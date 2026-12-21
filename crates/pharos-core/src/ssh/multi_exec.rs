//! One command sent to several servers: on the terminal's connection when one
//! is open, otherwise on a dedicated connection opened for the run (same host
//! key and secret checks) and closed right after. Bounded on every axis: a few
//! servers at a time, a timeout per server, a capped output, a single-line
//! command. Root accounts are refused unless the user opted in (setting) and
//! the server satisfies the root policy; a failing server never blocks the others.
//!
//! The command runs under the remote account's shell with that account's
//! rights. Refusing a typed `sudo` is a guard against mistakes, not a security
//! boundary: what the account may do is decided on the server.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::SshServerConfig;
use super::docker_exec::RemoteExec;
use super::root::{check_root_policy, is_root};
use super::session::{BoxFuture, SshError};

/// Servers running the command at the same time.
pub const MULTI_EXEC_CONCURRENCY: usize = 3;
pub const MAX_TARGETS: usize = 50;
pub const MAX_COMMAND_LEN: usize = 4096;
pub const OUTPUT_MAX_BYTES: usize = 256 * 1024;
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;
pub const MIN_TIMEOUT_SECS: u64 = 1;
pub const MAX_TIMEOUT_SECS: u64 = 600;

/// Refusals of the whole request, before anything is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiExecError {
    EmptyCommand,
    CommandTooLong,
    MultiLine,
    SudoRefused,
    NoTarget,
    TooManyTargets,
}

impl MultiExecError {
    pub fn code(self) -> &'static str {
        match self {
            Self::EmptyCommand => "empty_command",
            Self::CommandTooLong => "command_too_long",
            Self::MultiLine => "multi_line",
            Self::SudoRefused => "sudo_refused",
            Self::NoTarget => "no_target",
            Self::TooManyTargets => "too_many_targets",
        }
    }
}

/// Trims the command and checks it is a single, non-sudo line.
pub fn validate_command(command: &str) -> Result<String, MultiExecError> {
    let command = command.trim();
    if command.is_empty() {
        return Err(MultiExecError::EmptyCommand);
    }
    if command.len() > MAX_COMMAND_LEN {
        return Err(MultiExecError::CommandTooLong);
    }
    if command.chars().any(|c| c == '\n' || c == '\r' || c == '\0') {
        return Err(MultiExecError::MultiLine);
    }
    // sudo has its own task (password asked each time): never here, even inside a pipe.
    let uses_sudo = command
        .split(|c: char| c.is_whitespace() || ";|&()`$".contains(c))
        .any(|word| word == "sudo" || word.ends_with("/sudo"));
    if uses_sudo {
        return Err(MultiExecError::SudoRefused);
    }
    Ok(command.to_string())
}

/// Printed right before the command when the shell's startup files are loaded:
/// whatever they print first (banners, job-control warnings) is dropped.
pub const SHELL_CONFIG_MARKER: &str = "__PHAROS_COMMAND_START__";

/// Runs a validated command in an interactive shell of the account, so the
/// aliases and functions of `~/.zshrc` or `~/.bashrc` exist, like in the
/// terminal. A plain SSH exec only gets a non-interactive shell. stdin is
/// closed so a startup file waiting for input cannot hang the run.
pub fn with_shell_config(command: &str) -> String {
    let inner = format!("printf '%s\\n' {SHELL_CONFIG_MARKER}; {command}");
    let quoted = inner.replace('\'', r"'\''");
    format!("exec \"${{SHELL:-/bin/sh}}\" -i -c '{quoted}' </dev/null")
}

/// Drops what the startup files printed before the marker, marker included.
fn after_marker(text: &str) -> Option<&str> {
    let line = format!("{SHELL_CONFIG_MARKER}\n");
    text.find(&line).map(|pos| &text[pos + line.len()..])
}

