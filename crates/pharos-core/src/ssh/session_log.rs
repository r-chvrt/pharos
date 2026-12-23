//! Recording of a terminal session to a local text file, on request only.
//!
//! Only what the server displays is written, never the keys typed. The file is
//! plain text and can hold secrets shown on screen: it is private to the user
//! on Unix, and the console asks for an explicit acknowledgement first.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Longest line kept in memory; a longer one is written in several parts.
const MAX_LINE: usize = 64 * 1024;
const MAX_CSI_PARAMS: usize = 32;

#[derive(Default)]
enum State {
    #[default]
    Text,
    Escape,
    Csi(String),
    /// Window title and other strings that are never displayed.
    Hidden,
    /// Escape seen inside such a string: `ESC \` ends it.
    HiddenEscape,
}

/// Turns a terminal stream into readable text: colors and titles are dropped,
/// and edits of the current line (Backspace, history recall, progress bars)
/// are applied. Full-screen programs only leave fragments.
// ponytail: one column per character; wide characters can shift an edited line.
struct Renderer {
    cols: usize,
    state: State,
    utf8: Vec<u8>,
    line: Vec<char>,
    cursor: usize,
}

impl Renderer {
    fn new(cols: u16) -> Self {
        Self {
            cols: usize::from(cols.max(1)),
            state: State::default(),
            utf8: Vec::new(),
            line: Vec::new(),
            cursor: 0,
        }
    }

    /// Consumes terminal bytes and returns the lines they complete.
    fn push(&mut self, bytes: &[u8]) -> String {
        let mut out = String::new();
        for &byte in bytes {
            self.byte(byte, &mut out);
        }
        out
    }

    fn byte(&mut self, byte: u8, out: &mut String) {
        // CAN and SUB abort any sequence.
        if matches!(byte, 0x18 | 0x1a) {
            self.state = State::Text;
            return;
        }
        match std::mem::take(&mut self.state) {
            State::Text => self.text(byte, out),
            State::Escape => match byte {
                b'[' => self.state = State::Csi(String::new()),
                b']' | b'P' | b'X' | b'^' | b'_' => self.state = State::Hidden,
                // Intermediate bytes, as in the charset selection `ESC ( B`.
                0x20..=0x2f | 0x1b => self.state = State::Escape,
                _ => {}
            },
            State::Csi(mut params) => match byte {
                0x40..=0x7e => self.csi(&params, byte, out),
                0x1b => self.state = State::Escape,
                _ => {
                    if params.len() < MAX_CSI_PARAMS && (0x20..0x40).contains(&byte) {
                        params.push(char::from(byte));
                    }
                    self.state = State::Csi(params);
                }
            },
            State::Hidden => match byte {
                0x07 => {}
                0x1b => self.state = State::HiddenEscape,
                _ => self.state = State::Hidden,
            },
            State::HiddenEscape => {
                if byte != b'\\' {
                    self.state = State::Escape;
                    self.byte(byte, out);
                }
            }
        }
    }

    fn text(&mut self, byte: u8, out: &mut String) {
        if byte < 0x80 && !self.utf8.is_empty() {
            self.utf8.clear();
            self.put('\u{fffd}', out);
        }
        match byte {
            0x1b => self.state = State::Escape,
            b'\n' => self.end_line(out),
            b'\r' => self.cursor = self.row_start(),
            0x08 => self.cursor = self.cursor.saturating_sub(1),
            b'\t' | 0x20..=0x7e => self.put(char::from(byte), out),
            0x80.. => self.multibyte(byte, out),
            _ => {}
        }
    }

    fn multibyte(&mut self, byte: u8, out: &mut String) {
        self.utf8.push(byte);
        let decoded = match std::str::from_utf8(&self.utf8) {
            Ok(text) => text.chars().next(),
            // More bytes of the same character may come in the next chunk.
            Err(err) if err.error_len().is_none() => return,
            Err(_) => Some('\u{fffd}'),
        };
        self.utf8.clear();
        if let Some(c) = decoded.filter(|c| !c.is_control()) {
            self.put(c, out);
        }
    }

