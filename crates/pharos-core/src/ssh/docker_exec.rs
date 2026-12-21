//! Docker over SSH: fixed commands (`docker ps`, `docker logs`, and
//! `docker start|stop|restart`), run on the connection the terminal already
//! opened. No sudo, no free shell: the only value put on a command line is a
//! container id checked against `^[0-9a-f]{12,64}$`, a clamped tail count, or
//! one of three action verbs. Actions are never run as root.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::SshServerConfig;
use super::root::{ROOT_USER, check_root_policy};
use super::session::BoxFuture;

pub const DOCKER_TIMEOUT: Duration = Duration::from_secs(15);
pub const LOGS_MAX_BYTES: usize = 1024 * 1024;
pub const TAIL_MAX: i64 = 1000;
/// `docker stop` waits 10 s for the container before killing it; restart adds a start.
pub const ACTION_TIMEOUT: Duration = Duration::from_secs(60);
const ACTION_MAX_BYTES: usize = 8 * 1024;
const PS_MAX_BYTES: usize = 4 * 1024 * 1024;
const PS_COMMAND: &str = "docker ps -a --format '{{json .}}'";

/// Stable error codes, returned as-is to the frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockerSshError {
    RootRefused,
    DockerUnavailable,
    SshUnavailable,
    InvalidArgument,
    Timeout,
}

impl DockerSshError {
    pub fn code(self) -> &'static str {
        match self {
            Self::RootRefused => "root_refused",
            Self::DockerUnavailable => "docker_unavailable",
            Self::SshUnavailable => "ssh_unavailable",
            Self::InvalidArgument => "invalid_argument",
            Self::Timeout => "timeout",
        }
    }
}

impl fmt::Display for DockerSshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutput {
    /// stdout and stderr, merged in arrival order.
    pub output: Vec<u8>,
    pub exit_status: Option<u32>,
    pub truncated: bool,
}

pub trait RemoteExec: Send + Sync {
    /// Runs `command` on a new channel of the session. Keeps at most
    /// `max_bytes`: the first ones (and stops reading), or the last ones with `keep_tail`.
    fn exec(
        &self,
        command: String,
        max_bytes: usize,
        keep_tail: bool,
    ) -> BoxFuture<'_, Result<ExecOutput, String>>;

    /// Same as [`exec`](Self::exec), then writes `input` to the command's
    /// stdin and closes it. Used only to hand a sudo password to `sudo -S`:
    /// implementations must not keep or log `input`.
    fn exec_with_input<'a>(
        &'a self,
        command: String,
        input: &'a [u8],
        max_bytes: usize,
        keep_tail: bool,
    ) -> BoxFuture<'a, Result<ExecOutput, String>> {
        let _ = (command, input, max_bytes, keep_tail);
        Box::pin(async { Err("stdin not supported".to_string()) })
    }
}

/// Bounded output buffer shared by the real and the fake runner.
pub struct OutputBuffer {
    buf: Vec<u8>,
    max: usize,
    keep_tail: bool,
    truncated: bool,
}

impl OutputBuffer {
    pub fn new(max: usize, keep_tail: bool) -> Self {
        Self {
            buf: Vec::new(),
            max,
            keep_tail,
            truncated: false,
        }
    }

    /// Returns true when reading should stop (head mode, buffer full).
    pub fn push(&mut self, data: &[u8]) -> bool {
        if self.keep_tail {
            self.buf.extend_from_slice(data);
            if self.buf.len() > self.max {
                let excess = self.buf.len() - self.max;
                self.buf.drain(..excess);
                self.truncated = true;
            }
            return false;
        }
        let room = self.max - self.buf.len();
        if data.len() > room {
            self.buf.extend_from_slice(&data[..room]);
            self.truncated = true;
            return true;
        }
        self.buf.extend_from_slice(data);
        false
    }

