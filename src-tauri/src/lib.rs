mod app_lock;
mod docker;
mod full_window;
mod i18n;
mod multi_exec_export;
mod multi_exec_history;
mod secrets;
mod server_metrics;
mod settings_io;
mod ssh;
mod update_check;

use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pharos_core::config::{
    can_reuse_stored_secret, delete_source_in_config, load_config_or_recover, save_config,
    secret_key_for_source, update_command_aliases, update_general_settings, update_server_groups,
    upsert_source_in_config, validate_source_url, SecretStore,
};
use pharos_core::health::evaluate_fleet_health;
use pharos_core::models::{
    AppConfig, AuthType, CommandAlias, FleetSnapshot, HealthStatus, Language, ServerGroup,
    SourceConfig, SourceSaveInput, SourceSnapshot, SourceTestResult, Thresholds, TimeRange,
    WidgetConfig,
};
use pharos_core::prometheus::PrometheusClient;
use secrets::PlatformSecretStore;
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Position as TauriPosition, Size,
    State, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_positioner::{Position, WindowExt};
use tokio::sync::{Mutex as AsyncMutex, Notify};

pub(crate) const TRAY_ID: &str = "pharos-tray";
const WIDGET_WINDOW_LABEL: &str = "widget";
const BLUR_DEBOUNCE: Duration = Duration::from_millis(250);
const WIDGET_MOVE_DEBOUNCE: Duration = Duration::from_millis(400);

const ICON_OK: &[u8] = include_bytes!("../icons/tray-ok.png");
const ICON_WARN: &[u8] = include_bytes!("../icons/tray-warn.png");
const ICON_ERROR: &[u8] = include_bytes!("../icons/tray-error.png");
const ICON_UNKNOWN: &[u8] = include_bytes!("../icons/tray-unknown.png");

pub(crate) struct AppState {
    config_path: PathBuf,
    config: Mutex<AppConfig>,
    /// True only after the user explicitly enabled or confirmed root Docker in this session.
    docker_root_confirmed: AtomicBool,
    startup_warning: Option<String>,
    snapshot: Mutex<FleetSnapshot>,
    secrets: PlatformSecretStore,
    prom: PrometheusClient,
    auto_hide_on_blur: AtomicBool,
    last_blur_at: Mutex<Option<Instant>>,
    widget_move_seq: Arc<AtomicU64>,
    refresh_lock: AsyncMutex<()>,
    refresh_wake: Arc<Notify>,
    ssh: pharos_core::ssh::session::SessionManager,
}

fn current_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn empty_fleet(range: TimeRange, language: Language) -> FleetSnapshot {
    let (status, summary) = evaluate_fleet_health(&[], i18n::resolve(language));
    FleetSnapshot {
        status,
        summary,
        time_range: range,
        fetched_at_unix: current_unix(),
        sources: Vec::new(),
    }
}

fn tray_icon_bytes(status: HealthStatus) -> &'static [u8] {
    match status {
        HealthStatus::Ok => ICON_OK,
        HealthStatus::Warning => ICON_WARN,
        HealthStatus::Critical | HealthStatus::Offline => ICON_ERROR,
        HealthStatus::Unknown => ICON_UNKNOWN,
    }
}

fn update_tray_visuals(app: &AppHandle, snapshot: &FleetSnapshot) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(img) = Image::from_bytes(tray_icon_bytes(snapshot.status)) {
            let _ = tray.set_icon(Some(img));
        }
        let _ = tray.set_tooltip(Some(&snapshot.summary));
    }
}

fn show_flyout(app: &AppHandle, position: Position) {
    if let Some(window) = app.get_webview_window("main") {
        if window.move_window_constrained(position).is_err() {
            let _ = window.move_window_constrained(Position::BottomRight);
        }
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn position_in_any_monitor(window: &tauri::WebviewWindow, x: i32, y: i32) -> bool {
    let Ok(monitors) = window.available_monitors() else {
        return false;
    };
    monitors.into_iter().any(|monitor| {
        let pos = monitor.position();
        let size = monitor.size();
        let right = pos.x.saturating_add(size.width as i32);
        let bottom = pos.y.saturating_add(size.height as i32);
        x >= pos.x && x < right && y >= pos.y && y < bottom
    })
}

fn should_create_startup_window(label: &str) -> bool {
    label != WIDGET_WINDOW_LABEL
}

fn next_widget_enabled_from_tray(window_exists: bool) -> bool {
    !window_exists
}

fn ensure_widget_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(window) = app.get_webview_window(WIDGET_WINDOW_LABEL) {
        return Some(window);
    }
    let win_cfg = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == WIDGET_WINDOW_LABEL)?;
    match WebviewWindowBuilder::from_config(app, win_cfg).and_then(|b| b.build()) {
        Ok(window) => Some(window),
        Err(error) => {
            eprintln!("Pharos: impossible de créer la fenêtre widget : {error}");
            None
        }
    }
}

