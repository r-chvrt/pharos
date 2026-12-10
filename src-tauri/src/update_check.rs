//! Console commands of the opt-in update indicator. The check is started by the
//! interface only when the user enabled it; nothing is downloaded or installed.

use pharos_core::update_check::{LATEST_RELEASE_API, RELEASES_PAGE, UpdateStatus, check_latest};

use std::process::Stdio;

use crate::ssh::require_full;

#[tauri::command]
pub async fn check_for_update(window: tauri::WebviewWindow) -> Result<UpdateStatus, String> {
    require_full(&window)?;
    check_latest(LATEST_RELEASE_API, env!("CARGO_PKG_VERSION"))
        .await
        .map_err(|e| e.code().to_string())
}

/// Opens the fixed releases page in the default browser (no URL comes from the interface).
#[tauri::command]
pub fn open_release_page(window: tauri::WebviewWindow) -> Result<(), String> {
    require_full(&window)?;
    // Absolute path on Windows: a bare `explorer.exe` is searched first next to
    // the per-user (writable) install folder and in the current directory.
    #[cfg(target_os = "windows")]
    let mut command = {
        let windir = std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
        std::process::Command::new(windir.join("explorer.exe"))
    };
    #[cfg(not(target_os = "windows"))]
    let mut command = std::process::Command::new("xdg-open");
    let mut child = command
        .arg(RELEASES_PAGE)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "open_failed".to_string())?;
    // Reap the launcher so it does not linger as a zombie process.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
