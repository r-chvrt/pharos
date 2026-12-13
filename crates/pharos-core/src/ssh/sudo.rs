//! sudo on one server, password asked every time.
//!
//! - Offered only when `id -nG` shows the account in `sudo` or `wheel`
//!   (`docker` gives no prompt: it is already root-equivalent, and no sudo).
//! - The password goes to `sudo -S` through stdin, never on a command line;
//!   it is wiped from this buffer after the call and never stored or logged.
//! - `-k` ignores any cached sudo credential, so every run asks again.
//! - A wrong password ends the command (stdin is closed after one line): no
//!   retry loop.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use super::docker_exec::{RemoteExec, check_user};
use super::multi_exec::{
    MultiExecError, OUTPUT_MAX_BYTES, OutcomeStatus, ServerOutcome, validate_command,
};

pub const GROUPS_COMMAND: &str = "id -nG";
pub const GROUPS_TIMEOUT: Duration = Duration::from_secs(10);
pub const SUDO_GROUPS: [&str; 2] = ["sudo", "wheel"];
pub const MAX_PASSWORD_LEN: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SudoError {
    Command(MultiExecError),
    EmptyPassword,
    InvalidPassword,
    RootRefused,
    NotInSudoGroup,
    SshUnavailable,
    Timeout,
}

impl SudoError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Command(e) => e.code(),
            Self::EmptyPassword => "empty_password",
            Self::InvalidPassword => "invalid_password",
            Self::RootRefused => "root_refused",
            Self::NotInSudoGroup => "not_in_sudo_group",
            Self::SshUnavailable => "ssh_unavailable",
            Self::Timeout => "timeout",
        }
    }
}

pub fn in_sudo_group(id_output: &str) -> bool {
    id_output
        .split_whitespace()
        .any(|group| SUDO_GROUPS.contains(&group))
}

/// Wraps a validated command in a single-quoted `sh -c` run by `sudo -S`.
///
/// - `exec </dev/null` first: when sudo asks no password (NOPASSWD rule), the
///   password line is still on stdin and must never reach the command (`cat`
///   would print it, `sh` would run it).
/// - `LC_ALL=C` keeps sudo's messages in English so a refused password is
///   recognised; the command itself gets the account's locale back.
pub fn sudo_command(command: &str) -> String {
    let quoted = command.replace('\'', r"'\''");
    format!("LC_ALL=C sudo -S -k -p '' -- sh -c 'exec </dev/null; unset LC_ALL; {quoted}'")
}

/// The password as one stdin line; refuses what `sudo -S` could not read.
pub fn password_line(password: &str) -> Result<Vec<u8>, SudoError> {
    if password.is_empty() {
        return Err(SudoError::EmptyPassword);
    }
    if password.len() > MAX_PASSWORD_LEN || password.contains(['\n', '\r', '\0']) {
        return Err(SudoError::InvalidPassword);
    }
    let mut line = Vec::with_capacity(password.len() + 1);
    line.extend_from_slice(password.as_bytes());
    line.push(b'\n');
    Ok(line)
}

/// sudo's default lecture, printed before the first password prompt of an
/// account: part of sudo's own output, not of the command's.
const LECTURE_LINES: [&str; 6] = [
    "We trust you have received the usual lecture from the local System",
    "Administrator. It usually boils down to these three things:",
    "#1) Respect the privacy of others.",
    "#2) Think before you type.",
    "#3) With great power comes great responsibility.",
    "For security reasons, the password you type will not be visible.",
];

