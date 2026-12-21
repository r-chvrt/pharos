//! Real SSH transport on top of `russh`. No agent forwarding, X11 or port
//! forwarding is ever requested.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use russh::client::{self, Handle};
use russh::keys::{self, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{ChannelMsg, ChannelWriteHalf, Disconnect};
use russh_sftp::client::SftpSession;
use russh_sftp::client::error::Error as SftpClientError;
use russh_sftp::protocol::{FileAttributes, FileType, OpenFlags, StatusCode};
use tokio::io::AsyncWriteExt;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use super::docker_exec::{ExecOutput, OutputBuffer, RemoteExec};
use super::session::{
    BoxFuture, ConnectRequest, ResolvedAuth, ShellInput, ShellOutput, ShellPipe, SshError,
    SshTransport,
};
use super::sftp::{EntryKind, FsError, RawAttrs, RawEntry, RemoteFs, RemoteReader, join_remote};
use super::upload::{TEMP_PREFIX, UploadFile, UploadTarget};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const AUTH_TIMEOUT: Duration = Duration::from_secs(20);
const CHANNEL_TIMEOUT: Duration = Duration::from_secs(15);
const SFTP_TIMEOUT_SECS: u64 = 20;

struct PinnedHostKey {
    pinned: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    /// Jump session carrying this one: kept alive exactly as long as it.
    _via: Option<Handle<PinnedHostKey>>,
}

impl client::Handler for PinnedHostKey {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // Certificates are not supported in phase 1: refuse them.
        let PublicKeyOrCertificate::PublicKey { key, .. } = server_key else {
            return Ok(false);
        };
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let accepted = self.pinned.as_deref() == Some(fingerprint.as_str());
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(fingerprint);
        }
        Ok(accepted)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct RusshTransport;

fn client_config(keepalive_sec: u16) -> Arc<client::Config> {
    Arc::new(client::Config {
        // 0 disables SSH keepalives (see `SshServerConfig::keepalive_sec`).
        keepalive_interval: (keepalive_sec > 0).then(|| Duration::from_secs(keepalive_sec.into())),
        keepalive_max: 3,
        inactivity_timeout: None,
        nodelay: true,
        ..Default::default()
    })
}

fn host_key_error(pinned: Option<&str>, seen: Option<String>) -> Option<SshError> {
    let actual = seen?;
    match pinned {
        None => Some(SshError::HostKeyUnknown {
            fingerprint: actual,
        }),
        Some(expected) if expected != actual => Some(SshError::HostKeyMismatch {
            expected: expected.to_string(),
            actual,
        }),
        Some(_) => None,
    }
}

fn map_connect_error(err: russh::Error) -> SshError {
    match err {
        russh::Error::IO(io) => SshError::Unreachable(io.to_string()),
        russh::Error::ConnectionTimeout => SshError::Timeout,
        other => SshError::Protocol(other.to_string()),
    }
}

/// Connects to one SSH server, directly or through `via` (a `direct-tcpip`
/// channel of the previous hop), checks its pinned host key and authenticates.
async fn open_endpoint(
    host: &str,
    port: u16,
    username: &str,
    auth: &ResolvedAuth,
    pinned: Option<&str>,
    keepalive_sec: u16,
    via: Option<Handle<PinnedHostKey>>,
) -> Result<(Handle<PinnedHostKey>, String), SshError> {
    let seen = Arc::new(Mutex::new(None));
    let config = client_config(keepalive_sec);
    let connected = match via {
        None => {
            let handler = PinnedHostKey {
                pinned: pinned.map(str::to_string),
                seen: Arc::clone(&seen),
                _via: None,
            };
            tokio::time::timeout(
                CONNECT_TIMEOUT,
                client::connect(config, (host, port), handler),
            )
            .await
        }
        Some(jump) => {
            let channel = tokio::time::timeout(
                CHANNEL_TIMEOUT,
                jump.channel_open_direct_tcpip(host, port.into(), "127.0.0.1", 0),
            )
            .await
            .map_err(|_| SshError::Timeout)?
            .map_err(|e| SshError::Unreachable(e.to_string()))?;
            let handler = PinnedHostKey {
                pinned: pinned.map(str::to_string),
                seen: Arc::clone(&seen),
                _via: Some(jump),
            };
            tokio::time::timeout(
                CONNECT_TIMEOUT,
                client::connect_stream(config, channel.into_stream(), handler),
            )
            .await
        }
    };
    let seen_fp = || seen.lock().ok().and_then(|g| g.clone());
    let mut handle = match connected {
        Err(_) => return Err(SshError::Timeout),
        Ok(Err(err)) => {
            // A rejected host key surfaces as a generic error: report it precisely.
            if let Some(hk) = host_key_error(pinned, seen_fp()) {
                return Err(hk);
            }
            return Err(map_connect_error(err));
        }
        Ok(Ok(handle)) => handle,
    };
    let fingerprint = seen_fp().ok_or_else(|| SshError::Protocol("no host key".into()))?;

    let auth = async {
        match auth {
            ResolvedAuth::Password(password) => handle
                .authenticate_password(username.to_string(), password.clone())
                .await
                .map_err(|e| SshError::Protocol(e.to_string())),
            ResolvedAuth::Key { path, passphrase } => {
                let key =
                    keys::load_secret_key(path, passphrase.as_deref()).map_err(|e| match e {
                        keys::Error::KeyIsEncrypted => {
                            SshError::MissingSecret("passphrase_missing".into())
                        }
                        keys::Error::IO(_) => SshError::KeyUnusable("key_unreadable".into()),
                        _ => SshError::KeyUnusable("key_format".into()),
                    })?;
                let hash = if key.algorithm().is_rsa() {
                    handle
                        .best_supported_rsa_hash()
                        .await
                        .map_err(|e| SshError::Protocol(e.to_string()))?
                        .flatten()
                } else {
                    None
                };
                handle
                    .authenticate_publickey(
                        username.to_string(),
                        PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                    )
                    .await
                    .map_err(|e| SshError::Protocol(e.to_string()))
            }
        }
    };
    let result = tokio::time::timeout(AUTH_TIMEOUT, auth)
        .await
        .map_err(|_| SshError::Timeout)??;
    if !result.success() {
        let _ = handle.disconnect(Disconnect::ByApplication, "", "fr").await;
        return Err(SshError::AuthRejected);
    }
    Ok((handle, fingerprint))
}

/// Opens the jump chain hop by hop, then the destination. Any hop error aborts
/// the whole connection: there is no fallback to a direct connection.
async fn connect_and_auth(
    req: &ConnectRequest,
) -> Result<(Handle<PinnedHostKey>, String), SshError> {
    let mut via = None;
    for (index, hop) in req.jumps.iter().enumerate() {
        let (handle, _) = open_endpoint(
            &hop.host,
            hop.port,
            &hop.username,
            &hop.auth,
            Some(&hop.pinned_fingerprint),
            req.keepalive_sec,
            via.take(),
        )
        .await
        .map_err(|err| SshError::JumpFailed {
            hop: index + 1,
            // A hop key is pinned: any key problem is a mismatch, never a prompt.
            code: match err {
                SshError::HostKeyMismatch { .. } | SshError::HostKeyUnknown { .. } => {
                    "jump_host_key".to_string()
                }
                other => other.code().to_string(),
            },
        })?;
        via = Some(handle);
    }
    open_endpoint(
        &req.host,
        req.port,
        &req.username,
        &req.auth,
        req.pinned_fingerprint.as_deref(),
        req.keepalive_sec,
        via,
    )
    .await
}

impl SshTransport for RusshTransport {
    fn open_shell(&self, req: ConnectRequest) -> BoxFuture<'static, Result<ShellPipe, SshError>> {
        Box::pin(async move {
            let (handle, _fp) = connect_and_auth(&req).await?;
            let handle = Arc::new(handle);
            let proto = |e: russh::Error| SshError::Protocol(e.to_string());
            let setup = async {
                let channel = handle.channel_open_session().await.map_err(proto)?;
                channel
                    .request_pty(
                        false,
                        "xterm-256color",
                        u32::from(req.cols),
                        u32::from(req.rows),
                        0,
                        0,
                        &[],
                    )
                    .await
                    .map_err(proto)?;
                channel.request_shell(false).await.map_err(proto)?;
                Ok::<_, SshError>(channel)
            };
            let mut channel = tokio::time::timeout(CHANNEL_TIMEOUT, setup)
                .await
                .map_err(|_| SshError::Timeout)??;
            let sftp_handle = Arc::clone(&handle);

            let exec = Arc::new(RusshExec {
                handle: Arc::clone(&sftp_handle),
            });
            let files = Arc::new(RusshFs::new(sftp_handle));
            let (in_tx, mut in_rx) = mpsc::channel::<ShellInput>(256);
            let (out_tx, out_rx) = mpsc::channel::<ShellOutput>(256);
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        msg = channel.wait() => match msg {
                            Some(ChannelMsg::Data { data })
                            | Some(ChannelMsg::ExtendedData { data, .. }) => {
                                if out_tx.send(ShellOutput::Data(data.to_vec())).await.is_err() {
                                    break;
                                }
                            }
                            Some(ChannelMsg::ExitStatus { exit_status }) => {
                                let _ = out_tx.send(ShellOutput::Exit(exit_status)).await;
                            }
                            Some(ChannelMsg::Close) | None => break,
                            Some(_) => {}
                        },
                        cmd = in_rx.recv() => match cmd {
                            Some(ShellInput::Data(bytes)) => {
                                if channel.data(&bytes[..]).await.is_err() {
                                    break;
                                }
                            }
                            Some(ShellInput::Resize { cols, rows }) => {
                                let _ = channel
                                    .window_change(u32::from(cols), u32::from(rows), 0, 0)
                                    .await;
                            }
                            Some(ShellInput::Close) | None => {
                                let _ = channel.eof().await;
                                let _ = channel.close().await;
                                break;
                            }
                        },
                    }
                }
                let _ = handle.disconnect(Disconnect::ByApplication, "", "fr").await;
                let _ = out_tx.send(ShellOutput::Closed).await;
            });
            Ok(ShellPipe {
                input: in_tx,
                output: out_rx,
                fs: Some(Arc::clone(&files) as Arc<dyn RemoteFs>),
                exec: Some(exec as Arc<dyn RemoteExec>),
                upload: req
                    .allow_upload
                    .then(|| Arc::new(RusshUpload { files }) as Arc<dyn UploadTarget>),
            })
        })
    }

    fn probe(&self, req: ConnectRequest) -> BoxFuture<'static, Result<String, SshError>> {
        Box::pin(async move {
            let (handle, fp) = connect_and_auth(&req).await?;
            let _ = handle.disconnect(Disconnect::ByApplication, "", "fr").await;
            Ok(fp)
        })
    }

    fn open_exec(
        &self,
        req: ConnectRequest,
    ) -> BoxFuture<'static, Result<Arc<dyn RemoteExec>, SshError>> {
        Box::pin(async move {
            // Same checks as the terminal: pinned host key, stored secret, no PTY.
            let (handle, _fp) = connect_and_auth(&req).await?;
            let exec = RusshExec {
                handle: Arc::new(handle),
            };
            Ok(Arc::new(OneShotExec(exec)) as Arc<dyn RemoteExec>)
        })
    }
}