    pub fn finish(self, exit_status: Option<u32>) -> ExecOutput {
        ExecOutput {
            output: self.buf,
            exit_status,
            truncated: self.truncated,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ContainerState {
    Running,
    Exited,
    Paused,
    Restarting,
    Created,
    Dead,
    Removing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ContainerHealth {
    Healthy,
    Unhealthy,
    Starting,
    #[serde(rename = "none")]
    NoHealthcheck,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: ContainerState,
    /// Raw docker status text, for display.
    pub status: String,
    pub health: ContainerHealth,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerLogs {
    pub text: String,
    pub truncated: bool,
}

/// Refuses root unconditionally (shared by `sudo` and `multi_exec`).
pub fn check_user(username: &str) -> Result<(), DockerSshError> {
    if username == ROOT_USER {
        Err(DockerSshError::RootRefused)
    } else {
        Ok(())
    }
}

/// Checks whether Docker over SSH may run on `server`.
/// Root is refused unless `allow_root_setting` is enabled AND the server
/// satisfies the full root policy (`allowRoot`, key-only auth, pinned host key).
pub fn check_server(
    server: &SshServerConfig,
    allow_root_setting: bool,
) -> Result<(), DockerSshError> {
    if server.username != ROOT_USER {
        return Ok(());
    }
    if !allow_root_setting {
        return Err(DockerSshError::RootRefused);
    }
    check_root_policy(server).map_err(|_| DockerSshError::RootRefused)
}

pub fn is_container_id(id: &str) -> bool {
    (12..=64).contains(&id.len()) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn logs_command(container_id: &str, tail: i64) -> Result<String, DockerSshError> {
    if !is_container_id(container_id) {
        return Err(DockerSshError::InvalidArgument);
    }
    let tail = tail.clamp(1, TAIL_MAX);
    Ok(format!(
        "docker logs --tail {tail} --timestamps {container_id}"
    ))
}

/// The only state changes Pharos can make on a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ContainerAction {
    Start,
    Stop,
    Restart,
}

impl ContainerAction {
    pub fn verb(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }
}

pub fn action_command(
    container_id: &str,
    action: ContainerAction,
) -> Result<String, DockerSshError> {
    if !is_container_id(container_id) {
        return Err(DockerSshError::InvalidArgument);
    }
    Ok(format!("docker {} {container_id}", action.verb()))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PsLine {
    #[serde(rename = "ID")]
    id: String,
    names: String,
    image: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    status: String,
}

fn parse_state(state: &str, status: &str) -> Option<ContainerState> {
    let from_state = match state.to_ascii_lowercase().as_str() {
        "running" => Some(ContainerState::Running),
        "exited" => Some(ContainerState::Exited),
        "paused" => Some(ContainerState::Paused),
        "restarting" => Some(ContainerState::Restarting),
        "created" => Some(ContainerState::Created),
        "dead" => Some(ContainerState::Dead),
        "removing" => Some(ContainerState::Removing),
        _ => None,
    };
    // Older docker versions have no State field: fall back on the status text.
    from_state.or_else(|| {
        if status.starts_with("Up") {
            Some(if status.contains("(Paused)") {
                ContainerState::Paused
            } else {
                ContainerState::Running
            })
        } else if status.starts_with("Exited") {
            Some(ContainerState::Exited)
        } else if status.starts_with("Created") {
            Some(ContainerState::Created)
        } else if status.starts_with("Restarting") {
            Some(ContainerState::Restarting)
        } else if status.starts_with("Dead") {
            Some(ContainerState::Dead)
        } else if status.starts_with("Removal") {
            Some(ContainerState::Removing)
        } else {
            None
        }
    })
}

fn parse_health(status: &str) -> ContainerHealth {
    if status.contains("(unhealthy)") {
        ContainerHealth::Unhealthy
    } else if status.contains("(healthy)") {
        ContainerHealth::Healthy
    } else if status.contains("(health: starting)") {
        ContainerHealth::Starting
    } else {
        ContainerHealth::NoHealthcheck
    }
}

/// One JSON object per line; anything else (warnings, a cut last line) is skipped.
pub fn parse_ps(output: &str) -> Vec<SshContainer> {
    let mut rows: Vec<SshContainer> = output
        .lines()
        .filter_map(|line| serde_json::from_str::<PsLine>(line.trim()).ok())
        .filter_map(|line| {
            let id = line.id.get(..12)?.to_string();
            if !is_container_id(&id) {
                return None;
            }
            let name = line.names.split(',').next()?.trim().trim_start_matches('/');
            Some(SshContainer {
                id,
                name: name.to_string(),
                image: line.image,
                state: parse_state(&line.state, &line.status)?,
                health: parse_health(&line.status),
                status: line.status,
            })
        })
        .collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

async fn run(
    exec: &dyn RemoteExec,
    command: String,
    max_bytes: usize,
    keep_tail: bool,
    limit: Duration,
) -> Result<ExecOutput, DockerSshError> {
    tokio::time::timeout(limit, exec.exec(command, max_bytes, keep_tail))
        .await
        .map_err(|_| DockerSshError::Timeout)?
        .map_err(|_| DockerSshError::SshUnavailable)
}

async fn list_with(
    exec: &dyn RemoteExec,
    limit: Duration,
) -> Result<Vec<SshContainer>, DockerSshError> {
    let out = run(exec, PS_COMMAND.to_string(), PS_MAX_BYTES, false, limit).await?;
    // A full buffer stops the read early, so no exit status is expected then.
    if !out.truncated && out.exit_status != Some(0) {
        return Err(DockerSshError::DockerUnavailable);
    }
    Ok(parse_ps(&String::from_utf8_lossy(&out.output)))
}

pub async fn list_containers(exec: &dyn RemoteExec) -> Result<Vec<SshContainer>, DockerSshError> {
    list_with(exec, DOCKER_TIMEOUT).await
}

async fn logs_with(
    exec: &dyn RemoteExec,
    container_id: &str,
    tail: i64,
    limit: Duration,
) -> Result<DockerLogs, DockerSshError> {
    let command = logs_command(container_id, tail)?;
    let out = run(exec, command, LOGS_MAX_BYTES, true, limit).await?;
    let text = String::from_utf8_lossy(&out.output);
    if out.exit_status != Some(0) {
        return Err(if text.contains("No such container") {
            DockerSshError::InvalidArgument
        } else {
            DockerSshError::DockerUnavailable
        });
    }
    // Only the newest bytes are kept: drop the cut first line.
    let text = match (out.truncated, text.find('\n')) {
        (true, Some(pos)) => text[pos + 1..].to_string(),
        _ => text.into_owned(),
    };
    Ok(DockerLogs {
        text,
        truncated: out.truncated,
    })
}

pub async fn container_logs(
    exec: &dyn RemoteExec,
    container_id: &str,
    tail: i64,
) -> Result<DockerLogs, DockerSshError> {
    logs_with(exec, container_id, tail, DOCKER_TIMEOUT).await
}

async fn action_with(
    exec: &dyn RemoteExec,
    container_id: &str,
    action: ContainerAction,
    limit: Duration,
) -> Result<(), DockerSshError> {
    let command = action_command(container_id, action)?;
    let out = run(exec, command, ACTION_MAX_BYTES, false, limit).await?;
    if out.exit_status == Some(0) {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.output);
    Err(if text.contains("No such container") {
        DockerSshError::InvalidArgument
    } else {
        DockerSshError::DockerUnavailable
    })
}

/// Starts, stops or restarts one container. The caller refuses root first.
pub async fn container_action(
    exec: &dyn RemoteExec,
    container_id: &str,
    action: ContainerAction,
) -> Result<(), DockerSshError> {
    action_with(exec, container_id, action, ACTION_TIMEOUT).await
}

#[cfg(test)]
pub(crate) mod fake {
    use std::sync::Mutex;
    use std::time::Duration;

    use super::{BoxFuture, ExecOutput, OutputBuffer, RemoteExec};

    pub struct FakeExec {
        output: Vec<u8>,
        exit_status: Option<u32>,
        hang: bool,
        pub seen: Mutex<Vec<String>>,
        pub inputs: Mutex<Vec<Vec<u8>>>,
    }

    impl FakeExec {
        pub fn ok(output: &[u8], exit_status: u32) -> Self {
            Self {
                output: output.to_vec(),
                exit_status: Some(exit_status),
                hang: false,
                seen: Mutex::new(Vec::new()),
                inputs: Mutex::new(Vec::new()),
            }
        }

        pub fn hanging() -> Self {
            Self {
                hang: true,
                ..Self::ok(b"", 0)
            }
        }
    }

    impl RemoteExec for FakeExec {
        fn exec(
            &self,
            command: String,
            max_bytes: usize,
            keep_tail: bool,
        ) -> BoxFuture<'_, Result<ExecOutput, String>> {
            self.seen.lock().unwrap().push(command);
            Box::pin(async move {
                if self.hang {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
                let mut buf = OutputBuffer::new(max_bytes, keep_tail);
                let mut stopped = false;
                for chunk in self.output.chunks(1000) {
                    if buf.push(chunk) {
                        stopped = true;
                        break;
                    }
                }
                Ok(buf.finish(if stopped { None } else { self.exit_status }))
            })
        }

        fn exec_with_input<'a>(
            &'a self,
            command: String,
            input: &'a [u8],
            max_bytes: usize,
            keep_tail: bool,
        ) -> BoxFuture<'a, Result<ExecOutput, String>> {
            self.inputs.lock().unwrap().push(input.to_vec());
            self.exec(command, max_bytes, keep_tail)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeExec;
    use super::*;

    const ID: &str = "a1b2c3d4e5f6";

    fn ps_line(id: &str, names: &str, state: &str, status: &str) -> String {
        format!(
            r#"{{"ID":"{id}","Names":"{names}","Image":"img:1","State":"{state}","Status":"{status}"}}"#
        )
    }

    #[test]
    fn container_id_must_be_lowercase_hex_12_to_64() {
        assert!(is_container_id(ID));
        assert!(is_container_id(&"f".repeat(64)));
        assert!(!is_container_id("a1b2c3d4e5f"));
        assert!(!is_container_id(&"f".repeat(65)));
        assert!(!is_container_id("A1B2C3D4E5F6"));
        assert!(!is_container_id("a1b2c3d4e5f6; rm -rf /"));
        assert!(!is_container_id("$(reboot)abcd"));
    }

    #[test]
    fn logs_command_is_fixed_and_clamped() {
        assert_eq!(
            logs_command(ID, 5000).unwrap(),
            "docker logs --tail 1000 --timestamps a1b2c3d4e5f6"
        );
        assert_eq!(
            logs_command(ID, 0).unwrap(),
            "docker logs --tail 1 --timestamps a1b2c3d4e5f6"
        );
        assert_eq!(
            logs_command("nginx", 100),
            Err(DockerSshError::InvalidArgument)
        );
    }

    #[test]
    fn root_is_refused() {
        assert_eq!(check_user("root"), Err(DockerSshError::RootRefused));
        assert_eq!(check_user("deploy"), Ok(()));
    }

    #[test]
    fn check_server_requires_opt_in_and_full_root_policy() {
        use super::super::SshAuthMethod;
        let mk =
            |user: &str, allow_root: bool, auth: SshAuthMethod, fp: Option<&str>| SshServerConfig {
                id: "srv".into(),
                label: "Srv".into(),
                host: "10.0.0.2".into(),
                prometheus_label: None,
                port: 22,
                username: user.into(),
                auth_method: auth,
                key_path: Some("/tmp/k".into()),
                host_key_fingerprint: fp.map(str::to_string),
                last_known_port: None,
                last_known_fingerprint: None,
                has_secret: false,
                sftp_roots: vec!["/".into()],
                keepalive_sec: 30,
                allow_root,
                skip_root_confirm: false,
                allow_writes: false,
                jump_server_ids: Vec::new(),
            };
        let valid_root = mk("root", true, SshAuthMethod::Key, Some("SHA256:abc"));
        let non_root = mk("deploy", false, SshAuthMethod::Password, None);

        // Non-root always allowed regardless of the global switch.
        assert_eq!(check_server(&non_root, false), Ok(()));
        assert_eq!(check_server(&non_root, true), Ok(()));

        // Setting off: root is always refused, even when the server allows root.
        assert_eq!(
            check_server(&valid_root, false),
            Err(DockerSshError::RootRefused)
        );

        // Setting on: root is allowed only when the full root policy holds.
        assert_eq!(check_server(&valid_root, true), Ok(()));
        assert_eq!(
            check_server(
                &mk("root", false, SshAuthMethod::Key, Some("SHA256:abc")),
                true
            ),
            Err(DockerSshError::RootRefused)
        );
        assert_eq!(
            check_server(
                &mk("root", true, SshAuthMethod::Password, Some("SHA256:abc")),
                true
            ),
            Err(DockerSshError::RootRefused)
        );
        assert_eq!(
            check_server(&mk("root", true, SshAuthMethod::Key, None), true),
            Err(DockerSshError::RootRefused)
        );
    }

    #[test]
    fn ps_parses_state_health_and_names() {
        let out = [
            ps_line(
                "b2c3d4e5f6a1b2c3",
                "nextcloud",
                "running",
                "Up 5 hours (unhealthy)",
            ),
            "WARNING: some docker notice".to_string(),
            ps_line(ID, "/traefik", "running", "Up 3 days (healthy)"),
            ps_line(
                "c3d4e5f6a1b2",
                "web,old-link",
                "running",
                "Up 1 minute (health: starting)",
            ),
            ps_line("d4e5f6a1b2c3", "job", "", "Exited (0) 6 hours ago"),
            ps_line("e5f6a1b2c3d4", "paused", "", "Up 2 hours (Paused)"),
            ps_line("NOTHEXNOTHEX", "bad", "running", "Up"),
            ps_line("f6a1b2c3d4e5", "weird", "unknown", "Something"),
        ]
        .join("\n");
        let rows = parse_ps(&out);
        let view: Vec<_> = rows
            .iter()
            .map(|r| (r.name.as_str(), r.id.as_str(), r.state, r.health))
            .collect();
        assert_eq!(
            view,
            vec![
                (
                    "job",
                    "d4e5f6a1b2c3",
                    ContainerState::Exited,
                    ContainerHealth::NoHealthcheck
                ),
                (
                    "nextcloud",
                    "b2c3d4e5f6a1",
                    ContainerState::Running,
                    ContainerHealth::Unhealthy
                ),
                (
                    "paused",
                    "e5f6a1b2c3d4",
                    ContainerState::Paused,
                    ContainerHealth::NoHealthcheck
                ),
                (
                    "traefik",
                    ID,
                    ContainerState::Running,
                    ContainerHealth::Healthy
                ),
                (
                    "web",
                    "c3d4e5f6a1b2",
                    ContainerState::Running,
                    ContainerHealth::Starting
                ),
            ]
        );
    }

    #[test]
    fn container_serializes_to_the_frontend_contract() {
        let row = &parse_ps(&ps_line(ID, "traefik", "running", "Up 3 days"))[0];
        let json = serde_json::to_value(row).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "id": ID, "name": "traefik", "image": "img:1",
                "state": "running", "status": "Up 3 days", "health": "none"
            })
        );
    }

    #[tokio::test]
    async fn ps_runs_the_fixed_command() {
        let exec = FakeExec::ok(ps_line(ID, "traefik", "running", "Up").as_bytes(), 0);
        let rows = list_containers(&exec).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            exec.seen.lock().unwrap().as_slice(),
            ["docker ps -a --format '{{json .}}'"]
        );
    }

    #[tokio::test]
    async fn ps_failure_means_docker_unavailable() {
        let denied = FakeExec::ok(b"permission denied while trying to connect", 1);
        assert_eq!(
            list_containers(&denied).await,
            Err(DockerSshError::DockerUnavailable)
        );
        let missing = FakeExec::ok(b"sh: docker: not found", 127);
        assert_eq!(
            list_containers(&missing).await,
            Err(DockerSshError::DockerUnavailable)
        );
    }

    #[tokio::test]
    async fn slow_docker_times_out() {
        let exec = FakeExec::hanging();
        assert_eq!(
            list_with(&exec, Duration::from_millis(10)).await,
            Err(DockerSshError::Timeout)
        );
        assert_eq!(
            logs_with(&exec, ID, 100, Duration::from_millis(10)).await,
            Err(DockerSshError::Timeout)
        );
    }

    #[tokio::test]
    async fn logs_reject_a_bad_id_without_running_anything() {
        let exec = FakeExec::ok(b"", 0);
        assert_eq!(
            container_logs(&exec, "../../etc", 100).await,
            Err(DockerSshError::InvalidArgument)
        );
        assert!(exec.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn logs_keep_the_newest_mebibyte_on_whole_lines() {
        let line = format!("2026-11-29T20:00:00Z {}\n", "x".repeat(99));
        let big = line.repeat(LOGS_MAX_BYTES / line.len() + 50);
        let exec = FakeExec::ok(format!("{big}LAST\n").as_bytes(), 0);
        let logs = container_logs(&exec, ID, 1000).await.unwrap();
        assert!(logs.truncated);
        assert!(logs.text.len() <= LOGS_MAX_BYTES);
        assert!(logs.text.starts_with("2026-11-29T20:00:00Z "));
        assert!(logs.text.ends_with("LAST\n"));

        let small = FakeExec::ok(b"one\ntwo\n", 0);
        let logs = container_logs(&small, ID, 2).await.unwrap();
        assert_eq!(
            logs,
            DockerLogs {
                text: "one\ntwo\n".into(),
                truncated: false
            }
        );
    }

    #[tokio::test]
    async fn logs_of_a_gone_container_are_an_invalid_argument() {
        let gone = FakeExec::ok(b"Error response from daemon: No such container: a1b2", 1);
        assert_eq!(
            container_logs(&gone, ID, 100).await,
            Err(DockerSshError::InvalidArgument)
        );
        let denied = FakeExec::ok(b"permission denied", 1);
        assert_eq!(
            container_logs(&denied, ID, 100).await,
            Err(DockerSshError::DockerUnavailable)
        );
    }

    #[test]
    fn action_command_is_fixed() {
        assert_eq!(
            action_command(ID, ContainerAction::Stop).unwrap(),
            "docker stop a1b2c3d4e5f6"
        );
        assert_eq!(
            action_command(ID, ContainerAction::Restart).unwrap(),
            "docker restart a1b2c3d4e5f6"
        );
        assert_eq!(
            action_command("nginx; reboot", ContainerAction::Start),
            Err(DockerSshError::InvalidArgument)
        );
    }

    #[test]
    fn action_parses_only_the_three_verbs() {
        let ok: ContainerAction = serde_json::from_str("\"restart\"").unwrap();
        assert_eq!(ok, ContainerAction::Restart);
        assert!(serde_json::from_str::<ContainerAction>("\"rm\"").is_err());
        assert!(serde_json::from_str::<ContainerAction>("\"kill\"").is_err());
    }

    #[tokio::test]
    async fn action_runs_once_and_maps_errors() {
        let exec = FakeExec::ok(b"a1b2c3d4e5f6\n", 0);
        assert_eq!(
            container_action(&exec, ID, ContainerAction::Start).await,
            Ok(())
        );
        assert_eq!(
            exec.seen.lock().unwrap().as_slice(),
            ["docker start a1b2c3d4e5f6"]
        );

        let gone = FakeExec::ok(b"Error response from daemon: No such container: a1b2", 1);
        assert_eq!(
            container_action(&gone, ID, ContainerAction::Stop).await,
            Err(DockerSshError::InvalidArgument)
        );
        let denied = FakeExec::ok(b"permission denied", 1);
        assert_eq!(
            container_action(&denied, ID, ContainerAction::Stop).await,
            Err(DockerSshError::DockerUnavailable)
        );
        let bad = FakeExec::ok(b"", 0);
        assert_eq!(
            container_action(&bad, "$(reboot)abcdef", ContainerAction::Stop).await,
            Err(DockerSshError::InvalidArgument)
        );
        assert!(bad.seen.lock().unwrap().is_empty());
        assert_eq!(
            action_with(
                &FakeExec::hanging(),
                ID,
                ContainerAction::Restart,
                Duration::from_millis(10)
            )
            .await,
            Err(DockerSshError::Timeout)
        );
    }

    #[test]
    fn head_buffer_stops_when_full() {
        let mut buf = OutputBuffer::new(4, false);
        assert!(!buf.push(b"ab"));
        assert!(buf.push(b"cdef"));
        let out = buf.finish(None);
        assert_eq!(out.output, b"abcd");
        assert!(out.truncated);
    }
}