/// True only when the output is sudo's own refusal and nothing else: a refused
/// password means the command never ran, so a command that printed one of
/// these words itself stays an ordinary error.
fn auth_failed(output: &str, username: &str) -> bool {
    let not_sudoer = format!("{username} is not in the sudoers file");
    let not_allowed = format!("Sorry, user {username} may not run sudo");
    let own = |line: &str| line.strip_prefix("sudo: ").unwrap_or(line).to_string();
    let is_sudo_line = |line: &str| {
        line == "Sorry, try again."
            || LECTURE_LINES.contains(&line)
            || line.starts_with("sudo: ")
            || line.starts_with(&not_sudoer)
            || line.starts_with(&not_allowed)
    };
    let refusal = |line: &str| {
        let text = own(line);
        (line.starts_with("sudo: ")
            && (text.contains("incorrect password attempt")
                || text.contains("no password was provided")
                || text.contains("a password is required")))
            || text.starts_with(&not_sudoer)
            || line.starts_with(&not_allowed)
    };
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    !lines.is_empty() && lines.iter().all(|l| is_sudo_line(l)) && lines.iter().any(|l| refusal(l))
}

/// Read-only check, run before the sudo option is offered.
pub async fn can_sudo(exec: &dyn RemoteExec, username: &str) -> Result<bool, SudoError> {
    check_user(username).map_err(|_| SudoError::RootRefused)?;
    let out = tokio::time::timeout(
        GROUPS_TIMEOUT,
        exec.exec(GROUPS_COMMAND.to_string(), 4096, false),
    )
    .await
    .map_err(|_| SudoError::Timeout)?
    .map_err(|_| SudoError::SshUnavailable)?;
    Ok(out.exit_status == Some(0) && in_sudo_group(&String::from_utf8_lossy(&out.output)))
}

/// Runs `command` with sudo on one server. `password` is wiped before returning.
pub async fn run_with_sudo(
    exec: Arc<dyn RemoteExec>,
    server_id: String,
    username: &str,
    command: &str,
    password: &mut String,
    limit: Duration,
) -> Result<ServerOutcome, SudoError> {
    let line = password_line(password);
    wipe(password);
    let mut line = line?;
    let result = run_checked(exec, server_id, username, command, &line, limit).await;
    line.fill(0);
    result
}

async fn run_checked(
    exec: Arc<dyn RemoteExec>,
    server_id: String,
    username: &str,
    command: &str,
    line: &[u8],
    limit: Duration,
) -> Result<ServerOutcome, SudoError> {
    check_user(username).map_err(|_| SudoError::RootRefused)?;
    let command = validate_command(command).map_err(SudoError::Command)?;
    // Checked again here: the UI hides the option, the backend enforces it.
    if !can_sudo(exec.as_ref(), username).await? {
        return Err(SudoError::NotInSudoGroup);
    }
    let started = Instant::now();
    let run = exec.exec_with_input(sudo_command(&command), line, OUTPUT_MAX_BYTES, true);
    let result = tokio::time::timeout(limit, run).await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let out = match result {
        Err(_) => {
            return Ok(ServerOutcome {
                duration_ms,
                ..ServerOutcome::without_run(server_id, OutcomeStatus::Timeout)
            });
        }
        Ok(Err(_)) => return Err(SudoError::SshUnavailable),
        Ok(Ok(out)) => out,
    };
    let output = String::from_utf8_lossy(&out.output).into_owned();
    let status = match out.exit_status {
        Some(0) => OutcomeStatus::Ok,
        _ if auth_failed(&output, username) => OutcomeStatus::AuthFailed,
        _ => OutcomeStatus::Error,
    };
    Ok(ServerOutcome {
        server_id,
        status,
        exit_status: out.exit_status,
        output,
        truncated: out.truncated,
        duration_ms,
    })
}

fn wipe(secret: &mut String) {
    let mut bytes = std::mem::take(secret).into_bytes();
    bytes.fill(0);
}

#[cfg(test)]
mod tests {
    use super::super::docker_exec::fake::FakeExec;
    use super::*;

    #[test]
    fn detects_sudo_groups_only() {
        assert!(in_sudo_group("deploy adm sudo docker\n"));
        assert!(in_sudo_group("deploy wheel"));
        assert!(!in_sudo_group("deploy docker adm"));
        assert!(!in_sudo_group("sudoers deploy"));
        assert!(!in_sudo_group(""));
    }