/// A connection opened for one command (no terminal tab): disconnects on drop.
struct OneShotExec(RusshExec);

impl RemoteExec for OneShotExec {
    fn exec(
        &self,
        command: String,
        max_bytes: usize,
        keep_tail: bool,
    ) -> BoxFuture<'_, Result<ExecOutput, String>> {
        self.0.exec(command, max_bytes, keep_tail)
    }

    fn exec_with_input<'a>(
        &'a self,
        command: String,
        input: &'a [u8],
        max_bytes: usize,
        keep_tail: bool,
    ) -> BoxFuture<'a, Result<ExecOutput, String>> {
        self.0.exec_with_input(command, input, max_bytes, keep_tail)
    }
}

impl Drop for OneShotExec {
    fn drop(&mut self) {
        let handle = Arc::clone(&self.0.handle);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = handle.disconnect(Disconnect::ByApplication, "", "fr").await;
            });
        }
    }
}

/// One `exec` channel per command over the session's SSH connection, no PTY.
/// Callers pass fixed commands (see `docker_exec`) or validated ones (see
/// `multi_exec`, `sudo`).
struct RusshExec {
    handle: Arc<Handle<PinnedHostKey>>,
}

/// Closes the channel however the command ends. Callers drop `run` on timeout,
/// and russh does not close a dropped channel: it would keep one of the
/// server's `MaxSessions` until the terminal disconnects.
struct CloseOnDrop(Option<ChannelWriteHalf<client::Msg>>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if let (Some(channel), Ok(runtime)) = (self.0.take(), tokio::runtime::Handle::try_current())
        {
            runtime.spawn(async move {
                let _ = channel.close().await;
            });
        }
    }
}

