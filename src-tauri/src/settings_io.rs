//! Settings export and import through native file dialogs: local paths never
//! come from the frontend, and no secret is ever written or read.

use std::path::PathBuf;

use pharos_core::config::save_config;
use pharos_core::config_io::{
    self, ConfigIoError, ExportFormat, ExportScope, ImportMode, ImportReport, MAX_IMPORT_BYTES,
};
use pharos_core::models::AppConfig;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

use crate::i18n::{tr, Text};
use crate::ssh::require_full;
use crate::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    config: AppConfig,
    report: ImportReport,
}

fn code(e: ConfigIoError) -> String {
    e.to_string()
}

#[tauri::command]
pub async fn export_settings(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    scope: ExportScope,
    format: ExportFormat,
) -> Result<Option<String>, String> {
    require_full(&window)?;
    let doc = {
        let cfg = state
            .config
            .lock()
            .map_err(|_| code(ConfigIoError::ExportFailed))?;
        config_io::export_document(&cfg, scope).map_err(code)?
    };
    let content = config_io::render(&doc, format).map_err(code)?;
    let ext = format.extension();
    let (tx, rx) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(tr(&app, Text::ExportSettings))
        .set_file_name(format!("pharos-export.{ext}"))
        .add_filter(ext.to_uppercase(), &[ext])
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.ok().flatten().and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    std::fs::write(&path, content).map_err(|_| code(ConfigIoError::ExportFailed))?;
    Ok(Some(path.display().to_string()))
}

#[tauri::command]
pub async fn import_settings(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    scope: ExportScope,
    mode: ImportMode,
) -> Result<Option<ImportResult>, String> {
    require_full(&window)?;
    let (tx, rx) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(tr(&app, Text::ImportSettings))
        .add_filter(
            tr(&app, Text::ExportFilter),
            &["json", "yaml", "yml", "txt", "conf"],
        )
        .pick_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path): Option<PathBuf> = rx.await.ok().flatten().and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    let format = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(ExportFormat::from_extension)
        .ok_or_else(|| code(ConfigIoError::Unreadable))?;
    let size = std::fs::metadata(&path).map_err(|_| code(ConfigIoError::Unreadable))?;
    if size.len() > MAX_IMPORT_BYTES as u64 {
        return Err(code(ConfigIoError::TooLarge));
    }
    let content = std::fs::read_to_string(&path).map_err(|_| code(ConfigIoError::Unreadable))?;
    let doc = config_io::parse(&content, format).map_err(code)?;
    let result = {
        let mut lock = state.config.lock().map_err(|_| "config_lock".to_string())?;
        // Work on a copy; memory is updated only once the file is written.
        let mut next = lock.clone();
        let report =
            config_io::apply_import(&mut next, &doc, scope, mode, &state.secrets).map_err(code)?;
        let saved = save_config(&state.config_path, &next).map_err(|e| e.to_string())?;
        *lock = saved.clone();
        ImportResult {
            config: saved,
            report,
        }
    };
    crate::i18n::refresh_tray(&app, crate::TRAY_ID, result.config.language);
    crate::apply_widget_window_state(&app, &result.config.widget);
    let _ = app.emit("pharos://config", &result.config);
    Ok(Some(result))
}