    #[test]
    fn quotes_the_command_for_sh() {
        let prefix = "LC_ALL=C sudo -S -k -p '' -- sh -c 'exec </dev/null; unset LC_ALL; ";
        assert_eq!(
            sudo_command("systemctl restart nginx"),
            format!("{prefix}systemctl restart nginx'")
        );
        assert_eq!(
            sudo_command("echo 'a b'"),
            format!(r"{prefix}echo '\''a b'\'''")
        );
    }

    #[test]
    fn stdin_is_closed_before_the_command_runs() {
        // Regression guard for the password leak (NOPASSWD): stdin must be
        // closed inside `sh -c`, before anything of the user's command.
        let cmd = sudo_command("cat");
        let (sudo, script) = cmd.split_once(" -- sh -c '").unwrap();
        assert!(sudo.contains("sudo -S "), "{cmd}");
        assert!(script.starts_with("exec </dev/null; "), "{cmd}");
        assert!(script.ends_with("; cat'"), "{cmd}");
    }

    /// Replays the leak with a fake `sudo` that asks no password (NOPASSWD):
    /// the password line must reach neither `cat`, `sh` nor `read`.
    #[cfg(unix)]
    #[test]
    fn a_passwordless_sudo_never_hands_the_password_to_the_command() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        use std::process::{Command, Stdio};