impl RusshExec {
    async fn run(
        &self,
        command: String,
        input: Option<&[u8]>,
        max_bytes: usize,
        keep_tail: bool,
    ) -> Result<ExecOutput, String> {
        let (mut output, channel) = self
            .handle
            .channel_open_session()
            .await
            .map_err(|e| e.to_string())?
            .split();
        let guard = CloseOnDrop(Some(channel));
        let channel = guard.0.as_ref().expect("set above, taken on drop only");
        channel
            .exec(true, command)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(input) = input {
            // Never part of an error message: the input may be a password.
            channel
                .data(input)
                .await
                .map_err(|_| "stdin write failed".to_string())?;
            channel.eof().await.map_err(|e| e.to_string())?;
        }
        let mut buf = OutputBuffer::new(max_bytes, keep_tail);
        let mut exit_status = None;
        loop {
            match output.wait().await {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    if buf.push(&data) {
                        break;
                    }
                }
                Some(ChannelMsg::ExitStatus { exit_status: code }) => exit_status = Some(code),
                Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
        Ok(buf.finish(exit_status))
    }
}

impl RemoteExec for RusshExec {
    fn exec(
        &self,
        command: String,
        max_bytes: usize,
        keep_tail: bool,
    ) -> BoxFuture<'_, Result<ExecOutput, String>> {
        Box::pin(self.run(command, None, max_bytes, keep_tail))
    }

