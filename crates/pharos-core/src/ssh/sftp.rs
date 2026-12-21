//! Read-only remote file browsing over SFTP.
//!
//! [`RemoteFs`] only has read operations, so nothing above it can write. On top
//! of it, [`ReadOnlyBrowser`] confines every path to the server's configured
//! roots: paths are normalized lexically, then resolved on the server
//! (`realpath`) and checked again, so `..` or a symlink cannot escape a root.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::stream::{self, StreamExt};
use serde::Serialize;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use super::session::BoxFuture;

pub const HOME_ROOT: &str = "~";
pub const MAX_ROOTS: usize = 10;
const MAX_LINKS_RESOLVED: usize = 200;
/// Links resolved at once: each one costs two round trips.
const LINKS_IN_PARALLEL: usize = 16;
/// Entries sent to the UI per directory; larger directories are truncated.
pub const MAX_ENTRIES: usize = 2000;
pub(crate) const CHUNK: usize = 64 * 1024;
/// Bytes shown by the text preview; larger files show their beginning.
pub const MAX_TEXT_PREVIEW: usize = 1024 * 1024;

/// `(bytes done, total if known)`.
pub type Progress<'a> = &'a (dyn Fn(u64, Option<u64>) + Send + Sync);

pub fn default_roots() -> Vec<String> {
    vec![HOME_ROOT.to_string(), "/opt/stacks".to_string()]
}

/// Displayed as `code` or `code: detail`; the interface translates the code.
/// Details are raw values (names, library messages), never sentences.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FsError {
    #[error("permission_denied")]
    PermissionDenied,
    #[error("not_found")]
    NotFound,
    #[error("sftp_unavailable: {0}")]
    Unavailable(String),
    #[error("outside_root")]
    OutsideRoot,
    #[error("invalid_path: {0}")]
    InvalidPath(String),
    #[error("not_a_file")]
    NotAFile,
    #[error("not_a_dir")]
    NotADir,
    #[error("upload_name_refused: {0}")]
    UploadNameRefused(String),
    #[error("remote_is_dir: {0}")]
    RemoteIsDir(String),
    #[error("remote_special: {0}")]
    RemoteSpecial(String),
    #[error("local_changed")]
    LocalChanged,
    #[error("part_exists: {0}")]
    PartExists(String),
    #[error("unsafe_replace")]
    UnsafeReplace,
    #[error("upload_disabled")]
    UploadDisabled,
    #[error("upload_reconnect")]
    UploadNeedsReconnect,
    #[error("interrupted: {0}")]
    Interrupted(String),
    #[error("cancelled")]
    Cancelled,
    #[error("exists")]
    Exists,
    #[error("appeared_meanwhile")]
    AppearedMeanwhile,
    #[error("remote_exists")]
    RemoteExists,
    #[error("no_roots")]
    NoRoots,
    #[error("local_io: {0}")]
    LocalIo(String),
    #[error("not_text")]
    NotText,
    #[error("sftp_error: {0}")]
    Other(String),
}

