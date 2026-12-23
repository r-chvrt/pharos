//! Interactive SSH sessions, independent of the transport so the lifecycle can
//! be tested without network.

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use serde::Serialize;
use thiserror::Error;
use tokio::sync::mpsc;

use super::docker_exec::RemoteExec;
use super::sftp::RemoteFs;
use super::upload::UploadTarget;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Max bytes accepted from the frontend in a single write.
pub const MAX_INPUT_CHUNK: usize = 64 * 1024;

pub enum ResolvedAuth {
    Key {
        path: PathBuf,
        passphrase: Option<String>,
    },
    Password(String),
}

impl fmt::Debug for ResolvedAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key { path, passphrase } => f
                .debug_struct("Key")
                .field("path", path)
                .field("passphrase", &passphrase.as_ref().map(|_| "<redacted>"))
                .finish(),
            Self::Password(_) => f.write_str("Password(<redacted>)"),
        }
    }
}

/// One intermediate SSH server of a validated jump chain (see `proxy_jump`).
/// Its host key must be pinned: an unknown key aborts, it is never offered for trust.
#[derive(Debug)]
pub struct JumpHop {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: ResolvedAuth,
    pub pinned_fingerprint: String,
}

#[derive(Debug)]
pub struct ConnectRequest {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth: ResolvedAuth,
    pub pinned_fingerprint: Option<String>,
    pub cols: u16,
    pub rows: u16,
    /// SSH keepalive interval in seconds (0 = off).
    pub keepalive_sec: u16,
    /// Only then does the session get an [`UploadTarget`].
    pub allow_upload: bool,
    /// Ordered jump chain, empty for a direct connection. Each hop only opens a
    /// `direct-tcpip` channel to the next one: no port forwarding is exposed.
    pub jumps: Vec<JumpHop>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellInput {
    Data(Vec<u8>),
    Resize { cols: u16, rows: u16 },
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellOutput {
    Data(Vec<u8>),
    Exit(u32),
    Closed,
}

pub struct ShellPipe {
    pub input: mpsc::Sender<ShellInput>,
    pub output: mpsc::Receiver<ShellOutput>,
    /// Read-only file access over the same SSH connection (SFTP opened lazily).
    pub fs: Option<Arc<dyn RemoteFs>>,
    /// Present only for sessions opened with `allow_upload`.
    pub upload: Option<Arc<dyn UploadTarget>>,
    /// Fixed docker commands (ps, logs, start/stop/restart) over the same SSH connection.
    pub exec: Option<Arc<dyn RemoteExec>>,
}

/// Where a session is connected: a server sheet edited after the connection
/// (same id, other host, account or key) no longer matches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTarget {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub pinned_fingerprint: Option<String>,
}

impl SessionTarget {
    pub fn of(req: &ConnectRequest) -> Self {
        Self {
            host: req.host.clone(),
            port: req.port,
            username: req.username.clone(),
            pinned_fingerprint: req.pinned_fingerprint.clone(),
        }
    }
}

/// Result of looking for a terminal connection to reuse.
pub enum SessionLookup {
    /// A connected session to exactly the current target.
    Match(Arc<dyn RemoteExec>),
    /// Sessions exist for this server id, but none to the current target
    /// (sheet edited since): never reuse them.
    Stale,
    /// No connected session for this server id.
    None,
    /// The session table could not be read: refuse rather than guess.
    Unreadable,
}

struct SessionSlot {
    input: mpsc::Sender<ShellInput>,
    server_id: String,
    target: SessionTarget,
    fs: Option<Arc<dyn RemoteFs>>,
    upload: Option<Arc<dyn UploadTarget>>,
    exec: Option<Arc<dyn RemoteExec>>,
}

/// Displayed as `code` or `code: detail`; the interface translates the code.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SshError {
    #[error("unreachable: {0}")]
    Unreachable(String),
    #[error("timeout")]
    Timeout,
    #[error("auth_rejected")]
    AuthRejected,
    #[error("host_key_unknown: {fingerprint}")]
    HostKeyUnknown { fingerprint: String },
    #[error("host_key_mismatch: {actual}")]
    HostKeyMismatch { expected: String, actual: String },
    /// The payload is a code: `key_unreadable`, `key_format`…
    #[error("{0}")]
    KeyUnusable(String),
    /// The payload is a code: `password_missing`, `passphrase_missing`.
    #[error("{0}")]
    MissingSecret(String),
    /// The payload is a code, or a `code: detail` text from another error.
    #[error("{0}")]
    Config(String),
    #[error("protocol: {0}")]
    Protocol(String),
    /// A jump server failed: `hop` is 1-based, `code` is that hop's error code.
    #[error("jump_failed: {hop}: {code}")]
    JumpFailed { hop: usize, code: String },
}

