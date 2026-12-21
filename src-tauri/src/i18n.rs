//! Native texts (tray menu). Interface texts live in the frontend dictionaries.

use pharos_core::models::{Language, Locale};
use tauri::menu::{Menu, MenuItem};
use tauri::{AppHandle, Manager, Runtime};

pub fn resolve(language: Language) -> Locale {
    language.resolve(sys_locale::get_locale().as_deref())
}

struct TrayLabels {
    open: &'static str,
    companion: &'static str,
    widget: &'static str,
    settings: &'static str,
    refresh: &'static str,
    quit: &'static str,
}

fn tray_labels(locale: Locale) -> TrayLabels {
    match locale {
        Locale::Fr => TrayLabels {
            open: "Ouvrir Pharos",
            companion: "Ouvrir le compagnon",
            widget: "Afficher / masquer le widget",
            settings: "Paramètres",
            refresh: "Rafraîchir maintenant",
            quit: "Quitter",
        },
        Locale::En => TrayLabels {
            open: "Open Pharos",
            companion: "Open the companion",
            widget: "Show / hide the widget",
            settings: "Settings",
            refresh: "Refresh now",
            quit: "Quit",
        },
        Locale::Es => TrayLabels {
            open: "Abrir Pharos",
            companion: "Abrir el panel rápido",
            widget: "Mostrar / ocultar el widget",
            settings: "Ajustes",
            refresh: "Actualizar ahora",
            quit: "Salir",
        },
        Locale::De => TrayLabels {
            open: "Pharos öffnen",
            companion: "Schnellübersicht öffnen",
            widget: "Widget ein- oder ausblenden",
            settings: "Einstellungen",
            refresh: "Jetzt aktualisieren",
            quit: "Beenden",
        },
        Locale::PtBr => TrayLabels {
            open: "Abrir o Pharos",
            companion: "Abrir o painel rápido",
            widget: "Mostrar ou ocultar o widget",
            settings: "Configurações",
            refresh: "Atualizar agora",
            quit: "Sair",
        },
        Locale::Nl => TrayLabels {
            open: "Pharos openen",
            companion: "Sneloverzicht openen",
            widget: "Widget tonen of verbergen",
            settings: "Instellingen",
            refresh: "Nu vernieuwen",
            quit: "Afsluiten",
        },
        Locale::It => TrayLabels {
            open: "Apri Pharos",
            companion: "Apri il pannello rapido",
            widget: "Mostra o nascondi il widget",
            settings: "Impostazioni",
            refresh: "Aggiorna ora",
            quit: "Esci",
        },
    }
}

