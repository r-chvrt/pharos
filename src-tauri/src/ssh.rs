//! Tauri commands for the full window: SSH server settings and terminal sessions.
//! Commands take a `server_id`; secrets are read here and never cross IPC.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pharos_core::config::SecretStore;
use pharos_core::models::AppConfig;
use pharos_core::ssh::docker_exec::{
    self, ContainerAction, DockerLogs, DockerSshError, RemoteExec, SshContainer,
};
use pharos_core::ssh::multi_exec::{self, ExecSource, MultiExecError, ServerOutcome, Target};
use pharos_core::ssh::proxy_jump::JumpRoute;
use pharos_core::ssh::root::{
    AuditOnce, ROOT_CONFIRM_DELAY, RootGate, append_audit, authorize_connection, check_root_policy,
    is_root,
};
use pharos_core::ssh::session::{
    ConnectRequest, JumpHop, ResolvedAuth, SessionEvent, SshError, SshErrorView, decode_input,
};
use pharos_core::ssh::session::{SessionEventKind, SessionLookup, SessionState, SessionTarget};
use pharos_core::ssh::session_log::SessionLogs;
use pharos_core::ssh::sftp::{
    FsError, FsErrorView, Listing, RemoteFs, RootsCache, SftpRoot, TextPreview,
};
use pharos_core::ssh::ssh_config::{SshConfigScan, read_ssh_config_from_dir};
use pharos_core::ssh::sudo::{self, SudoError};
use pharos_core::ssh::transfer::{TransferGate, clamp_concurrency};
use pharos_core::ssh::upload::{UploadPlan, UploadTarget, plan_upload, upload};
use pharos_core::ssh::{
    SshAuthMethod, SshKeyFile, SshServerConfig, SshServerInput, default_ssh_dir,
    delete_ssh_server as delete_server_in, list_private_keys, pin_host_key,
    record_known_connection, resolve_key_path, secret_key_for_ssh,
    upsert_ssh_server as upsert_server_in,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::i18n::{Text, tr};
use crate::multi_exec_export::sanitize_txt_filename;
use tokio::sync::oneshot;

use crate::{AppState, update_config};

pub const FULL_WINDOW: &str = "full";
pub const SSH_EVENT: &str = "pharos://ssh";
/// Session id of a recording that stopped because its file could not be written.
pub const RECORDING_FAILED_EVENT: &str = "pharos://ssh-recording-failed";
pub const SFTP_DRAG_EVENT: &str = "pharos://sftp-drag";
const DROP_TOKEN_TTL: Duration = Duration::from_secs(30);
const MAX_DROP_UPLOAD_FILES: usize = 100;

pub fn show_full_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(FULL_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
pub fn open_full_window(app: AppHandle) {
    show_full_window(&app);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshKeyListing {
    pub dir: Option<String>,
    pub keys: Vec<SshKeyFile>,
}

#[tauri::command]
pub fn list_ssh_keys(window: tauri::WebviewWindow) -> Result<SshKeyListing, String> {
    require_full(&window)?;
    let dir = default_ssh_dir();
    Ok(SshKeyListing {
        keys: dir.as_deref().map(list_private_keys).unwrap_or_default(),
        // Shown as a label only: the full user path is not sent to the frontend.
        dir: dir.map(|_| {
            let label = if cfg!(windows) {
                "%USERPROFILE%\\.ssh"
            } else {
                "~/.ssh"
            };
            label.to_string()
        }),
    })
}

/// Reads candidate server sheets from the user's local `~/.ssh/config`.
/// Local paths never come from the frontend; no server is created automatically.
#[tauri::command]
pub fn read_ssh_config_candidates(window: tauri::WebviewWindow) -> Result<SshConfigScan, String> {
    require_full(&window)?;
    let Some(dir) = default_ssh_dir() else {
        return Ok(SshConfigScan {
            found: false,
            candidates: Vec::new(),
            skipped_wildcards: 0,
        });
    };
    read_ssh_config_from_dir(&dir)
}

#[tauri::command]
pub fn upsert_ssh_server(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    input: SshServerInput,
) -> Result<AppConfig, String> {
    require_full(&window)?;
    update_config(&app, &state, |cfg| {
        upsert_server_in(&mut cfg.ssh_servers, input, &state.secrets).map_err(|e| e.to_string())
    })
}

#[tauri::command]
pub fn delete_ssh_server(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
) -> Result<AppConfig, String> {
    require_full(&window)?;
    update_config(&app, &state, |cfg| {
        delete_server_in(&mut cfg.ssh_servers, &server_id, &state.secrets)
            .map_err(|e| e.to_string())
    })
}

/// Pins a fingerprint the user explicitly confirmed after a first connection.
#[tauri::command]
pub fn trust_ssh_host_key(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
    fingerprint: String,
) -> Result<AppConfig, String> {
    require_full(&window)?;
    update_config(&app, &state, |cfg| {
        let server = cfg
            .ssh_servers
            .iter_mut()
            .find(|s| s.id == server_id)
            .ok_or_else(|| "server_not_found".to_string())?;
        pin_host_key(server, &fingerprint).map_err(|e| e.to_string())
    })
}

fn find_server(state: &AppState, server_id: &str) -> Result<SshServerConfig, SshError> {
    state
        .config
        .lock()
        .map_err(|_| SshError::Config("config_lock".into()))?
        .ssh_servers
        .iter()
        .find(|s| s.id == server_id)
        .cloned()
        .ok_or_else(|| SshError::Config("server_not_found".into()))
}

/// Password or key of a sheet, with its stored secret (keyring).
fn resolve_auth(state: &AppState, server: &SshServerConfig) -> Result<ResolvedAuth, SshError> {
    let secret = if server.has_secret {
        state
            .secrets
            .get(&secret_key_for_ssh(&server.id))
            .map_err(|e| SshError::Config(e.to_string()))?
    } else {
        None
    };
    Ok(match server.auth_method {
        SshAuthMethod::Password => ResolvedAuth::Password(
            secret.ok_or_else(|| SshError::MissingSecret("password_missing".into()))?,
        ),
        SshAuthMethod::Key => {
            let dir =
                default_ssh_dir().ok_or_else(|| SshError::Config("home_dir_missing".into()))?;
            let name = server.key_path.as_deref().unwrap_or("");
            let path =
                resolve_key_path(&dir, name).map_err(|e| SshError::KeyUnusable(e.to_string()))?;
            ResolvedAuth::Key {
                path,
                passphrase: secret,
            }
        }
    })
}

/// Jump chain of a sheet, checked against the current sheets at every
/// connection and audited (outcome only). An invalid chain aborts: never a
/// silent direct connection.
fn resolve_jumps(state: &AppState, server: &SshServerConfig) -> Result<Vec<JumpHop>, SshError> {
    let route = JumpRoute::of(server);
    if route.jump_server_ids.is_empty() {
        return Ok(Vec::new());
    }
    let servers = state
        .config
        .lock()
        .map_err(|_| SshError::Config("config_lock".into()))?
        .ssh_servers
        .clone();
    let audit_log = state.config_path.with_file_name("audit.log");
    let hops = route
        .prepare(server, &servers, &audit_log)
        .map_err(|e| SshError::Config(e.to_string()))?;
    hops.into_iter()
        .enumerate()
        .map(|(index, hop)| {
            let jump_err = |err: SshError| SshError::JumpFailed {
                hop: index + 1,
                code: err.code().to_string(),
            };
            Ok(JumpHop {
                host: hop.host.clone(),
                port: hop.port,
                username: hop.username.clone(),
                auth: resolve_auth(state, hop).map_err(jump_err)?,
                // `prepare` refuses a hop without a valid pin.
                pinned_fingerprint: hop
                    .host_key_fingerprint
                    .clone()
                    .ok_or_else(|| SshError::Config("ssh_jump_pin".into()))?,
            })
        })
        .collect()
}

fn build_request(
    state: &AppState,
    server: SshServerConfig,
    cols: u16,
    rows: u16,
) -> Result<ConnectRequest, SshError> {
    let allow_upload = server.may_upload();
    let jumps = resolve_jumps(state, &server)?;
    let auth = resolve_auth(state, &server)?;
    Ok(ConnectRequest {
        host: server.host,
        port: server.port,
        username: server.username,
        auth,
        pinned_fingerprint: server.host_key_fingerprint,
        cols: cols.clamp(10, 1000),
        rows: rows.clamp(2, 500),
        keepalive_sec: server.keepalive_sec,
        allow_upload,
        jumps,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTestResult {
    pub ok: bool,
    pub fingerprint: Option<String>,
    pub error: Option<SshErrorView>,
}

fn record_known_ssh(app: &AppHandle, server_id: &str, port: u16, fingerprint: Option<&str>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    // Best effort: a failed write is retried at the next connection.
    let _ = update_config(app, &state, |cfg| {
        cfg.ssh_servers
            .iter_mut()
            .find(|s| s.id == server_id)
            .map(|server| record_known_connection(server, port, fingerprint))
            .filter(|changed| *changed)
            .ok_or_else(|| "unchanged".to_string())
    });
}

#[tauri::command]
pub async fn test_ssh_server(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
) -> Result<SshTestResult, String> {
    require_full(&window)?;
    let request = find_server(&state, &server_id).and_then(|server| {
        if is_root(&server) {
            // Every root connection goes through the confirmation panel.
            return Err(SshError::Config("root_no_test".into()));
        }
        build_request(&state, server, 80, 24)
    });
    let tested_port = request.as_ref().ok().map(|req| req.port);
    let outcome = match request {
        Ok(req) => state.ssh.transport().probe(req).await,
        Err(err) => Err(err),
    };
    Ok(match outcome {
        Ok(fingerprint) => {
            if let Some(port) = tested_port {
                record_known_ssh(&app, &server_id, port, Some(&fingerprint));
            }
            SshTestResult {
                ok: true,
                fingerprint: Some(fingerprint),
                error: None,
            }
        }
        Err(err) => SshTestResult {
            ok: false,
            fingerprint: None,
            error: Some(err.view()),
        },
    })
}

struct PendingDrop {
    token: String,
    paths: Vec<PathBuf>,
    created_at: Instant,
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum SftpDragPayload {
    Over,
    Leave,
    Drop { token: String },
}

/// Per-app SSH runtime state of the full window.
#[derive(Default)]
pub struct Console {
    root_gate: RootGate,
    root_docker_audit: AuditOnce,
    roots: Arc<RootsCache>,
    gate: Arc<TransferGate>,
    next_transfer: AtomicU64,
    running: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    next_drop: AtomicU64,
    pending_drop: Mutex<Option<PendingDrop>>,
    recordings: Arc<SessionLogs>,
}

/// Captures native drag-and-drop paths on the full window in Rust so local
/// file paths never cross IPC from or to the webview.
pub fn on_full_drag_drop(window: &tauri::Window, event: &tauri::DragDropEvent) {
    let app = window.app_handle();
    match event {
        tauri::DragDropEvent::Enter { .. } | tauri::DragDropEvent::Over { .. } => {
            let _ = app.emit_to(FULL_WINDOW, SFTP_DRAG_EVENT, SftpDragPayload::Over);
        }
        tauri::DragDropEvent::Leave => {
            let _ = app.emit_to(FULL_WINDOW, SFTP_DRAG_EVENT, SftpDragPayload::Leave);
        }
        tauri::DragDropEvent::Drop { paths, .. } => {
            let regular: Vec<PathBuf> = paths
                .iter()
                .filter(|p| p.is_file())
                .take(MAX_DROP_UPLOAD_FILES)
                .cloned()
                .collect();
            if regular.is_empty() {
                let _ = app.emit_to(FULL_WINDOW, SFTP_DRAG_EVENT, SftpDragPayload::Leave);
                return;
            }
            let Some(console) = app.try_state::<Console>() else {
                return;
            };
            let seq = console.next_drop.fetch_add(1, Ordering::Relaxed) + 1;
            let token = format!("drop-{seq}");
            if let Ok(mut slot) = console.pending_drop.lock() {
                *slot = Some(PendingDrop {
                    token: token.clone(),
                    paths: regular,
                    created_at: Instant::now(),
                });
            }
            let _ = app.emit_to(
                FULL_WINDOW,
                SFTP_DRAG_EVENT,
                SftpDragPayload::Drop { token },
            );
        }
        _ => {}
    }
}

fn take_pending_drop(console: &Console, token: &str) -> Vec<PathBuf> {
    let mut slot = console
        .pending_drop
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let Some(pending) = slot.take() else {
        return Vec::new();
    };
    if pending.token != token || pending.created_at.elapsed() > DROP_TOKEN_TTL {
        return Vec::new();
    }
    pending.paths
}

fn audit(app: &AppHandle, event: &str, server: &SshServerConfig) -> Result<(), String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    append_audit(&dir.join("audit.log"), event, server)
        .map_err(|e| format!("audit_unavailable: {e}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootChallenge {
    pub token: String,
    pub delay_sec: u64,
}

/// Starts the confirmation of a root connection; the token only becomes
/// usable once the countdown has elapsed.
#[tauri::command]
pub fn ssh_root_challenge(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    server_id: String,
) -> Result<RootChallenge, String> {
    require_full(&window)?;
    let server = find_server(&state, &server_id).map_err(|e| e.to_string())?;
    check_root_policy(&server)?;
    Ok(RootChallenge {
        token: console.root_gate.issue(&server.id),
        delay_sec: ROOT_CONFIRM_DELAY.as_secs(),
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ssh_open(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    server_id: String,
    cols: u16,
    rows: u16,
    root_token: Option<String>,
) -> Result<u64, SshErrorView> {
    let refused = |msg: String| SshError::Config(msg).view();
    require_full(&window).map_err(refused)?;
    let server = find_server(&state, &server_id).map_err(|e| e.view())?;
    let root = is_root(&server).then(|| server.clone());
    if let Err(msg) = authorize_connection(&server, root_token.as_deref(), &console.root_gate) {
        if let Some(server) = &root {
            let _ = audit(&app, "root_refused", server);
        }
        return Err(refused(msg));
    }
    // A root connection that cannot be audited does not happen.
    if let Some(server) = &root {
        let event = if server.skip_root_confirm {
            "root_connect_unconfirmed"
        } else {
            "root_connect"
        };
        audit(&app, event, server).map_err(refused)?;
    }
    let connected_port = server.port;
    let connected_fp = server.host_key_fingerprint.clone();
    let req = build_request(&state, server, cols, rows).map_err(|e| e.view())?;
    let roots = Arc::clone(&console.roots);
    let recordings = Arc::clone(&console.recordings);
    let known_server_id = server_id.clone();
    let sink = Arc::new(move |event: SessionEvent| {
        let audit_event = match &event.kind {
            SessionEventKind::State {
                state: SessionState::Connected,
            } => {
                record_known_ssh(
                    &app,
                    &known_server_id,
                    connected_port,
                    connected_fp.as_deref(),
                );
                Some("root_connected")
            }
            SessionEventKind::Error { .. } => Some("root_failed"),
            SessionEventKind::State {
                state: SessionState::Closed,
            } => {
                roots.forget(event.session_id);
                Some("root_closed")
            }
            _ => None,
        };
        if let (Some(server), Some(name)) = (&root, audit_event) {
            let _ = audit(&app, name, server);
        }
        let recorded = match &event.kind {
            SessionEventKind::Output { data } => {
                recordings.record(event.session_id, || decode_input(data).unwrap_or_default())
            }
            SessionEventKind::State {
                state: SessionState::Closed,
            } => recordings.stop(event.session_id),
            _ => Ok(()),
        };
        if recorded.is_err() {
            let _ = app.emit_to(FULL_WINDOW, RECORDING_FAILED_EVENT, event.session_id);
        }
        let _ = app.emit_to(FULL_WINDOW, SSH_EVENT, &event);
    });
    Ok(state.ssh.open(server_id, req, sink))
}

#[tauri::command]
pub fn set_transfer_concurrency(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    value: u8,
) -> Result<AppConfig, String> {
    require_full(&window)?;
    update_config(&app, &state, |cfg| {
        cfg.transfer_concurrency = clamp_concurrency(value);
        Ok(())
    })
}

#[tauri::command]
pub async fn ssh_write(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    session_id: u64,
    data: String,
) -> Result<(), String> {
    require_full(&window)?;
    let bytes = decode_input(&data)?;
    state.ssh.write(session_id, bytes).await
}

#[tauri::command]
pub async fn ssh_resize(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    session_id: u64,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    require_full(&window)?;
    console.recordings.resize(session_id, cols);
    state.ssh.resize(session_id, cols, rows).await
}

#[tauri::command]
pub async fn ssh_close(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    session_id: u64,
) -> Result<(), String> {
    require_full(&window)?;
    state.ssh.close(session_id).await;
    Ok(())
}

/// Records what the terminal displays into a text file chosen in a native
/// dialog. Returns the path, or `None` if the dialog was cancelled.
#[tauri::command]
pub async fn ssh_record_start(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    session_id: u64,
    cols: u16,
    suggested_name: String,
) -> Result<Option<String>, String> {
    require_full(&window)?;
    let Some(path) = ask_save_path(&app, &sanitize_txt_filename(&suggested_name)).await else {
        return Ok(None);
    };
    // The console can lock itself while the dialog is open.
    require_full(&window)?;
    let shown = path.display().to_string();
    console
        .recordings
        .start(session_id, path, cols, || state.ssh.is_open(session_id))?;
    Ok(Some(shown))
}

#[tauri::command]
pub async fn ssh_record_stop(
    window: tauri::WebviewWindow,
    console: State<'_, Console>,
    session_id: u64,
) -> Result<(), String> {
    require_full(&window)?;
    console.recordings.stop(session_id)
}

// ---- Docker over SSH, read-only ------------------------------------------
// Two fixed commands on the terminal's connection. Errors are the stable codes
// of `DockerSshError`; root accounts are refused unless `docker_allow_root` is
// enabled and the server passes the full root policy; every root usage is
// audited; nothing ever uses sudo.

/// Host, port, account and pinned key of the sheet as it is now: a terminal
/// opened before an edit of the sheet is never reused.
fn session_target(server: &SshServerConfig) -> SessionTarget {
    SessionTarget {
        host: server.host.clone(),
        port: server.port,
        username: server.username.clone(),
        pinned_fingerprint: server.host_key_fingerprint.clone(),
    }
}

fn docker_exec_for(
    app: &AppHandle,
    state: &AppState,
    server_id: &str,
) -> Result<Arc<dyn RemoteExec>, String> {
    let code = |e: DockerSshError| e.code().to_string();
    let (server, allow_root_setting) = {
        let cfg = state
            .config
            .lock()
            .map_err(|_| code(DockerSshError::SshUnavailable))?;
        let srv = cfg
            .ssh_servers
            .iter()
            .find(|s| s.id == server_id)
            .cloned()
            .ok_or_else(|| code(DockerSshError::SshUnavailable))?;
        (srv, cfg.docker_allow_root)
    };
    let allow_root_effective =
        allow_root_setting && state.docker_root_confirmed.load(Ordering::SeqCst);
    docker_exec::check_server(&server, allow_root_effective).map_err(code)?;
    let exec = match state
        .ssh
        .exec_for_target(server_id, &session_target(&server))
    {
        SessionLookup::Match(exec) => exec,
        _ => return Err(code(DockerSshError::SshUnavailable)),
    };
    // A root Docker access that cannot be audited does not happen. One line per
    // connection: containers are polled in the background.
    if is_root(&server) {
        app.state::<Console>()
            .root_docker_audit
            .check(server_id, &exec, || audit(app, "root_docker", &server))?;
    }
    Ok(exec)
}

#[tauri::command]
pub async fn ssh_docker_ps(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
) -> Result<Vec<SshContainer>, String> {
    require_full(&window)?;
    let exec = docker_exec_for(&app, &state, &server_id)?;
    docker_exec::list_containers(exec.as_ref())
        .await
        .map_err(|e| e.code().to_string())
}

#[tauri::command]
pub async fn ssh_docker_logs(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
    container_id: String,
    tail: i64,
) -> Result<DockerLogs, String> {
    require_full(&window)?;
    let exec = docker_exec_for(&app, &state, &server_id)?;
    docker_exec::container_logs(exec.as_ref(), &container_id, tail)
        .await
        .map_err(|e| e.code().to_string())
}

/// Starts, stops or restarts one container. Never on root, even when root may
/// read Docker; every action is written to the audit log first, and an action
/// that cannot be audited does not run.
#[tauri::command]
pub async fn ssh_docker_action(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
    container_id: String,
    action: ContainerAction,
) -> Result<(), String> {
    require_full(&window)?;
    let code = |e: DockerSshError| e.code().to_string();
    let server =
        find_server(&state, &server_id).map_err(|_| code(DockerSshError::SshUnavailable))?;
    docker_exec::check_user(&server.username).map_err(code)?;
    if !docker_exec::is_container_id(&container_id) {
        return Err(code(DockerSshError::InvalidArgument));
    }
    let exec = docker_exec_for(&app, &state, &server_id)?;
    audit(
        &app,
        &format!("docker_{}:{container_id}", action.verb()),
        &server,
    )?;
    docker_exec::container_action(exec.as_ref(), &container_id, action)
        .await
        .map_err(code)
}

// ---- Multi-server command ------------------------------------------------
// One validated, single-line command sent to the selected servers, a few at a
// time, with a timeout per server: on the terminal's connection when open,
// otherwise on a dedicated one closed after the run. No root.

#[tauri::command]
pub async fn ssh_multi_exec(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_ids: Vec<String>,
    command: String,
    timeout_sec: Option<u64>,
    load_shell_config: Option<bool>,
) -> Result<Vec<ServerOutcome>, String> {
    require_full(&window)?;
    let code = |e: MultiExecError| e.code().to_string();
    let raw_command = multi_exec::validate_command(&command).map_err(code)?;
    let use_shell_config = load_shell_config.unwrap_or(false);
    // Checked as typed; the wrapper only loads the account's own startup files.
    let command = if use_shell_config {
        multi_exec::with_shell_config(&raw_command)
    } else {
        raw_command.clone()
    };
    let mut ids: Vec<String> = Vec::new();
    for id in server_ids {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Err(code(MultiExecError::NoTarget));
    }
    if ids.len() > multi_exec::MAX_TARGETS {
        return Err(code(MultiExecError::TooManyTargets));
    }
    let allow_root_setting = state
        .config
        .lock()
        .map(|cfg| cfg.multi_exec_allow_root)
        .unwrap_or(false);
    let mut labels: HashMap<String, String> = HashMap::new();
    let targets = ids
        .into_iter()
        .map(|server_id| match find_server(&state, &server_id) {
            // An unknown server id is reported as unavailable, never run.
            Err(e) => Target {
                server_id,
                username: String::new(),
                allow_root: false,
                source: ExecSource::Unavailable(e.to_string()),
            },
            Ok(server) => {
                labels.insert(server_id.clone(), server.label.clone());
                let username = server.username.clone();
                let allow_root = multi_exec::root_allowed(&server, allow_root_setting);
                let source = if is_root(&server) && !allow_root {
                    // Refused by the runner before any connection.
                    ExecSource::Unavailable(String::new())
                } else {
                    multi_exec_source(&app, &state, &server_id, server)
                };
                Target {
                    server_id,
                    username,
                    allow_root,
                    source,
                }
            }
        })
        .collect();
    let outcomes = multi_exec::run_on_servers(
        targets,
        &command,
        multi_exec::clamp_timeout(timeout_sec),
        multi_exec::MULTI_EXEC_CONCURRENCY,
    )
    .await;
    let labelled: Vec<(String, &ServerOutcome)> = outcomes
        .iter()
        .map(|o| {
            let label = labels
                .get(&o.server_id)
                .cloned()
                .unwrap_or_else(|| o.server_id.clone());
            (label, o)
        })
        .collect();
    crate::multi_exec_history::record_after_run(&app, &raw_command, use_shell_config, &labelled);
    Ok(outcomes)
}

/// The open terminal's connection when it matches the sheet, otherwise a
/// dedicated one (pinned host key, stored secret) closed after the command.
/// Root (already allowed by the setting and the root policy) keeps the
/// terminal's 5 s confirmation: without an open root terminal, a dedicated
/// connection is only opened when the server skips that confirmation. Every
/// root run is audited first (never the command); no audit, no run.
fn multi_exec_source(
    app: &AppHandle,
    state: &AppState,
    server_id: &str,
    server: SshServerConfig,
) -> ExecSource {
    let root = is_root(&server);
    let source = match state
        .ssh
        .exec_for_target(server_id, &session_target(&server))
    {
        SessionLookup::Match(exec) => ExecSource::Session(exec),
        SessionLookup::Unreadable => {
            return ExecSource::Unavailable("sessions_unreadable".to_string());
        }
        // No terminal, or one opened before the sheet changed.
        SessionLookup::None | SessionLookup::Stale => {
            if root && !server.skip_root_confirm {
                return ExecSource::Unavailable("root_open_terminal_first".to_string());
            }
            match build_request(state, server.clone(), 80, 24) {
                Ok(req) => ExecSource::Connect(state.ssh.transport().open_exec(req)),
                Err(e) => return ExecSource::Unavailable(e.to_string()),
            }
        }
    };
    if root && let Err(e) = audit(app, "root_multi_exec", &server) {
        return ExecSource::Unavailable(e);
    }
    source
}

// ---- sudo, password asked every time ---------------------------------------
// The password crosses IPC once, goes to `sudo -S` on stdin and is wiped; it is
// never stored, logged or echoed. Only offered when `id -nG` lists sudo/wheel.

async fn sudo_target(
    state: &AppState,
    server_id: &str,
) -> Result<(String, Arc<dyn RemoteExec>), String> {
    let code = |e: SudoError| e.code().to_string();
    let server = find_server(state, server_id).map_err(|_| code(SudoError::SshUnavailable))?;
    if is_root(&server) {
        return Err(code(SudoError::RootRefused));
    }
    let username = server.username.clone();
    match state
        .ssh
        .exec_for_target(server_id, &session_target(&server))
    {
        SessionLookup::Match(exec) => return Ok((username, exec)),
        SessionLookup::Unreadable => return Err(code(SudoError::SshUnavailable)),
        SessionLookup::None | SessionLookup::Stale => {}
    }
    // No terminal, or one opened before the sheet changed: a dedicated
    // connection to the current sheet (pinned key, stored secret), closed when
    // the runner is dropped at the end of the command.
    let req = build_request(state, server, 80, 24).map_err(|_| code(SudoError::SshUnavailable))?;
    let exec = state
        .ssh
        .transport()
        .open_exec(req)
        .await
        .map_err(|_| code(SudoError::SshUnavailable))?;
    Ok((username, exec))
}

#[tauri::command]
pub async fn ssh_sudo_available(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
) -> Result<bool, String> {
    require_full(&window)?;
    let (username, exec) = sudo_target(&state, &server_id).await?;
    sudo::can_sudo(exec.as_ref(), &username)
        .await
        .map_err(|e| e.code().to_string())
}

#[tauri::command]
pub async fn ssh_sudo_exec(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
    command: String,
    mut password: String,
    timeout_sec: Option<u64>,
) -> Result<ServerOutcome, String> {
    let target = match require_full(&window) {
        Ok(()) => sudo_target(&state, &server_id).await,
        Err(e) => Err(e),
    };
    let (username, exec) = match target {
        Ok(target) => target,
        Err(e) => {
            // Wipe even when refused early.
            let mut bytes = std::mem::take(&mut password).into_bytes();
            bytes.fill(0);
            return Err(e);
        }
    };
    sudo::run_with_sudo(
        exec,
        server_id,
        &username,
        &command,
        &mut password,
        multi_exec::clamp_timeout(timeout_sec),
    )
    .await
    .map_err(|e| e.code().to_string())
}

// ---- SFTP ----------------------------------------------------------------
// List, preview and download, plus `sftp_upload` (opt-in per server, never on root,
// files captured by Rust from a window drop). Nothing renames, deletes or chmods.

/// Console commands run from the console window only (not the flyout or the
/// widget), and never while it is locked.
pub(crate) fn require_full(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != FULL_WINDOW {
        return Err("console_only".to_string());
    }
    crate::app_lock::ensure_unlocked(window.app_handle())
}

pub const SFTP_EVENT: &str = "pharos://sftp";
const PROGRESS_STEP: u64 = 256 * 1024;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadEvent {
    /// "down" or "up".
    direction: &'static str,
    download_id: u64,
    session_id: u64,
    name: String,
    received: u64,
    total: Option<u64>,
    state: &'static str,
    error: Option<FsErrorView>,
}

fn fs_view(msg: String) -> FsErrorView {
    FsError::Unavailable(msg).view()
}

fn server_roots(state: &AppState, server_id: &str) -> Result<Vec<String>, FsErrorView> {
    state
        .config
        .lock()
        .map_err(|_| fs_view("config_lock".into()))?
        .ssh_servers
        .iter()
        .find(|s| s.id == server_id)
        .map(|s| s.sftp_roots.clone())
        .ok_or_else(|| fs_view("server_not_found".into()))
}

fn session_files(
    state: &AppState,
    session_id: u64,
) -> Result<(Arc<dyn RemoteFs>, Vec<String>), FsErrorView> {
    let (server_id, fs) = state.ssh.files(session_id).map_err(fs_view)?;
    let roots = server_roots(state, &server_id)?;
    Ok((fs, roots))
}

#[tauri::command]
pub async fn sftp_roots(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    session_id: u64,
) -> Result<Vec<SftpRoot>, FsErrorView> {
    require_full(&window).map_err(fs_view)?;
    let (fs, roots) = session_files(&state, session_id)?;
    // Loading the Files tab resolves the roots again.
    console.roots.forget(session_id);
    let browser = console
        .roots
        .browser(session_id, fs.as_ref(), &roots)
        .await
        .map_err(|e| e.view())?;
    Ok(browser.roots())
}

#[tauri::command]
pub async fn sftp_list(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    session_id: u64,
    path: String,
) -> Result<Listing, FsErrorView> {
    require_full(&window).map_err(fs_view)?;
    let (fs, roots) = session_files(&state, session_id)?;
    let browser = console
        .roots
        .browser(session_id, fs.as_ref(), &roots)
        .await
        .map_err(|e| e.view())?;
    browser.list(&path).await.map_err(|e| e.view())
}

/// Text preview of a file inside the roots (first 1 MiB, binary refused).
#[tauri::command]
pub async fn sftp_read_text(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    session_id: u64,
    path: String,
) -> Result<TextPreview, FsErrorView> {
    require_full(&window).map_err(fs_view)?;
    let (fs, roots) = session_files(&state, session_id)?;
    let browser = console
        .roots
        .browser(session_id, fs.as_ref(), &roots)
        .await
        .map_err(|e| e.view())?;
    browser.read_text(&path).await.map_err(|e| e.view())
}

async fn ask_save_path(app: &AppHandle, file_name: &str) -> Option<PathBuf> {
    let (tx, rx) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(tr(app, Text::SaveAs))
        .set_file_name(file_name)
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    rx.await.ok().flatten()?.into_path().ok()
}

/// Asks before replacing files; the confirm button reads "Replace".
async fn confirm(app: &AppHandle, title: String, message: String) -> bool {
    let (tx, rx) = oneshot::channel();
    app.dialog()
        .message(message)
        .title(title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            tr(app, Text::Replace),
            tr(app, Text::Cancel),
        ))
        .show(move |ok| {
            let _ = tx.send(ok);
        });
    rx.await.unwrap_or(false)
}

fn concurrency(app: &AppHandle) -> u8 {
    app.state::<AppState>()
        .config
        .lock()
        .map(|c| c.transfer_concurrency)
        .unwrap_or(1)
}

/// Sends the final state of a transfer and forgets its cancel flag.
fn finish_transfer(app: &AppHandle, event: &DownloadEvent, result: Result<u64, FsError>) {
    let final_event = match result {
        Ok(n) => DownloadEvent {
            received: n,
            total: Some(n),
            state: "done",
            ..event.clone()
        },
        Err(FsError::Cancelled) => DownloadEvent {
            state: "cancelled",
            ..event.clone()
        },
        Err(e) => DownloadEvent {
            state: "error",
            error: Some(e.view()),
            ..event.clone()
        },
    };
    let _ = app.emit_to(FULL_WINDOW, SFTP_EVENT, &final_event);
    if let Some(console) = app.try_state::<Console>()
        && let Ok(mut map) = console.running.lock()
    {
        map.remove(&event.download_id);
    }
}

fn register_transfer(console: &Console) -> (u64, Arc<AtomicBool>) {
    let id = console.next_transfer.fetch_add(1, Ordering::Relaxed) + 1;
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut map) = console.running.lock() {
        map.insert(id, Arc::clone(&cancel));
    }
    (id, cancel)
}

/// Asks for a destination with the native "Save as" dialog (the path never
/// comes from the frontend), then queues the download.
/// Returns `None` when the user cancels the dialog.
#[tauri::command]
pub async fn sftp_download(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    session_id: u64,
    path: String,
) -> Result<Option<u64>, FsErrorView> {
    require_full(&window).map_err(fs_view)?;
    let (fs, roots) = session_files(&state, session_id)?;
    let cache = Arc::clone(&console.roots);
    let remote = {
        let browser = cache
            .browser(session_id, fs.as_ref(), &roots)
            .await
            .map_err(|e| e.view())?;
        browser.resolve(&path).await.map_err(|e| e.view())?.0
    };
    let name = remote.rsplit('/').next().unwrap_or("file").to_string();
    let Some(dest) = ask_save_path(&app, &name).await else {
        return Ok(None);
    };
    let overwrite = dest.exists();
    if overwrite {
        let shown = dest
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let question = tr(&app, Text::ReplaceLocal).replace("{name}", &shown);
        if !confirm(&app, tr(&app, Text::ExistingFileTitle), question).await {
            return Ok(None);
        }
    }

    let (id, cancel) = register_transfer(&console);
    let gate = Arc::clone(&console.gate);
    let event = DownloadEvent {
        direction: "down",
        download_id: id,
        session_id,
        name,
        received: 0,
        total: None,
        state: "running",
        error: None,
    };
    tauri::async_runtime::spawn(async move {
        let emit = |e: &DownloadEvent| {
            let _ = app.emit_to(FULL_WINDOW, SFTP_EVENT, e);
        };
        emit(&DownloadEvent {
            state: "queued",
            ..event.clone()
        });
        let last = Mutex::new(0u64);
        let progress = |received: u64, total: Option<u64>| {
            let mut last = last.lock().unwrap_or_else(|p| p.into_inner());
            if received == 0 || received - *last >= PROGRESS_STEP {
                *last = received;
                emit(&DownloadEvent {
                    received,
                    total,
                    ..event.clone()
                });
            }
        };
        let result = async {
            // Waits for a free slot (`transferConcurrency`).
            let _permit = gate.acquire(|| concurrency(&app), &cancel).await?;
            let browser = cache.browser(session_id, fs.as_ref(), &roots).await?;
            browser
                .download(&remote, &dest, overwrite, &cancel, &progress)
                .await
        }
        .await;
        finish_transfer(&app, &event, result);
    });
    Ok(Some(id))
}

#[tauri::command]
pub fn sftp_cancel(
    window: tauri::WebviewWindow,
    console: State<'_, Console>,
    download_id: u64,
) -> Result<(), String> {
    require_full(&window)?;
    if let Some(flag) = console
        .running
        .lock()
        .map_err(|_| "config_lock".to_string())?
        .get(&download_id)
    {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(())
}

// ---- Upload (opt-in per server, `allowWrites`) ---------------------------
// The only command that writes on a server. It refuses unless the server's
// switch is on *now* and the session was opened with it.

fn upload_server(state: &AppState, session_id: u64) -> Result<SshServerConfig, FsError> {
    let (server_id, _) = state.ssh.files(session_id).map_err(FsError::Unavailable)?;
    let server = find_server(state, &server_id).map_err(|e| FsError::Unavailable(e.to_string()))?;
    if !server.may_upload() {
        return Err(FsError::UploadDisabled);
    }
    Ok(server)
}

async fn pick_files(app: &AppHandle, title: String) -> Vec<PathBuf> {
    let (tx, rx) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .pick_files(move |paths| {
            let _ = tx.send(paths);
        });
    rx.await
        .ok()
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .collect()
}

async fn run_sftp_upload(
    app: &AppHandle,
    state: &State<'_, AppState>,
    console: &State<'_, Console>,
    session_id: u64,
    dir: &str,
    picked: Vec<PathBuf>,
) -> Result<Vec<u64>, FsErrorView> {
    let server = upload_server(state, session_id).map_err(|e| e.view())?;
    let target: Arc<dyn UploadTarget> = state
        .ssh
        .uploader(session_id)
        .ok_or_else(|| FsError::UploadNeedsReconnect.view())?;
    let (fs, roots) = session_files(state, session_id)?;
    let browser = console
        .roots
        .browser(session_id, fs.as_ref(), &roots)
        .await
        .map_err(|e| e.view())?;
    let dir = browser.resolve(dir).await.map_err(|e| e.view())?.0;

    let mut plans: Vec<(PathBuf, UploadPlan)> = Vec::new();
    for local in picked {
        let plan = plan_upload(&browser, target.as_ref(), &local, &dir)
            .await
            .map_err(|e| e.view())?;
        plans.push((local, plan));
    }
    let existing: Vec<&str> = plans
        .iter()
        .filter(|(_, p)| p.replaces_a_file())
        .map(|(_, p)| p.name.as_str())
        .collect();
    if !existing.is_empty() {
        let mut names = existing
            .iter()
            .take(10)
            .copied()
            .collect::<Vec<_>>()
            .join("\n");
        if existing.len() > 10 {
            let more =
                tr(app, Text::MoreFiles).replace("{count}", &(existing.len() - 10).to_string());
            names.push('\n');
            names.push_str(&more);
        }
        let template = if existing.len() == 1 {
            Text::ReplaceRemoteOne
        } else {
            Text::ReplaceRemoteMany
        };
        let question = tr(app, template)
            .replace("{count}", &existing.len().to_string())
            .replace("{server}", &server.label)
            .replace("{dir}", &dir)
            .replace("{names}", &names);
        if !confirm(app, tr(app, Text::ReplaceRemoteTitle), question).await {
            return Ok(Vec::new());
        }
    }

    let mut ids = Vec::new();
    for (local, plan) in plans {
        let (id, cancel) = register_transfer(console);
        ids.push(id);
        let event = DownloadEvent {
            direction: "up",
            download_id: id,
            session_id,
            name: plan.name.clone(),
            received: 0,
            total: Some(plan.size),
            state: "running",
            error: None,
        };
        let (app, target, gate) = (app.clone(), Arc::clone(&target), Arc::clone(&console.gate));
        // Replacement was confirmed above, only for files that existed then.
        let replace = plan.replaces_a_file();
        tauri::async_runtime::spawn(async move {
            let emit = |e: &DownloadEvent| {
                let _ = app.emit_to(FULL_WINDOW, SFTP_EVENT, e);
            };
            emit(&DownloadEvent {
                state: "queued",
                ..event.clone()
            });
            let last = Mutex::new(0u64);
            let progress = |sent: u64, total: Option<u64>| {
                let mut last = last.lock().unwrap_or_else(|p| p.into_inner());
                if sent == 0 || sent - *last >= PROGRESS_STEP {
                    *last = sent;
                    emit(&DownloadEvent {
                        received: sent,
                        total,
                        ..event.clone()
                    });
                }
            };
            let result = async {
                let _permit = gate.acquire(|| concurrency(&app), &cancel).await?;
                // The switch may have been turned off while the file was queued.
                upload_server(&app.state::<AppState>(), session_id)?;
                upload(target.as_ref(), &local, &plan, replace, &cancel, &progress).await
            }
            .await;
            finish_transfer(&app, &event, result);
        });
    }
    Ok(ids)
}

/// Opens the native file picker, or consumes a single-use drop token captured
/// natively in Rust (local paths never come from the frontend), asks once
/// before replacing anything, then queues one transfer per file.
/// Returns the transfer ids; empty when the user cancels or the drop token expired.
#[tauri::command]
pub async fn sftp_upload(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    console: State<'_, Console>,
    session_id: u64,
    dir: String,
    drop_token: Option<String>,
) -> Result<Vec<u64>, FsErrorView> {
    require_full(&window).map_err(fs_view)?;
    let server = upload_server(&state, session_id).map_err(|e| e.view())?;
    let (fs, roots) = session_files(&state, session_id)?;
    let browser = console
        .roots
        .browser(session_id, fs.as_ref(), &roots)
        .await
        .map_err(|e| e.view())?;
    let resolved_dir = browser.resolve(&dir).await.map_err(|e| e.view())?.0;

    let picked: Vec<PathBuf> = match drop_token {
        Some(token) => take_pending_drop(&console, &token),
        None => {
            let target_label = format!("{}:{resolved_dir}", server.label);
            pick_files(
                &app,
                tr(&app, Text::UploadTo).replace("{target}", &target_label),
            )
            .await
        }
    };
    if picked.is_empty() {
        return Ok(Vec::new());
    }
    run_sftp_upload(&app, &state, &console, session_id, &resolved_dir, picked).await
}