    fn exec_with_input<'a>(
        &'a self,
        command: String,
        input: &'a [u8],
        max_bytes: usize,
        keep_tail: bool,
    ) -> BoxFuture<'a, Result<ExecOutput, String>> {
        Box::pin(self.run(command, Some(input), max_bytes, keep_tail))
    }
}

/// SFTP over the session's existing SSH connection, opened on first use.
/// Only read requests are ever issued (files are opened with `READ` only).
/// If the SFTP channel dies while SSH is still up, it is reopened once on the
/// next request, without touching the terminal.
struct RusshFs {
    handle: Arc<Handle<PinnedHostKey>>,
    sftp: AsyncMutex<Option<Arc<SftpSession>>>,
}

impl RusshFs {
    fn new(handle: Arc<Handle<PinnedHostKey>>) -> Self {
        Self {
            handle,
            sftp: AsyncMutex::new(None),
        }
    }

    async fn open_session(&self) -> Result<Arc<SftpSession>, FsError> {
        let open = async {
            let channel = self
                .handle
                .channel_open_session()
                .await
                .map_err(|e| FsError::Unavailable(e.to_string()))?;
            channel
                .request_subsystem(true, "sftp")
                .await
                .map_err(|e| FsError::Unavailable(e.to_string()))?;
            let sftp = SftpSession::new(channel.into_stream())
                .await
                .map_err(|_| FsError::Unavailable("sftp subsystem".into()))?;
            sftp.set_timeout(SFTP_TIMEOUT_SECS);
            Ok::<_, FsError>(Arc::new(sftp))
        };
        tokio::time::timeout(CHANNEL_TIMEOUT, open)
            .await
            .map_err(|_| FsError::Unavailable("timeout".into()))?
    }

