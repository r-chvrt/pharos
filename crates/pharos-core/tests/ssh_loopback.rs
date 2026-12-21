//! Exercises the real russh transport against an in-process SSH server on
//! 127.0.0.1 (no external network): host key pinning, password and key auth,
//! PTY shell, resize, exit, and read-only SFTP over the same connection.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pharos_core::ssh::russh_transport::RusshTransport;
use pharos_core::ssh::session::{
    ConnectRequest, JumpHop, ResolvedAuth, ShellInput, ShellOutput, SshError, SshTransport,
};
use russh::keys::{Algorithm, HashAlg, PrivateKey, PublicKey, ssh_key::LineEnding};
use russh::server::{self, Auth, Msg, Session};
use russh::{Channel, ChannelId};

#[derive(Clone)]
struct TestServer {
    client_pub: PublicKey,
    resizes: Arc<Mutex<Vec<(u32, u32)>>>,
    pty: Arc<Mutex<Option<(String, u32, u32)>>>,
    channels: Arc<Mutex<HashMap<ChannelId, Channel<Msg>>>>,
    sftp_channels: Arc<Mutex<Vec<ChannelId>>>,
    sftp: Option<jail::Jail>,
    /// `direct-tcpip` targets requested through this server (jump tests).
    forwards: Arc<Mutex<Vec<(String, u32)>>>,
    relay_channels: Arc<Mutex<Vec<ChannelId>>>,
    /// Channels the client asked to close.
    closed: Arc<AtomicUsize>,
}

impl server::Handler for TestServer {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "deploy" && password == "good-pass" {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let ok = user == "deploy" && key.public_key.key_data() == self.client_pub.key_data();
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.lock().unwrap().insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    /// Jump relay for tests: loopback targets only, everything else refused.
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host_to_connect: &str,
        port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.forwards
            .lock()
            .unwrap()
            .push((host_to_connect.to_string(), port_to_connect));
        let port = u16::try_from(port_to_connect).ok();
        let socket = match (host_to_connect, port) {
            ("127.0.0.1", Some(port)) => tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .ok(),
            _ => None,
        };
        let Some(mut socket) = socket else {
            reply.reject(russh::ChannelOpenFailure::ConnectFailed).await;
            return Ok(());
        };
        self.relay_channels.lock().unwrap().push(channel.id());
        reply.accept().await;
        tokio::spawn(async move {
            let mut stream = channel.into_stream();
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut socket).await;
        });
        Ok(())
    }

    async fn channel_close(
        &mut self,
        _channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.closed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel_id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let channel = self.channels.lock().unwrap().remove(&channel_id);
        match (name, &self.sftp, channel) {
            ("sftp", Some(jail), Some(channel)) => {
                session.channel_success(channel_id)?;
                self.sftp_channels.lock().unwrap().push(channel_id);
                let handler = jail.clone();
                tokio::spawn(russh_sftp::server::run(channel.into_stream(), handler));
            }
            _ => session.channel_failure(channel_id)?,
        }
        Ok(())
    }

    async fn pty_request(
        &mut self,
        _channel: ChannelId,
        term: &str,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _modes: &[(russh::Pty, u32)],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        *self.pty.lock().unwrap() = Some((term.to_string(), cols, rows));
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.data(channel, b"welcome\r\n".to_vec())?;
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        _channel: ChannelId,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.resizes.lock().unwrap().push((cols, rows));
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.sftp_channels.lock().unwrap().contains(&channel)
            || self.relay_channels.lock().unwrap().contains(&channel)
        {
            return Ok(()); // handled by the SFTP subsystem or the jump relay stream
        }
        if data == b"exit\n" {
            session.exit_status_request(channel, 7)?;
            session.eof(channel)?;
            session.close(channel)?;
        } else {
            session.data(channel, data.to_ascii_uppercase())?;
        }
        Ok(())
    }
}

struct Fixture {
    #[allow(dead_code)]
    jail_dir: Option<std::path::PathBuf>,
    port: u16,
    host_fp: String,
    key_dir: std::path::PathBuf,
    server: TestServer,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.key_dir);
        if let Some(dir) = &self.jail_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

async fn start_server() -> Fixture {
    start_server_with(None).await
}