impl SshError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable(_) => "unreachable",
            Self::Timeout => "timeout",
            Self::AuthRejected => "auth_rejected",
            Self::HostKeyUnknown { .. } => "host_key_unknown",
            Self::HostKeyMismatch { .. } => "host_key_mismatch",
            Self::KeyUnusable(_) => "key_unusable",
            Self::MissingSecret(_) => "missing_secret",
            Self::Config(_) => "config",
            Self::Protocol(_) => "protocol",
            Self::JumpFailed { .. } => "jump_failed",
        }
    }

    /// `code` as sent to the interface: the code part of the text for coded payloads.
    fn ui_code(&self) -> String {
        match self {
            Self::KeyUnusable(_) | Self::MissingSecret(_) | Self::Config(_) => {
                let text = self.to_string();
                text.split_once(": ")
                    .map_or(text.clone(), |(code, _)| code.to_string())
            }
            _ => self.code().to_string(),
        }
    }

    pub fn view(&self) -> SshErrorView {
        let (fingerprint, expected) = match self {
            Self::HostKeyUnknown { fingerprint } => (Some(fingerprint.clone()), None),
            Self::HostKeyMismatch { expected, actual } => {
                (Some(actual.clone()), Some(expected.clone()))
            }
            _ => (None, None),
        };
        SshErrorView {
            code: self.ui_code(),
            detail: crate::ssh::sftp::error_detail(&self.to_string()),
            fingerprint,
            expected,
        }
    }
}

/// What the frontend receives for an error: no secret can end up here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshErrorView {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub fingerprint: Option<String>,
    pub expected: Option<String>,
}