pub(crate) fn apply_widget_window_state(app: &AppHandle, widget: &WidgetConfig) {
    if !widget.enabled {
        if let Some(state) = app.try_state::<AppState>() {
            state.widget_move_seq.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(window) = app.get_webview_window(WIDGET_WINDOW_LABEL) {
            let _ = window.destroy();
        }
        return;
    }

    let Some(window) = ensure_widget_window(app) else {
        return;
    };
    let _ = window.set_always_on_top(widget.always_on_top);
    let placed_at_saved = match (widget.x, widget.y) {
        (Some(x), Some(y)) if position_in_any_monitor(&window, x, y) => window
            .set_position(TauriPosition::Physical(PhysicalPosition::new(x, y)))
            .is_ok(),
        _ => false,
    };
    if !placed_at_saved && window.move_window_constrained(Position::TopRight).is_err() {
        let _ = window.move_window_constrained(Position::BottomRight);
    }
    let _ = window.show();
}

async fn run_refresh_cycle(app: &AppHandle) -> Result<FleetSnapshot, String> {
    let state = app.state::<AppState>();
    let _guard = state.refresh_lock.lock().await;

    let cfg = {
        let lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        lock.clone()
    };

    let enabled_sources: Vec<SourceConfig> =
        cfg.sources.iter().filter(|s| s.enabled).cloned().collect();

    let mut handles = Vec::with_capacity(enabled_sources.len());
    for source in enabled_sources {
        let secret = if source.has_secret {
            state
                .secrets
                .get(&secret_key_for_source(&source.id))
                .unwrap_or(None)
        } else {
            None
        };
        let prom = state.prom.clone();
        let range = cfg.time_range;
        let thresholds = cfg.thresholds.clone();
        handles.push(tokio::spawn(async move {
            prom.fetch_source(&source, secret.as_deref(), range, &thresholds, None)
                .await
        }));
    }

    let mut source_snapshots: Vec<SourceSnapshot> = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(snap) = handle.await {
            source_snapshots.push(snap);
        }
    }

    let (status, summary) = evaluate_fleet_health(&source_snapshots, i18n::resolve(cfg.language));
    let fleet = FleetSnapshot {
        status,
        summary,
        time_range: cfg.time_range,
        fetched_at_unix: current_unix(),
        sources: source_snapshots,
    };

    if let Ok(mut snap_lock) = state.snapshot.lock() {
        *snap_lock = fleet.clone();
    }
    update_tray_visuals(app, &fleet);
    let _ = app.emit("pharos://snapshot", &fleet);

    Ok(fleet)
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    let lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
    Ok(lock.clone())
}

#[tauri::command]
fn save_language(
    app: AppHandle,
    state: State<'_, AppState>,
    language: Language,
) -> Result<AppConfig, String> {
    let saved = {
        let mut lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        let mut next = lock.clone();
        next.language = language;
        let saved = save_config(&state.config_path, &next).map_err(|e| e.to_string())?;
        *lock = saved.clone();
        saved
    };
    i18n::refresh_tray(&app, TRAY_ID, saved.language);
    let _ = app.emit("pharos://config", &saved);
    // The tray tooltip and the summary follow the new language.
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = run_refresh_cycle(&handle).await;
    });
    Ok(saved)
}

#[tauri::command]
fn get_startup_warning(state: State<'_, AppState>) -> Option<String> {
    state.startup_warning.clone()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn save_general_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    refresh_interval_sec: u64,
    time_range: TimeRange,
    thresholds: Thresholds,
    docker_allow_root: Option<bool>,
    multi_exec_allow_root: Option<bool>,
) -> Result<AppConfig, String> {
    app_lock::ensure_unlocked(&app)?;
    let saved = {
        let mut lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        let normalized = update_general_settings(
            &state.config_path,
            &mut lock,
            refresh_interval_sec,
            time_range,
            thresholds,
            docker_allow_root,
            multi_exec_allow_root,
        )
        .map_err(|e| e.to_string())?;
        if let Some(allow) = docker_allow_root {
            state.docker_root_confirmed.store(allow, Ordering::SeqCst);
        }
        normalized
    };
    let _ = app.emit("pharos://config", &saved);
    let _ = run_refresh_cycle(&app).await;
    state.refresh_wake.notify_one();
    Ok(saved)
}

