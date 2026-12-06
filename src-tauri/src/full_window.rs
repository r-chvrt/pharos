//! Restores and remembers the size, position and maximized state of the full window.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use pharos_core::window_geometry::{self, SavedGeometry, WorkArea};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Window, WindowEvent};

const LABEL: &str = "full";
const FILE: &str = "full-window.json";
/// Lets a move, resize or maximize settle before reading the window.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

struct State {
    path: PathBuf,
    // Maximizing a hidden window would show it: done when it first gets the focus.
    maximize_on_show: AtomicBool,
    save_ticket: AtomicU64,
}

/// Call once, after the windows are built. A failure leaves the configured defaults.
pub fn restore(app: &AppHandle, config_dir: &Path) {
    let path = config_dir.join(FILE);
    let maximized = apply(app, window_geometry::load(&path)).unwrap_or(false);
    app.manage(State {
        path,
        maximize_on_show: AtomicBool::new(maximized),
        save_ticket: AtomicU64::new(0),
    });
}

/// Returns whether the window has to be maximized.
fn apply(app: &AppHandle, saved: Option<SavedGeometry>) -> Option<bool> {
    let window = app.get_webview_window(LABEL)?;
    let monitors = window.available_monitors().ok()?;
    let primary = window.primary_monitor().ok().flatten();
    let primary = monitors
        .iter()
        .position(|m| {
            primary
                .as_ref()
                .is_some_and(|p| p.position() == m.position())
        })
        .unwrap_or(0);
    let areas: Vec<WorkArea> = monitors
        .iter()
        .map(|monitor| {
            let area = monitor.work_area();
            WorkArea {
                x: area.position.x,
                y: area.position.y,
                width: area.size.width,
                height: area.size.height,
                scale: monitor.scale_factor(),
            }
        })
        .collect();
    let (outer, inner) = (window.outer_size().ok()?, window.inner_size().ok()?);
    let scale = window.scale_factor().ok()?;
    let frame = (
        f64::from(outer.width.saturating_sub(inner.width)) / scale,
        f64::from(outer.height.saturating_sub(inner.height)) / scale,
    );
    let placement = window_geometry::place(saved, &areas, primary, frame)?;

    let min = LogicalSize::new(placement.min_width, placement.min_height);
    let _ = window.set_min_size(Some(min));
    // Position first: entering a monitor with another DPI rescales the window.
    let _ = window.set_position(PhysicalPosition::new(placement.x, placement.y));
    let _ = window.set_size(PhysicalSize::new(placement.width, placement.height));
    Some(placement.maximized)
}

fn save_now(window: &Window) {
    let Some(state) = window.try_state::<State>() else {
        return;
    };
    // Hidden or minimized windows report positions that must not be remembered.
    if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(true) {
        return;
    }
    let (Ok(position), Ok(size), Ok(scale), Ok(maximized)) = (
        window.outer_position(),
        window.inner_size(),
        window.scale_factor(),
        window.is_maximized(),
    ) else {
        return;
    };
    let size = size.to_logical::<f64>(scale);
    let current = SavedGeometry {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
        maximized,
    };
    let geometry = window_geometry::remember(window_geometry::load(&state.path), current);
    if let Err(err) = window_geometry::save(&state.path, &geometry) {
        eprintln!("Pharos: géométrie de la console non enregistrée : {err}");
    }
}

pub fn on_event(window: &Window, event: &WindowEvent) {
    let Some(state) = window.try_state::<State>() else {
        return;
    };
    match event {
        WindowEvent::Focused(true) => {
            if state.maximize_on_show.swap(false, Ordering::Relaxed) {
                let _ = window.maximize();
            }
        }
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            let ticket = state.save_ticket.fetch_add(1, Ordering::Relaxed) + 1;
            let window = window.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SAVE_DEBOUNCE).await;
                let latest = window
                    .try_state::<State>()
                    .is_some_and(|s| s.save_ticket.load(Ordering::Relaxed) == ticket);
                if latest {
                    save_now(&window);
                }
            });
        }
        WindowEvent::CloseRequested { .. } => save_now(window),
        _ => {}
    }
}
