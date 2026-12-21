//! Settings export and import (JSON, YAML or plain `key = value` text).
//!
//! Secrets never leave the Windows Credential Manager: the files hold no
//! password, passphrase, token or key, and no `hasSecret` flag. An import
//! never grants an opt-in: root access, the root confirmation skip and
//! uploads are kept only when the same local server already has them, and the
//! global root settings are neither exported nor imported.

use serde::Deserialize;
use serde_json::{Map, Value};
use thiserror::Error;

use crate::config::{
    SecretStore, delete_source_in_config, upsert_source_in_config, validate_command_aliases,
    validate_server_groups,
};
use crate::models::{AppConfig, CommandAlias, ServerGroup, SourceConfig, SourceSaveInput};
use crate::ssh::{SshServerConfig, SshServerInput, delete_ssh_server, upsert_ssh_server};

pub const EXPORT_VERSION: u64 = 1;
pub const MAX_IMPORT_BYTES: usize = 1024 * 1024;
const MAX_TEXT_INDEX: usize = 10_000;
/// Global opt-ins that a file must never carry.
// The lock flag stays on this machine: its password hash lives in the local vault.
const NEVER_EXPORTED: [&str; 4] = [
    "sshServers",
    "dockerAllowRoot",
    "multiExecAllowRoot",
    "appLock",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportScope {
    Servers,
    App,
    All,
}

impl ExportScope {
    fn servers(self) -> bool {
        self != Self::App
    }
    fn app(self) -> bool {
        self != Self::Servers
    }
    fn name(self) -> &'static str {
        match self {
            Self::Servers => "servers",
            Self::App => "app",
            Self::All => "all",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Json,
    Yaml,
    Text,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::Text => "txt",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "yaml" | "yml" => Some(Self::Yaml),
            "txt" | "conf" => Some(Self::Text),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    /// Adds and updates; nothing local is removed.
    Merge,
    /// The file's lists replace the local ones (servers, sources, aliases).
    Replace,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigIoError {
    #[error("import_unreadable")]
    Unreadable,
    #[error("import_too_large")]
    TooLarge,
    #[error("import_invalid: {0}")]
    Invalid(String),
    #[error("export_failed")]
    ExportFailed,
    #[error("import_not_pharos")]
    NotPharosExport,
    #[error("import_no_servers")]
    NoServers,
    #[error("import_no_settings")]
    NoSettings,
}

fn invalid(detail: impl Into<String>) -> ConfigIoError {
    ConfigIoError::Invalid(detail.into())
}

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub servers: usize,
    pub sources: usize,
    pub aliases: usize,
    /// Root servers not already allowed on this PC: left out, to add by hand.
    pub skipped_root_servers: Vec<String>,
}

fn strip_has_secret(list: &mut Value) {
    if let Value::Array(items) = list {
        for item in items {
            if let Value::Object(map) = item {
                map.remove("hasSecret");
                map.remove("lastKnownPort");
                map.remove("lastKnownFingerprint");
            }
        }
    }
}

/// The document written to disk, before formatting.
pub fn export_document(cfg: &AppConfig, scope: ExportScope) -> Result<Value, ConfigIoError> {
    let mut doc = Map::new();
    doc.insert("pharos".into(), Value::from(EXPORT_VERSION));
    doc.insert("scope".into(), Value::from(scope.name()));
    if scope.servers() {
        let mut servers =
            serde_json::to_value(&cfg.ssh_servers).map_err(|_| ConfigIoError::ExportFailed)?;
        strip_has_secret(&mut servers);
        doc.insert("sshServers".into(), servers);
    }
    if scope.app() {
        let Value::Object(mut settings) =
            serde_json::to_value(cfg).map_err(|_| ConfigIoError::ExportFailed)?
        else {
            return Err(ConfigIoError::ExportFailed);
        };
        for key in NEVER_EXPORTED {
            settings.remove(key);
        }
        if let Some(sources) = settings.get_mut("sources") {
            strip_has_secret(sources);
        }
        doc.insert("settings".into(), Value::Object(settings));
    }
    Ok(Value::Object(doc))
}

pub fn render(doc: &Value, format: ExportFormat) -> Result<String, ConfigIoError> {
    match format {
        ExportFormat::Json => {
            serde_json::to_string_pretty(doc).map_err(|_| ConfigIoError::ExportFailed)
        }
        ExportFormat::Yaml => serde_norway::to_string(doc).map_err(|_| ConfigIoError::ExportFailed),
        ExportFormat::Text => {
            let mut out = String::from("# Pharos export: one JSON value per line, no secret.\n");
            flatten("", doc, &mut out);
            Ok(out)
        }
    }
}

pub fn parse(content: &str, format: ExportFormat) -> Result<Value, ConfigIoError> {
    if content.len() > MAX_IMPORT_BYTES {
        return Err(ConfigIoError::TooLarge);
    }
    let doc: Value = match format {
        ExportFormat::Json => serde_json::from_str(content).map_err(|e| invalid(e.to_string()))?,
        ExportFormat::Yaml => {
            serde_norway::from_str(content).map_err(|e| invalid(e.to_string()))?
        }
        ExportFormat::Text => unflatten(content)?,
    };
    if doc.get("pharos").and_then(Value::as_u64) != Some(EXPORT_VERSION) {
        return Err(ConfigIoError::NotPharosExport);
    }
    Ok(doc)
}

fn flatten(prefix: &str, value: &Value, out: &mut String) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (key, item) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&path, item, out);
            }
        }
        Value::Array(items) if !items.is_empty() => {
            for (index, item) in items.iter().enumerate() {
                flatten(&format!("{prefix}[{index}]"), item, out);
            }
        }
        leaf => out.push_str(&format!("{prefix} = {leaf}\n")),
    }
}