    fn csi(&mut self, params: &str, action: u8, out: &mut String) {
        // Private modes (`?25h`), colors and the like display nothing.
        let first = params.split(';').next().unwrap_or("");
        let Ok(value) = (if first.is_empty() { "0" } else { first }).parse::<usize>() else {
            return;
        };
        let count = value.clamp(1, 1000);
        let row = self.row_start();
        match action {
            b'C' => self.cursor = (self.cursor + count).min(MAX_LINE),
            b'D' => self.cursor = self.cursor.saturating_sub(count),
            b'G' => self.cursor = row + count - 1,
            // A long command wraps over several rows of the same line.
            b'A' if self.cursor >= count * self.cols => self.cursor -= count * self.cols,
            b'B' if self.cursor + count * self.cols <= self.line.len() => {
                self.cursor += count * self.cols;
            }
            b'K' => match value {
                0 => self.erase(self.cursor, row + self.cols),
                1 => self.erase(row, self.cursor + 1),
                _ => self.erase(row, row + self.cols),
            },
            b'J' if value == 0 => self.erase(self.cursor, usize::MAX),
            b'X' => self.erase(self.cursor, self.cursor + count),
            b'P' => {
                let start = self.cursor.min(self.line.len());
                let end = (start + count).min(self.line.len());
                self.line.drain(start..end);
            }
            b'@' if self.cursor < self.line.len() && self.line.len() < MAX_LINE => {
                let blanks = std::iter::repeat_n(' ', count);
                self.line.splice(self.cursor..self.cursor, blanks);
            }
            // The cursor leaves the line: what follows is other text.
            b'A' | b'B' | b'E' | b'F' | b'H' | b'J' | b'd' | b'f' if !self.line.is_empty() => {
                self.end_line(out);
            }
            _ => {}
        }
    }

    /// First column of the screen row that holds the cursor.
    fn row_start(&self) -> usize {
        self.cursor.saturating_sub(1) / self.cols * self.cols
    }

    fn erase(&mut self, from: usize, to: usize) {
        if to >= self.line.len() {
            self.line.truncate(from);
        } else if from < to {
            self.line[from..to].fill(' ');
        }
    }

    fn put(&mut self, c: char, out: &mut String) {
        if self.cursor >= MAX_LINE || self.line.len() >= MAX_LINE {
            self.flush(out);
        }
        if self.cursor > self.line.len() {
            self.line.resize(self.cursor, ' ');
        }
        if self.cursor < self.line.len() {
            self.line[self.cursor] = c;
        } else {
            self.line.push(c);
        }
        self.cursor += 1;
    }

    fn end_line(&mut self, out: &mut String) {
        while self.line.last() == Some(&' ') {
            self.line.pop();
        }
        self.flush(out);
        out.push('\n');
    }

    /// Moves the current line, even unfinished, to `out`.
    fn flush(&mut self, out: &mut String) {
        out.extend(self.line.drain(..));
        self.cursor = 0;
    }
}

struct SessionLog {
    path: PathBuf,
    file: File,
    renderer: Renderer,
}

impl SessionLog {
    fn finish(mut self) -> io::Result<()> {
        let mut rest = String::new();
        self.renderer.flush(&mut rest);
        if !rest.is_empty() {
            rest.push('\n');
            self.file.write_all(rest.as_bytes())?;
        }
        self.file.sync_all()
    }
}

/// Creates or empties the file, readable by its owner only on Unix.
fn create_private(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let file = options.mode(0o600).open(path)?;
        // An existing file keeps its own mode when opened.
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.set_len(0)?;
        Ok(file)
    }
    #[cfg(not(unix))]
    options.truncate(true).open(path)
}

/// Recordings in progress, by session id. Errors are stable codes.
#[derive(Default)]
pub struct SessionLogs(Mutex<HashMap<u64, SessionLog>>);

impl SessionLogs {
    fn logs(&self) -> std::sync::MutexGuard<'_, HashMap<u64, SessionLog>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Starts recording a session. `is_open` is read once the table is locked,
    /// so that a session that closes meanwhile cannot leave a recording behind.
    pub fn start(
        &self,
        session_id: u64,
        path: PathBuf,
        cols: u16,
        is_open: impl FnOnce() -> bool,
    ) -> Result<(), String> {
        let mut logs = self.logs();
        if !is_open() {
            return Err("session_closed".to_string());
        }
        // Emptying the file of a running recording would destroy it.
        if logs.contains_key(&session_id) || logs.values().any(|log| same_file(&log.path, &path)) {
            return Err("recording_in_use".to_string());
        }
        let file = create_private(&path).map_err(|_| "recording_failed".to_string())?;
        let renderer = Renderer::new(cols);
        logs.insert(
            session_id,
            SessionLog {
                path,
                file,
                renderer,
            },
        );
        Ok(())
    }

    /// Adds terminal output, if the session is recorded. On a write error the
    /// recording stops.
    pub fn record(&self, session_id: u64, bytes: impl FnOnce() -> Vec<u8>) -> Result<(), String> {
        let mut logs = self.logs();
        let Some(log) = logs.get_mut(&session_id) else {
            return Ok(());
        };
        let text = log.renderer.push(&bytes());
        if log.file.write_all(text.as_bytes()).is_err() {
            logs.remove(&session_id);
            return Err("recording_failed".to_string());
        }
        Ok(())
    }

    pub fn resize(&self, session_id: u64, cols: u16) {
        if let Some(log) = self.logs().get_mut(&session_id) {
            log.renderer.cols = usize::from(cols.max(1));
        }
    }