pub fn tray_menu<R: Runtime, M: Manager<R>>(app: &M, language: Language) -> tauri::Result<Menu<R>> {
    let labels = tray_labels(resolve(language));
    let items = [
        MenuItem::with_id(app, "open", labels.open, true, None::<&str>)?,
        MenuItem::with_id(app, "companion", labels.companion, true, None::<&str>)?,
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
    ExportMultiExec,
    PlainTextFilter,
}

pub fn text(locale: Locale, key: Text) -> &'static str {
    use Locale::{De, En, Es, Fr, It, Nl, PtBr};
    match (key, locale) {
        (Text::SaveAs, Fr) => "Enregistrer sous",
        (Text::SaveAs, En) => "Save as",
        (Text::SaveAs, Es) => "Guardar como",
        (Text::SaveAs, De) => "Speichern unter",
        (Text::SaveAs, PtBr) => "Salvar como",
        (Text::SaveAs, Nl) => "Opslaan als",
        (Text::SaveAs, It) => "Salva con nome",
        (Text::ExistingFileTitle, Fr) => "Fichier existant",
        (Text::ExistingFileTitle, En) => "File already exists",
        (Text::ExistingFileTitle, Es) => "El archivo ya existe",
        (Text::ExistingFileTitle, De) => "Datei bereits vorhanden",
        (Text::ExistingFileTitle, PtBr) => "O arquivo já existe",
        (Text::ExistingFileTitle, Nl) => "Bestand bestaat al",
        (Text::ExistingFileTitle, It) => "Il file esiste già",
        (Text::ReplaceLocal, Fr) => "« {name} » existe déjà. Le remplacer ?",
        (Text::ReplaceLocal, En) => "\"{name}\" already exists. Replace it?",
        (Text::ReplaceLocal, Es) => "«{name}» ya existe. ¿Reemplazarlo?",
        (Text::ReplaceLocal, De) => "„{name}“ ist bereits vorhanden. Ersetzen?",
        (Text::ReplaceLocal, PtBr) => "“{name}” já existe. Substituir?",
        (Text::ReplaceLocal, Nl) => "‘{name}’ bestaat al. Vervangen?",
        (Text::ReplaceLocal, It) => "«{name}» esiste già. Sostituirlo?",
        (Text::Replace, Fr) => "Remplacer",
        (Text::Replace, En) => "Replace",
        (Text::Replace, Es) => "Reemplazar",
        (Text::Replace, De) => "Ersetzen",
        (Text::Replace, PtBr) => "Substituir",
        (Text::Replace, Nl) => "Vervangen",
        (Text::Replace, It) => "Sostituisci",
        (Text::Cancel, Fr) => "Annuler",
        (Text::Cancel, En) => "Cancel",
        (Text::Cancel, Es) => "Cancelar",
        (Text::Cancel, De) => "Abbrechen",
        (Text::Cancel, PtBr) => "Cancelar",
        (Text::Cancel, Nl) => "Annuleren",
        (Text::Cancel, It) => "Annulla",
        (Text::UploadTo, Fr) => "Envoyer vers {target}",
        (Text::UploadTo, En) => "Upload to {target}",
        (Text::UploadTo, Es) => "Enviar a {target}",
        (Text::UploadTo, De) => "Nach {target} hochladen",
        (Text::UploadTo, PtBr) => "Enviar para {target}",
        (Text::UploadTo, Nl) => "Uploaden naar {target}",
        (Text::UploadTo, It) => "Carica in {target}",
        (Text::ReplaceRemoteTitle, Fr) => "Remplacer sur le serveur ?",
        (Text::ReplaceRemoteTitle, En) => "Replace on the server?",
        (Text::ReplaceRemoteTitle, Es) => "¿Reemplazar en el servidor?",
        (Text::ReplaceRemoteTitle, De) => "Auf dem Server ersetzen?",
        (Text::ReplaceRemoteTitle, PtBr) => "Substituir no servidor?",
        (Text::ReplaceRemoteTitle, Nl) => "Vervangen op de server?",
        (Text::ReplaceRemoteTitle, It) => "Sostituire sul server?",
        (Text::ReplaceRemoteOne, Fr) => {
            "1 fichier existe déjà sur {server} dans {dir} :\n{names}\n\nLe remplacer ?"
        }
        (Text::ReplaceRemoteOne, En) => {
            "1 file already exists on {server} in {dir}:\n{names}\n\nReplace it?"
        }
        (Text::ReplaceRemoteOne, Es) => {
            "1 archivo ya existe en {server}, en {dir}:\n{names}\n\n¿Reemplazarlo?"
        }
        (Text::ReplaceRemoteOne, De) => {
            "Auf {server} ist unter {dir} bereits eine Datei vorhanden:\n{names}\n\nErsetzen?"
        }
        (Text::ReplaceRemoteOne, PtBr) => {
            "Já existe um arquivo em {server}, na pasta {dir}:\n{names}\n\nSubstituir?"
        }
        (Text::ReplaceRemoteOne, Nl) => {
            "Er bestaat al 1 bestand op {server} in {dir}:\n{names}\n\nVervangen?"
        }
        (Text::ReplaceRemoteOne, It) => {
            "Un file esiste già su {server}, in {dir}:\n{names}\n\nSostituirlo?"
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
        (Text::ReplaceRemoteMany, De) => {
            "Auf {server} sind unter {dir} bereits {count} Dateien vorhanden:\n{names}\n\nErsetzen?"
        }
        (Text::ReplaceRemoteMany, PtBr) => {
            "Já existem {count} arquivos em {server}, na pasta {dir}:\n{names}\n\nSubstituir?"
        }
        (Text::ReplaceRemoteMany, Nl) => {
            "Er bestaan al {count} bestanden op {server} in {dir}:\n{names}\n\nVervangen?"
        }
        (Text::ReplaceRemoteMany, It) => {
            "{count} file esistono già su {server}, in {dir}:\n{names}\n\nSostituirli?"
        }
        (Text::MoreFiles, Fr) => "… et {count} autres",
        (Text::MoreFiles, En) => "… and {count} more",
        (Text::MoreFiles, Es) => "… y {count} más",
        (Text::MoreFiles, De) => "… und {count} weitere",
        (Text::MoreFiles, PtBr) => "… e mais {count}",
        (Text::MoreFiles, Nl) => "… en nog {count}",
        (Text::MoreFiles, It) => "… e altri {count}",
        (Text::ExportSettings, Fr) => "Exporter les paramètres",
        (Text::ExportSettings, En) => "Export settings",
        (Text::ExportSettings, Es) => "Exportar los ajustes",
        (Text::ExportSettings, De) => "Einstellungen exportieren",
        (Text::ExportSettings, PtBr) => "Exportar configurações",
        (Text::ExportSettings, Nl) => "Instellingen exporteren",
        (Text::ExportSettings, It) => "Esporta le impostazioni",
        (Text::ImportSettings, Fr) => "Importer des paramètres",
        (Text::ImportSettings, En) => "Import settings",
        (Text::ImportSettings, Es) => "Importar ajustes",
        (Text::ImportSettings, De) => "Einstellungen importieren",
        (Text::ImportSettings, PtBr) => "Importar configurações",
        (Text::ImportSettings, Nl) => "Instellingen importeren",
        (Text::ImportSettings, It) => "Importa le impostazioni",
        (Text::ExportFilter, Fr) => "Export Pharos",
        (Text::ExportFilter, En) => "Pharos export",
        (Text::ExportFilter, Es) => "Exportación de Pharos",
        (Text::ExportFilter, De) => "Pharos-Export",
        (Text::ExportFilter, PtBr) => "Exportação do Pharos",
        (Text::ExportFilter, Nl) => "Pharos-export",
        (Text::ExportFilter, It) => "Esportazione di Pharos",
        (Text::ExportMultiExec, Fr) => "Exporter les résultats",
        (Text::ExportMultiExec, En) => "Export results",
        (Text::ExportMultiExec, Es) => "Exportar los resultados",
        (Text::ExportMultiExec, De) => "Ergebnisse exportieren",
        (Text::ExportMultiExec, PtBr) => "Exportar resultados",
        (Text::ExportMultiExec, Nl) => "Resultaten exporteren",
        (Text::ExportMultiExec, It) => "Esporta i risultati",
        (Text::PlainTextFilter, Fr) => "Fichier texte",
        (Text::PlainTextFilter, En) => "Text file",
        (Text::PlainTextFilter, Es) => "Archivo de texto",
        (Text::PlainTextFilter, De) => "Textdatei",
        (Text::PlainTextFilter, PtBr) => "Arquivo de texto",
        (Text::PlainTextFilter, Nl) => "Tekstbestand",
        (Text::PlainTextFilter, It) => "File di testo",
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