#[tauri::command]
fn save_command_aliases(
    app: AppHandle,
    state: State<'_, AppState>,
    aliases: Vec<CommandAlias>,
) -> Result<AppConfig, String> {
    app_lock::ensure_unlocked(&app)?;
    let saved = {
        let mut config = state.config.lock().map_err(|_| "config_lock".to_string())?;
        update_command_aliases(&state.config_path, &mut config, aliases)
            .map_err(|e| e.to_string())?
    };
    let _ = app.emit("pharos://config", &saved);
    Ok(saved)
}

#[tauri::command]
fn save_server_groups(
    app: AppHandle,
    state: State<'_, AppState>,
    groups: Vec<ServerGroup>,
) -> Result<AppConfig, String> {
    app_lock::ensure_unlocked(&app)?;
    let saved = {
        let mut config = state.config.lock().map_err(|_| "config_lock".to_string())?;
        update_server_groups(&state.config_path, &mut config, groups).map_err(|e| e.to_string())?
    };
    let _ = app.emit("pharos://config", &saved);
    Ok(saved)
}

#[tauri::command]
async fn upsert_source(
    app: AppHandle,
    state: State<'_, AppState>,
    input: SourceSaveInput,
) -> Result<AppConfig, String> {
    app_lock::ensure_unlocked(&app)?;
    let saved = {
        let mut lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        upsert_source_in_config(&mut lock, input, &state.secrets).map_err(|e| e.to_string())?;
        let normalized = save_config(&state.config_path, &lock).map_err(|e| e.to_string())?;
        *lock = normalized.clone();
        normalized
    };
    let _ = app.emit("pharos://config", &saved);
    let _ = run_refresh_cycle(&app).await;
    state.refresh_wake.notify_one();
    Ok(saved)
}

#[tauri::command]
async fn delete_source(
    app: AppHandle,
    state: State<'_, AppState>,
    source_id: String,
) -> Result<AppConfig, String> {
    app_lock::ensure_unlocked(&app)?;
    let saved = {
        let mut lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        delete_source_in_config(&mut lock, &source_id, &state.secrets)
            .map_err(|e| e.to_string())?;
        let normalized = save_config(&state.config_path, &lock).map_err(|e| e.to_string())?;
        *lock = normalized.clone();
        normalized
    };
    let _ = app.emit("pharos://config", &saved);
    let _ = run_refresh_cycle(&app).await;
    state.refresh_wake.notify_one();
    Ok(saved)
}

#[tauri::command]
async fn save_widget_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    mut widget: WidgetConfig,
) -> Result<AppConfig, String> {
    let saved = {
        let mut lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        if widget.x.is_none() {
            widget.x = lock.widget.x;
        }
        if widget.y.is_none() {
            widget.y = lock.widget.y;
        }
        lock.widget = widget;
        let normalized = save_config(&state.config_path, &lock).map_err(|e| e.to_string())?;
        *lock = normalized.clone();
        normalized
    };
    apply_widget_window_state(&app, &saved.widget);
    let _ = app.emit("pharos://config", &saved);
    Ok(saved)
}