async fn start_server_with(sftp: Option<jail::Jail>) -> Fixture {
    let mut rng = rand::rng();
    let host_key = PrivateKey::random(&mut rng, Algorithm::Ed25519).unwrap();
    let host_fp = host_key
        .public_key()
        .fingerprint(HashAlg::Sha256)
        .to_string();
    let client_key = PrivateKey::random(&mut rng, Algorithm::Ed25519).unwrap();

    let key_dir = std::env::temp_dir().join(format!(
        "pharos-ssh-loopback-{}-{}",
        std::process::id(),
        host_fp.len() + rand::random::<u16>() as usize
    ));
    std::fs::create_dir_all(&key_dir).unwrap();
    std::fs::write(
        key_dir.join("id_test"),
        client_key.to_openssh(LineEnding::LF).unwrap().as_bytes(),
    )
    .unwrap();
    let encrypted = client_key.encrypt(&mut rng, "phrase-de-test").unwrap();
    std::fs::write(
        key_dir.join("id_encrypted"),
        encrypted.to_openssh(LineEnding::LF).unwrap().as_bytes(),
    )
    .unwrap();

    let server = TestServer {
        client_pub: client_key.public_key().clone(),
        resizes: Arc::new(Mutex::new(Vec::new())),
        pty: Arc::new(Mutex::new(None)),
        channels: Arc::new(Mutex::new(HashMap::new())),
        sftp_channels: Arc::new(Mutex::new(Vec::new())),
        sftp: sftp.clone(),
        forwards: Arc::new(Mutex::new(Vec::new())),
        relay_channels: Arc::new(Mutex::new(Vec::new())),
        closed: Arc::new(AtomicUsize::new(0)),
    };
    let config = Arc::new(server::Config {
        keys: vec![host_key],
        auth_rejection_time: Duration::from_millis(10),
        auth_rejection_time_initial: Some(Duration::from_millis(0)),
        inactivity_timeout: Some(Duration::from_secs(20)),
        ..Default::default()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handler = server.clone();
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                return;
            };
            let config = Arc::clone(&config);
            let handler = handler.clone();
            tokio::spawn(async move {
                if let Ok(running) = server::run_stream(config, socket, handler).await {
                    let _ = running.await;
                }
            });
        }
    });
    Fixture {
        jail_dir: sftp.map(|j| j.dir),
        port,
        host_fp,
        key_dir,
        server,
    }
}

fn request(fx: &Fixture, auth: ResolvedAuth, pinned: Option<String>) -> ConnectRequest {
    ConnectRequest {
        host: "127.0.0.1".into(),
        port: fx.port,
        username: "deploy".into(),
        auth,
        pinned_fingerprint: pinned,
        cols: 100,
        rows: 30,
        keepalive_sec: 30,
        allow_upload: false,
        jumps: Vec::new(),
    }
}

fn password(p: &str) -> ResolvedAuth {
    ResolvedAuth::Password(p.into())
}

async fn recv_until(
    out: &mut tokio::sync::mpsc::Receiver<ShellOutput>,
    pred: impl Fn(&ShellOutput) -> bool,
) -> Vec<ShellOutput> {
    let mut seen = Vec::new();
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), out.recv())
            .await
            .expect("timeout")
            .expect("closed");
        let done = pred(&msg);
        seen.push(msg);
        if done {
            return seen;
        }
    }
}

#[tokio::test]
async fn first_connection_reports_unknown_fingerprint_and_refuses() {
    let fx = start_server().await;
    let err = RusshTransport
        .probe(request(&fx, password("good-pass"), None))
        .await
        .unwrap_err();
    assert_eq!(
        err,
        SshError::HostKeyUnknown {
            fingerprint: fx.host_fp.clone()
        }
    );
}

#[tokio::test]
async fn changed_fingerprint_is_refused() {
    let fx = start_server().await;
    let wrong = "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU".to_string();
    let err = RusshTransport
        .open_shell(request(&fx, password("good-pass"), Some(wrong.clone())))
        .await
        .err()
        .unwrap();
    assert_eq!(
        err,
        SshError::HostKeyMismatch {
            expected: wrong,
            actual: fx.host_fp.clone()
        }
    );
}

#[tokio::test]
async fn wrong_password_is_rejected() {
    let fx = start_server().await;
    let err = RusshTransport
        .probe(request(&fx, password("bad"), Some(fx.host_fp.clone())))
        .await
        .unwrap_err();
    assert_eq!(err, SshError::AuthRejected);
}

#[tokio::test]
async fn unreachable_host_is_reported() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let err = RusshTransport
        .probe(ConnectRequest {
            host: "127.0.0.1".into(),
            port,
            username: "deploy".into(),
            auth: password("x"),
            pinned_fingerprint: None,
            cols: 80,
            rows: 24,
            keepalive_sec: 0,
            allow_upload: false,
            jumps: Vec::new(),
        })
        .await
        .unwrap_err();
    assert!(matches!(err, SshError::Unreachable(_)), "{err:?}");
}

#[tokio::test]
async fn password_probe_returns_pinned_fingerprint() {
    let fx = start_server().await;
    let fp = RusshTransport
        .probe(request(
            &fx,
            password("good-pass"),
            Some(fx.host_fp.clone()),
        ))
        .await
        .unwrap();
    assert_eq!(fp, fx.host_fp);
}

#[tokio::test]
async fn key_auth_shell_pty_resize_and_exit() {
    let fx = start_server().await;
    let auth = ResolvedAuth::Key {
        path: fx.key_dir.join("id_test"),
        passphrase: None,
    };
    let mut pipe = RusshTransport
        .open_shell(request(&fx, auth, Some(fx.host_fp.clone())))
        .await
        .unwrap();

    recv_until(
        &mut pipe.output,
        |m| matches!(m, ShellOutput::Data(d) if d.as_slice() == b"welcome\r\n"),
    )
    .await;
    assert_eq!(
        *fx.server.pty.lock().unwrap(),
        Some(("xterm-256color".to_string(), 100, 30))
    );

    pipe.input
        .send(ShellInput::Resize {
            cols: 132,
            rows: 43,
        })
        .await
        .unwrap();
    pipe.input
        .send(ShellInput::Data(b"uptime\n".to_vec()))
        .await
        .unwrap();
    recv_until(
        &mut pipe.output,
        |m| matches!(m, ShellOutput::Data(d) if d.as_slice() == b"UPTIME\n"),
    )
    .await;
    assert_eq!(*fx.server.resizes.lock().unwrap(), vec![(132, 43)]);

    pipe.input
        .send(ShellInput::Data(b"exit\n".to_vec()))
        .await
        .unwrap();
    let tail = recv_until(&mut pipe.output, |m| *m == ShellOutput::Closed).await;
    assert!(tail.contains(&ShellOutput::Exit(7)), "{tail:?}");
}

