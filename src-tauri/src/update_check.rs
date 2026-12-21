//! Console commands of the opt-in update indicator and of the in-app update.
//!
//! The check is started by the interface only when the user enabled it. A
//! package is downloaded only on request, from the latest stable GitHub release,
//! and kept only when its size and SHA-256 match the release `SHA256SUMS.txt`.
//! Installing needs a second click and checks the file again first.

use pharos_core::update_check::{LATEST_RELEASE_API, RELEASES_PAGE, UpdateStatus, check_latest};
use pharos_core::update_package::{
    PackageKind, PreparedUpdate, Source, UpdateLock, prepare_update, verify_file,
};

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ssh::require_full;

pub const UPDATE_PROGRESS_EVENT: &str = "pharos://update-progress";
const PROGRESS_STEP: u64 = 512 * 1024;

/// Package downloaded and verified in this session, waiting for the install click.
/// `busy` is held for the whole download or install, so a second click or a
/// second call made at the same time is refused with `update_busy`.
#[derive(Default)]
pub struct UpdateState {
    prepared: Mutex<Option<PreparedUpdate>>,
    busy: UpdateLock,
}

impl UpdateState {
    fn prepared(&self) -> Option<PreparedUpdate> {
        self.prepared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_prepared(&self, value: Option<PreparedUpdate>) {
        *self.prepared.lock().unwrap_or_else(|e| e.into_inner()) = value;
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    received: u64,
    total: u64,
}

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
    open_with_system(OsStr::new(RELEASES_PAGE))
}

/// Opens a page or a folder with the system opener.
fn open_with_system(target: &OsStr) -> Result<(), String> {
    // Absolute path on Windows: a bare `explorer.exe` is searched first next to
    // the per-user (writable) install folder and in the current directory.
    #[cfg(target_os = "windows")]
    let mut command = {
        let windir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        std::process::Command::new(windir.join("explorer.exe"))
    };
    #[cfg(not(target_os = "windows"))]
    let mut command = std::process::Command::new("xdg-open");
    let child = command
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "open_failed".to_string())?;
    reap(child);
    Ok(())
}

/// Waits for a launched process so it does not linger as a zombie.
fn reap(mut child: std::process::Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

/// Path of the running AppImage, only when Pharos really runs from one: the
/// `APPIMAGE` variable must name an existing `.AppImage` file and the binary
/// must run from the AppImage mount point.
#[cfg(target_os = "linux")]
fn running_appimage(app: &AppHandle) -> Option<PathBuf> {
    let path = PathBuf::from(app.env().appimage?);
    let is_appimage_name = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("AppImage"));
    let is_file = std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file());
    let mount = std::env::temp_dir().join(".mount_");
    let mount = mount.to_string_lossy();
    let mounted =
        std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().starts_with(mount.as_ref()));
    (path.is_absolute() && is_appimage_name && is_file && mounted).then_some(path)
}