    /// Writes the unfinished line and closes the file.
    pub fn stop(&self, session_id: u64) -> Result<(), String> {
        let log = self.logs().remove(&session_id);
        log.map_or(Ok(()), SessionLog::finish)
            .map_err(|_| "recording_failed".to_string())
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pharos-log-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn render(cols: u16, input: &str) -> String {
        let mut renderer = Renderer::new(cols);
        // One byte at a time: chunks can cut sequences and characters anywhere.
        let mut out: String = input.bytes().map(|b| renderer.push(&[b])).collect();
        renderer.flush(&mut out);
        out
    }

    #[test]
    fn colors_titles_and_modes_are_dropped() {
        let input = "\x1b]0;me@host: ~\x07\x1b[?2004h\x1b[01;32mme@host\x1b[0m:~$ ls\r\n\
                     \x1b[?2004l\r\x1b(Bété 日本\x07\r\n\x1bP+q\x1b\\ok\r\n";
        assert_eq!(render(80, input), "me@host:~$ ls\nété 日本\nok\n");
    }

    #[test]
    fn line_edits_are_applied() {
        // Backspace, as echoed by bash.
        assert_eq!(render(80, "$ lss\x08\x1b[K -l\r\n"), "$ ls -l\n");
        // A character inserted in the middle after two left arrows.
        assert_eq!(render(80, "$ abd\x08\x08Xbd\x08\x08\r\n"), "$ aXbd\n");
        // History recall replaces the previous entry.
        assert_eq!(render(80, "$ first\r\x1b[2C\x1b[Ksecond\r\n"), "$ second\n");
        assert_eq!(render(80, "10%\r50%\r100%\r\n"), "100%\n");
        assert_eq!(render(80, "$ abcd\x08\x08\x1b[P\r\n"), "$ abd\n");
        assert_eq!(render(80, "$ ac\x08\x1b[@b\r\n"), "$ abc\n");
    }

    #[test]
    fn a_wrapped_command_stays_whole() {
        // At the right edge readline prints the next character, then CR.
        assert_eq!(render(10, "$ abcdefgh \rijkl\r\n"), "$ abcdefghijkl\n");
        assert_eq!(render(10, "0123456789\r\nnext\r\n"), "0123456789\nnext\n");
    }

    #[test]
    fn a_cleared_screen_starts_a_new_line() {
        assert_eq!(render(80, "$ a\x1b[H\x1b[2J$ b\r\n"), "$ a\n$ b\n");
    }

    #[test]
    fn hostile_output_stays_bounded() {
        let mut renderer = Renderer::new(80);
        for _ in 0..200 {
            renderer.push(b"\x1b[999999999C\x1b[1000@\x1b[99999999999999999999999Gx");
            renderer.push(&[0xff, 0xc3, b'a', 0x9b]);
        }
        renderer.push(&b"\x1b[D\x1b[1000@".repeat(200));
        assert!(renderer.line.len() <= MAX_LINE + 1000);
        renderer.push("y".repeat(3 * MAX_LINE).as_bytes());
        assert!(renderer.line.len() <= MAX_LINE + 1000);
    }

    #[test]
    fn a_recording_writes_only_its_session_and_ends_cleanly() {
        let dir = temp_dir("write");
        let path = dir.join("log.txt");
        std::fs::write(&path, "previous content, longer than the new one").unwrap();
        let logs = SessionLogs::default();
        logs.start(1, path.clone(), 80, || true).unwrap();
        logs.record(1, || b"hello\r\n$ ".to_vec()).unwrap();
        logs.record(2, || panic!("session 2 is not recorded"))
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello\n");
        logs.stop(1).unwrap();
        logs.record(1, || panic!("stopped")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello\n$ \n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_recording_is_refused_on_a_closed_session_or_a_file_in_use() {
        let dir = temp_dir("refused");
        let path = dir.join("log.txt");
        let logs = SessionLogs::default();
        assert_eq!(
            logs.start(1, path.clone(), 80, || false),
            Err("session_closed".to_string())
        );
        assert!(!path.exists());
        logs.start(1, path.clone(), 80, || true).unwrap();
        logs.record(1, || b"kept\r\n".to_vec()).unwrap();
        assert_eq!(
            logs.start(2, path.clone(), 80, || true),
            Err("recording_in_use".to_string())
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept\n");
        assert_eq!(
            logs.start(2, dir.join("missing/log.txt"), 80, || true),
            Err("recording_failed".to_string())
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_stops_the_recording() {
        let logs = SessionLogs::default();
        let file = File::options().write(true).open("/dev/full").unwrap();
        logs.logs().insert(
            1,
            SessionLog {
                path: "/dev/full".into(),
                file,
                renderer: Renderer::new(80),
            },
        );
        assert!(logs.record(1, || b"x\r\n".to_vec()).is_err());
        assert!(logs.logs().is_empty());
    }
}