/// The test server never answers a command: like a hung Docker daemon.
#[tokio::test]
async fn a_command_that_times_out_closes_its_channel() {
    let fx = start_server().await;
    let pipe = RusshTransport
        .open_shell(request(
            &fx,
            password("good-pass"),
            Some(fx.host_fp.clone()),
        ))
        .await
        .unwrap();
    let exec = pipe.exec.clone().unwrap();
    for _ in 0..3 {
        let run = exec.exec("docker ps".into(), 1024, false);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), run)
                .await
                .is_err()
        );
    }
    for _ in 0..50 {
        if fx.server.closed.load(Ordering::SeqCst) == 3 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!(
        "channels left open: {} closed of 3",
        fx.server.closed.load(Ordering::SeqCst)
    );
}

#[tokio::test]
async fn missing_key_file_is_a_clear_error() {
    let fx = start_server().await;
    let auth = ResolvedAuth::Key {
        path: fx.key_dir.join("absent"),
        passphrase: None,
    };
    let err = RusshTransport
        .probe(request(&fx, auth, Some(fx.host_fp.clone())))
        .await
        .unwrap_err();
    assert!(matches!(err, SshError::KeyUnusable(_)), "{err:?}");
}

#[tokio::test]
async fn encrypted_key_needs_its_passphrase() {
    let fx = start_server().await;
    let key = |passphrase: Option<&str>| ResolvedAuth::Key {
        path: fx.key_dir.join("id_encrypted"),
        passphrase: passphrase.map(str::to_string),
    };
    let pin = Some(fx.host_fp.clone());
    let err = RusshTransport
        .probe(request(&fx, key(None), pin.clone()))
        .await
        .unwrap_err();
    assert!(matches!(err, SshError::MissingSecret(_)), "{err:?}");
    let err = RusshTransport
        .probe(request(&fx, key(Some("mauvaise")), pin.clone()))
        .await
        .unwrap_err();
    assert!(matches!(err, SshError::KeyUnusable(_)), "{err:?}");
    let fp = RusshTransport
        .probe(request(&fx, key(Some("phrase-de-test")), pin))
        .await
        .unwrap();
    assert_eq!(fp, fx.host_fp);
}

/// Minimal SFTP server exposing a temp directory as `/`, recording every
/// mutating request so the tests can prove the client never sends one.
mod jail {
    use super::*;
    use russh_sftp::protocol::{
        Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, Status, StatusCode,
        Version,
    };
    use std::path::{Path, PathBuf};

    #[derive(Clone)]
    pub struct Jail {
        pub dir: PathBuf,
        pub writes: Arc<AtomicUsize>,
        pub open_flags: Arc<Mutex<Vec<u32>>>,
        /// When set, the next stat answers "connection lost" (simulated dead channel).
        pub lose_once: Arc<AtomicBool>,
        pub inits: Arc<AtomicUsize>,
        /// Accepts writes (upload tests); otherwise every mutation is denied.
        pub writable: bool,
        /// Every mutating request received, accepted or not.
        pub ops: Arc<Mutex<Vec<String>>>,
        handles: Arc<Mutex<HashMap<SftpHandle, (PathBuf, bool)>>>,
        listed: Arc<Mutex<HashMap<SftpHandle, bool>>>,
        next: Arc<AtomicUsize>,
    }

    impl Jail {
        pub fn new(dir: PathBuf) -> Self {
            Self {
                dir,
                writes: Arc::new(AtomicUsize::new(0)),
                open_flags: Arc::new(Mutex::new(Vec::new())),
                lose_once: Arc::new(AtomicBool::new(false)),
                inits: Arc::new(AtomicUsize::new(0)),
                writable: false,
                ops: Arc::new(Mutex::new(Vec::new())),
                handles: Arc::new(Mutex::new(HashMap::new())),
                listed: Arc::new(Mutex::new(HashMap::new())),
                next: Arc::new(AtomicUsize::new(1)),
            }
        }

        fn host(&self, remote: &str) -> PathBuf {
            let rel = if remote == "." {
                "home/deploy"
            } else {
                remote.trim_start_matches('/')
            };
            self.dir.join(rel)
        }

        fn remote(&self, host: &Path) -> Option<String> {
            let base = self.dir.canonicalize().ok()?;
            let rel = host.strip_prefix(&base).ok()?;
            Some(format!("/{}", rel.to_string_lossy()))
        }

        fn status(id: u32) -> Status {
            Status {
                id,
                status_code: StatusCode::Ok,
                error_message: "Ok".into(),
                language_tag: "en".into(),
            }
        }

        fn record(&self, op: impl Into<String>) {
            self.ops.lock().unwrap().push(op.into());
        }

