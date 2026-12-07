//! IPC side of the optional console lock (see `pharos_core::app_lock`). The
//! hash lives in the system vault, the "password set" flag in the config; the
//! lock state lives in memory and starts locked whenever the flag is set.
//! Every console command goes through `ssh::require_full`, which refuses
//! while locked.

use std::time::Instant;

use pharos_core::app_lock::{self, AppLock, LockError};
use pharos_core::config::{save_config, SecretStore};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ssh::require_full;
use crate::AppState;

pub const LOCK_EVENT: &str = "pharos://lock";

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LockStatus {
    /// A password is set.
    pub enabled: bool,
    pub locked: bool,
}

fn stored_hash(state: &AppState) -> Result<Option<String>, String> {
    state
        .secrets
        .get(app_lock::SECRET_KEY)
        .map_err(|e| e.to_string())
}

/// The config flag, not the vault, says whether a password is set: an
/// unreadable vault must neither open the console nor hide that it is locked.
fn status(lock: &AppLock, state: &AppState) -> Result<LockStatus, String> {
    let enabled = state
        .config
        .lock()
        .map(|cfg| cfg.app_lock)
        .map_err(|_| "config_lock".to_string())?;
    Ok(LockStatus {
        enabled,
        locked: lock.is_locked(),
    })
}

fn save_flag(state: &AppState, enabled: bool) -> Result<(), String> {
    let mut cfg = state.config.lock().map_err(|_| "config_lock".to_string())?;
    let mut next = cfg.clone();
    next.app_lock = enabled;
    *cfg = save_config(&state.config_path, &next).map_err(|e| e.to_string())?;
    Ok(())
}

fn publish(app: &AppHandle, status: LockStatus) -> LockStatus {
    let _ = app.emit(LOCK_EVENT, status);
    status
}

pub(crate) fn ensure_unlocked(app: &AppHandle) -> Result<(), String> {
    if app.state::<AppLock>().is_locked() {
        Err("app_locked".to_string())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub fn app_lock_status(
    lock: State<'_, AppLock>,
    state: State<'_, AppState>,
) -> Result<LockStatus, String> {
    status(&lock, &state)
}

#[tauri::command]
pub fn app_lock_now(
    app: AppHandle,
    lock: State<'_, AppLock>,
    state: State<'_, AppState>,
) -> Result<LockStatus, String> {
    if !status(&lock, &state)?.enabled {
        return Err(LockError::NotSet.code());
    }
    lock.lock();
    Ok(publish(&app, status(&lock, &state)?))
}

#[tauri::command]
pub async fn app_unlock(
    app: AppHandle,
    lock: State<'_, AppLock>,
    state: State<'_, AppState>,
    password: String,
) -> Result<LockStatus, String> {
    let hash = stored_hash(&state)?;
    lock.check(&password, hash.as_deref(), Instant::now())
        .map_err(LockError::code)?;
    Ok(publish(&app, status(&lock, &state)?))
}

/// Sets, changes (`current` required) or removes (`new_password` = None) the password.
#[tauri::command]
pub async fn app_lock_set(
    app: AppHandle,
    window: tauri::WebviewWindow,
    lock: State<'_, AppLock>,
    state: State<'_, AppState>,
    current: Option<String>,
    new_password: Option<String>,
) -> Result<LockStatus, String> {
    require_full(&window)?;
    if status(&lock, &state)?.enabled {
        let hash = stored_hash(&state)?;
        lock.check(
            current.as_deref().unwrap_or(""),
            hash.as_deref(),
            Instant::now(),
        )
        .map_err(LockError::code)?;
    }
    match new_password {
        Some(password) => {
            let hash = app_lock::hash_password(&password).map_err(LockError::code)?;
            state
                .secrets
                .set(app_lock::SECRET_KEY, &hash)
                .map_err(|e| e.to_string())?;
            save_flag(&state, true)?;
        }
        None => {
            state
                .secrets
                .delete(app_lock::SECRET_KEY)
                .map_err(|e| e.to_string())?;
            save_flag(&state, false)?;
            lock.release();
        }
    }
    Ok(publish(&app, status(&lock, &state)?))
}
