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

/// Texts of native dialogs. `{name}`-style placeholders are filled by the caller.
#[derive(Clone, Copy)]
pub enum Text {
    SaveAs,
    ExistingFileTitle,
    ReplaceLocal,
    Replace,
    Cancel,
    UploadTo,
    ReplaceRemoteTitle,
    ReplaceRemoteOne,
    ReplaceRemoteMany,
    MoreFiles,
    ExportSettings,
    ImportSettings,
    ExportFilter,
}

pub fn text(locale: Locale, key: Text) -> &'static str {
    use Locale::{En, Es, Fr};
    match (key, locale) {
        (Text::SaveAs, Fr) => "Enregistrer sous",
        (Text::SaveAs, En) => "Save as",
        (Text::SaveAs, Es) => "Guardar como",
        (Text::ExistingFileTitle, Fr) => "Fichier existant",
        (Text::ExistingFileTitle, En) => "File already exists",
        (Text::ExistingFileTitle, Es) => "El archivo ya existe",
        (Text::ReplaceLocal, Fr) => "« {name} » existe déjà. Le remplacer ?",
        (Text::ReplaceLocal, En) => "\"{name}\" already exists. Replace it?",
        (Text::ReplaceLocal, Es) => "«{name}» ya existe. ¿Reemplazarlo?",
        (Text::Replace, Fr) => "Remplacer",
        (Text::Replace, En) => "Replace",
        (Text::Replace, Es) => "Reemplazar",
        (Text::Cancel, Fr) => "Annuler",
        (Text::Cancel, En) => "Cancel",
        (Text::Cancel, Es) => "Cancelar",
        (Text::UploadTo, Fr) => "Envoyer vers {target}",
        (Text::UploadTo, En) => "Upload to {target}",
        (Text::UploadTo, Es) => "Enviar a {target}",
        (Text::ReplaceRemoteTitle, Fr) => "Remplacer sur le serveur ?",
        (Text::ReplaceRemoteTitle, En) => "Replace on the server?",
        (Text::ReplaceRemoteTitle, Es) => "¿Reemplazar en el servidor?",
        (Text::ReplaceRemoteOne, Fr) => {
            "1 fichier existe déjà sur {server} dans {dir} :\n{names}\n\nLe remplacer ?"
        }
        (Text::ReplaceRemoteOne, En) => {
            "1 file already exists on {server} in {dir}:\n{names}\n\nReplace it?"
        }
        (Text::ReplaceRemoteOne, Es) => {
            "1 archivo ya existe en {server}, en {dir}:\n{names}\n\n¿Reemplazarlo?"
        }
        (Text::ReplaceRemoteMany, Fr) => {
            "{count} fichiers existent déjà sur {server} dans {dir} :\n{names}\n\nLes remplacer ?"
        }
        (Text::ReplaceRemoteMany, En) => {
            "{count} files already exist on {server} in {dir}:\n{names}\n\nReplace them?"
        }
        (Text::ReplaceRemoteMany, Es) => {
            "{count} archivos ya existen en {server}, en {dir}:\n{names}\n\n¿Reemplazarlos?"
        }
        (Text::MoreFiles, Fr) => "… et {count} autres",
        (Text::MoreFiles, En) => "… and {count} more",
        (Text::MoreFiles, Es) => "… y {count} más",
        (Text::ExportSettings, Fr) => "Exporter les paramètres",
        (Text::ExportSettings, En) => "Export settings",
        (Text::ExportSettings, Es) => "Exportar los ajustes",
        (Text::ImportSettings, Fr) => "Importer des paramètres",
        (Text::ImportSettings, En) => "Import settings",
        (Text::ImportSettings, Es) => "Importar ajustes",
        (Text::ExportFilter, Fr) => "Export Pharos",
        (Text::ExportFilter, En) => "Pharos export",
        (Text::ExportFilter, Es) => "Exportación de Pharos",
    }
}

/// Interface locale from the saved config.
pub fn app_locale(app: &AppHandle) -> Locale {
    let language = app
        .state::<crate::AppState>()
        .config
        .lock()
        .map(|cfg| cfg.language)
        .unwrap_or_default();
    resolve(language)
}

/// Native dialog text in the interface language.
pub fn tr(app: &AppHandle, key: Text) -> String {
    text(app_locale(app), key).to_string()
}