        /// OpenSSH semantics: plain rename never overwrites, posix-rename does.
        fn do_rename(&self, from: &str, to: &str, replace: bool) -> Result<(), StatusCode> {
            let (from, to) = (self.host(from), self.host(to));
            if !replace && std::fs::symlink_metadata(&to).is_ok() {
                return Err(StatusCode::Failure);
            }
            std::fs::rename(from, to).map_err(io_status)
        }

        fn deny(&self) -> StatusCode {
            self.writes.fetch_add(1, Ordering::SeqCst);
            StatusCode::PermissionDenied
        }
    }

    fn io_status(e: std::io::Error) -> StatusCode {
        match e.kind() {
            std::io::ErrorKind::NotFound => StatusCode::NoSuchFile,
            std::io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
            _ => StatusCode::Failure,
        }
    }

    impl russh_sftp::server::Handler for Jail {
        type Error = StatusCode;

        fn unimplemented(&self) -> Self::Error {
            StatusCode::OpUnsupported
        }

        async fn init(
            &mut self,
            _v: u32,
            _e: HashMap<String, String>,
        ) -> Result<Version, Self::Error> {
            self.inits.fetch_add(1, Ordering::SeqCst);
            let mut version = Version::new();
            if self.writable {
                version
                    .extensions
                    .insert("posix-rename@openssh.com".into(), "1".into());
            }
            Ok(version)
        }

        async fn realpath(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
            let host = self.host(&path).canonicalize().map_err(io_status)?;
            let remote = self.remote(&host).ok_or(StatusCode::NoSuchFile)?;
            Ok(Name {
                id,
                files: vec![File::dummy(remote)],
            })
        }

        async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
            if self.lose_once.swap(false, Ordering::SeqCst) {
                return Err(StatusCode::ConnectionLost);
            }
            let meta = std::fs::metadata(self.host(&path)).map_err(io_status)?;
            Ok(Attrs {
                id,
                attrs: FileAttributes::from(&meta),
            })
        }