enum Segment {
    Key(String),
    Index(usize),
}

fn parse_path(path: &str) -> Result<Vec<Segment>, ConfigIoError> {
    let mut segments = Vec::new();
    for part in path.split('.') {
        let (name, mut rest) = part.split_at(part.find('[').unwrap_or(part.len()));
        let valid_name = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !valid_name {
            return Err(invalid(format!("bad path {path}")));
        }
        segments.push(Segment::Key(name.to_string()));
        while !rest.is_empty() {
            let close = rest
                .find(']')
                .filter(|_| rest.starts_with('['))
                .ok_or_else(|| invalid(format!("bad path {path}")))?;
            let index: usize = rest[1..close]
                .parse()
                .map_err(|_| invalid(format!("bad index {path}")))?;
            if index > MAX_TEXT_INDEX {
                return Err(invalid(format!("index too large {path}")));
            }
            segments.push(Segment::Index(index));
            rest = &rest[close + 1..];
        }
    }
    Ok(segments)
}

fn insert(root: &mut Value, path: &str, value: Value) -> Result<(), ConfigIoError> {
    let mut node = root;
    for segment in parse_path(path)? {
        node = match segment {
            Segment::Key(key) => {
                if node.is_null() {
                    *node = Value::Object(Map::new());
                }
                node.as_object_mut()
                    .ok_or_else(|| invalid(format!("inconsistent path {path}")))?
                    .entry(key)
                    .or_insert(Value::Null)
            }
            Segment::Index(index) => {
                if node.is_null() {
                    *node = Value::Array(Vec::new());
                }
                let items = node
                    .as_array_mut()
                    .ok_or_else(|| invalid(format!("inconsistent path {path}")))?;
                // Indices come in order: no gap, so no oversized allocation.
                if index == items.len() {
                    items.push(Value::Null);
                } else if index > items.len() {
                    return Err(invalid(format!("index out of order {path}")));
                }
                &mut items[index]
            }
        };
    }
    if !node.is_null() {
        return Err(invalid(format!("duplicate value {path}")));
    }
    *node = value;
    Ok(())
}

