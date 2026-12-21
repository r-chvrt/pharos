//! Guard rails for root connections: a per-server switch (`allowRoot`), key
//! authentication only, a pinned host key, a 5-second confirmation enforced by
//! the backend (not only by the UI), and a local audit log.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::docker_exec::RemoteExec;
use super::{SshAuthMethod, SshServerConfig};

pub const ROOT_USER: &str = "root";
pub const ROOT_CONFIRM_DELAY: Duration = Duration::from_secs(5);
pub const ROOT_CONFIRM_MAX_AGE: Duration = Duration::from_secs(120);
const AUDIT_MAX_BYTES: u64 = 1024 * 1024;

pub fn is_root(server: &SshServerConfig) -> bool {
    server.username == ROOT_USER
}

/// Checks done again right before every root connection, whatever the config file says.
pub fn check_root_policy(server: &SshServerConfig) -> Result<(), String> {
    if !is_root(server) {
        return Ok(());
    }
    if !server.allow_root {
        return Err("root_not_allowed".into());
    }
    if server.auth_method != SshAuthMethod::Key {
        return Err("root_key_only".into());
    }
    if server.host_key_fingerprint.is_none() {
        return Err("root_fingerprint_required".into());
    }
    Ok(())
}

/// Everything required right before opening a connection: the root policy,
/// then, for root only, a confirmation token whose countdown has elapsed,
/// unless the server is set to skip it (`skipRootConfirm`).
pub fn authorize_connection(
    server: &SshServerConfig,
    token: Option<&str>,
    gate: &RootGate,
) -> Result<(), String> {
    check_root_policy(server)?;
    if is_root(server) && !server.skip_root_confirm {
        gate.redeem(token.unwrap_or_default(), &server.id)?;
    }
    Ok(())
}

/// One-shot confirmation tokens. A token is redeemable only after
/// `min_wait` (the countdown) and before `max_age`, for the server it was issued for.
pub struct RootGate {
    min_wait: Duration,
    max_age: Duration,
    seq: AtomicU64,
    pending: Mutex<HashMap<String, (String, Instant)>>,
}

impl Default for RootGate {
    fn default() -> Self {
        Self::new(ROOT_CONFIRM_DELAY, ROOT_CONFIRM_MAX_AGE)
    }
}

impl RootGate {
    pub fn new(min_wait: Duration, max_age: Duration) -> Self {
        Self {
            min_wait,
            max_age,
            seq: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
        }
    }

    pub fn issue(&self, server_id: &str) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let token = format!("r{}-{nanos:x}", self.seq.fetch_add(1, Ordering::Relaxed));
        if let Ok(mut map) = self.pending.lock() {
            map.retain(|_, (_, at)| at.elapsed() <= self.max_age);
            map.insert(token.clone(), (server_id.to_string(), Instant::now()));
        }
        token
    }

    pub fn redeem(&self, token: &str, server_id: &str) -> Result<(), String> {
        let mut map = self
            .pending
            .lock()
            .map_err(|_| "root_confirm_lock".to_string())?;
        let (issued_for, at) = map
            .get(token)
            .cloned()
            .ok_or_else(|| "root_confirm_missing".to_string())?;
        if issued_for != server_id {
            return Err("root_confirm_other_server".into());
        }
        let age = at.elapsed();
        if age < self.min_wait {
            // Keep the token: the user may still confirm once the countdown ends.
            return Err("root_confirm_too_early".into());
        }
        map.remove(token);
        if age > self.max_age {
            return Err("root_confirm_expired".into());
        }
        Ok(())
    }
}

/// Appends one line to the local audit log: time, event, server and host.
/// Never commands, paths, contents or secrets.
pub fn append_audit(path: &Path, event: &str, server: &SshServerConfig) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > AUDIT_MAX_BYTES) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
    let ts = crate::now_unix();
    let clean = |s: &str| s.replace(['\n', '\r', ' '], "_");
    let line = format!(
        "ts={ts} event={} server={} user={} host={}:{}\n",
        clean(event),
        clean(&server.id),
        clean(&server.username),
        clean(&server.host),
        server.port
    );
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(line.as_bytes())
}