    async fn session(&self) -> Result<Arc<SftpSession>, FsError> {
        let mut slot = self.sftp.lock().await;
        if let Some(sftp) = slot.as_ref() {
            return Ok(Arc::clone(sftp));
        }
        let sftp = self.open_session().await?;
        *slot = Some(Arc::clone(&sftp));
        Ok(sftp)
    }

    /// Runs `op` on the SFTP session; if the channel turns out to be dead,
    /// drops it and retries once on a fresh SFTP channel.
    async fn with_retry<T, F, Fut>(&self, op: F) -> Result<T, FsError>
    where
        F: Fn(Arc<SftpSession>) -> Fut,
        Fut: std::future::Future<Output = Result<T, SftpClientError>>,
    {
        let first = op(self.session().await?).await;
        match first {
            Err(err) if is_channel_failure(&err) => {
                *self.sftp.lock().await = None;
                op(self.session().await?).await.map_err(map_sftp_error)
            }
            other => other.map_err(map_sftp_error),
        }
    }
}

fn is_channel_failure(err: &SftpClientError) -> bool {
    match err {
        SftpClientError::IO(_) => true,
        SftpClientError::Status(status) => matches!(
            status.status_code,
            StatusCode::ConnectionLost | StatusCode::NoConnection
        ),
        _ => false,
    }
}

fn map_sftp_error(err: SftpClientError) -> FsError {
    match err {
        SftpClientError::Status(status) => match status.status_code {
            StatusCode::PermissionDenied => FsError::PermissionDenied,
            StatusCode::NoSuchFile => FsError::NotFound,
            StatusCode::ConnectionLost | StatusCode::NoConnection => {
                FsError::Unavailable("connection lost".into())
            }
            other => FsError::Other(other.to_string()),
        },
        SftpClientError::Timeout => FsError::Interrupted("timeout".into()),
        SftpClientError::IO(msg) => FsError::Unavailable(msg),
        other => FsError::Other(other.to_string()),
    }
}

fn kind_of(file_type: FileType) -> EntryKind {
    match file_type {
        FileType::Dir => EntryKind::Dir,
        FileType::File => EntryKind::File,
        FileType::Symlink => EntryKind::Symlink,
        _ => EntryKind::Other,
    }
}

fn raw_attrs(meta: &russh_sftp::protocol::FileAttributes) -> RawAttrs {
    RawAttrs {
        kind: kind_of(meta.file_type()),
        size: meta.size,
        mtime: meta.mtime.map(u64::from),
        mode: meta.permissions.map(|p| p & 0o7777),
    }
}

impl RemoteFs for RusshFs {
    fn realpath(&self, path: String) -> BoxFuture<'_, Result<String, FsError>> {
        Box::pin(async move {
            self.with_retry(|sftp| {
                let path = path.clone();
                async move { sftp.canonicalize(path).await }
            })
            .await
        })
    }

    fn read_dir(&self, path: String) -> BoxFuture<'_, Result<Vec<RawEntry>, FsError>> {
        Box::pin(async move {
            let dir = self
                .with_retry(|sftp| {
                    let path = path.clone();
                    async move { sftp.read_dir(path).await }
                })
                .await?;
            Ok(dir
                .map(|entry| RawEntry {
                    name: entry.file_name(),
                    attrs: raw_attrs(&entry.metadata()),
                })
                .collect())
        })
    }

    fn stat(&self, path: String) -> BoxFuture<'_, Result<RawAttrs, FsError>> {
        Box::pin(async move {
            let meta = self
                .with_retry(|sftp| {
                    let path = path.clone();
                    async move { sftp.metadata(path).await }
                })
                .await?;
            Ok(raw_attrs(&meta))
        })
    }

    fn open_read(&self, path: String) -> BoxFuture<'_, Result<RemoteReader, FsError>> {
        Box::pin(async move {
            // `open` uses OpenFlags::READ only: no create, write, truncate or append.
            let file = self
                .with_retry(|sftp| {
                    let path = path.clone();
                    async move { sftp.open(path).await }
                })
                .await?;
            Ok(Box::new(file) as RemoteReader)
        })
    }
}

