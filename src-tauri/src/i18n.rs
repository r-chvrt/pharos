//! Native texts (tray menu). Interface texts live in the frontend dictionaries.

use pharos_core::models::{Language, Locale};
use tauri::menu::{Menu, MenuItem};
use tauri::{AppHandle, Manager, Runtime};

pub fn resolve(language: Language) -> Locale {
    language.resolve(sys_locale::get_locale().as_deref())
}

struct TrayLabels {
    open: &'static str,
    full: &'static str,
    widget: &'static str,
    settings: &'static str,
    refresh: &'static str,
    quit: &'static str,
}

fn tray_labels(locale: Locale) -> TrayLabels {
    match locale {
        Locale::Fr => TrayLabels {
            open: "Ouvrir Pharos",
            full: "Ouvrir le compagnon",
            widget: "Afficher / masquer le widget",
            settings: "Paramètres",
            refresh: "Rafraîchir maintenant",
            quit: "Quitter",
        },
        Locale::En => TrayLabels {
            open: "Open Pharos",
            full: "Open the companion",
            widget: "Show / hide the widget",
            settings: "Settings",
            refresh: "Refresh now",
            quit: "Quit",
        },
        Locale::Es => TrayLabels {
            open: "Abrir Pharos",
            full: "Abrir el panel rápido",
            widget: "Mostrar / ocultar el widget",
            settings: "Ajustes",
            refresh: "Actualizar ahora",
            quit: "Salir",
        },
    }
}

pub fn tray_menu<R: Runtime, M: Manager<R>>(app: &M, language: Language) -> tauri::Result<Menu<R>> {
    let labels = tray_labels(resolve(language));
    let items = [
        MenuItem::with_id(app, "open", labels.open, true, None::<&str>)?,
        MenuItem::with_id(app, "full", labels.full, true, None::<&str>)?,
        MenuItem::with_id(app, "widget", labels.widget, true, None::<&str>)?,
        MenuItem::with_id(app, "settings", labels.settings, true, None::<&str>)?,
        MenuItem::with_id(app, "refresh", labels.refresh, true, None::<&str>)?,
        MenuItem::with_id(app, "quit", labels.quit, true, None::<&str>)?,
    ];
    let refs: Vec<&dyn tauri::menu::IsMenuItem<R>> = items
        .iter()
        .map(|item| item as &dyn tauri::menu::IsMenuItem<R>)
        .collect();
    Menu::with_items(app, &refs)
}

/// Rebuilds the tray menu after a language change.
pub fn refresh_tray<R: Runtime>(app: &AppHandle<R>, tray_id: &str, language: Language) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(tray_id), tray_menu(app, language)) {
        let _ = tray.set_menu(Some(menu));
    }
}