impl FsError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::PermissionDenied => "permission_denied",
            Self::NotFound => "not_found",
            Self::Unavailable(_) => "sftp_unavailable",
            Self::OutsideRoot => "outside_root",
            Self::InvalidPath(_) => "invalid_path",
            Self::NotAFile => "not_a_file",
            Self::NotADir => "not_a_dir",
            Self::UploadNameRefused(_) => "upload_name_refused",
            Self::RemoteIsDir(_) => "remote_is_dir",
            Self::RemoteSpecial(_) => "remote_special",
            Self::LocalChanged => "local_changed",
            Self::PartExists(_) => "part_exists",
            Self::UnsafeReplace => "unsafe_replace",
            Self::UploadDisabled => "upload_disabled",
            Self::UploadNeedsReconnect => "upload_reconnect",
            Self::Interrupted(_) => "interrupted",
            Self::Cancelled => "cancelled",
            Self::Exists => "exists",
            Self::AppearedMeanwhile => "appeared_meanwhile",
            Self::RemoteExists => "remote_exists",
            Self::NoRoots => "no_roots",
            Self::LocalIo(_) => "local_io",
            Self::NotText => "not_text",
            Self::Other(_) => "sftp_error",
        }
    }

    pub fn view(&self) -> FsErrorView {
        FsErrorView {
            code: self.code(),
            detail: error_detail(&self.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FsErrorView {
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The `detail` part of a `code: detail` error text.
pub fn error_detail(text: &str) -> Option<String> {
    text.split_once(": ").map(|(_, detail)| detail.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawAttrs {
    pub kind: EntryKind,
    pub size: Option<u64>,
    pub mtime: Option<u64>,
    /// Unix permission bits (lower 12 bits are used).
    pub mode: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawEntry {
    pub name: String,
    /// Attributes of the entry itself (symlinks are not followed).
    pub attrs: RawAttrs,
}

pub type RemoteReader = Box<dyn AsyncRead + Send + Unpin>;

/// Read-only remote filesystem. There is intentionally no write method.
pub trait RemoteFs: Send + Sync {
    fn realpath(&self, path: String) -> BoxFuture<'_, Result<String, FsError>>;
    fn read_dir(&self, path: String) -> BoxFuture<'_, Result<Vec<RawEntry>, FsError>>;
    /// Follows symlinks.
    fn stat(&self, path: String) -> BoxFuture<'_, Result<RawAttrs, FsError>>;
    /// Opens a file for reading only.
    fn open_read(&self, path: String) -> BoxFuture<'_, Result<RemoteReader, FsError>>;
}

/// Lexical normalization of an absolute POSIX path: collapses `//` and `.`,
/// refuses `..`, NUL and relative paths.
pub fn normalize_remote_path(raw: &str) -> Result<String, FsError> {
    if !raw.starts_with('/') {
        return Err(FsError::InvalidPath(raw.to_string()));
    }
    if raw.contains('\0') {
        return Err(FsError::InvalidPath("NUL".into()));
    }
    let mut parts = Vec::new();
    for part in raw.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(FsError::InvalidPath("..".into())),
            p => parts.push(p),
        }
    }
    Ok(format!("/{}", parts.join("/")))
}

fn is_forbidden_root(path: &str) -> bool {
    path == "/" || path == "/root" || path.starts_with("/root/")
}

/// Validates the roots typed in the settings (`~` or absolute paths).
pub fn validate_roots(raw: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for root in raw.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
        let normalized = if root == HOME_ROOT {
            HOME_ROOT.to_string()
        } else {
            let n =
                normalize_remote_path(root).map_err(|_| format!("root_path_invalid: {root}"))?;
            if is_forbidden_root(&n) {
                return Err(format!("root_path_forbidden: {n}"));
            }
            n
        };
        if !out.contains(&normalized) {
            out.push(normalized);
        }
    }
    if out.is_empty() {
        return Ok(default_roots());
    }
    if out.len() > MAX_ROOTS {
        return Err(format!("too_many_roots: {MAX_ROOTS}"));
    }
    Ok(out)
}

pub fn is_within(root: &str, path: &str) -> bool {
    path == root || path.starts_with(&format!("{}/", root.trim_end_matches('/')))
}

pub fn join_remote(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

/// `rwxr-xr-x` from permission bits.
pub fn format_mode(mode: u32) -> String {
    let flags = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    flags
        .iter()
        .map(|(bit, c)| if mode & bit != 0 { *c } else { '-' })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SftpRoot {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub size: Option<u64>,
    pub modified: Option<u64>,
    pub permissions: Option<String>,
    /// For symlinks: resolved target, when it could be resolved.
    pub link_target: Option<String>,
    /// For symlinks: whether the target stays inside an allowed root.
    pub link_allowed: Option<bool>,
    /// For symlinks: kind of the target.
    pub target_kind: Option<EntryKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub path: String,
    pub root: String,
    pub entries: Vec<RemoteEntry>,
    /// Number of entries in the directory before truncation.
    pub total: usize,
    /// True when only the first [`MAX_ENTRIES`] entries (by name) are returned.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TextPreview {
    pub text: String,
    /// True when only the first [`MAX_TEXT_PREVIEW`] bytes are returned.
    pub truncated: bool,
    pub size: Option<u64>,
}

/// UTF-8 text without NUL bytes; a cut inside the last character is dropped.
fn decode_text(mut bytes: Vec<u8>, truncated: bool) -> Result<String, FsError> {
    if bytes.contains(&0) {
        return Err(FsError::NotText);
    }
    match std::str::from_utf8(&bytes) {
        Ok(_) => {}
        Err(e) if truncated && e.error_len().is_none() => bytes.truncate(e.valid_up_to()),
        Err(_) => return Err(FsError::NotText),
    }
    String::from_utf8(bytes).map_err(|_| FsError::NotText)
}

pub struct ReadOnlyBrowser<'a> {
    fs: &'a dyn RemoteFs,
    roots: Vec<String>,
}

impl<'a> ReadOnlyBrowser<'a> {
    /// Resolves the configured roots on the server (`~` = login home). Roots that
    /// do not exist or resolve to a forbidden place are dropped.
    pub async fn new(fs: &'a dyn RemoteFs, configured: &[String]) -> Result<Self, FsError> {
        let mut roots = Vec::new();
        for root in configured {
            let target = if root == HOME_ROOT {
                ".".to_string()
            } else {
                root.clone()
            };
            let resolved = match fs.realpath(target).await {
                Ok(p) => normalize_remote_path(&p)?,
                Err(FsError::Unavailable(m)) => return Err(FsError::Unavailable(m)),
                Err(_) => continue,
            };
            if !is_forbidden_root(&resolved) && !roots.contains(&resolved) {
                roots.push(resolved);
            }
        }
        Self::from_resolved(fs, roots)
    }

    /// Builds a browser from roots already resolved for this session (see [`RootsCache`]).
    pub fn from_resolved(fs: &'a dyn RemoteFs, roots: Vec<String>) -> Result<Self, FsError> {
        if roots.is_empty() {
            return Err(FsError::NoRoots);
        }
        Ok(Self { fs, roots })
    }

    pub fn resolved_roots(&self) -> &[String] {
        &self.roots
    }

    pub fn roots(&self) -> Vec<SftpRoot> {
        self.roots
            .iter()
            .map(|r| SftpRoot {
                label: r
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(r)
                    .to_string(),
                path: r.clone(),
            })
            .collect()
    }

    fn root_of(&self, path: &str) -> Option<&str> {
        self.roots
            .iter()
            .filter(|r| is_within(r, path))
            .max_by_key(|r| r.len())
            .map(String::as_str)
    }

    /// Normalizes, checks against roots, resolves on the server, checks again.
    pub async fn resolve(&self, raw: &str) -> Result<(String, String), FsError> {
        let lexical = normalize_remote_path(raw)?;
        if self.root_of(&lexical).is_none() {
            return Err(FsError::OutsideRoot);
        }
        let real = normalize_remote_path(&self.fs.realpath(lexical).await?)?;
        let root = self.root_of(&real).ok_or(FsError::OutsideRoot)?.to_string();
        Ok((real, root))
    }

    pub async fn list(&self, raw: &str) -> Result<Listing, FsError> {
        let (path, root) = self.resolve(raw).await?;
        let mut raw_entries = self.fs.read_dir(path.clone()).await?;
        raw_entries.retain(|e| e.name != "." && e.name != ".." && !e.name.contains('/'));
        let total = raw_entries.len();
        let truncated = total > MAX_ENTRIES;
        if truncated {
            raw_entries.sort_by(|a, b| a.name.cmp(&b.name));
            raw_entries.truncate(MAX_ENTRIES);
        }
        let mut links_left = MAX_LINKS_RESOLVED;
        let pending = raw_entries.into_iter().map(|e| {
            let follow = e.attrs.kind == EntryKind::Symlink && links_left > 0;
            if follow {
                links_left -= 1;
            }
            self.entry(join_remote(&path, &e.name), e, follow)
        });
        // `buffered` keeps the order of the directory.
        let entries = stream::iter(pending)
            .buffered(LINKS_IN_PARALLEL)
            .collect()
            .await;
        Ok(Listing {
            path,
            root,
            entries,
            total,
            truncated,
        })
    }

    async fn entry(&self, path: String, raw: RawEntry, follow: bool) -> RemoteEntry {
        let (mut link_target, mut link_allowed, mut target_kind) = (None, None, None);
        if follow
            && let Ok(target) = self.fs.realpath(path.clone()).await
            && let Ok(target) = normalize_remote_path(&target)
        {
            let allowed = self.root_of(&target).is_some();
            link_allowed = Some(allowed);
            // Never touch a target outside the roots, not even with stat.
            if allowed {
                target_kind = self.fs.stat(target.clone()).await.ok().map(|a| a.kind);
            }
            link_target = Some(target);
        }
        RemoteEntry {
            name: raw.name,
            path,
            kind: raw.attrs.kind,
            size: raw.attrs.size,
            modified: raw.attrs.mtime,
            permissions: raw.attrs.mode.map(format_mode),
            link_target,
            link_allowed,
            target_kind,
        }
    }

    /// Reads the beginning of a text file for display. Binary files are refused.
    pub async fn read_text(&self, raw: &str) -> Result<TextPreview, FsError> {
        let (path, _root) = self.resolve(raw).await?;
        let attrs = self.fs.stat(path.clone()).await?;
        if attrs.kind != EntryKind::File {
            return Err(FsError::NotAFile);
        }
        let reader = self.fs.open_read(path).await?;
        let mut bytes = Vec::new();
        reader
            .take(MAX_TEXT_PREVIEW as u64 + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(|e| FsError::Interrupted(e.to_string()))?;
        let truncated = bytes.len() > MAX_TEXT_PREVIEW;
        bytes.truncate(MAX_TEXT_PREVIEW);
        Ok(TextPreview {
            text: decode_text(bytes, truncated)?,
            truncated,
            size: attrs.size,
        })
    }

    /// Downloads a remote file to `dest` through a `.pharos-part` temp file.
    /// Never overwrites unless `overwrite` is true.
    pub async fn download(
        &self,
        raw: &str,
        dest: &Path,
        overwrite: bool,
        cancel: &AtomicBool,
        progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<u64, FsError> {
        let (path, _root) = self.resolve(raw).await?;
        let attrs = self.fs.stat(path.clone()).await?;
        if attrs.kind != EntryKind::File {
            return Err(FsError::NotAFile);
        }
        if dest.exists() && !overwrite {
            return Err(FsError::Exists);
        }
        let part = part_path(dest);
        if part.exists() {
            return Err(FsError::PartExists(
                part.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ));
        }
        let result = self
            .copy_to(&path, &part, attrs.size, cancel, progress)
            .await;
        match result {
            Ok(n) => {
                // A file may have appeared at `dest` during a long download:
                // without explicit consent, do not replace it.
                if !overwrite && dest.exists() {
                    let _ = std::fs::remove_file(&part);
                    return Err(FsError::AppearedMeanwhile);
                }
                std::fs::rename(&part, dest).map_err(|e| {
                    let _ = std::fs::remove_file(&part);
                    FsError::LocalIo(e.to_string())
                })?;
                Ok(n)
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                Err(e)
            }
        }
    }

    async fn copy_to(
        &self,
        path: &str,
        part: &Path,
        total: Option<u64>,
        cancel: &AtomicBool,
        progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<u64, FsError> {
        let mut reader = self.fs.open_read(path.to_string()).await?;
        // create_new: never clobber an unrelated file that happens to have this name.
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(part)
            .await
            .map_err(|e| FsError::LocalIo(e.to_string()))?;
        let mut buf = vec![0u8; CHUNK];
        let mut received: u64 = 0;
        progress(0, total);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(FsError::Cancelled);
            }
            let n = reader
                .read(&mut buf)
                .await
                .map_err(|e| FsError::Interrupted(e.to_string()))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])
                .await
                .map_err(|e| FsError::LocalIo(e.to_string()))?;
            received += n as u64;
            progress(received, total);
        }
        if let Some(expected) = total
            && received < expected
        {
            return Err(FsError::Interrupted(format!("{received}/{expected}")));
        }
        file.flush()
            .await
            .map_err(|e| FsError::LocalIo(e.to_string()))?;
        // Data must be on disk before the file is renamed and reported as done.
        file.sync_all()
            .await
            .map_err(|e| FsError::LocalIo(e.to_string()))?;
        Ok(received)
    }
}

/// `(configured roots, roots resolved on the server)`.
type ResolvedRoots = (Vec<String>, Vec<String>);

/// Roots resolved once per session: avoids a `realpath` round trip per root on
/// every navigation. Re-resolved when the configured roots change.
#[derive(Default)]
pub struct RootsCache {
    entries: Mutex<HashMap<u64, ResolvedRoots>>,
}

impl RootsCache {
    pub async fn browser<'a>(
        &self,
        session_id: u64,
        fs: &'a dyn RemoteFs,
        configured: &[String],
    ) -> Result<ReadOnlyBrowser<'a>, FsError> {
        let cached = self
            .entries
            .lock()
            .ok()
            .and_then(|m| m.get(&session_id).cloned())
            .filter(|(conf, _)| conf.as_slice() == configured)
            .map(|(_, resolved)| resolved);
        if let Some(resolved) = cached {
            return ReadOnlyBrowser::from_resolved(fs, resolved);
        }
        let browser = ReadOnlyBrowser::new(fs, configured).await?;
        if let Ok(mut m) = self.entries.lock() {
            m.insert(
                session_id,
                (configured.to_vec(), browser.resolved_roots().to_vec()),
            );
        }
        Ok(browser)
    }

    pub fn forget(&self, session_id: u64) {
        if let Ok(mut m) = self.entries.lock() {
            m.remove(&session_id);
        }
    }
}

pub fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".pharos-part");
    dest.with_file_name(name)
}