/// Audits root Docker access once per SSH connection. Containers are polled in
/// the background: one line per poll would push useful lines out of the log.
#[derive(Default)]
pub struct AuditOnce {
    seen: Mutex<HashMap<String, Weak<dyn RemoteExec>>>,
}

impl AuditOnce {
    /// Runs `write` on the first access through this connection. A failed write
    /// is returned and not remembered, so the next access must be audited too.
    pub fn check(
        &self,
        server_id: &str,
        exec: &Arc<dyn RemoteExec>,
        write: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let mut seen = self.seen.lock().unwrap_or_else(|p| p.into_inner());
        let connection = Arc::downgrade(exec);
        if seen
            .get(server_id)
            .is_some_and(|known| known.ptr_eq(&connection))
        {
            return Ok(());
        }
        write()?;
        seen.insert(server_id.to_string(), connection);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::docker_exec::ExecOutput;
    use super::*;
    use futures_util::future::BoxFuture;

    fn server(user: &str, allow: bool, method: SshAuthMethod, fp: Option<&str>) -> SshServerConfig {
        SshServerConfig {
            id: "zephyr".into(),
            label: "Zephyr".into(),
            host: "203.0.113.10".into(),
            prometheus_label: None,
            port: 22,
            username: user.into(),
            auth_method: method,
            key_path: Some("id_ed25519".into()),
            host_key_fingerprint: fp.map(str::to_string),
            last_known_port: None,
            last_known_fingerprint: None,
            has_secret: false,
            sftp_roots: vec![],
            keepalive_sec: 30,
            allow_root: allow,
            skip_root_confirm: false,
            allow_writes: false,
            jump_server_ids: Vec::new(),
        }
    }

    const FP: Option<&str> = Some("SHA256:225mcDXzhegSqot7gupjp+fl+lmSNyfCqp3GWq7vP1Q");

    #[test]
    fn root_policy() {
        assert!(check_root_policy(&server("alice", false, SshAuthMethod::Password, None)).is_ok());
        assert!(check_root_policy(&server("root", false, SshAuthMethod::Key, FP)).is_err());
        assert!(check_root_policy(&server("root", true, SshAuthMethod::Password, FP)).is_err());
        assert!(check_root_policy(&server("root", true, SshAuthMethod::Key, None)).is_err());
        assert!(check_root_policy(&server("root", true, SshAuthMethod::Key, FP)).is_ok());
    }

    #[test]
    fn root_connection_is_refused_without_switch_or_confirmation() {
        let gate = RootGate::new(Duration::from_millis(40), Duration::from_secs(5));
        let off = server("root", false, SshAuthMethod::Key, FP);
        let token = gate.issue("zephyr");
        std::thread::sleep(Duration::from_millis(60));
        assert!(authorize_connection(&off, Some(&token), &gate).is_err());

        let on = server("root", true, SshAuthMethod::Key, FP);
        assert!(authorize_connection(&on, None, &gate).is_err());
        let early = gate.issue("zephyr");
        assert!(authorize_connection(&on, Some(&early), &gate).is_err());
        std::thread::sleep(Duration::from_millis(60));
        authorize_connection(&on, Some(&early), &gate).unwrap();

        // Non-root accounts need no token.
        let user = server("alice", false, SshAuthMethod::Password, None);
        authorize_connection(&user, None, &gate).unwrap();
    }

    #[test]
    fn skip_confirm_drops_only_the_token() {
        let gate = RootGate::default();
        let mut skip = server("root", true, SshAuthMethod::Key, FP);
        skip.skip_root_confirm = true;
        authorize_connection(&skip, None, &gate).unwrap();
        // The rest of the root policy still applies.
        let mut off = server("root", false, SshAuthMethod::Key, FP);
        off.skip_root_confirm = true;
        assert!(authorize_connection(&off, None, &gate).is_err());
        let mut unpinned = server("root", true, SshAuthMethod::Key, None);
        unpinned.skip_root_confirm = true;
        assert!(authorize_connection(&unpinned, None, &gate).is_err());
        let mut password = server("root", true, SshAuthMethod::Password, FP);
        password.skip_root_confirm = true;
        assert!(authorize_connection(&password, None, &gate).is_err());
    }

    #[test]
    fn confirmation_needs_the_countdown_and_is_single_use() {
        let gate = RootGate::new(Duration::from_millis(80), Duration::from_secs(5));
        let token = gate.issue("zephyr");
        assert!(
            gate.redeem(&token, "zephyr")
                .unwrap_err()
                .contains("root_confirm_too_early")
        );
        assert!(
            gate.redeem(&token, "arcturus")
                .unwrap_err()
                .contains("root_confirm_other_server")
        );
        std::thread::sleep(Duration::from_millis(100));
        gate.redeem(&token, "zephyr").unwrap();
        assert!(gate.redeem(&token, "zephyr").is_err(), "token reused");
        assert!(gate.redeem("forged", "zephyr").is_err());
    }

    #[test]
    fn confirmation_expires() {
        let gate = RootGate::new(Duration::ZERO, Duration::from_millis(30));
        let token = gate.issue("zephyr");
        std::thread::sleep(Duration::from_millis(50));
        assert!(
            gate.redeem(&token, "zephyr")
                .unwrap_err()
                .contains("root_confirm_expired")
        );
    }

    #[test]
    fn default_delay_is_five_seconds() {
        assert_eq!(ROOT_CONFIRM_DELAY, Duration::from_secs(5));
        let gate = RootGate::default();
        let token = gate.issue("zephyr");
        assert!(gate.redeem(&token, "zephyr").is_err());
    }

    #[test]
    fn audit_lines_have_no_secret_or_injection() {
        let dir = std::env::temp_dir().join(format!("pharos-audit-{}", std::process::id()));
        let path = dir.join("audit.log");
        let mut s = server("root", true, SshAuthMethod::Key, FP);
        s.id = "zephyr\nevent=forged".into();
        append_audit(&path, "root_connect", &s).unwrap();
        append_audit(&path, "root_docker", &s).unwrap();
        append_audit(&path, "root_closed", &s).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains(
            "event=root_connect server=zephyr_event=forged user=root host=203.0.113.10:22"
        ));
        assert!(lines[1].starts_with("ts="));
        assert!(lines[1].contains(
            "event=root_docker server=zephyr_event=forged user=root host=203.0.113.10:22"
        ));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn docker_audit_is_written_once_per_connection() {
        struct Idle;
        impl RemoteExec for Idle {
            fn exec(
                &self,
                _: String,
                _: usize,
                _: bool,
            ) -> BoxFuture<'_, Result<ExecOutput, String>> {
                unreachable!("nothing is run")
            }
        }
        let once = AuditOnce::default();
        let first: Arc<dyn RemoteExec> = Arc::new(Idle);
        let mut lines = 0;

        // Log not writable: refused, and refused again on the next access.
        for _ in 0..2 {
            assert!(once.check("a", &first, || Err("full".into())).is_err());
        }
        for _ in 0..3 {
            let mut write = || {
                lines += 1;
                Ok(())
            };
            once.check("a", &first, &mut write).unwrap();
        }
        // A new connection, or another server, is written again.
        let second: Arc<dyn RemoteExec> = Arc::new(Idle);
        for (id, exec) in [("a", &second), ("b", &first), ("b", &first)] {
            once.check(id, exec, || {
                lines += 1;
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(lines, 3);
    }
}