/// Upload over the same SFTP session. Only created for `allow_upload` sessions.
struct RusshUpload {
    files: Arc<RusshFs>,
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_name() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{TEMP_PREFIX}{nanos:x}-{}-{}",
        std::process::id(),
        TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

impl UploadTarget for RusshUpload {
    fn lstat(&self, path: String) -> BoxFuture<'_, Result<Option<RawAttrs>, FsError>> {
        Box::pin(async move {
            let found = self
                .files
                .with_retry(|sftp| {
                    let path = path.clone();
                    async move { sftp.symlink_metadata(path).await }
                })
                .await;
            match found {
                Ok(meta) => Ok(Some(raw_attrs(&meta))),
                Err(FsError::NotFound) => Ok(None),
                Err(e) => Err(e),
            }
        })
    }

    fn begin(&self, dir: String, mode: u32) -> BoxFuture<'_, Result<Box<dyn UploadFile>, FsError>> {
        Box::pin(async move {
            let sftp = self.files.session().await?;
            let temp = join_remote(&dir, &temp_name());
            // EXCLUDE: never opens an existing file. Mode is set at creation (no chmod).
            let file = sftp
                .open_with_flags_and_attributes(
                    temp.clone(),
                    OpenFlags::CREATE | OpenFlags::WRITE | OpenFlags::EXCLUDE,
                    FileAttributes {
                        permissions: Some(mode),
                        ..FileAttributes::empty()
                    },
                )
                .await
                .map_err(map_sftp_error)?;
            Ok(Box::new(RusshUploadFile { sftp, temp, file }) as Box<dyn UploadFile>)
        })
    }
}

struct RusshUploadFile {
    sftp: Arc<SftpSession>,
    /// The only path this object ever renames or removes.
    temp: String,
    file: russh_sftp::client::fs::File,
}

impl RusshUploadFile {
    async fn finish(&mut self, dest: &str, replace: bool) -> Result<(), FsError> {
        let interrupted = |e: std::io::Error| FsError::Interrupted(e.to_string());
        self.file.flush().await.map_err(interrupted)?;
        self.file.sync_all().await.map_err(map_sftp_error)?;
        self.file.shutdown().await.map_err(interrupted)?;
        let (from, to) = (self.temp.clone(), dest.to_string());
        if replace {
            let atomic = self
                .sftp
                .posix_rename(from, to)
                .await
                .map_err(map_sftp_error)?;
            if !atomic {
                return Err(FsError::UnsafeReplace);
            }
        } else {
            if self.sftp.symlink_metadata(to.clone()).await.is_ok() {
                return Err(FsError::AppearedMeanwhile);
            }
            // Plain SFTP rename: OpenSSH refuses to overwrite an existing file.
            self.sftp.rename(from, to).await.map_err(map_sftp_error)?;
        }
        Ok(())
    }
}

impl UploadFile for RusshUploadFile {
    fn write_chunk(&mut self, data: Vec<u8>) -> BoxFuture<'_, Result<(), FsError>> {
        Box::pin(async move {
            self.file
                .write_all(&data)
                .await
                .map_err(|e| FsError::Interrupted(e.to_string()))
        })
    }

    fn publish(
        mut self: Box<Self>,
        dest: String,
        replace: bool,
    ) -> BoxFuture<'static, Result<(), FsError>> {
        Box::pin(async move {
            let result = self.finish(&dest, replace).await;
            if result.is_err() {
                let _ = self.sftp.remove_file(self.temp.clone()).await;
            }
            result
        })
    }

    fn discard(mut self: Box<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let _ = self.file.shutdown().await;
            let _ = self.sftp.remove_file(self.temp.clone()).await;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_key_decision() {
        assert_eq!(
            host_key_error(Some("SHA256:a"), Some("SHA256:a".into())),
            None
        );
        assert_eq!(
            host_key_error(None, Some("SHA256:a".into())),
            Some(SshError::HostKeyUnknown {
                fingerprint: "SHA256:a".into()
            })
        );
        assert_eq!(
            host_key_error(Some("SHA256:a"), Some("SHA256:b".into())),
            Some(SshError::HostKeyMismatch {
                expected: "SHA256:a".into(),
                actual: "SHA256:b".into()
            })
        );
        assert_eq!(host_key_error(None, None), None);
    }
}