#[tauri::command]
async fn reset_widget_position(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppConfig, String> {
    let saved = {
        let mut lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        lock.widget.x = None;
        lock.widget.y = None;
        let normalized = save_config(&state.config_path, &lock).map_err(|e| e.to_string())?;
        *lock = normalized.clone();
        normalized
    };
    apply_widget_window_state(&app, &saved.widget);
    let _ = app.emit("pharos://config", &saved);
    Ok(saved)
}

#[tauri::command]
fn resize_widget(app: AppHandle, width: f64, height: f64) {
    if let Some(window) = app.get_webview_window(WIDGET_WINDOW_LABEL) {
        let w = width.clamp(180.0, 440.0).round();
        let h = height.clamp(44.0, 560.0).round();
        let _ = window.set_size(Size::Logical(LogicalSize::new(w, h)));
    }
}

#[tauri::command]
fn open_flyout(app: AppHandle, open_settings: bool) {
    if open_settings {
        let _ = app.emit("pharos://open-settings", ());
    }
    show_flyout(&app, Position::TrayCenter);
}

#[tauri::command]
async fn test_source(
    state: State<'_, AppState>,
    source_id: Option<String>,
    url: String,
    auth_type: AuthType,
    username: Option<String>,
    secret: Option<String>,
) -> Result<SourceTestResult, String> {
    let provided_secret = secret
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let effective_secret = if auth_type == AuthType::None {
        None
    } else if provided_secret.is_some() {
        provided_secret
    } else if let Some(id) = source_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let allow_stored = validate_source_url(&url).ok().is_some_and(|normalized| {
            state
                .config
                .lock()
                .ok()
                .and_then(|cfg| {
                    cfg.sources
                        .iter()
                        .find(|s| s.id == id)
                        .map(|existing| can_reuse_stored_secret(existing, &normalized, auth_type))
                })
                .unwrap_or(false)
        });
        if allow_stored {
            state
                .secrets
                .get(&secret_key_for_source(id))
                .map_err(|e| e.to_string())?
        } else {
            None
        }
    } else {
        None
    };

    Ok(state
        .prom
        .discover_source(
            &url,
            auth_type,
            username.as_deref(),
            effective_secret.as_deref(),
        )
        .await)
}

#[tauri::command]
fn get_snapshot(state: State<'_, AppState>) -> Result<FleetSnapshot, String> {
    let lock = state
        .snapshot
        .lock()
        .map_err(|_| "snapshot_lock".to_string())?;
    Ok(lock.clone())
}

#[tauri::command]
async fn refresh_now(app: AppHandle) -> Result<FleetSnapshot, String> {
    run_refresh_cycle(&app).await
}