pub trait SshTransport: Send + Sync + 'static {
    /// Connects, verifies the host key, authenticates, opens a PTY shell.
    fn open_shell(&self, req: ConnectRequest) -> BoxFuture<'static, Result<ShellPipe, SshError>>;
    /// Connects and authenticates, then disconnects. Returns the host fingerprint.
    fn probe(&self, req: ConnectRequest) -> BoxFuture<'static, Result<String, SshError>>;
    /// Connects and authenticates without a terminal, for one-off commands.
    /// The connection is closed when the returned runner is dropped.
    fn open_exec(
        &self,
        req: ConnectRequest,
    ) -> BoxFuture<'static, Result<Arc<dyn RemoteExec>, SshError>> {
        let _ = req;
        Box::pin(async { Err(SshError::Config("exec_unsupported".into())) })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionState {
    Connecting,
    Connected,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SessionEventKind {
    State {
        state: SessionState,
    },
    /// Terminal bytes, base64-encoded so non-UTF-8 sequences survive IPC.
    Output {
        data: String,
    },
    Error {
        error: SshErrorView,
    },
    #[serde(rename_all = "camelCase")]
    Exit {
        exit_status: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEvent {
    pub session_id: u64,
    pub server_id: String,
    #[serde(flatten)]
    pub kind: SessionEventKind,
}

pub type EventSink = Arc<dyn Fn(SessionEvent) + Send + Sync>;

pub struct SessionManager {
    transport: Arc<dyn SshTransport>,
    sessions: Arc<Mutex<HashMap<u64, SessionSlot>>>,
    next_id: AtomicU64,
}

impl SessionManager {
    pub fn new(transport: Arc<dyn SshTransport>) -> Self {
        Self {
            transport,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn transport(&self) -> Arc<dyn SshTransport> {
        Arc::clone(&self.transport)
    }

    /// Starts a session in the background and returns its id at once.
    /// Must be called from within a Tokio runtime.
    pub fn open(&self, server_id: String, req: ConnectRequest, sink: EventSink) -> u64 {
        let session_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, mut rx) = mpsc::channel::<ShellInput>(256);
        if let Ok(mut map) = self.sessions.lock() {
            map.insert(
                session_id,
                SessionSlot {
                    input: tx,
                    server_id: server_id.clone(),
                    target: SessionTarget::of(&req),
                    fs: None,
                    upload: None,
                    exec: None,
                },
            );
        }
        let sessions = Arc::clone(&self.sessions);
        let transport = Arc::clone(&self.transport);
        let emit = move |kind: SessionEventKind| {
            sink(SessionEvent {
                session_id,
                server_id: server_id.clone(),
                kind,
            })
        };

        tokio::spawn(async move {
            emit(SessionEventKind::State {
                state: SessionState::Connecting,
            });
            match transport.open_shell(req).await {
                Err(err) => emit(SessionEventKind::Error { error: err.view() }),
                Ok(mut pipe) => {
                    if let Ok(mut map) = sessions.lock()
                        && let Some(slot) = map.get_mut(&session_id)
                    {
                        slot.fs = pipe.fs.take();
                        slot.upload = pipe.upload.take();
                        slot.exec = pipe.exec.take();
                    }
                    emit(SessionEventKind::State {
                        state: SessionState::Connected,
                    });
                    loop {
                        tokio::select! {
                            cmd = rx.recv() => {
                                let cmd = cmd.unwrap_or(ShellInput::Close);
                                let closing = cmd == ShellInput::Close;
                                if pipe.input.send(cmd).await.is_err() || closing {
                                    break;
                                }
                            }
                            out = pipe.output.recv() => match out {
                                Some(ShellOutput::Data(bytes)) => emit(SessionEventKind::Output {
                                    data: base64::engine::general_purpose::STANDARD.encode(bytes),
                                }),
                                Some(ShellOutput::Exit(exit_status)) => {
                                    emit(SessionEventKind::Exit { exit_status })
                                }
                                Some(ShellOutput::Closed) | None => break,
                            },
                        }
                    }
                }
            }
            if let Ok(mut map) = sessions.lock() {
                map.remove(&session_id);
            }
            emit(SessionEventKind::State {
                state: SessionState::Closed,
            });
        });
        session_id
    }

    fn sender(&self, session_id: u64) -> Result<mpsc::Sender<ShellInput>, String> {
        self.sessions
            .lock()
            .map_err(|_| "sessions_lock".to_string())?
            .get(&session_id)
            .map(|slot| slot.input.clone())
            .ok_or_else(|| "session_closed".to_string())
    }

    pub async fn write(&self, session_id: u64, data: Vec<u8>) -> Result<(), String> {
        if data.len() > MAX_INPUT_CHUNK {
            return Err("terminal_input_invalid".to_string());
        }
        self.sender(session_id)?
            .send(ShellInput::Data(data))
            .await
            .map_err(|_| "session_closed".to_string())
    }

    pub async fn resize(&self, session_id: u64, cols: u16, rows: u16) -> Result<(), String> {
        let cols = cols.clamp(10, 1000);
        let rows = rows.clamp(2, 500);
        self.sender(session_id)?
            .send(ShellInput::Resize { cols, rows })
            .await
            .map_err(|_| "session_closed".to_string())
    }

    pub async fn close(&self, session_id: u64) {
        if let Ok(tx) = self.sender(session_id) {
            let _ = tx.send(ShellInput::Close).await;
        }
    }

    /// File access for a connected session, with the server it belongs to.
    pub fn files(&self, session_id: u64) -> Result<(String, Arc<dyn RemoteFs>), String> {
        let map = self
            .sessions
            .lock()
            .map_err(|_| "sessions_lock".to_string())?;
        let slot = map
            .get(&session_id)
            .ok_or_else(|| "session_closed".to_string())?;
        let fs = slot
            .fs
            .clone()
            .ok_or_else(|| "session_not_ready".to_string())?;
        Ok((slot.server_id.clone(), fs))
    }

    /// Write capability of a connected session, if it was opened with it.
    pub fn uploader(&self, session_id: u64) -> Option<Arc<dyn UploadTarget>> {
        self.sessions.lock().ok()?.get(&session_id)?.upload.clone()
    }

    /// Command runner of a connected session of this server, only if that
    /// session goes to `target` (host, port, account and pinned key of the
    /// current sheet).
    pub fn exec_for_target(&self, server_id: &str, target: &SessionTarget) -> SessionLookup {
        let Ok(map) = self.sessions.lock() else {
            return SessionLookup::Unreadable;
        };
        let mut connected = map
            .values()
            .filter(|slot| slot.server_id == server_id)
            .filter_map(|slot| slot.exec.clone().map(|exec| (&slot.target, exec)))
            .peekable();
        if connected.peek().is_none() {
            return SessionLookup::None;
        }
        connected
            .find(|(slot_target, _)| *slot_target == target)
            .map_or(SessionLookup::Stale, |(_, exec)| SessionLookup::Match(exec))
    }

    /// False once the session is over, just before its `Closed` event.
    pub fn is_open(&self, session_id: u64) -> bool {
        self.sessions
            .lock()
            .is_ok_and(|map| map.contains_key(&session_id))
    }

    pub fn active_sessions(&self) -> usize {
        self.sessions.lock().map(|m| m.len()).unwrap_or(0)
    }
}

pub fn decode_input(data_b64: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(data_b64)
        .map_err(|_| "terminal_input_invalid".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Fake transport: echoes input in upper case, reports resizes, fails on demand.
    struct FakeTransport {
        fail: Option<SshError>,
        seen: Arc<Mutex<Vec<ShellInput>>>,
    }

    impl SshTransport for FakeTransport {
        fn open_shell(
            &self,
            _req: ConnectRequest,
        ) -> BoxFuture<'static, Result<ShellPipe, SshError>> {
            let fail = self.fail.clone();
            let seen = Arc::clone(&self.seen);
            Box::pin(async move {
                if let Some(err) = fail {
                    return Err(err);
                }
                let (in_tx, mut in_rx) = mpsc::channel::<ShellInput>(16);
                let (out_tx, out_rx) = mpsc::channel::<ShellOutput>(16);
                tokio::spawn(async move {
                    let _ = out_tx.send(ShellOutput::Data(b"$ ".to_vec())).await;
                    while let Some(cmd) = in_rx.recv().await {
                        seen.lock().unwrap().push(cmd.clone());
                        match cmd {
                            ShellInput::Data(d) if d == b"exit\n" => {
                                let _ = out_tx.send(ShellOutput::Exit(0)).await;
                                let _ = out_tx.send(ShellOutput::Closed).await;
                                return;
                            }
                            ShellInput::Data(d) => {
                                let _ =
                                    out_tx.send(ShellOutput::Data(d.to_ascii_uppercase())).await;
                            }
                            ShellInput::Resize { .. } => {}
                            ShellInput::Close => return,
                        }
                    }
                });
                Ok(ShellPipe {
                    input: in_tx,
                    output: out_rx,
                    upload: None,
                    exec: Some(Arc::new(crate::ssh::docker_exec::fake::FakeExec::ok(
                        b"", 0,
                    ))),
                    fs: Some(Arc::new(crate::ssh::sftp::fake::FakeFs::new(
                        "/home/deploy",
                        &[
                            ("/home", crate::ssh::sftp::fake::Node::Dir),
                            ("/home/deploy", crate::ssh::sftp::fake::Node::Dir),
                        ],
                    ))),
                })
            })
        }

        fn probe(&self, _req: ConnectRequest) -> BoxFuture<'static, Result<String, SshError>> {
            Box::pin(async { Ok("SHA256:x".to_string()) })
        }
    }

    fn req() -> ConnectRequest {
        ConnectRequest {
            host: "127.0.0.1".into(),
            port: 22,
            username: "deploy".into(),
            auth: ResolvedAuth::Password("s3cr3t-value".into()),
            pinned_fingerprint: None,
            cols: 80,
            rows: 24,
            keepalive_sec: 30,
            allow_upload: false,
            jumps: Vec::new(),
        }
    }

    fn collecting_sink() -> (EventSink, Arc<Mutex<Vec<SessionEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let clone = Arc::clone(&events);
        (Arc::new(move |e| clone.lock().unwrap().push(e)), events)
    }

    async fn wait_for(
        events: &Arc<Mutex<Vec<SessionEvent>>>,
        pred: impl Fn(&[SessionEvent]) -> bool,
    ) {
        for _ in 0..200 {
            if pred(&events.lock().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("timeout, events: {:?}", events.lock().unwrap());
    }

    fn is_closed(e: &SessionEvent) -> bool {
        e.kind
            == SessionEventKind::State {
                state: SessionState::Closed,
            }
    }

    fn b64(s: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(s)
    }

    #[tokio::test]
    async fn session_lifecycle_output_resize_exit() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mgr = SessionManager::new(Arc::new(FakeTransport {
            fail: None,
            seen: Arc::clone(&seen),
        }));
        let (sink, events) = collecting_sink();
        let id = mgr.open("zephyr".into(), req(), sink);
        wait_for(&events, |e| {
            e.iter()
                .any(|e| matches!(e.kind, SessionEventKind::Output { .. }))
        })
        .await;

        mgr.resize(id, 120, 40).await.unwrap();
        mgr.write(id, b"ls\n".to_vec()).await.unwrap();
        wait_for(&events, |e| {
            e.iter()
                .any(|e| e.kind == SessionEventKind::Output { data: b64(b"LS\n") })
        })
        .await;
        mgr.write(id, b"exit\n".to_vec()).await.unwrap();
        wait_for(&events, |e| e.iter().any(is_closed)).await;

        let kinds: Vec<_> = events
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.kind.clone())
            .collect();
        assert_eq!(
            kinds.first(),
            Some(&SessionEventKind::State {
                state: SessionState::Connecting
            })
        );
        assert_eq!(
            kinds[1],
            SessionEventKind::State {
                state: SessionState::Connected
            }
        );
        assert!(kinds.contains(&SessionEventKind::Exit { exit_status: 0 }));
        assert!(seen.lock().unwrap().contains(&ShellInput::Resize {
            cols: 120,
            rows: 40
        }));
        assert_eq!(mgr.active_sessions(), 0);
        assert!(mgr.write(id, b"x".to_vec()).await.is_err());
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .all(|e| e.server_id == "zephyr" && e.session_id == id)
        );
    }

    #[tokio::test]
    async fn files_follow_the_session_lifecycle() {
        let mgr = SessionManager::new(Arc::new(FakeTransport {
            fail: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        }));
        let (sink, events) = collecting_sink();
        let id = mgr.open("zephyr".into(), req(), sink);
        wait_for(&events, |e| {
            e.iter().any(|e| {
                e.kind
                    == SessionEventKind::State {
                        state: SessionState::Connected,
                    }
            })
        })
        .await;
        let (server, fs) = mgr.files(id).unwrap();
        assert_eq!(server, "zephyr");
        assert_eq!(fs.realpath(".".into()).await.unwrap(), "/home/deploy");
        mgr.close(id).await;
        wait_for(&events, |e| e.iter().any(is_closed)).await;
        assert!(mgr.files(id).is_err());
    }

    #[tokio::test]
    async fn exec_follows_the_server_session() {
        let mgr = SessionManager::new(Arc::new(FakeTransport {
            fail: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        }));
        let current = SessionTarget::of(&req());
        let found = |id: &str, target: &SessionTarget| match mgr.exec_for_target(id, target) {
            SessionLookup::Match(_) => "match",
            SessionLookup::Stale => "stale",
            SessionLookup::None => "none",
            SessionLookup::Unreadable => "unreadable",
        };
        assert_eq!(found("zephyr", &current), "none");
        let (sink, events) = collecting_sink();
        let id = mgr.open("zephyr".into(), req(), sink);
        wait_for(&events, |e| {
            e.iter().any(|e| {
                e.kind
                    == SessionEventKind::State {
                        state: SessionState::Connected,
                    }
            })
        })
        .await;
        assert_eq!(found("zephyr", &current), "match");
        assert_eq!(found("arcturus", &current), "none");
        // Sheet edited after connecting: same id, other host, account or key.
        let moved = SessionTarget {
            host: "10.0.0.9".into(),
            ..current.clone()
        };
        let as_root = SessionTarget {
            username: "root".into(),
            ..current.clone()
        };
        let rekeyed = SessionTarget {
            pinned_fingerprint: Some("SHA256:new".into()),
            ..current.clone()
        };
        for edited in [&moved, &as_root, &rekeyed] {
            assert_eq!(found("zephyr", edited), "stale");
        }
        mgr.close(id).await;
        wait_for(&events, |e| e.iter().any(is_closed)).await;
        assert_eq!(found("zephyr", &current), "none");
    }

    #[tokio::test]
    async fn user_close_ends_session() {
        let mgr = SessionManager::new(Arc::new(FakeTransport {
            fail: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        }));
        let (sink, events) = collecting_sink();
        let id = mgr.open("arcturus".into(), req(), sink);
        wait_for(&events, |e| e.len() >= 2).await;
        mgr.close(id).await;
        wait_for(&events, |e| e.iter().any(is_closed)).await;
        assert_eq!(mgr.active_sessions(), 0);
    }

    #[tokio::test]
    async fn host_key_mismatch_is_reported_and_closes() {
        let mgr = SessionManager::new(Arc::new(FakeTransport {
            fail: Some(SshError::HostKeyMismatch {
                expected: "SHA256:old".into(),
                actual: "SHA256:new".into(),
            }),
            seen: Arc::new(Mutex::new(Vec::new())),
        }));
        let (sink, events) = collecting_sink();
        mgr.open("zephyr".into(), req(), sink);
        wait_for(&events, |e| e.iter().any(is_closed)).await;
        let events = events.lock().unwrap();
        let err = events
            .iter()
            .find_map(|e| match &e.kind {
                SessionEventKind::Error { error } => Some(error.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(err.code, "host_key_mismatch");
        assert_eq!(err.expected.as_deref(), Some("SHA256:old"));
        assert_eq!(err.fingerprint.as_deref(), Some("SHA256:new"));
        assert!(!events.iter().any(|e| e.kind
            == SessionEventKind::State {
                state: SessionState::Connected
            }));
    }

    #[test]
    fn secrets_never_appear_in_debug_or_events() {
        let r = req();
        let dbg = format!("{r:?}");
        assert!(!dbg.contains("s3cr3t-value"), "{dbg}");
        let key = ResolvedAuth::Key {
            path: "id".into(),
            passphrase: Some("phrase-xyz".into()),
        };
        assert!(!format!("{key:?}").contains("phrase-xyz"));
        let json = serde_json::to_string(&SessionEvent {
            session_id: 1,
            server_id: "zephyr".into(),
            kind: SessionEventKind::Error {
                error: SshError::AuthRejected.view(),
            },
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"sessionId":1,"serverId":"zephyr","type":"error","error":{"code":"auth_rejected","fingerprint":null,"expected":null}}"#
        );
        let unreachable = SshError::Unreachable("connection refused".into()).view();
        assert_eq!(unreachable.code, "unreachable");
        assert_eq!(unreachable.detail.as_deref(), Some("connection refused"));
    }

    #[tokio::test]
    async fn rejects_oversized_input_and_bad_base64() {
        let mgr = SessionManager::new(Arc::new(FakeTransport {
            fail: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        }));
        assert_eq!(
            mgr.write(99, vec![0; MAX_INPUT_CHUNK + 1]).await,
            Err("terminal_input_invalid".to_string())
        );
        assert!(decode_input("@@@").is_err());
        assert_eq!(decode_input(&b64(&[0xff, 0x00])).unwrap(), vec![0xff, 0x00]);
    }
}