/// Package matching the running installation.
fn running_kind(app: &AppHandle) -> Result<PackageKind, String> {
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        Ok(PackageKind::WindowsInstaller)
    }
    #[cfg(target_os = "linux")]
    {
        Ok(if running_appimage(app).is_some() {
            PackageKind::AppImage
        } else {
            PackageKind::Deb
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = app;
        Err("update_unsupported".to_string())
    }
}

/// Folder that receives the package: the Downloads folder for the `.deb`
/// (installed by the user with `apt`), the app cache otherwise.
fn download_folder(app: &AppHandle, kind: PackageKind) -> Result<PathBuf, String> {
    let cache = || {
        app.path()
            .app_cache_dir()
            .map(|dir| dir.join("updates"))
            .map_err(|_| "update_io".to_string())
    };
    match kind {
        PackageKind::Deb => match app.path().download_dir() {
            Ok(dir) if dir.is_dir() => Ok(dir),
            _ => cache(),
        },
        PackageKind::WindowsInstaller | PackageKind::AppImage => cache(),
    }
}

#[tauri::command]
pub fn update_package_kind(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<PackageKind, String> {
    require_full(&window)?;
    running_kind(&app)
}

/// Downloads the package of the latest stable release and keeps it only when
/// it matches the published checksum. Nothing is installed here.
#[tauri::command]
pub async fn download_update(
    window: tauri::WebviewWindow,
    app: AppHandle,
    state: State<'_, UpdateState>,
) -> Result<PreparedUpdate, String> {
    require_full(&window)?;
    let kind = running_kind(&app)?;
    let _busy = state.busy.try_acquire().map_err(|e| e.code().to_string())?;
    state.set_prepared(None);
    let dir = download_folder(&app, kind)?;
    let mut last = 0u64;
    let prepared = prepare_update(
        &Source::github(),
        env!("CARGO_PKG_VERSION"),
        kind,
        &dir,
        |received, total| {
            if received == total || received.saturating_sub(last) >= PROGRESS_STEP {
                last = received;
                let _ = window.emit(UPDATE_PROGRESS_EVENT, ProgressEvent { received, total });
            }
        },
    )
    .await
    .map_err(|e| e.code().to_string())?;
    state.set_prepared(Some(prepared.clone()));
    Ok(prepared)
}

/// Checks the prepared package again, then installs it: the Windows installer
/// is started and Pharos closes; the AppImage is replaced (the previous one is
/// kept as `<name>.old`) and Pharos restarts. The `.deb` stays manual.
#[tauri::command]
pub async fn install_update(
    window: tauri::WebviewWindow,
    app: AppHandle,
    state: State<'_, UpdateState>,
) -> Result<(), String> {
    require_full(&window)?;
    // Held until the function returns, on every error path too: two installs
    // can never run together, and a download cannot replace the file meanwhile.
    let _busy = state.busy.try_acquire().map_err(|e| e.code().to_string())?;
    let prepared = state
        .prepared()
        .ok_or_else(|| "update_not_ready".to_string())?;
    if prepared.kind == PackageKind::Deb {
        return Err("update_manual_install".to_string());
    }
    if prepared.kind != running_kind(&app)? {
        return Err("update_unsupported".to_string());
    }

    let checked = prepared.clone();
    let verified = tauri::async_runtime::spawn_blocking(move || {
        verify_file(&checked.path, checked.size, &checked.sha256)
    })
    .await
    .map_err(|_| "update_io".to_string())?;
    if let Err(err) = verified {
        state.set_prepared(None);
        let _ = std::fs::remove_file(&prepared.path);
        return Err(err.code().to_string());
    }

    match prepared.kind {
        PackageKind::WindowsInstaller => {
            start_installer(&prepared.path)?;
            // A click arriving before Pharos has closed finds nothing to install.
            state.set_prepared(None);
            app.exit(0);
            Ok(())
        }
        PackageKind::AppImage => install_appimage(&app, &prepared).await,
        PackageKind::Deb => Err("update_manual_install".to_string()),
    }
}

/// Replaces the running AppImage (the previous one stays as `<name>.old`) and restarts.
#[cfg(target_os = "linux")]
async fn install_appimage(app: &AppHandle, prepared: &PreparedUpdate) -> Result<(), String> {
    let target = running_appimage(app).ok_or_else(|| "update_unsupported".to_string())?;
    let source = prepared.path.clone();
    let (size, sha256) = (prepared.size, prepared.sha256.clone());
    tauri::async_runtime::spawn_blocking(move || {
        pharos_core::update_package::replace_appimage(&target, &source, size, &sha256)
    })
    .await
    .map_err(|_| "update_io".to_string())?
    .map_err(|e| e.code().to_string())?;
    let _ = std::fs::remove_file(&prepared.path);
    app.restart()
}

#[cfg(not(target_os = "linux"))]
async fn install_appimage(_app: &AppHandle, _prepared: &PreparedUpdate) -> Result<(), String> {
    Err("update_unsupported".to_string())
}

/// Starts the verified installer with its own window (no silent install).
fn start_installer(path: &Path) -> Result<(), String> {
    let child = std::process::Command::new(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "update_launch_failed".to_string())?;
    reap(child);
    Ok(())
}

/// Opens the folder of the prepared package (used for the `.deb`).
#[tauri::command]
pub fn open_update_folder(
    window: tauri::WebviewWindow,
    state: State<'_, UpdateState>,
) -> Result<(), String> {
    require_full(&window)?;
    let prepared = state
        .prepared()
        .ok_or_else(|| "update_not_ready".to_string())?;
    let folder = prepared
        .path
        .parent()
        .ok_or_else(|| "update_io".to_string())?;
    open_with_system(folder.as_os_str())
}
