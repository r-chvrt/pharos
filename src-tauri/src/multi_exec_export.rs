//! Export of multi-server command results to a user-chosen `.txt` file through
//! a native save dialog. Paths never come from the frontend.

use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

use crate::i18n::{Text, tr};
use crate::ssh::require_full;

const MAX_MULTI_EXEC_EXPORT_BYTES: usize = 16 * 1024 * 1024;

/// Sanitizes a suggested `.txt` filename so it never carries path separators or control chars.
pub(crate) fn sanitize_txt_filename(suggested: &str) -> String {
    let cleaned: String = suggested
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(80)
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if trimmed.is_empty() {
        "pharos.txt".to_string()
    } else if trimmed.ends_with(".txt") {
        trimmed.to_string()
    } else {
        format!("{trimmed}.txt")
    }
}

#[tauri::command]
pub async fn export_multi_exec_results(
    app: AppHandle,
    window: tauri::WebviewWindow,
    content: String,
    suggested_name: String,
) -> Result<Option<String>, String> {
    require_full(&window)?;
    if content.len() > MAX_MULTI_EXEC_EXPORT_BYTES {
        return Err("too_large".to_string());
    }
    let file_name = sanitize_txt_filename(&suggested_name);
    let (tx, rx) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(tr(&app, Text::ExportMultiExec))
        .set_file_name(file_name)
        .add_filter(tr(&app, Text::PlainTextFilter), &["txt"])
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.ok().flatten().and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    std::fs::write(&path, content).map_err(|_| "export_failed".to_string())?;
    Ok(Some(path.display().to_string()))
}
