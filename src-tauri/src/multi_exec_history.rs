//! IPC side of the local multi-server command history (`multi-exec-history.json`).
//!
//! Every command goes through `ssh::require_full`, so a locked console refuses
//! reads and writes. Commands or outputs that look like they contain secrets
//! are never persisted; `last_skipped_secret` tells the UI to display a notice.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use pharos_core::config::save_config;
use pharos_core::ssh::multi_exec::ServerOutcome;
use pharos_core::ssh::multi_exec_history::{
    self, HISTORY_FILE, HistoryEntry, RecordStatus, clamp_retention_days, now_unix,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::AppState;
use crate::ssh::require_full;

pub struct MultiExecHistory {
    path: PathBuf,
    io_lock: Mutex<()>,
    next_seq: AtomicU64,
    last_skipped_secret: AtomicBool,
}

impl MultiExecHistory {
    pub fn new(config_dir: &std::path::Path) -> Self {
        Self {
            path: config_dir.join(HISTORY_FILE),
            io_lock: Mutex::new(()),
            next_seq: AtomicU64::new(1),
            last_skipped_secret: AtomicBool::new(false),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySnapshot {
    pub entries: Vec<HistoryEntry>,
    pub retention_days: u16,
    pub last_skipped_secret: bool,
}

fn retention_days(state: &AppState) -> u16 {
    state
        .config
        .lock()
        .map(|cfg| clamp_retention_days(cfg.multi_exec_history_days))
        .unwrap_or(multi_exec_history::DEFAULT_RETENTION_DAYS)
}

/// Called right after `ssh_multi_exec` finishes. Any I/O error is logged and
/// never fails the command results already collected from servers.
pub(crate) fn record_after_run(
    app: &AppHandle,
    command: &str,
    load_shell_config: bool,
    outcomes: &[(String, &ServerOutcome)],
) {
    let Some(history) = app.try_state::<MultiExecHistory>() else {
        return;
    };
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let days = retention_days(&state);
    let now = now_unix();
    let seq = history.next_seq.fetch_add(1, Ordering::Relaxed);
    let id = format!("{now}-{seq}");
    let Ok(_guard) = history.io_lock.lock() else {
        return;
    };
    match multi_exec_history::record_run(
        &history.path,
        command,
        load_shell_config,
        outcomes,
        days,
        now,
        id,
    ) {
        Ok(RecordStatus::SkippedSecret) => {
            history.last_skipped_secret.store(true, Ordering::SeqCst);
        }
        Ok(RecordStatus::Saved | RecordStatus::Disabled) => {
            history.last_skipped_secret.store(false, Ordering::SeqCst);
        }
        Err(err) => {
            eprintln!("Pharos: multi-exec history not saved: {err}");
        }
    }
}

#[tauri::command]
pub fn multi_exec_history_list(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    history: State<'_, MultiExecHistory>,
) -> Result<HistorySnapshot, String> {
    require_full(&window)?;
    let days = retention_days(&state);
    let _guard = history
        .io_lock
        .lock()
        .map_err(|_| "config_lock".to_string())?;
    let loaded = multi_exec_history::load(&history.path);
    let pruned = multi_exec_history::prune(loaded.clone(), days, now_unix());
    if pruned.len() != loaded.len() {
        let _ = multi_exec_history::save(&history.path, &pruned);
    }
    Ok(HistorySnapshot {
        entries: pruned,
        retention_days: days,
        last_skipped_secret: history.last_skipped_secret.load(Ordering::SeqCst),
    })
}

#[tauri::command]
pub fn multi_exec_history_set_retention(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    history: State<'_, MultiExecHistory>,
    days: u16,
) -> Result<HistorySnapshot, String> {
    require_full(&window)?;
    let clamped = clamp_retention_days(days);
    let saved = {
        let mut lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        let mut next = lock.clone();
        next.multi_exec_history_days = clamped;
        let normalized = save_config(&state.config_path, &next).map_err(|e| e.to_string())?;
        *lock = normalized.clone();
        normalized
    };
    let _ = app.emit("pharos://config", &saved);

    let _guard = history
        .io_lock
        .lock()
        .map_err(|_| "config_lock".to_string())?;
    let pruned =
        multi_exec_history::prune(multi_exec_history::load(&history.path), clamped, now_unix());
    multi_exec_history::save(&history.path, &pruned).map_err(|_| "config_io".to_string())?;
    if clamped == 0 {
        history.last_skipped_secret.store(false, Ordering::SeqCst);
    }
    Ok(HistorySnapshot {
        entries: pruned,
        retention_days: clamped,
        last_skipped_secret: history.last_skipped_secret.load(Ordering::SeqCst),
    })
}

#[tauri::command]
pub fn multi_exec_history_delete(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    history: State<'_, MultiExecHistory>,
    entry_id: String,
) -> Result<HistorySnapshot, String> {
    require_full(&window)?;
    let days = retention_days(&state);
    let _guard = history
        .io_lock
        .lock()
        .map_err(|_| "config_lock".to_string())?;
    let entries = multi_exec_history::delete_entry(&history.path, &entry_id, days, now_unix())
        .map_err(|_| "config_io".to_string())?;
    Ok(HistorySnapshot {
        entries,
        retention_days: days,
        last_skipped_secret: history.last_skipped_secret.load(Ordering::SeqCst),
    })
}

#[tauri::command]
pub fn multi_exec_history_clear(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    history: State<'_, MultiExecHistory>,
) -> Result<HistorySnapshot, String> {
    require_full(&window)?;
    let days = retention_days(&state);
    let _guard = history
        .io_lock
        .lock()
        .map_err(|_| "config_lock".to_string())?;
    multi_exec_history::clear(&history.path).map_err(|_| "config_io".to_string())?;
    history.last_skipped_secret.store(false, Ordering::SeqCst);
    Ok(HistorySnapshot {
        entries: Vec::new(),
        retention_days: days,
        last_skipped_secret: false,
    })
}