        async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
            let meta = std::fs::symlink_metadata(self.host(&path)).map_err(io_status)?;
            Ok(Attrs {
                id,
                attrs: FileAttributes::from(&meta),
            })
        }

        async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
            let host = self.host(&path);
            std::fs::read_dir(&host).map_err(io_status)?;
            let h = SftpHandle::from(format!("d{}", self.next.fetch_add(1, Ordering::SeqCst)));
            self.handles.lock().unwrap().insert(h.clone(), (host, true));
            self.listed.lock().unwrap().insert(h.clone(), false);
            Ok(Handle { id, handle: h })
        }

        async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
            let (dir, _) = self
                .handles
                .lock()
                .unwrap()
                .get(&handle)
                .cloned()
                .ok_or(StatusCode::Failure)?;
            let mut listed = self.listed.lock().unwrap();
            if listed.get(&handle).copied().unwrap_or(true) {
                return Err(StatusCode::Eof);
            }
            listed.insert(handle, true);
            let files = std::fs::read_dir(&dir)
                .map_err(io_status)?
                .flatten()
                .filter_map(|e| {
                    let meta = std::fs::symlink_metadata(e.path()).ok()?;
                    Some(File::new(
                        e.file_name().to_string_lossy().to_string(),
                        FileAttributes::from(&meta),
                    ))
                })
                .collect();
            Ok(Name { id, files })
        }

        async fn open(
            &mut self,
            id: u32,
            filename: String,
            flags: OpenFlags,
            attrs: FileAttributes,
        ) -> Result<Handle, Self::Error> {
            self.open_flags.lock().unwrap().push(flags.bits());
            if flags.bits() != OpenFlags::READ.bits() {
                self.record(format!("open-write {filename}"));
                if !self.writable {
                    return Err(self.deny());
                }
                use std::os::unix::fs::OpenOptionsExt;
                // The client must only ever create brand new files.
                assert!(flags.contains(OpenFlags::CREATE | OpenFlags::EXCLUDE));
                assert!(!flags.contains(OpenFlags::TRUNCATE));
                let host = self.host(&filename);
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(attrs.permissions.unwrap_or(0o644) & 0o777)
                    .open(&host)
                    .map_err(io_status)?;
                let h = SftpHandle::from(format!("w{}", self.next.fetch_add(1, Ordering::SeqCst)));
                self.handles
                    .lock()
                    .unwrap()
                    .insert(h.clone(), (host, false));
                return Ok(Handle { id, handle: h });
            }
            let host = self.host(&filename);
            std::fs::File::open(&host).map_err(io_status)?;
            let h = SftpHandle::from(format!("f{}", self.next.fetch_add(1, Ordering::SeqCst)));
            self.handles
                .lock()
                .unwrap()
                .insert(h.clone(), (host, false));
            Ok(Handle { id, handle: h })
        }

        async fn read(
            &mut self,
            id: u32,
            handle: SftpHandle,
            offset: u64,
            len: u32,
        ) -> Result<Data, Self::Error> {
            use std::io::{Read, Seek, SeekFrom};
            let (path, _) = self
                .handles
                .lock()
                .unwrap()
                .get(&handle)
                .cloned()
                .ok_or(StatusCode::Failure)?;
            let mut f = std::fs::File::open(path).map_err(io_status)?;
            f.seek(SeekFrom::Start(offset)).map_err(io_status)?;
            let mut buf = vec![0u8; len as usize];
            let n = f.read(&mut buf).map_err(io_status)?;
            if n == 0 {
                return Err(StatusCode::Eof);
            }
            buf.truncate(n);
            Ok(Data { id, data: buf })
        }

        async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, Self::Error> {
            self.handles.lock().unwrap().remove(&handle);
            Ok(Self::status(id))
        }

        async fn write(
            &mut self,
            id: u32,
            handle: SftpHandle,
            offset: u64,
            data: Vec<u8>,
        ) -> Result<Status, Self::Error> {
            use std::io::{Seek, SeekFrom, Write};
            if !self.writable {
                return Err(self.deny());
            }
            let (path, _) = self
                .handles
                .lock()
                .unwrap()
                .get(&handle)
                .cloned()
                .ok_or(StatusCode::Failure)?;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .open(path)
                .map_err(io_status)?;
            f.seek(SeekFrom::Start(offset)).map_err(io_status)?;
            f.write_all(&data).map_err(io_status)?;
            Ok(Self::status(id))
        }
        async fn remove(&mut self, id: u32, filename: String) -> Result<Status, Self::Error> {
            self.record(format!("remove {filename}"));
            if !self.writable {
                return Err(self.deny());
            }
            std::fs::remove_file(self.host(&filename)).map_err(io_status)?;
            Ok(Self::status(id))
        }
        async fn rename(
            &mut self,
            id: u32,
            oldpath: String,
            newpath: String,
        ) -> Result<Status, Self::Error> {
            self.record(format!("rename {oldpath} {newpath}"));
            if !self.writable {
                return Err(self.deny());
            }
            self.do_rename(&oldpath, &newpath, false)?;
            Ok(Self::status(id))
        }
        async fn extended(
            &mut self,
            id: u32,
            request: String,
            data: Vec<u8>,
        ) -> Result<russh_sftp::protocol::Packet, Self::Error> {
            if request != "posix-rename@openssh.com" || !self.writable {
                return Err(StatusCode::OpUnsupported);
            }
            let mut rest = data.as_slice();
            let mut next = || {
                let len = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
                let text = String::from_utf8(rest[4..4 + len].to_vec()).unwrap();
                rest = &rest[4 + len..];
                text
            };
            let (from, to) = (next(), next());
            self.record(format!("posix-rename {from} {to}"));
            self.do_rename(&from, &to, true)?;
            Ok(russh_sftp::protocol::Packet::Status(Self::status(id)))
        }
        async fn mkdir(
            &mut self,
            _id: u32,
            path: String,
            _a: FileAttributes,
        ) -> Result<Status, Self::Error> {
            self.record(format!("mkdir {path}"));
            Err(self.deny())
        }
        async fn rmdir(&mut self, _id: u32, path: String) -> Result<Status, Self::Error> {
            self.record(format!("rmdir {path}"));
            Err(self.deny())
        }
        async fn setstat(
            &mut self,
            _id: u32,
            path: String,
            _a: FileAttributes,
        ) -> Result<Status, Self::Error> {
            self.record(format!("setstat {path}"));
            Err(self.deny())
        }
        async fn fsetstat(
            &mut self,
            _id: u32,
            _h: SftpHandle,
            _a: FileAttributes,
        ) -> Result<Status, Self::Error> {
            self.record("fsetstat");
            Err(self.deny())
        }
        async fn symlink(
            &mut self,
            _id: u32,
            link: String,
            _t: String,
        ) -> Result<Status, Self::Error> {
            self.record(format!("symlink {link}"));
            Err(self.deny())
        }
    }
}