        let dir = std::env::temp_dir().join(format!("pharos-fake-sudo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("sudo");
        std::fs::write(
            &fake,
            "#!/bin/sh\nwhile [ \"$1\" != \"--\" ]; do shift; done; shift\nexec \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!(
            "{}:{}",
            dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        for command in ["cat", "sh", "read l; echo \"[$l]\"", "head -c 64"] {
            let mut child = Command::new("sh")
                .arg("-c")
                .arg(sudo_command(command))
                .env("PATH", &path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            // The command may exit before reading stdin (passwordless sudo): a broken pipe is fine.
            match child.stdin.take().unwrap().write_all(b"FAKE-PW-LINE\n") {
                Err(err) if err.kind() != std::io::ErrorKind::BrokenPipe => panic!("{err}"),
                _ => {}
            }
            let out = child.wait_with_output().unwrap();
            let all = [out.stdout, out.stderr].concat();
            assert!(
                !String::from_utf8_lossy(&all).contains("FAKE-PW-LINE"),
                "{command}"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_sudo_refusals_count_as_a_wrong_password() {
        let first_use = "\nWe trust you have received the usual lecture from the local System\nAdministrator. It usually boils down to these three things:\n\n    #1) Respect the privacy of others.\n    #2) Think before you type.\n    #3) With great power comes great responsibility.\n\nFor security reasons, the password you type will not be visible.\n\nSorry, try again.\nsudo: 1 incorrect password attempt\n";
        assert!(auth_failed(first_use, "deploy"));
        let wrong = "Sorry, try again.\nsudo: 1 incorrect password attempt\n";
        assert!(auth_failed(wrong, "deploy"));
        assert!(auth_failed(
            "deploy is not in the sudoers file.\n",
            "deploy"
        ));
        assert!(auth_failed(
            "sudo: deploy is not in the sudoers file.\n",
            "deploy"
        ));
        assert!(auth_failed(
            "Sorry, user deploy may not run sudo on arcturus.\n",
            "deploy"
        ));
        // The command ran (as root) and failed: its own words do not count.
        assert!(!auth_failed("pam: Authentication failure\n", "deploy"));
        assert!(!auth_failed(
            "log line\nsudo: 1 incorrect password attempt\n",
            "deploy"
        ));
        assert!(!auth_failed("", "deploy"));
    }

    #[test]
    fn password_is_one_stdin_line() {
        assert_eq!(password_line("s3cret").unwrap(), b"s3cret\n");
        assert_eq!(password_line(""), Err(SudoError::EmptyPassword));
        assert_eq!(password_line("a\nb"), Err(SudoError::InvalidPassword));
        assert_eq!(
            password_line(&"x".repeat(MAX_PASSWORD_LEN + 1)),
            Err(SudoError::InvalidPassword)
        );
    }

    /// Answers `id -nG` with `groups`, then the sudo command with `reply`.
    struct Server {
        groups: FakeExec,
        reply: FakeExec,
    }

    impl RemoteExec for Server {
        fn exec(
            &self,
            command: String,
            max: usize,
            tail: bool,
        ) -> super::super::session::BoxFuture<
            '_,
            Result<super::super::docker_exec::ExecOutput, String>,
        > {
            self.groups.exec(command, max, tail)
        }
        fn exec_with_input<'a>(
            &'a self,
            command: String,
            input: &'a [u8],
            max: usize,
            tail: bool,
        ) -> super::super::session::BoxFuture<
            'a,
            Result<super::super::docker_exec::ExecOutput, String>,
        > {
            self.reply.exec_with_input(command, input, max, tail)
        }
    }

    fn server(groups: &[u8], reply: &[u8], code: u32) -> Arc<Server> {
        Arc::new(Server {
            groups: FakeExec::ok(groups, 0),
            reply: FakeExec::ok(reply, code),
        })
    }

    async fn run(
        server: Arc<Server>,
        user: &str,
        cmd: &str,
        password: &str,
    ) -> Result<ServerOutcome, SudoError> {
        let mut password = password.to_string();
        let out = run_with_sudo(
            server,
            "arcturus".into(),
            user,
            cmd,
            &mut password,
            Duration::from_secs(5),
        )
        .await;
        assert!(password.is_empty(), "password must be wiped");
        out
    }

    #[tokio::test]
    async fn sends_the_password_on_stdin_only() {
        let srv = server(b"deploy sudo\n", b"ok\n", 0);
        let out = run(srv.clone(), "deploy", "apt list --upgradable", "s3cret")
            .await
            .unwrap();
        assert_eq!(out.status, OutcomeStatus::Ok);
        assert_eq!(out.output, "ok\n");
        let seen = srv.reply.seen.lock().unwrap().clone();
        assert_eq!(seen, [sudo_command("apt list --upgradable")]);
        assert!(!seen[0].contains("s3cret"));
        assert_eq!(
            srv.reply.inputs.lock().unwrap().as_slice(),
            [b"s3cret\n".to_vec()]
        );
        assert_eq!(srv.groups.seen.lock().unwrap().as_slice(), [GROUPS_COMMAND]);
    }

    #[tokio::test]
    async fn reports_a_wrong_password_once() {
        let srv = server(
            b"deploy sudo",
            b"Sorry, try again.\nsudo: 1 incorrect password attempt\n",
            1,
        );
        let out = run(srv.clone(), "deploy", "id", "wrong").await.unwrap();
        assert_eq!(out.status, OutcomeStatus::AuthFailed);
        assert_eq!(srv.reply.inputs.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn refuses_before_sending_anything() {
        let cases: [(&[u8], &str, &str, &str, SudoError); 5] = [
            (
                b"deploy docker",
                "deploy",
                "id",
                "pw",
                SudoError::NotInSudoGroup,
            ),
            (b"root sudo", "root", "id", "pw", SudoError::RootRefused),
            (
                b"deploy sudo",
                "deploy",
                "sudo id",
                "pw",
                SudoError::Command(MultiExecError::SudoRefused),
            ),
            (
                b"deploy sudo",
                "deploy",
                "id\nreboot",
                "pw",
                SudoError::Command(MultiExecError::MultiLine),
            ),
            (b"deploy sudo", "deploy", "id", "", SudoError::EmptyPassword),
        ];
        for (groups, user, cmd, pw, expected) in cases {
            let srv = server(groups, b"", 0);
            assert_eq!(
                run(srv.clone(), user, cmd, pw).await.unwrap_err(),
                expected,
                "{cmd}"
            );
            assert!(srv.reply.inputs.lock().unwrap().is_empty());
        }
    }
}