#[tauri::command]
fn get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable().map_err(|e| e.to_string())?;
    } else {
        launcher.disable().map_err(|e| e.to_string())?;
    }
    launcher.is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_auto_hide(state: State<'_, AppState>, enabled: bool) {
    state.auto_hide_on_blur.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

#[tauri::command]
fn return_to_companion(app: AppHandle) {
    if let Some(window) = app.get_webview_window("full") {
        let _ = window.hide();
    }
    show_flyout(&app, Position::TrayCenter);
}

#[tauri::command]
fn quit_pharos(app: AppHandle) {
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_positioner::init())
        // Used from Rust only (save dialog); no dialog permission is granted to the frontend.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .setup(|app| {
            // Refresh existing Windows login entries so upgrades gain the tray-only flag.
            #[cfg(windows)]
            if app.autolaunch().is_enabled().unwrap_or(false) {
                if let Err(error) = app.autolaunch().enable() {
                    eprintln!("Pharos: could not update autostart: {error}");
                }
            }

            let config_dir = app.path().app_config_dir()?;
            let config_path = config_dir.join("config.json");
            let load_outcome = load_config_or_recover(&config_path);
            if let Some(ref warning) = load_outcome.warning {
                eprintln!("Pharos: {warning}");
            }
            let config = load_outcome.config;
            let startup_warning = load_outcome.warning;
            let has_startup_warning = startup_warning.is_some();
            let initial_widget = config.widget.clone();
            let initial_language = config.language;
            let initial_snapshot = empty_fleet(config.time_range, config.language);
            let refresh_wake = Arc::new(Notify::new());

            app.manage(ssh::Console::default());
            app.manage(pharos_core::app_lock::AppLock::new(config.app_lock));
            app.manage(multi_exec_history::MultiExecHistory::new(&config_dir));
            app.manage(AppState {
                config_path,
                config: Mutex::new(config),
                docker_root_confirmed: AtomicBool::new(false),
                startup_warning,
                snapshot: Mutex::new(initial_snapshot.clone()),
                secrets: PlatformSecretStore::new(),
                prom: PrometheusClient::new(),
                auto_hide_on_blur: AtomicBool::new(true),
                last_blur_at: Mutex::new(None),
                widget_move_seq: Arc::new(AtomicU64::new(0)),
                refresh_lock: AsyncMutex::new(()),
                refresh_wake: Arc::clone(&refresh_wake),
                ssh: pharos_core::ssh::session::SessionManager::new(Arc::new(
                    pharos_core::ssh::russh_transport::RusshTransport,
                )),
            });

            // Create windows only after AppState is managed so early frontend invoke() calls never race.
            // The widget window is created lazily only when widget.enabled is true.
            let window_configs = app.config().app.windows.clone();
            for win_cfg in &window_configs {
                if !should_create_startup_window(&win_cfg.label) {
                    continue;
                }
                WebviewWindowBuilder::from_config(app.handle(), win_cfg)?.build()?;
            }
            full_window::restore(app.handle(), &config_dir);

            let tray_menu = i18n::tray_menu(app, initial_language)?;

            let initial_icon = Image::from_bytes(ICON_UNKNOWN)?;
            TrayIconBuilder::with_id(TRAY_ID)
                .icon(initial_icon)
                .tooltip(&initial_snapshot.summary)
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => {
                        ssh::show_full_window(app);
                    }
                    "full" => {
                        show_flyout(app, Position::TrayCenter);
                    }
                    "widget" => {
                        let state = app.state::<AppState>();
                        let next_enabled = next_widget_enabled_from_tray(
                            app.get_webview_window(WIDGET_WINDOW_LABEL).is_some(),
                        );
                        let next_cfg = state.config.lock().ok().and_then(|mut lock| {
                            lock.widget.enabled = next_enabled;
                            save_config(&state.config_path, &lock)
                                .ok()
                                .inspect(|saved| {
                                    *lock = saved.clone();
                                })
                        });
                        if let Some(saved) = next_cfg {
                            let _ = app.emit("pharos://config", &saved);
                            let handle = app.clone();
                            let widget = saved.widget.clone();
                            tauri::async_runtime::spawn(async move {
                                apply_widget_window_state(&handle, &widget);
                            });
                        }
                    }
                    "settings" => {
                        ssh::show_full_window(app);
                        let _ = app.emit("pharos://open-settings", ());
                    }
                    "refresh" => {
                        let handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = run_refresh_cycle(&handle).await;
                        });
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    let app = tray.app_handle();
                    tauri_plugin_positioner::on_tray_event(app, &event);

                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(window) = app.get_webview_window("main") {
                            let state = app.state::<AppState>();
                            let recently_blurred = state
                                .last_blur_at
                                .lock()
                                .ok()
                                .and_then(|g| *g)
                                .is_some_and(|t| t.elapsed() < BLUR_DEBOUNCE);

                            if recently_blurred {
                                return;
                            }

                            if window.is_visible().unwrap_or(false) {
                                let _ = window.hide();
                            } else {
                                show_flyout(app, Position::TrayCenter);
                            }
                        }
                    }
                })
                .build(app)?;

            let bg_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let _ = run_refresh_cycle(&bg_handle).await;
                loop {
                    let interval_secs = {
                        let state = bg_handle.state::<AppState>();
                        state
                            .config
                            .lock()
                            .map(|c| c.refresh_interval_sec)
                            .unwrap_or(15)
                    };
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(interval_secs)) => {
                            let _ = run_refresh_cycle(&bg_handle).await;
                        }
                        _ = refresh_wake.notified() => {}
                    }
                }
            });

            let started_at_login = std::env::args_os().any(|arg| arg == "--autostart");
            if initial_widget.enabled && !started_at_login {
                apply_widget_window_state(app.handle(), &initial_widget);
            }

            if !started_at_login {
                ssh::show_full_window(app.handle());
                if has_startup_warning {
                    let _ = app.emit("pharos://open-settings", ());
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| match window.label() {
            "main" => match event {
                WindowEvent::Focused(false) => {
                    let Some(state) = window.app_handle().try_state::<AppState>() else {
                        return;
                    };
                    if state.auto_hide_on_blur.load(Ordering::Relaxed) {
                        if let Ok(mut blur_guard) = state.last_blur_at.lock() {
                            *blur_guard = Some(Instant::now());
                        }
                        let _ = window.hide();
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                _ => {}
            },
            "widget" => match event {
                WindowEvent::Moved(pos) => {
                    let app = window.app_handle().clone();
                    let Some(state) = app.try_state::<AppState>() else {
                        return;
                    };
                    let should_save = state
                        .config
                        .lock()
                        .map(|c| c.widget.enabled && !c.widget.locked)
                        .unwrap_or(false);
                    if !should_save {
                        return;
                    }
                    let seq_ref = Arc::clone(&state.widget_move_seq);
                    let ticket = seq_ref.fetch_add(1, Ordering::Relaxed) + 1;
                    let (x, y) = (pos.x, pos.y);
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(WIDGET_MOVE_DEBOUNCE).await;
                        if seq_ref.load(Ordering::Relaxed) != ticket {
                            return;
                        }
                        let Some(st) = app.try_state::<AppState>() else {
                            return;
                        };
                        let updated = st.config.lock().ok().and_then(|mut lock| {
                            if !lock.widget.enabled || lock.widget.locked {
                                return None;
                            }
                            lock.widget.x = Some(x);
                            lock.widget.y = Some(y);
                            save_config(&st.config_path, &lock).ok().inspect(|saved| {
                                *lock = saved.clone();
                            })
                        });
                        if let Some(saved) = updated {
                            let _ = app.emit("pharos://config", &saved);
                        }
                    });
                }
                WindowEvent::CloseRequested { .. } => {
                    let app = window.app_handle();
                    let Some(state) = app.try_state::<AppState>() else {
                        return;
                    };
                    state.widget_move_seq.fetch_add(1, Ordering::Relaxed);
                    let updated = state.config.lock().ok().and_then(|mut lock| {
                        lock.widget.enabled = false;
                        save_config(&state.config_path, &lock)
                            .ok()
                            .inspect(|saved| {
                                *lock = saved.clone();
                            })
                    });
                    if let Some(saved) = updated {
                        let _ = app.emit("pharos://config", &saved);
                    }
                }
                _ => {}
            },
            "full" => {
                full_window::on_event(window, event);
                if let WindowEvent::DragDrop(drop_event) = event {
                    ssh::on_full_drag_drop(window, drop_event);
                }
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.emit("pharos://full-close-request", ());
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            get_startup_warning,
            save_general_settings,
            save_language,
            save_command_aliases,
            save_server_groups,
            settings_io::export_settings,
            settings_io::import_settings,
            multi_exec_export::export_multi_exec_results,
            update_check::check_for_update,
            update_check::open_release_page,
            upsert_source,
            delete_source,
            save_widget_settings,
            reset_widget_position,
            resize_widget,
            open_flyout,
            test_source,
            get_snapshot,
            refresh_now,
            get_autostart,
            set_autostart,
            set_auto_hide,
            hide_window,
            return_to_companion,
            quit_pharos,
            ssh::open_full_window,
            ssh::list_ssh_keys,
            ssh::read_ssh_config_candidates,
            ssh::upsert_ssh_server,
            ssh::delete_ssh_server,
            ssh::trust_ssh_host_key,
            ssh::test_ssh_server,
            ssh::ssh_open,
            ssh::ssh_write,
            ssh::ssh_resize,
            ssh::ssh_close,
            ssh::ssh_docker_ps,
            ssh::ssh_docker_logs,
            ssh::ssh_docker_action,
            ssh::ssh_multi_exec,
            multi_exec_history::multi_exec_history_list,
            multi_exec_history::multi_exec_history_set_retention,
            multi_exec_history::multi_exec_history_delete,
            multi_exec_history::multi_exec_history_clear,
            app_lock::app_lock_status,
            app_lock::app_lock_now,
            app_lock::app_unlock,
            app_lock::app_lock_set,
            ssh::ssh_sudo_available,
            ssh::ssh_sudo_exec,
            ssh::sftp_roots,
            ssh::sftp_list,
            ssh::sftp_download,
            ssh::sftp_read_text,
            ssh::sftp_cancel,
            ssh::ssh_root_challenge,
            ssh::set_transfer_concurrency,
            ssh::sftp_upload,
            docker::docker_snapshot,
            server_metrics::server_metrics
        ])
        .run(tauri::generate_context!())
        .expect("error while running Pharos");
}

#[cfg(test)]
mod tests {
    use super::{next_widget_enabled_from_tray, should_create_startup_window};

    #[test]
    fn startup_window_loop_skips_widget() {
        assert!(should_create_startup_window("main"));
        assert!(should_create_startup_window("full"));
        assert!(!should_create_startup_window("widget"));
    }

    #[test]
    fn tray_toggle_follows_actual_widget_window_presence() {
        assert!(next_widget_enabled_from_tray(false));
        assert!(!next_widget_enabled_from_tray(true));
    }
}