#[cfg(unix)]
fn build_jail(tag: &str) -> jail::Jail {
    let dir = std::env::temp_dir().join(format!("pharos-sftp-jail-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["home/deploy/sub", "opt/stacks/app", "etc", "root"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("home/deploy/notes.txt"), b"bonjour").unwrap();
    std::fs::write(dir.join("home/deploy/sub/big.bin"), vec![42u8; 300_000]).unwrap();
    std::fs::write(dir.join("opt/stacks/app/compose.yml"), b"services: {}\n").unwrap();
    std::fs::write(dir.join("etc/shadow"), b"secret").unwrap();
    std::os::unix::fs::symlink(dir.join("opt/stacks"), dir.join("home/deploy/stacks")).unwrap();
    std::os::unix::fs::symlink(dir.join("etc"), dir.join("home/deploy/etc")).unwrap();
    jail::Jail::new(dir)
}

#[cfg(unix)]
#[tokio::test]
async fn sftp_read_only_on_the_shell_connection() {
    use pharos_core::ssh::sftp::{EntryKind, FsError, ReadOnlyBrowser, default_roots};

    let jail = build_jail("ro");
    let fx = start_server_with(Some(jail.clone())).await;
    let mut pipe = RusshTransport
        .open_shell(request(
            &fx,
            password("good-pass"),
            Some(fx.host_fp.clone()),
        ))
        .await
        .unwrap();
    recv_until(&mut pipe.output, |m| matches!(m, ShellOutput::Data(_))).await;
    assert!(
        pipe.upload.is_none(),
        "upload capability without allow_writes"
    );
    let fs = pipe.fs.take().expect("fs on shell connection");

    let browser = ReadOnlyBrowser::new(fs.as_ref(), &default_roots())
        .await
        .unwrap();
    let roots: Vec<_> = browser.roots().into_iter().map(|r| r.path).collect();
    assert_eq!(roots, vec!["/home/deploy", "/opt/stacks"]);

    let home = browser.list("/home/deploy").await.unwrap();
    let names: Vec<_> = home.entries.iter().map(|e| e.name.as_str()).collect();
    for n in ["notes.txt", "sub", "stacks", "etc"] {
        assert!(names.contains(&n), "{names:?}");
    }
    let notes = home.entries.iter().find(|e| e.name == "notes.txt").unwrap();
    assert_eq!((notes.kind, notes.size), (EntryKind::File, Some(7)));
    assert!(notes.permissions.is_some() && notes.modified.is_some());
    let stacks = home.entries.iter().find(|e| e.name == "stacks").unwrap();
    assert_eq!(stacks.kind, EntryKind::Symlink);
    assert_eq!(stacks.link_target.as_deref(), Some("/opt/stacks"));
    assert_eq!(stacks.link_allowed, Some(true));
    let etc = home.entries.iter().find(|e| e.name == "etc").unwrap();
    assert_eq!(etc.link_allowed, Some(false));

    assert_eq!(
        browser.list("/home/deploy/stacks").await.unwrap().path,
        "/opt/stacks"
    );
    assert_eq!(
        browser.list("/etc").await.unwrap_err(),
        FsError::OutsideRoot
    );
    assert_eq!(
        browser.list("/home/deploy/etc").await.unwrap_err(),
        FsError::OutsideRoot
    );
    assert_eq!(
        browser.list("/home/deploy/nope").await.unwrap_err(),
        FsError::NotFound
    );

    let out = std::env::temp_dir().join(format!("pharos-sftp-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let dest = out.join("big.bin");
    let cancel = AtomicBool::new(false);
    let last = Mutex::new((0, None));
    let n = browser
        .download(
            "/home/deploy/sub/big.bin",
            &dest,
            false,
            &cancel,
            &|r, t| *last.lock().unwrap() = (r, t),
        )
        .await
        .unwrap();
    assert_eq!(n, 300_000);
    assert_eq!(*last.lock().unwrap(), (300_000, Some(300_000)));
    assert_eq!(std::fs::read(&dest).unwrap(), vec![42u8; 300_000]);
    assert_eq!(
        browser
            .download(
                "/home/deploy/etc/shadow",
                &out.join("shadow"),
                false,
                &cancel,
                &|_, _| {}
            )
            .await
            .unwrap_err(),
        FsError::OutsideRoot
    );
    std::fs::remove_dir_all(&out).unwrap();

    // The terminal still works on the same connection.
    pipe.input
        .send(ShellInput::Data(b"ok\n".to_vec()))
        .await
        .unwrap();
    recv_until(
        &mut pipe.output,
        |m| matches!(m, ShellOutput::Data(d) if d.as_slice() == b"OK\n"),
    )
    .await;

    assert_eq!(
        jail.writes.load(Ordering::SeqCst),
        0,
        "a mutating SFTP request was sent"
    );
    let flags = jail.open_flags.lock().unwrap().clone();
    assert!(
        !flags.is_empty() && flags.iter().all(|f| *f == 0x1),
        "{flags:?}"
    );
}

#[tokio::test]
async fn sftp_unavailable_is_reported() {
    use pharos_core::ssh::sftp::{FsError, ReadOnlyBrowser, default_roots};

    let fx = start_server().await;
    let mut pipe = RusshTransport
        .open_shell(request(
            &fx,
            password("good-pass"),
            Some(fx.host_fp.clone()),
        ))
        .await
        .unwrap();
    let fs = pipe.fs.take().unwrap();
    let err = ReadOnlyBrowser::new(fs.as_ref(), &default_roots())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, FsError::Unavailable(_)), "{err:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn dead_sftp_channel_is_reopened_without_touching_the_terminal() {
    use pharos_core::ssh::sftp::EntryKind;

    let jail = build_jail("reopen");
    let fx = start_server_with(Some(jail.clone())).await;
    let mut pipe = RusshTransport
        .open_shell(request(
            &fx,
            password("good-pass"),
            Some(fx.host_fp.clone()),
        ))
        .await
        .unwrap();
    recv_until(&mut pipe.output, |m| matches!(m, ShellOutput::Data(_))).await;
    let fs = pipe.fs.take().unwrap();

    assert_eq!(fs.realpath(".".into()).await.unwrap(), "/home/deploy");
    assert_eq!(jail.inits.load(Ordering::SeqCst), 1);

    // The SFTP channel reports a lost connection once: one transparent reopen.
    jail.lose_once.store(true, Ordering::SeqCst);
    let attrs = fs.stat("/home/deploy/notes.txt".into()).await.unwrap();
    assert_eq!(attrs.kind, EntryKind::File);
    assert_eq!(jail.inits.load(Ordering::SeqCst), 2);

    // The terminal on the same SSH connection is unaffected.
    pipe.input
        .send(ShellInput::Data(b"still\n".to_vec()))
        .await
        .unwrap();
    recv_until(
        &mut pipe.output,
        |m| matches!(m, ShellOutput::Data(d) if d.as_slice() == b"STILL\n"),
    )
    .await;
    assert_eq!(jail.writes.load(Ordering::SeqCst), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn explicit_upload_is_the_only_possible_write() {
    use pharos_core::ssh::sftp::{FsError, ReadOnlyBrowser, default_roots};
    use pharos_core::ssh::upload::{TEMP_PREFIX, plan_upload, upload};
    use std::os::unix::fs::PermissionsExt;

    let mut jail = build_jail("up");
    jail.writable = true;
    let home = jail.dir.join("home/deploy");
    std::fs::set_permissions(
        home.join("notes.txt"),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let fx = start_server_with(Some(jail.clone())).await;
    let mut req = request(&fx, password("good-pass"), Some(fx.host_fp.clone()));
    req.allow_upload = true;
    let mut pipe = RusshTransport.open_shell(req).await.unwrap();
    recv_until(&mut pipe.output, |m| matches!(m, ShellOutput::Data(_))).await;
    let fs = pipe.fs.take().unwrap();
    let target = pipe.upload.take().expect("allow_upload gives a target");
    let browser = ReadOnlyBrowser::new(fs.as_ref(), &default_roots())
        .await
        .unwrap();

    // Browsing alone writes nothing.
    browser.list("/home/deploy").await.unwrap();
    assert!(jail.ops.lock().unwrap().is_empty());

    let local = std::env::temp_dir().join(format!("pharos-upload-src-{}", std::process::id()));
    std::fs::create_dir_all(&local).unwrap();
    let big = local.join("new.bin");
    std::fs::write(&big, vec![9u8; 200_000]).unwrap();
    let notes = local.join("notes.txt");
    std::fs::write(&notes, b"replaced content").unwrap();
    let never = AtomicBool::new(false);
    let leftovers = || {
        std::fs::read_dir(&home)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(TEMP_PREFIX))
            .count()
    };

    // Outside the roots (directly or through a link): refused before any write.
    for dir in ["/etc", "/home/deploy/etc", "/root"] {
        let err = plan_upload(&browser, target.as_ref(), &big, dir)
            .await
            .unwrap_err();
        assert_eq!(err, FsError::OutsideRoot, "{dir}");
    }
    assert!(jail.ops.lock().unwrap().is_empty());

    // New file.
    let plan = plan_upload(&browser, target.as_ref(), &big, "/home/deploy")
        .await
        .unwrap();
    assert!(!plan.replaces_a_file());
    let last = Mutex::new(0);
    let n = upload(target.as_ref(), &big, &plan, false, &never, &|done, _| {
        *last.lock().unwrap() = done
    })
    .await
    .unwrap();
    assert_eq!((n, *last.lock().unwrap()), (200_000, 200_000));
    assert_eq!(
        std::fs::read(home.join("new.bin")).unwrap(),
        vec![9u8; 200_000]
    );

    // Existing file: never replaced without consent.
    let plan = plan_upload(&browser, target.as_ref(), &notes, "/home/deploy")
        .await
        .unwrap();
    assert!(plan.replaces_a_file());
    let err = upload(target.as_ref(), &notes, &plan, false, &never, &|_, _| {})
        .await
        .unwrap_err();
    assert_eq!(err, FsError::RemoteExists);
    assert_eq!(std::fs::read(home.join("notes.txt")).unwrap(), b"bonjour");

    // Cancelled replacement: original intact, temporary file removed.
    let cancel = AtomicBool::new(false);
    let err = upload(target.as_ref(), &notes, &plan, true, &cancel, &|done, _| {
        if done == 0 {
            cancel.store(true, Ordering::SeqCst);
        }
    })
    .await
    .unwrap_err();
    assert_eq!(err, FsError::Cancelled);
    assert_eq!(std::fs::read(home.join("notes.txt")).unwrap(), b"bonjour");
    assert_eq!(leftovers(), 0);

    // Confirmed replacement keeps the permissions.
    upload(target.as_ref(), &notes, &plan, true, &never, &|_, _| {})
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(home.join("notes.txt")).unwrap(),
        b"replaced content"
    );
    let mode = std::fs::metadata(home.join("notes.txt"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    // A file appearing after the plan is not overwritten.
    let late = local.join("late.txt");
    std::fs::write(&late, b"mine").unwrap();
    let plan = plan_upload(&browser, target.as_ref(), &late, "/home/deploy")
        .await
        .unwrap();
    std::fs::write(home.join("late.txt"), b"theirs").unwrap();
    let err = upload(target.as_ref(), &late, &plan, false, &never, &|_, _| {})
        .await
        .unwrap_err();
    assert_eq!(err, FsError::AppearedMeanwhile);
    assert_eq!(std::fs::read(home.join("late.txt")).unwrap(), b"theirs");
    assert_eq!(leftovers(), 0);

    // A directory or a symlink is never a valid destination.
    for name in ["sub", "etc"] {
        let file = local.join(name);
        std::fs::write(&file, b"x").unwrap();
        let err = plan_upload(&browser, target.as_ref(), &file, "/home/deploy")
            .await
            .unwrap_err();
        assert!(
            matches!(err, FsError::RemoteIsDir(_) | FsError::RemoteSpecial(_)),
            "{name}: {err:?}"
        );
    }

    // Only temporary files were ever opened, renamed or removed.
    let ops = jail.ops.lock().unwrap().clone();
    assert!(!ops.is_empty());
    for op in &ops {
        let mut words = op.split(' ');
        let verb = words.next().unwrap();
        let subject = words.next().unwrap_or_default();
        assert!(
            ["open-write", "rename", "posix-rename", "remove"].contains(&verb),
            "unexpected request {op}"
        );
        assert!(
            subject.contains(TEMP_PREFIX),
            "touched a non temporary file: {op}"
        );
    }
    assert_eq!(jail.writes.load(Ordering::SeqCst), 0);
    std::fs::remove_dir_all(local).unwrap();
}

fn hop(fx: &Fixture, auth: ResolvedAuth, pinned: &str) -> JumpHop {
    JumpHop {
        host: "127.0.0.1".into(),
        port: fx.port,
        username: "deploy".into(),
        auth,
        pinned_fingerprint: pinned.into(),
    }
}

#[tokio::test]
async fn shell_through_two_jump_servers() {
    let first = start_server().await;
    let second = start_server().await;
    let target = start_server().await;
    let mut req = request(&target, password("good-pass"), Some(target.host_fp.clone()));
    req.jumps = vec![
        hop(&first, password("good-pass"), &first.host_fp),
        hop(
            &second,
            ResolvedAuth::Key {
                path: second.key_dir.join("id_test"),
                passphrase: None,
            },
            &second.host_fp,
        ),
    ];
    let mut pipe = RusshTransport.open_shell(req).await.unwrap();
    recv_until(
        &mut pipe.output,
        |o| matches!(o, ShellOutput::Data(d) if d.windows(7).any(|w| w == b"welcome")),
    )
    .await;
    pipe.input
        .send(ShellInput::Data(b"via\n".to_vec()))
        .await
        .unwrap();
    recv_until(
        &mut pipe.output,
        |o| matches!(o, ShellOutput::Data(d) if d.windows(3).any(|w| w == b"VIA")),
    )
    .await;
    // Each hop only opened a channel to the next one, nothing else.
    assert_eq!(
        *first.server.forwards.lock().unwrap(),
        vec![("127.0.0.1".to_string(), u32::from(second.port))]
    );
    assert_eq!(
        *second.server.forwards.lock().unwrap(),
        vec![("127.0.0.1".to_string(), u32::from(target.port))]
    );
    assert!(target.server.forwards.lock().unwrap().is_empty());
}

#[tokio::test]
async fn probe_through_jump_returns_destination_fingerprint() {
    let jump = start_server().await;
    let target = start_server().await;
    let mut req = request(&target, password("good-pass"), Some(target.host_fp.clone()));
    req.jumps = vec![hop(&jump, password("good-pass"), &jump.host_fp)];
    assert_eq!(RusshTransport.probe(req).await.unwrap(), target.host_fp);
}

#[tokio::test]
async fn jump_with_wrong_pin_aborts_before_destination() {
    let jump = start_server().await;
    let target = start_server().await;
    let mut req = request(&target, password("good-pass"), Some(target.host_fp.clone()));
    req.jumps = vec![hop(&jump, password("good-pass"), &target.host_fp)];
    let err = RusshTransport.probe(req).await.unwrap_err();
    assert_eq!(
        err,
        SshError::JumpFailed {
            hop: 1,
            code: "jump_host_key".into()
        }
    );
    // A hop key problem is never offered for trust like a destination key.
    assert_eq!(err.view().fingerprint, None);
    assert!(jump.server.forwards.lock().unwrap().is_empty());
}

#[tokio::test]
async fn jump_with_wrong_password_aborts() {
    let jump = start_server().await;
    let target = start_server().await;
    let mut req = request(&target, password("good-pass"), Some(target.host_fp.clone()));
    req.jumps = vec![hop(&jump, password("bad"), &jump.host_fp)];
    let err = RusshTransport.probe(req).await.unwrap_err();
    assert_eq!(
        err,
        SshError::JumpFailed {
            hop: 1,
            code: "auth_rejected".into()
        }
    );
    assert!(jump.server.forwards.lock().unwrap().is_empty());
}

#[tokio::test]
async fn destination_key_is_still_checked_behind_a_jump() {
    let jump = start_server().await;
    let target = start_server().await;
    let mut req = request(&target, password("good-pass"), None);
    req.jumps = vec![hop(&jump, password("good-pass"), &jump.host_fp)];
    let err = RusshTransport.probe(req).await.unwrap_err();
    assert_eq!(
        err,
        SshError::HostKeyUnknown {
            fingerprint: target.host_fp.clone()
        }
    );
}

#[tokio::test]
async fn refused_relay_is_a_jump_error() {
    let jump = start_server().await;
    let mut req = request(&jump, password("good-pass"), Some(jump.host_fp.clone()));
    req.host = "192.0.2.1".into();
    req.jumps = vec![hop(&jump, password("good-pass"), &jump.host_fp)];
    let err = RusshTransport.probe(req).await.unwrap_err();
    assert!(matches!(err, SshError::Unreachable(_)), "{err:?}");
}