pub fn clamp_timeout(secs: Option<u64>) -> Duration {
    Duration::from_secs(
        secs.unwrap_or(DEFAULT_TIMEOUT_SECS)
            .clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeStatus {
    /// Exit status 0.
    Ok,
    /// Non-zero exit status, or the connection dropped mid-command.
    Error,
    Timeout,
    /// No open SSH connection for this server.
    Unavailable,
    RootRefused,
    /// sudo refused the password (sudo runs only).
    AuthFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerOutcome {
    pub server_id: String,
    pub status: OutcomeStatus,
    pub exit_status: Option<u32>,
    /// stdout and stderr merged, last bytes kept.
    pub output: String,
    pub truncated: bool,
    pub duration_ms: u64,
}

pub enum ExecSource {
    /// The connection of the server's open terminal.
    Session(Arc<dyn RemoteExec>),
    /// A dedicated connection, opened only when the server's turn comes.
    Connect(BoxFuture<'static, Result<Arc<dyn RemoteExec>, SshError>>),
    /// Unknown server or incomplete configuration: nothing is sent.
    Unavailable(String),
}

pub struct Target {
    pub server_id: String,
    pub username: String,
    /// Set by the caller from `root_allowed`; ignored for non-root accounts.
    pub allow_root: bool,
    pub source: ExecSource,
}

/// A root server may receive group commands only when the user enabled the
/// setting AND the server satisfies the full root policy (`allowRoot`,
/// key-only auth, pinned host key).
pub fn root_allowed(server: &SshServerConfig, allow_setting: bool) -> bool {
    !is_root(server) || (allow_setting && check_root_policy(server).is_ok())
}

impl ServerOutcome {
    pub(crate) fn without_run(server_id: String, status: OutcomeStatus) -> Self {
        Self {
            server_id,
            status,
            exit_status: None,
            output: String::new(),
            truncated: false,
            duration_ms: 0,
        }
    }
}

async fn run_one(
    target: Target,
    command: String,
    limit: Duration,
    gate: Arc<Semaphore>,
) -> ServerOutcome {
    if target.username == "root" && !target.allow_root {
        return ServerOutcome::without_run(target.server_id, OutcomeStatus::RootRefused);
    }
    let unavailable = |server_id: String, reason: String, duration_ms: u64| ServerOutcome {
        output: reason,
        duration_ms,
        ..ServerOutcome::without_run(server_id, OutcomeStatus::Unavailable)
    };
    let source = match target.source {
        ExecSource::Unavailable(reason) => return unavailable(target.server_id, reason, 0),
        other => other,
    };
    let Ok(_permit) = gate.acquire_owned().await else {
        return ServerOutcome::without_run(target.server_id, OutcomeStatus::Unavailable);
    };
    let started = Instant::now();
    // The timeout covers the connection too: one limit per server.
    let result = tokio::time::timeout(limit, async {
        let exec = match source {
            ExecSource::Session(exec) => exec,
            ExecSource::Connect(connect) => connect.await.map_err(|e| e.to_string())?,
            ExecSource::Unavailable(reason) => return Err(reason),
        };
        exec.exec(command, OUTPUT_MAX_BYTES, true)
            .await
            .map_err(|_| "connection_lost".to_string())
    })
    .await;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match result {
        Err(_) => ServerOutcome {
            duration_ms,
            ..ServerOutcome::without_run(target.server_id, OutcomeStatus::Timeout)
        },
        Ok(Err(reason)) => unavailable(target.server_id, reason, duration_ms),
        Ok(Ok(out)) => {
            let text = String::from_utf8_lossy(&out.output);
            // Only the newest bytes are kept: drop the cut first line.
            let output = match (after_marker(&text), out.truncated, text.find('\n')) {
                (Some(rest), _, _) => rest.to_string(),
                (None, true, Some(pos)) => text[pos + 1..].to_string(),
                _ => text.into_owned(),
            };
            ServerOutcome {
                server_id: target.server_id,
                status: if out.exit_status == Some(0) {
                    OutcomeStatus::Ok
                } else {
                    OutcomeStatus::Error
                },
                exit_status: out.exit_status,
                output,
                truncated: out.truncated,
                duration_ms,
            }
        }
    }
}

/// Runs `command` (already validated) on every target, `concurrency` at a
/// time. Results come back in the order of `targets`.
pub async fn run_on_servers(
    targets: Vec<Target>,
    command: &str,
    limit: Duration,
    concurrency: usize,
) -> Vec<ServerOutcome> {
    let gate = Arc::new(Semaphore::new(concurrency.max(1)));
    let ids: Vec<String> = targets.iter().map(|t| t.server_id.clone()).collect();
    let mut tasks = JoinSet::new();
    for (index, target) in targets.into_iter().enumerate() {
        let run = run_one(target, command.to_string(), limit, gate.clone());
        tasks.spawn(async move { (index, run.await) });
    }
    let mut slots: Vec<Option<ServerOutcome>> = vec![None; ids.len()];
    while let Some(joined) = tasks.join_next().await {
        if let Ok((index, outcome)) = joined {
            slots[index] = Some(outcome);
        }
    }
    // A panicked task still gets a row, so no server silently disappears.
    slots
        .into_iter()
        .zip(ids)
        .map(|(slot, id)| {
            slot.unwrap_or_else(|| ServerOutcome::without_run(id, OutcomeStatus::Error))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::docker_exec::fake::FakeExec;
    use super::super::docker_exec::{ExecOutput, OutputBuffer};
    use super::super::session::BoxFuture;
    use super::*;

    fn target(id: &str, exec: Option<Arc<dyn RemoteExec>>) -> Target {
        Target {
            server_id: id.to_string(),
            username: "deploy".to_string(),
            allow_root: false,
            source: match exec {
                Some(exec) => ExecSource::Session(exec),
                None => ExecSource::Unavailable("server_not_found".to_string()),
            },
        }
    }

    #[test]
    fn validates_commands() {
        assert_eq!(validate_command("  uptime  "), Ok("uptime".to_string()));
        assert_eq!(
            validate_command("df -h | tail -n 3"),
            Ok("df -h | tail -n 3".to_string())
        );
        assert_eq!(validate_command("   "), Err(MultiExecError::EmptyCommand));
        assert_eq!(
            validate_command("ls\nrm -rf x"),
            Err(MultiExecError::MultiLine)
        );
        assert_eq!(validate_command("ls\r"), Ok("ls".to_string()));
        assert_eq!(validate_command("ls\rpwd"), Err(MultiExecError::MultiLine));
        assert_eq!(
            validate_command(&"a".repeat(MAX_COMMAND_LEN + 1)),
            Err(MultiExecError::CommandTooLong)
        );
        for cmd in [
            "sudo ls",
            "ls; sudo reboot",
            "echo x|sudo tee y",
            "/usr/bin/sudo id",
            "(sudo id)",
        ] {
            assert_eq!(
                validate_command(cmd),
                Err(MultiExecError::SudoRefused),
                "{cmd}"
            );
        }
        // Words that merely contain "sudo" are fine.
        assert!(validate_command("grep sudoers /etc/group").is_ok());
    }

    #[test]
    fn clamps_timeout() {
        assert_eq!(
            clamp_timeout(None),
            Duration::from_secs(DEFAULT_TIMEOUT_SECS)
        );
        assert_eq!(
            clamp_timeout(Some(0)),
            Duration::from_secs(MIN_TIMEOUT_SECS)
        );
        assert_eq!(
            clamp_timeout(Some(99_999)),
            Duration::from_secs(MAX_TIMEOUT_SECS)
        );
    }

    #[tokio::test]
    async fn reports_each_server_in_order() {
        let ok = Arc::new(FakeExec::ok(b"up 3 days\n", 0));
        let failing = Arc::new(FakeExec::ok(b"boom\n", 2));
        let hanging = Arc::new(FakeExec::hanging());
        let mut root = target("root-box", Some(ok.clone()));
        root.username = "root".to_string();
        let outcomes = run_on_servers(
            vec![
                target("arcturus", Some(ok.clone())),
                target("zephyr", Some(failing)),
                target("helios", Some(hanging)),
                target("offline", None),
                root,
            ],
            "uptime",
            Duration::from_millis(200),
            MULTI_EXEC_CONCURRENCY,
        )
        .await;

        let summary: Vec<_> = outcomes
            .iter()
            .map(|o| (o.server_id.as_str(), o.status, o.exit_status))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("arcturus", OutcomeStatus::Ok, Some(0)),
                ("zephyr", OutcomeStatus::Error, Some(2)),
                ("helios", OutcomeStatus::Timeout, None),
                ("offline", OutcomeStatus::Unavailable, None),
                ("root-box", OutcomeStatus::RootRefused, None),
            ]
        );
        assert_eq!(outcomes[0].output, "up 3 days\n");
        assert_eq!(outcomes[1].output, "boom\n");
        assert!(outcomes[2].duration_ms >= 200);
        // The root server never received the command.
        assert_eq!(ok.seen.lock().unwrap().as_slice(), ["uptime"]);
    }

    #[tokio::test]
    async fn drops_what_startup_files_print_before_the_marker() {
        let text = format!("Welcome to box\nuptime: 4 days\n{SHELL_CONFIG_MARKER}\nACTIVE\n");
        let exec = Arc::new(FakeExec::ok(text.as_bytes(), 0));
        let outcomes = run_on_servers(
            vec![target("arcturus", Some(exec.clone()))],
            &with_shell_config("helper status"),
            Duration::from_secs(5),
            3,
        )
        .await;
        assert_eq!(outcomes[0].output, "ACTIVE\n");
        assert!(exec.seen.lock().unwrap()[0].starts_with("exec \"${SHELL:-/bin/sh}\" -i -c "));
    }

    /// Runs the wrapped command through a real sh, with an interactive bash
    /// whose startup file prints a banner and defines a function.
    #[cfg(unix)]
    #[test]
    fn startup_file_functions_exist_and_quotes_survive() {
        let Ok(bash) = which_bash() else { return };
        let home = std::env::temp_dir().join(format!("pharos-rc-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join(".bashrc"),
            "echo 'Welcome banner'\nhelper() { echo \"helper:$1:$2\"; }\n",
        )
        .unwrap();
        let wrapped = with_shell_config("helper on 'a b' && echo \"it's $((1 + 1))\"");
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&wrapped)
            .env_clear()
            .env("HOME", &home)
            .env("SHELL", &bash)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&home);
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{text}");
        assert_eq!(after_marker(&text), Some("helper:on:a b\nit's 2\n"));
    }

    #[cfg(unix)]
    fn which_bash() -> Result<String, ()> {
        ["/bin/bash", "/usr/bin/bash"]
            .into_iter()
            .find(|p| std::path::Path::new(p).exists())
            .map(str::to_string)
            .ok_or(())
    }

    #[tokio::test]
    async fn keeps_the_end_of_long_outputs() {
        let mut text = b"first line\n".to_vec();
        text.extend(std::iter::repeat_n(b'x', OUTPUT_MAX_BYTES));
        text.extend_from_slice(b"\nlast line\n");
        let exec = Arc::new(FakeExec::ok(&text, 0));
        let outcomes = run_on_servers(
            vec![target("arcturus", Some(exec))],
            "cat big",
            Duration::from_secs(5),
            3,
        )
        .await;
        assert!(outcomes[0].truncated);
        assert_eq!(outcomes[0].output, "last line\n");
        assert_eq!(outcomes[0].status, OutcomeStatus::Ok);
    }

    #[tokio::test]
    async fn opens_a_connection_only_when_needed() {
        let fresh: Arc<dyn RemoteExec> = Arc::new(FakeExec::ok(b"ok\n", 0));
        let refused = Target {
            server_id: "zephyr".to_string(),
            username: "deploy".to_string(),
            allow_root: false,
            source: ExecSource::Connect(Box::pin(async { Err(SshError::AuthRejected) })),
        };
        let mut root = target("root-box", None);
        root.username = "root".to_string();
        root.source = ExecSource::Connect(Box::pin(async { panic!("root must never connect") }));
        let outcomes = run_on_servers(
            vec![
                Target {
                    server_id: "arcturus".to_string(),
                    username: "deploy".to_string(),
                    allow_root: false,
                    source: ExecSource::Connect(Box::pin(async move { Ok(fresh) })),
                },
                refused,
                root,
            ],
            "uptime",
            Duration::from_secs(5),
            3,
        )
        .await;
        assert_eq!(outcomes[0].status, OutcomeStatus::Ok);
        assert_eq!(outcomes[1].status, OutcomeStatus::Unavailable);
        assert_eq!(outcomes[1].output, "auth_rejected");
        assert_eq!(outcomes[2].status, OutcomeStatus::RootRefused);
    }

    #[tokio::test]
    async fn runs_on_root_only_when_allowed() {
        let exec = Arc::new(FakeExec::ok(b"root ok\n", 0));
        let mut root = target("root-box", Some(exec.clone()));
        root.username = "root".to_string();
        root.allow_root = true;
        let outcomes = run_on_servers(vec![root], "id -u", Duration::from_secs(5), 3).await;
        assert_eq!(outcomes[0].status, OutcomeStatus::Ok);
        assert_eq!(outcomes[0].output, "root ok\n");
        assert_eq!(exec.seen.lock().unwrap().as_slice(), ["id -u"]);
    }

    #[test]
    fn root_needs_the_setting_and_the_full_policy() {
        use super::super::SshAuthMethod;
        let server = |username: &str| -> SshServerConfig {
            serde_json::from_value(serde_json::json!({
                "id": "s", "label": "s", "host": "h", "port": 22, "username": username,
                "authMethod": "key", "hostKeyFingerprint": "SHA256:abc", "allowRoot": true
            }))
            .unwrap()
        };
        assert!(root_allowed(&server("deploy"), false));
        let ready = server("root");
        assert!(root_allowed(&ready, true));
        assert!(!root_allowed(&ready, false));
        for broken in [
            SshServerConfig {
                allow_root: false,
                ..ready.clone()
            },
            SshServerConfig {
                auth_method: SshAuthMethod::Password,
                ..ready.clone()
            },
            SshServerConfig {
                host_key_fingerprint: None,
                ..ready.clone()
            },
        ] {
            assert!(!root_allowed(&broken, true));
        }
    }

    /// Counts how many commands run at the same time.
    struct Probe {
        running: AtomicUsize,
        peak: AtomicUsize,
        calls: Mutex<usize>,
    }

    impl RemoteExec for Probe {
        fn exec(
            &self,
            _: String,
            max: usize,
            tail: bool,
        ) -> BoxFuture<'_, Result<ExecOutput, String>> {
            Box::pin(async move {
                *self.calls.lock().unwrap() += 1;
                let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
                self.peak.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(30)).await;
                self.running.fetch_sub(1, Ordering::SeqCst);
                Ok(OutputBuffer::new(max, tail).finish(Some(0)))
            })
        }
    }

    #[tokio::test]
    async fn never_exceeds_the_concurrency_limit() {
        let probe = Arc::new(Probe {
            running: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            calls: Mutex::new(0),
        });
        let targets = (0..8)
            .map(|i| target(&format!("s{i}"), Some(probe.clone())))
            .collect();
        let outcomes = run_on_servers(targets, "uptime", Duration::from_secs(5), 3).await;
        assert_eq!(outcomes.len(), 8);
        assert!(outcomes.iter().all(|o| o.status == OutcomeStatus::Ok));
        assert_eq!(*probe.calls.lock().unwrap(), 8);
        assert_eq!(probe.peak.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_dropped_connection_is_reported_without_blocking_others() {
        struct Broken;
        impl RemoteExec for Broken {
            fn exec(
                &self,
                _: String,
                _: usize,
                _: bool,
            ) -> BoxFuture<'_, Result<ExecOutput, String>> {
                Box::pin(async { Err("channel closed".to_string()) })
            }
        }
        let outcomes = run_on_servers(
            vec![
                target("a", Some(Arc::new(Broken))),
                target("b", Some(Arc::new(FakeExec::ok(b"ok\n", 0)))),
            ],
            "uptime",
            Duration::from_secs(5),
            1,
        )
        .await;
        assert_eq!(outcomes[0].status, OutcomeStatus::Unavailable);
        assert_eq!(outcomes[0].output, "connection_lost");
        assert_eq!(outcomes[1].status, OutcomeStatus::Ok);
    }
}