fn unflatten(text: &str) -> Result<Value, ConfigIoError> {
    let mut root = Value::Object(Map::new());
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (path, value) = line
            .split_once(" = ")
            .ok_or_else(|| invalid(format!("line {}: expected `path = value`", number + 1)))?;
        let value: Value = serde_json::from_str(value.trim())
            .map_err(|_| invalid(format!("line {}: JSON value expected", number + 1)))?;
        insert(&mut root, path.trim(), value)?;
    }
    Ok(root)
}

fn field<T: serde::de::DeserializeOwned>(value: &Value, what: &str) -> Result<T, ConfigIoError> {
    serde_json::from_value(value.clone()).map_err(|e| invalid(format!("{what}: {e}")))
}

/// Applies an import to `cfg` (a copy: the caller saves it, then publishes).
/// Secrets of updated entries are kept by the usual upsert rules.
pub fn apply_import(
    cfg: &mut AppConfig,
    doc: &Value,
    scope: ExportScope,
    mode: ImportMode,
    secrets: &dyn SecretStore,
) -> Result<ImportReport, ConfigIoError> {
    let mut report = ImportReport::default();
    if scope.servers() {
        let list = doc.get("sshServers").ok_or(ConfigIoError::NoServers)?;
        let servers: Vec<SshServerConfig> = field(list, "serveurs")?;
        import_servers(cfg, servers, mode, secrets, &mut report)?;
    }
    if scope.app() {
        let settings = doc
            .get("settings")
            .and_then(Value::as_object)
            .ok_or(ConfigIoError::NoSettings)?;
        import_settings(cfg, settings, mode, secrets, &mut report)?;
    }
    Ok(report)
}