#[cfg(test)]
pub(crate) mod fake {
    //! In-memory read-only filesystem with symlinks, for tests.
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Clone)]
    pub enum Node {
        Dir,
        File(Vec<u8>, u32),
        Link(String),
    }

    pub struct FakeFs {
        pub home: String,
        pub nodes: BTreeMap<String, Node>,
        pub calls: Mutex<Vec<String>>,
        pub fail_read_after: Option<usize>,
        /// Network delay of one `realpath`.
        pub latency: std::time::Duration,
    }

    impl FakeFs {
        pub fn new(home: &str, nodes: &[(&str, Node)]) -> Self {
            Self {
                home: home.into(),
                nodes: nodes
                    .iter()
                    .map(|(p, n)| (p.to_string(), n.clone()))
                    .collect(),
                calls: Mutex::new(Vec::new()),
                fail_read_after: None,
                latency: std::time::Duration::ZERO,
            }
        }

        fn resolve(&self, path: &str) -> Result<String, FsError> {
            let mut current = String::new();
            for part in path.split('/').filter(|p| !p.is_empty()) {
                if part == ".." {
                    current = current
                        .rsplit_once('/')
                        .map(|(a, _)| a.to_string())
                        .unwrap_or_default();
                    continue;
                }
                current = format!("{current}/{part}");
                let mut hops = 0;
                while let Some(Node::Link(target)) = self.nodes.get(&current) {
                    hops += 1;
                    if hops > 8 {
                        return Err(FsError::Other("symlink loop".into()));
                    }
                    current = target.clone();
                }
                if !self.nodes.contains_key(&current) {
                    return Err(FsError::NotFound);
                }
            }
            Ok(if current.is_empty() {
                "/".into()
            } else {
                current
            })
        }

        fn attrs(node: &Node) -> RawAttrs {
            match node {
                Node::Dir => RawAttrs {
                    kind: EntryKind::Dir,
                    size: Some(4096),
                    mtime: Some(1),
                    mode: Some(0o755),
                },
                Node::File(data, mode) => RawAttrs {
                    kind: EntryKind::File,
                    size: Some(data.len() as u64),
                    mtime: Some(2),
                    mode: Some(*mode),
                },
                Node::Link(_) => RawAttrs {
                    kind: EntryKind::Symlink,
                    size: None,
                    mtime: None,
                    mode: Some(0o777),
                },
            }
        }
    }

    impl RemoteFs for FakeFs {
        fn realpath(&self, path: String) -> BoxFuture<'_, Result<String, FsError>> {
            self.calls.lock().unwrap().push(format!("realpath {path}"));
            let p = if path == "." { self.home.clone() } else { path };
            let r = self.resolve(&p);
            Box::pin(async move {
                if !self.latency.is_zero() {
                    tokio::time::sleep(self.latency).await;
                }
                r
            })
        }

        fn read_dir(&self, path: String) -> BoxFuture<'_, Result<Vec<RawEntry>, FsError>> {
            self.calls.lock().unwrap().push(format!("read_dir {path}"));
            let prefix = if path == "/" {
                "/".to_string()
            } else {
                format!("{path}/")
            };
            let r = match self.nodes.get(&path) {
                Some(Node::Dir) => Ok(self
                    .nodes
                    .iter()
                    .filter_map(|(p, n)| {
                        let rest = p.strip_prefix(&prefix)?;
                        (!rest.contains('/') && !rest.is_empty()).then(|| RawEntry {
                            name: rest.to_string(),
                            attrs: Self::attrs(n),
                        })
                    })
                    .collect()),
                Some(_) => Err(FsError::NotADir),
                None => Err(FsError::NotFound),
            };
            Box::pin(async move { r })
        }

        fn stat(&self, path: String) -> BoxFuture<'_, Result<RawAttrs, FsError>> {
            self.calls.lock().unwrap().push(format!("stat {path}"));
            let r = self
                .resolve(&path)
                .and_then(|p| self.nodes.get(&p).map(Self::attrs).ok_or(FsError::NotFound));
            Box::pin(async move { r })
        }

        fn open_read(&self, path: String) -> BoxFuture<'_, Result<RemoteReader, FsError>> {
            self.calls.lock().unwrap().push(format!("open_read {path}"));
            let r = match self.resolve(&path).map(|p| self.nodes.get(&p).cloned()) {
                Ok(Some(Node::File(data, mode))) if mode & 0o444 == 0 => {
                    let _ = data;
                    Err(FsError::PermissionDenied)
                }
                Ok(Some(Node::File(data, _))) => {
                    let data = match self.fail_read_after {
                        Some(n) => data[..n.min(data.len())].to_vec(),
                        None => data,
                    };
                    Ok(Box::new(std::io::Cursor::new(data)) as RemoteReader)
                }
                Ok(_) => Err(FsError::NotAFile),
                Err(e) => Err(e),
            };
            Box::pin(async move { r })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{FakeFs, Node};
    use super::*;
    use std::sync::Mutex;

    #[tokio::test]
    async fn links_are_resolved_together_and_keep_their_order() {
        let mut fs = tree();
        fs.nodes.insert("/home/deploy/links".into(), Node::Dir);
        for i in 0..64 {
            fs.nodes.insert(
                format!("/home/deploy/links/l{i:02}"),
                Node::Link("/home/deploy/notes.txt".into()),
            );
        }
        let roots = vec!["/home/deploy".to_string()];
        fs.latency = std::time::Duration::from_millis(20);
        let browser = ReadOnlyBrowser::from_resolved(&fs, roots).unwrap();
        let started = std::time::Instant::now();
        let listing = browser.list("/home/deploy/links").await.unwrap();
        // One by one: 64 x 20 ms = 1.3 s.
        assert!(started.elapsed() < std::time::Duration::from_millis(650));
        assert_eq!(listing.entries.len(), 64);
        for (i, entry) in listing.entries.iter().enumerate() {
            assert_eq!(entry.name, format!("l{i:02}"));
            assert_eq!(entry.target_kind, Some(EntryKind::File));
        }
    }

    fn tree() -> FakeFs {
        FakeFs::new(
            "/home/deploy",
            &[
                ("/home", Node::Dir),
                ("/home/deploy", Node::Dir),
                (
                    "/home/deploy/notes.txt",
                    Node::File(b"bonjour".to_vec(), 0o644),
                ),
                ("/home/deploy/secret.key", Node::File(b"x".to_vec(), 0o000)),
                ("/home/deploy/stacks", Node::Link("/opt/stacks".into())),
                ("/home/deploy/etc", Node::Link("/etc".into())),
                ("/home/deploy/sub", Node::Dir),
                (
                    "/home/deploy/sub/big.bin",
                    Node::File(vec![7u8; 200_000], 0o600),
                ),
                ("/opt", Node::Dir),
                ("/opt/stacks", Node::Dir),
                (
                    "/opt/stacks/compose.yml",
                    Node::File(b"services: {}".to_vec(), 0o644),
                ),
                ("/etc", Node::Dir),
                ("/etc/shadow", Node::File(b"no".to_vec(), 0o640)),
                ("/root", Node::Dir),
            ],
        )
    }

    fn dest_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pharos-sftp-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn normalization_refuses_dotdot_relative_and_nul() {
        assert_eq!(
            normalize_remote_path("/opt//stacks/./a/").unwrap(),
            "/opt/stacks/a"
        );
        assert_eq!(normalize_remote_path("/").unwrap(), "/");
        assert!(normalize_remote_path("/opt/stacks/../../etc").is_err());
        assert!(normalize_remote_path("etc/passwd").is_err());
        assert!(normalize_remote_path("/a\0b").is_err());
        assert!(is_within("/opt/stacks", "/opt/stacks/x"));
        assert!(!is_within("/opt/stacks", "/opt/stacks2"));
    }

    #[test]
    fn root_settings_validation() {
        assert_eq!(validate_roots(&[]).unwrap(), default_roots());
        assert_eq!(
            validate_roots(&["~".into(), " /srv/data/ ".into(), "/srv/data".into()]).unwrap(),
            vec!["~".to_string(), "/srv/data".to_string()]
        );
        for bad in ["/", "/root", "/root/x", "/srv/../root", "relative"] {
            assert!(validate_roots(&[bad.into()]).is_err(), "{bad}");
        }
        let many: Vec<String> = (0..11).map(|i| format!("/srv/{i}")).collect();
        assert!(validate_roots(&many).is_err());
    }

    #[test]
    fn mode_formatting() {
        assert_eq!(format_mode(0o100755), "rwxr-xr-x");
        assert_eq!(format_mode(0o640), "rw-r-----");
    }

    #[tokio::test]
    async fn roots_resolve_home_and_drop_missing_or_forbidden() {
        let fs = tree();
        let b = ReadOnlyBrowser::new(&fs, &["~".into(), "/opt/stacks".into(), "/missing".into()])
            .await
            .unwrap();
        let paths: Vec<_> = b.roots().into_iter().map(|r| r.path).collect();
        assert_eq!(paths, vec!["/home/deploy", "/opt/stacks"]);
        let root_home = FakeFs::new("/root", &[("/root", Node::Dir)]);
        assert_eq!(
            ReadOnlyBrowser::new(&root_home, &["~".into()]).await.err(),
            Some(FsError::NoRoots)
        );
    }

    #[tokio::test]
    async fn listing_shows_metadata_and_resolved_links() {
        let fs = tree();
        let b = ReadOnlyBrowser::new(&fs, &default_roots()).await.unwrap();
        let listing = b.list("/home/deploy").await.unwrap();
        assert_eq!(listing.root, "/home/deploy");
        let get = |n: &str| {
            listing
                .entries
                .iter()
                .find(|e| e.name == n)
                .unwrap()
                .clone()
        };
        let notes = get("notes.txt");
        assert_eq!(
            (notes.kind, notes.size, notes.permissions.as_deref()),
            (EntryKind::File, Some(7), Some("rw-r--r--"))
        );
        let stacks = get("stacks");
        assert_eq!(stacks.kind, EntryKind::Symlink);
        assert_eq!(stacks.link_target.as_deref(), Some("/opt/stacks"));
        assert_eq!(stacks.link_allowed, Some(true));
        assert_eq!(stacks.target_kind, Some(EntryKind::Dir));
        let etc = get("etc");
        assert_eq!(etc.link_target.as_deref(), Some("/etc"));
        assert_eq!(etc.link_allowed, Some(false));
        assert_eq!(etc.target_kind, None);
        assert!(!fs.calls.lock().unwrap().iter().any(|c| c == "stat /etc"));
    }

    #[tokio::test]
    async fn escapes_are_refused() {
        let fs = tree();
        let b = ReadOnlyBrowser::new(&fs, &default_roots()).await.unwrap();
        assert_eq!(b.list("/etc").await.unwrap_err(), FsError::OutsideRoot);
        assert_eq!(b.list("/root").await.unwrap_err(), FsError::OutsideRoot);
        assert!(matches!(
            b.list("/home/deploy/../../etc").await.unwrap_err(),
            FsError::InvalidPath(_)
        ));
        // Symlink pointing outside: listed, but cannot be opened or downloaded.
        assert_eq!(
            b.list("/home/deploy/etc").await.unwrap_err(),
            FsError::OutsideRoot
        );
        let dir = dest_dir("escape");
        let flag = AtomicBool::new(false);
        let err = b
            .download(
                "/home/deploy/etc/shadow",
                &dir.join("shadow"),
                false,
                &flag,
                &|_, _| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err, FsError::OutsideRoot);
        assert!(!dir.join("shadow").exists());
        // Symlink inside a root is followed.
        let via_link = b.list("/home/deploy/stacks").await.unwrap();
        assert_eq!(via_link.path, "/opt/stacks");
        assert!(
            !fs.calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c == "read_dir /etc")
        );
        assert!(
            !fs.calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("stat /etc")),
            "a link target outside the roots was stat-ed"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn read_text_shows_text_and_refuses_the_rest() {
        let mut big = "é".repeat(MAX_TEXT_PREVIEW).into_bytes();
        big.push(b'!');
        let fs = FakeFs::new(
            "/home/deploy",
            &[
                ("/home", Node::Dir),
                ("/home/deploy", Node::Dir),
                ("/home/deploy/.env", Node::File(b"A=1\n".to_vec(), 0o600)),
                ("/home/deploy/big.md", Node::File(big, 0o644)),
                (
                    "/home/deploy/img.png",
                    Node::File(b"\x89PNG\0".to_vec(), 0o644),
                ),
                (
                    "/home/deploy/latin1.txt",
                    Node::File(b"caf\xe9".to_vec(), 0o644),
                ),
                ("/home/deploy/locked", Node::File(b"x".to_vec(), 0o000)),
                ("/home/deploy/etc", Node::Link("/etc".into())),
                ("/etc", Node::Dir),
                ("/etc/shadow", Node::File(b"no".to_vec(), 0o640)),
            ],
        );
        let b = ReadOnlyBrowser::new(&fs, &["~".to_string()]).await.unwrap();
        let env = b.read_text("/home/deploy/.env").await.unwrap();
        assert_eq!(
            (env.text.as_str(), env.truncated, env.size),
            ("A=1\n", false, Some(4))
        );

        // 1 MiB cut in the middle of a 2-byte character: the partial one is dropped.
        let big = b.read_text("/home/deploy/big.md").await.unwrap();
        assert!(big.truncated);
        assert_eq!(big.text.len(), MAX_TEXT_PREVIEW);
        assert!(big.text.chars().all(|c| c == 'é'));

        for (path, err) in [
            ("/home/deploy/img.png", FsError::NotText),
            ("/home/deploy/latin1.txt", FsError::NotText),
            ("/home/deploy/locked", FsError::PermissionDenied),
            ("/home/deploy/etc/shadow", FsError::OutsideRoot),
        ] {
            assert_eq!(b.read_text(path).await.unwrap_err(), err, "{path}");
        }
        assert_eq!(
            b.read_text("/home/deploy").await.unwrap_err(),
            FsError::NotAFile
        );
    }

    #[tokio::test]
    async fn download_reports_progress_and_never_overwrites_silently() {
        let fs = tree();
        let b = ReadOnlyBrowser::new(&fs, &default_roots()).await.unwrap();
        let dir = dest_dir("dl");
        let dest = dir.join("big.bin");
        let seen = Mutex::new(Vec::new());
        let flag = AtomicBool::new(false);
        let n = b
            .download("/home/deploy/sub/big.bin", &dest, false, &flag, &|r, t| {
                seen.lock().unwrap().push((r, t))
            })
            .await
            .unwrap();
        assert_eq!(n, 200_000);
        assert_eq!(std::fs::read(&dest).unwrap().len(), 200_000);
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.first(), Some(&(0, Some(200_000))));
        assert_eq!(seen.last(), Some(&(200_000, Some(200_000))));
        assert!(!part_path(&dest).exists());

        let err = b
            .download("/home/deploy/notes.txt", &dest, false, &flag, &|_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, FsError::Exists);
        assert_eq!(std::fs::read(&dest).unwrap().len(), 200_000);
        b.download("/home/deploy/notes.txt", &dest, true, &flag, &|_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"bonjour");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn file_created_during_download_is_not_replaced() {
        let fs = tree();
        let b = ReadOnlyBrowser::new(&fs, &default_roots()).await.unwrap();
        let dir = dest_dir("race");
        let dest = dir.join("big.bin");
        let flag = AtomicBool::new(false);
        let err = b
            .download(
                "/home/deploy/sub/big.bin",
                &dest,
                false,
                &flag,
                &|received, _| {
                    if received > 0 && !dest.exists() {
                        std::fs::write(&dest, b"created meanwhile").unwrap();
                    }
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err, FsError::AppearedMeanwhile);
        assert_eq!(std::fs::read(&dest).unwrap(), b"created meanwhile");
        assert!(!part_path(&dest).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn download_errors_cleanup_partial_files() {
        let mut fs = tree();
        fs.fail_read_after = Some(1000);
        let b = ReadOnlyBrowser::new(&fs, &default_roots()).await.unwrap();
        let dir = dest_dir("err");
        let flag = AtomicBool::new(false);
        let dest = dir.join("big.bin");
        let err = b
            .download("/home/deploy/sub/big.bin", &dest, false, &flag, &|_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(err, FsError::Interrupted(_)), "{err:?}");
        assert!(!dest.exists() && !part_path(&dest).exists());

        let err = b
            .download("/home/deploy/secret.key", &dest, false, &flag, &|_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, FsError::PermissionDenied);
        let err = b
            .download("/home/deploy/absent", &dest, false, &flag, &|_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, FsError::NotFound);
        let err = b
            .download("/home/deploy/sub", &dest, false, &flag, &|_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, FsError::NotAFile);

        flag.store(true, Ordering::Relaxed);
        let err = b
            .download("/home/deploy/notes.txt", &dest, false, &flag, &|_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, FsError::Cancelled);
        assert!(!dest.exists() && !part_path(&dest).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn roots_are_resolved_once_per_session() {
        let fs = tree();
        let cache = RootsCache::default();
        let roots = default_roots();
        let count = |fs: &FakeFs| {
            fs.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| *c == "realpath ." || *c == "realpath /opt/stacks")
                .count()
        };
        for _ in 0..3 {
            let b = cache.browser(1, &fs, &roots).await.unwrap();
            b.list("/home/deploy").await.unwrap();
        }
        assert_eq!(count(&fs), 2, "roots resolved more than once");
        // Other roots in the settings: resolved again.
        cache.browser(1, &fs, &["~".to_string()]).await.unwrap();
        assert_eq!(count(&fs), 3);
        cache.forget(1);
        cache.browser(1, &fs, &["~".to_string()]).await.unwrap();
        assert_eq!(count(&fs), 4);
    }

    #[tokio::test]
    async fn huge_directories_are_truncated_not_frozen() {
        let mut nodes: Vec<(String, Node)> = vec![
            ("/home".into(), Node::Dir),
            ("/home/deploy".into(), Node::Dir),
            ("/home/deploy/big".into(), Node::Dir),
        ];
        for i in 0..(MAX_ENTRIES + 25) {
            nodes.push((
                format!("/home/deploy/big/f{i:05}"),
                Node::File(vec![], 0o644),
            ));
        }
        let refs: Vec<(&str, Node)> = nodes.iter().map(|(p, n)| (p.as_str(), n.clone())).collect();
        let fs = FakeFs::new("/home/deploy", &refs);
        let b = ReadOnlyBrowser::new(&fs, &["~".into()]).await.unwrap();
        let listing = b.list("/home/deploy/big").await.unwrap();
        assert!(listing.truncated);
        assert_eq!(listing.total, MAX_ENTRIES + 25);
        assert_eq!(listing.entries.len(), MAX_ENTRIES);
        assert_eq!(listing.entries[0].name, "f00000");
        let small = b.list("/home/deploy").await.unwrap();
        assert!(!small.truncated);
        assert_eq!(small.total, small.entries.len());
    }
}