fn import_servers(
    cfg: &mut AppConfig,
    servers: Vec<SshServerConfig>,
    mode: ImportMode,
    secrets: &dyn SecretStore,
    report: &mut ImportReport,
) -> Result<(), ConfigIoError> {
    let mut kept = Vec::new();
    for server in servers {
        let local = cfg.ssh_servers.iter().find(|s| s.id == server.id).cloned();
        let granted = |wanted: bool, local_has: fn(&SshServerConfig) -> bool| {
            wanted && local.as_ref().is_some_and(local_has)
        };
        let allow_root = granted(server.allow_root, |s| s.allow_root);
        if server.username == "root" && !allow_root {
            report.skipped_root_servers.push(server.label);
            if let Some(local) = &local {
                kept.push(local.id.clone());
            }
            continue;
        }
        let input = SshServerInput {
            id: local.as_ref().map(|s| s.id.clone()),
            label: server.label.clone(),
            host: server.host,
            prometheus_label: server.prometheus_label,
            port: Some(server.port),
            username: server.username,
            auth_method: server.auth_method,
            key_path: server.key_path,
            host_key_fingerprint: server.host_key_fingerprint,
            secret: None,
            clear_secret: false,
            sftp_roots: Some(server.sftp_roots),
            keepalive_sec: Some(server.keepalive_sec),
            allow_root,
            skip_root_confirm: granted(server.skip_root_confirm, |s| s.skip_root_confirm),
            allow_writes: granted(server.allow_writes, |s| s.allow_writes),
            // Imported ids may change: a jump chain is never imported, the
            // local one (if any) is kept and checked again at connection.
            jump_server_ids: None,
        };
        let saved = upsert_ssh_server(&mut cfg.ssh_servers, input, secrets)
            .map_err(|e| invalid(format!("{}: {e}", server.label)))?;
        kept.push(saved.id);
        report.servers += 1;
    }
    if mode == ImportMode::Replace {
        let removed: Vec<String> = cfg
            .ssh_servers
            .iter()
            .filter(|s| !kept.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        for id in removed {
            delete_ssh_server(&mut cfg.ssh_servers, &id, secrets)
                .map_err(|e| invalid(e.to_string()))?;
        }
    }
    Ok(())
}

fn import_settings(
    cfg: &mut AppConfig,
    settings: &Map<String, Value>,
    mode: ImportMode,
    secrets: &dyn SecretStore,
    report: &mut ImportReport,
) -> Result<(), ConfigIoError> {
    // Plain values: only the known keys, clamped again on save.
    if let Some(v) = settings.get("refreshIntervalSec") {
        cfg.refresh_interval_sec = field(v, "refreshIntervalSec")?;
    }
    if let Some(v) = settings.get("timeRange") {
        cfg.time_range = field(v, "timeRange")?;
    }
    if let Some(v) = settings.get("thresholds") {
        cfg.thresholds = field(v, "thresholds")?;
    }
    if let Some(v) = settings.get("widget") {
        cfg.widget = field(v, "widget")?;
    }
    if let Some(v) = settings.get("transferConcurrency") {
        cfg.transfer_concurrency = field(v, "transferConcurrency")?;
    }
    if let Some(v) = settings.get("language") {
        cfg.language = field(v, "language")?;
    }
    if let Some(v) = settings.get("multiExecHistoryDays") {
        cfg.multi_exec_history_days = field(v, "multiExecHistoryDays")?;
    }
    if let Some(v) = settings.get("sources") {
        let sources: Vec<SourceConfig> = field(v, "sources")?;
        let mut kept = Vec::new();
        for source in sources {
            let local = cfg.sources.iter().any(|s| s.id == source.id);
            let input = SourceSaveInput {
                id: local.then(|| source.id.clone()),
                name: source.name.clone(),
                url: source.url,
                enabled: source.enabled,
                auth_type: source.auth_type,
                username: source.username,
                secret: None,
                clear_secret: false,
                nodes: source.nodes,
            };
            let saved = upsert_source_in_config(cfg, input, secrets)
                .map_err(|e| invalid(format!("{}: {e}", source.name)))?;
            kept.push(saved.id);
            report.sources += 1;
        }
        if mode == ImportMode::Replace {
            let removed: Vec<String> = cfg
                .sources
                .iter()
                .filter(|s| !kept.contains(&s.id))
                .map(|s| s.id.clone())
                .collect();
            for id in removed {
                delete_source_in_config(cfg, &id, secrets).map_err(|e| invalid(e.to_string()))?;
            }
        }
    }
    if let Some(v) = settings.get("commandAliases") {
        let incoming: Vec<CommandAlias> = field(v, "commandAliases")?;
        report.aliases = incoming.len();
        let aliases = match mode {
            ImportMode::Replace => incoming,
            ImportMode::Merge => {
                let mut merged = cfg.command_aliases.clone();
                for alias in incoming {
                    match merged.iter_mut().find(|a| a.id == alias.id) {
                        Some(slot) => *slot = alias,
                        None => merged.push(alias),
                    }
                }
                merged
            }
        };
        validate_command_aliases(&aliases).map_err(invalid)?;
        cfg.command_aliases = aliases;
    }
    if let Some(v) = settings.get("serverGroups") {
        let incoming: Vec<ServerGroup> = field(v, "serverGroups")?;
        let groups = match mode {
            ImportMode::Replace => incoming,
            ImportMode::Merge => {
                let mut merged = cfg.server_groups.clone();
                for group in incoming {
                    match merged.iter_mut().find(|g| g.id == group.id) {
                        Some(slot) => *slot = group,
                        None => merged.push(group),
                    }
                }
                merged
            }
        };
        validate_server_groups(&groups).map_err(invalid)?;
        cfg.server_groups = groups;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MemorySecretStore as MemorySecrets;
    use crate::ssh::secret_key_for_ssh;

    const FP: &str = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    fn server(id: &str, username: &str) -> SshServerConfig {
        serde_json::from_value(serde_json::json!({
            "id": id, "label": id, "host": format!("{id}.lan"), "port": 22,
            "username": username, "authMethod": "key", "keyPath": "id_ed25519",
            "hostKeyFingerprint": FP, "hasSecret": true
        }))
        .unwrap()
    }

    fn sample() -> AppConfig {
        let mut root = server("box", "root");
        root.allow_root = true;
        root.skip_root_confirm = true;
        let mut cfg = AppConfig {
            ssh_servers: vec![server("arcturus", "deploy"), root],
            docker_allow_root: true,
            refresh_interval_sec: 30,
            app_lock: true,
            ..Default::default()
        };
        cfg.command_aliases = vec![CommandAlias {
            id: "up".into(),
            label: "Uptime".into(),
            command: "uptime".into(),
        }];
        cfg
    }

    #[test]
    fn exports_no_secret_flag_and_no_global_root_opt_in() {
        let doc = export_document(&sample(), ExportScope::All).unwrap();
        for format in [ExportFormat::Json, ExportFormat::Yaml, ExportFormat::Text] {
            let text = render(&doc, format).unwrap();
            assert!(!text.contains("hasSecret"), "{format:?}");
            assert!(!text.contains("dockerAllowRoot"), "{format:?}");
            assert!(!text.contains("multiExecAllowRoot"), "{format:?}");
            assert!(!text.contains("appLock"), "{format:?}");
            assert_eq!(parse(&text, format).unwrap(), doc, "{format:?} round trip");
        }
        let servers_only = export_document(&sample(), ExportScope::Servers).unwrap();
        assert!(servers_only.get("settings").is_none());
        let app_only = export_document(&sample(), ExportScope::App).unwrap();
        assert!(app_only.get("sshServers").is_none());
    }

    #[test]
    fn rejects_foreign_oversized_and_malformed_files() {
        assert_eq!(
            parse("{}", ExportFormat::Json).unwrap_err(),
            ConfigIoError::NotPharosExport
        );
        let huge = " ".repeat(MAX_IMPORT_BYTES + 1);
        assert_eq!(
            parse(&huge, ExportFormat::Json),
            Err(ConfigIoError::TooLarge)
        );
        for text in [
            "pharos = 1\nsshServers[1].id = \"x\"",
            "pharos = 1\npharos = 1",
            "pharos 1",
            "pharos = not-json",
            "a..b = 1",
        ] {
            assert!(
                matches!(
                    parse(text, ExportFormat::Text),
                    Err(ConfigIoError::Invalid(_))
                ),
                "{text}"
            );
        }
    }

    #[test]
    fn import_never_grants_root_or_uploads_and_keeps_local_secrets() {
        let secrets = MemorySecrets::default();
        secrets
            .set(&secret_key_for_ssh("arcturus"), "pass")
            .unwrap();
        let doc = export_document(&sample(), ExportScope::Servers).unwrap();

        // A fresh PC: the root server is left out, the other one has no secret.
        let mut fresh = AppConfig::default();
        let report = apply_import(
            &mut fresh,
            &doc,
            ExportScope::Servers,
            ImportMode::Merge,
            &secrets,
        )
        .unwrap();
        assert_eq!(report.servers, 1);
        assert_eq!(report.skipped_root_servers, vec!["box".to_string()]);
        assert_eq!(fresh.ssh_servers.len(), 1);
        assert!(!fresh.ssh_servers[0].has_secret);

        // The same PC: root kept as already granted, secret kept.
        let mut same = sample();
        let report = apply_import(
            &mut same,
            &doc,
            ExportScope::Servers,
            ImportMode::Merge,
            &secrets,
        )
        .unwrap();
        assert_eq!(report.servers, 2);
        assert!(same.ssh_servers[0].has_secret);
        assert!(same.ssh_servers[1].allow_root && same.ssh_servers[1].skip_root_confirm);

        // A file that asks for uploads on a server that does not allow them.
        let mut asks = doc.clone();
        asks["sshServers"][0]["allowWrites"] = Value::Bool(true);
        let mut local = sample();
        apply_import(
            &mut local,
            &asks,
            ExportScope::Servers,
            ImportMode::Merge,
            &secrets,
        )
        .unwrap();
        assert!(!local.ssh_servers[0].allow_writes);
    }

    #[test]
    fn an_imported_sheet_never_rejoins_the_chain_of_a_deleted_one() {
        let secrets = MemorySecrets::default();
        let mut cfg = sample();
        let mut target = server("interne", "deploy");
        target.jump_server_ids = vec!["arcturus".into()];
        cfg.ssh_servers.push(target);
        // The backup still holds the old jump sheet.
        let doc = export_document(&cfg, ExportScope::Servers).unwrap();

        crate::ssh::delete_ssh_server(&mut cfg.ssh_servers, "arcturus", &secrets).unwrap();
        let chain = |cfg: &AppConfig| {
            cfg.ssh_servers
                .iter()
                .find(|s| s.id == "interne")
                .unwrap()
                .jump_server_ids
                .clone()
        };
        assert!(chain(&cfg).is_empty());

        for mode in [ImportMode::Merge, ImportMode::Replace] {
            let mut restored = cfg.clone();
            apply_import(&mut restored, &doc, ExportScope::Servers, mode, &secrets).unwrap();
            assert!(
                restored.ssh_servers.iter().any(|s| s.id == "arcturus"),
                "the sheet is back with the same id"
            );
            assert!(chain(&restored).is_empty(), "but not in the chain");
        }
    }

    #[test]
    fn replace_removes_absent_entries_and_merge_keeps_them() {
        let secrets = MemorySecrets::default();
        let mut only_ares = sample();
        only_ares.ssh_servers.truncate(1);
        only_ares.command_aliases.clear();
        let doc = export_document(&only_ares, ExportScope::All).unwrap();

        let mut merged = sample();
        apply_import(
            &mut merged,
            &doc,
            ExportScope::All,
            ImportMode::Merge,
            &secrets,
        )
        .unwrap();
        assert_eq!(merged.ssh_servers.len(), 2);
        assert_eq!(merged.command_aliases.len(), 1);
        assert!(merged.docker_allow_root, "global root opt-in untouched");

        let mut replaced = sample();
        apply_import(
            &mut replaced,
            &doc,
            ExportScope::All,
            ImportMode::Replace,
            &secrets,
        )
        .unwrap();
        assert_eq!(replaced.ssh_servers.len(), 1);
        assert!(replaced.command_aliases.is_empty());
        assert!(replaced.docker_allow_root, "global root opt-in untouched");
        assert_eq!(replaced.refresh_interval_sec, 30);
    }

    #[test]
    fn invalid_aliases_in_a_file_are_refused() {
        let secrets = MemorySecrets::default();
        let mut doc = export_document(&sample(), ExportScope::App).unwrap();
        doc["settings"]["commandAliases"][0]["command"] = Value::from("sudo reboot");
        let mut cfg = sample();
        let err = apply_import(
            &mut cfg,
            &doc,
            ExportScope::App,
            ImportMode::Merge,
            &secrets,
        )
        .unwrap_err();
        assert_eq!(err, invalid("alias_command_sudo"));
    }

    #[test]
    fn formats_follow_the_file_extension() {
        assert_eq!(
            ExportFormat::from_extension("YML"),
            Some(ExportFormat::Yaml)
        );
        assert_eq!(
            ExportFormat::from_extension("txt"),
            Some(ExportFormat::Text)
        );
        assert_eq!(ExportFormat::from_extension("exe"), None);
    }

    #[test]
    fn export_omits_local_last_known_ssh_fields() {
        let mut cfg = sample();
        cfg.ssh_servers[0].last_known_port = Some(22);
        cfg.ssh_servers[0].last_known_fingerprint = Some(FP.into());
        let doc = export_document(&cfg, ExportScope::Servers).unwrap();
        let entry = &doc["sshServers"][0];
        assert!(entry.get("lastKnownPort").is_none());
        assert!(entry.get("lastKnownFingerprint").is_none());
    }
}
