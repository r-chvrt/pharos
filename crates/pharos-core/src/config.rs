use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;
use url::Url;

use crate::models::{
    AppConfig, AuthType, CommandAlias, MAX_REFRESH_INTERVAL_SEC, MIN_REFRESH_INTERVAL_SEC,
    NodeDisplayConfig, ServerGroup, SourceConfig, SourceSaveInput, Thresholds, TimeRange,
};
use crate::ssh::multi_exec::{MultiExecError, validate_command};

static SOURCE_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_COMMAND_ALIASES: usize = 50;
const MAX_SERVER_GROUPS: usize = 50;
const MAX_SERVER_GROUP_NAME_LEN: usize = 60;
const MAX_ALIAS_LABEL_LEN: usize = 60;

/// Displayed as `code` or `code: detail`: the interface translates the code
/// (`errors.<code>`) and shows the detail as is.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The payload is the reason code (`url_empty`, `url_scheme`…).
    #[error("{0}")]
    InvalidUrl(&'static str),
    #[error("source_name_required")]
    EmptyName,
    #[error("basic_username_required")]
    MissingUsername,
    #[error("config_io: {0}")]
    Io(#[from] std::io::Error),
    #[error("config_json: {0}")]
    Json(#[from] serde_json::Error),
    /// The payload is a stable error code.
    #[error("{0}")]
    Invalid(String),
    #[error("secret_store: {0}")]
    SecretStore(String),
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, ConfigError>;
    fn set(&self, key: &str, secret: &str) -> Result<(), ConfigError>;
    fn delete(&self, key: &str) -> Result<(), ConfigError>;
}

#[derive(Debug, Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<String, String>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, ConfigError> {
        let guard = self
            .entries
            .lock()
            .map_err(|_| ConfigError::SecretStore("poisoned lock".to_string()))?;
        Ok(guard.get(key).cloned())
    }

    fn set(&self, key: &str, secret: &str) -> Result<(), ConfigError> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ConfigError::SecretStore("poisoned lock".to_string()))?;
        guard.insert(key.to_string(), secret.to_string());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), ConfigError> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ConfigError::SecretStore("poisoned lock".to_string()))?;
        guard.remove(key);
        Ok(())
    }
}

pub fn secret_key_for_source(source_id: &str) -> String {
    format!("source:{source_id}")
}

pub fn validate_source_url(raw: &str) -> Result<String, ConfigError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::InvalidUrl("url_empty"));
    }
    let parsed = Url::parse(trimmed).map_err(|_| ConfigError::InvalidUrl("url_parse"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return Err(ConfigError::InvalidUrl("url_scheme")),
    }
    if !parsed.has_host() {
        return Err(ConfigError::InvalidUrl("url_host_missing"));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ConfigError::InvalidUrl("url_credentials"));
    }
    if parsed.query().is_some()
        || parsed.fragment().is_some()
        || trimmed.contains('?')
        || trimmed.contains('#')
    {
        return Err(ConfigError::InvalidUrl("url_query"));
    }
    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

pub fn clamp_config(mut cfg: AppConfig) -> AppConfig {
    cfg.refresh_interval_sec = cfg
        .refresh_interval_sec
        .clamp(MIN_REFRESH_INTERVAL_SEC, MAX_REFRESH_INTERVAL_SEC);
    cfg.thresholds = normalize_thresholds(cfg.thresholds);
    cfg.widget.selected_nodes = cfg.widget.selected_nodes.map(|list| {
        let mut out = Vec::new();
        for raw in list {
            let trimmed = raw.trim().to_string();
            if !trimmed.is_empty() && !out.contains(&trimmed) {
                out.push(trimmed);
            }
        }
        out
    });
    cfg.transfer_concurrency = crate::ssh::transfer::clamp_concurrency(cfg.transfer_concurrency);
    cfg.multi_exec_history_days =
        crate::ssh::multi_exec_history::clamp_retention_days(cfg.multi_exec_history_days);
    cfg
}

fn normalize_thresholds(mut t: Thresholds) -> Thresholds {
    t.cpu_warn = t.cpu_warn.clamp(1.0, 99.0);
    t.cpu_crit = t.cpu_crit.clamp(t.cpu_warn, 100.0);
    t.memory_warn = t.memory_warn.clamp(1.0, 99.0);
    t.memory_crit = t.memory_crit.clamp(t.memory_warn, 100.0);
    t.disk_warn = t.disk_warn.clamp(1.0, 99.0);
    t.disk_crit = t.disk_crit.clamp(t.disk_warn, 100.0);
    t
}

pub fn load_config(path: &Path) -> Result<AppConfig, ConfigError> {
    if !path.exists() {
        return Ok(AppConfig::default());
    }
    let raw = fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok(AppConfig::default());
    }
    let cfg: AppConfig = serde_json::from_str(&raw)?;
    Ok(clamp_config(cfg))
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConfigLoadOutcome {
    pub config: AppConfig,
    pub warning: Option<String>,
}

fn backup_corrupt_config(path: &Path) -> Result<String, std::io::Error> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    let ts = crate::now_unix();
    for attempt in 0u32..100 {
        let backup_name = if attempt == 0 {
            format!("{file_name}.corrupt-{ts}")
        } else {
            format!("{file_name}.corrupt-{ts}-{attempt}")
        };
        let backup_path = path.with_file_name(&backup_name);
        if !backup_path.exists() {
            fs::rename(path, &backup_path)?;
            return Ok(backup_name);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no free backup name",
    ))
}

pub fn load_config_or_recover(path: &Path) -> ConfigLoadOutcome {
    match load_config(path) {
        Ok(config) => ConfigLoadOutcome {
            config,
            warning: None,
        },
        Err(err) => {
            // `code: detail`, translated by the interface.
            let warning = if path.exists() {
                match backup_corrupt_config(path) {
                    Ok(backup_name) => format!("config_recovered: {backup_name} ({err})"),
                    Err(backup_err) => format!("config_backup_failed: {err} / {backup_err}"),
                }
            } else {
                format!("config_load_failed: {err}")
            };
            ConfigLoadOutcome {
                config: AppConfig::default(),
                warning: Some(warning),
            }
        }
    }
}

pub fn save_config(path: &Path, cfg: &AppConfig) -> Result<AppConfig, ConfigError> {
    let normalized = clamp_config(cfg.clone());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let payload = serde_json::to_string_pretty(&normalized)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp"));
    let mut tmp = fs::File::create(&tmp_path)?;
    tmp.write_all(payload.as_bytes())?;
    // Without this, a power cut after the rename can leave an empty file.
    tmp.sync_all()?;
    drop(tmp);
    fs::rename(&tmp_path, path)?;
    Ok(normalized)
}

/// Applies `change` to a copy, writes the config file, and updates `current` in
/// memory only once the file is written. An error from `change` writes nothing.
pub fn update_config<T>(
    path: &Path,
    current: &mut AppConfig,
    change: impl FnOnce(&mut AppConfig) -> Result<T, ConfigError>,
) -> Result<AppConfig, ConfigError> {
    let mut candidate = current.clone();
    change(&mut candidate)?;
    let saved = save_config(path, &candidate)?;
    *current = saved.clone();
    Ok(saved)
}

/// General settings of the Monitoring and Security tabs (`None` keeps a switch).
pub fn update_general_settings(
    path: &Path,
    current: &mut AppConfig,
    refresh_interval_sec: u64,
    time_range: TimeRange,
    thresholds: Thresholds,
    docker_allow_root: Option<bool>,
    multi_exec_allow_root: Option<bool>,
) -> Result<AppConfig, ConfigError> {
    update_config(path, current, |cfg| {
        cfg.refresh_interval_sec = refresh_interval_sec;
        cfg.time_range = time_range;
        cfg.thresholds = thresholds;
        if let Some(allow) = docker_allow_root {
            cfg.docker_allow_root = allow;
        }
        if let Some(allow) = multi_exec_allow_root {
            cfg.multi_exec_allow_root = allow;
        }
        Ok(())
    })
}

pub(crate) fn validate_command_aliases(aliases: &[CommandAlias]) -> Result<(), &'static str> {
    if aliases.len() > MAX_COMMAND_ALIASES {
        return Err("alias_too_many");
    }

    let mut ids = HashSet::with_capacity(aliases.len());
    for alias in aliases {
        let label = alias.label.trim();
        if label.is_empty() {
            return Err("alias_label_empty");
        }
        if label.chars().count() > MAX_ALIAS_LABEL_LEN {
            return Err("alias_label_too_long");
        }
        // Check before trimming so a trailing line break is also rejected.
        if alias.command.contains(['\n', '\r', '\0']) {
            return Err("alias_command_multi_line");
        }
        validate_command(&alias.command).map_err(|error| match error {
            MultiExecError::EmptyCommand => "alias_command_empty",
            MultiExecError::CommandTooLong => "alias_command_too_long",
            MultiExecError::MultiLine => "alias_command_multi_line",
            MultiExecError::SudoRefused => "alias_command_sudo",
            MultiExecError::NoTarget | MultiExecError::TooManyTargets => {
                unreachable!("command validation does not select targets")
            }
        })?;
        if !ids.insert(alias.id.as_str()) {
            return Err("alias_duplicate_id");
        }
    }
    Ok(())
}

pub fn update_command_aliases(
    path: &Path,
    current: &mut AppConfig,
    mut aliases: Vec<CommandAlias>,
) -> Result<AppConfig, ConfigError> {
    validate_command_aliases(&aliases).map_err(|code| ConfigError::Invalid(code.to_owned()))?;
    for alias in &mut aliases {
        alias.label = alias.label.trim().to_owned();
        alias.command = alias.command.trim().to_owned();
    }

    update_config(path, current, |cfg| {
        cfg.command_aliases = aliases;
        Ok(())
    })
}

pub(crate) fn validate_server_groups(groups: &[ServerGroup]) -> Result<(), &'static str> {
    if groups.len() > MAX_SERVER_GROUPS {
        return Err("group_too_many");
    }

    let mut ids = HashSet::with_capacity(groups.len());
    for group in groups {
        if group.id.trim().is_empty() {
            return Err("group_invalid_id");
        }
        let name = group.name.trim();
        if name.is_empty() {
            return Err("group_name_empty");
        }
        if name.chars().count() > MAX_SERVER_GROUP_NAME_LEN {
            return Err("group_name_too_long");
        }
        if !ids.insert(group.id.as_str()) {
            return Err("group_duplicate_id");
        }
    }
    Ok(())
}

pub fn update_server_groups(
    path: &Path,
    current: &mut AppConfig,
    mut groups: Vec<ServerGroup>,
) -> Result<AppConfig, ConfigError> {
    validate_server_groups(&groups).map_err(|code| ConfigError::Invalid(code.to_owned()))?;
    for group in &mut groups {
        group.name = group.name.trim().to_owned();
        let mut seen = HashSet::new();
        group.server_ids.retain(|id| seen.insert(id.clone()));
    }

    update_config(path, current, |cfg| {
        cfg.server_groups = groups;
        Ok(())
    })
}

fn generate_source_id(name: &str, existing: &[SourceConfig]) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    let prefix = if slug.is_empty() { "source" } else { slug };
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    loop {
        let seq = SOURCE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = format!("{prefix}-{millis:x}-{seq}");
        if !existing.iter().any(|s| s.id == candidate) {
            return candidate;
        }
    }
}

fn sanitize_nodes(nodes: Vec<NodeDisplayConfig>) -> Vec<NodeDisplayConfig> {
    let mut out = Vec::new();
    for node in nodes {
        let instance = node.instance.trim().to_string();
        if instance.is_empty()
            || out
                .iter()
                .any(|n: &NodeDisplayConfig| n.instance == instance)
        {
            continue;
        }
        let alias = node
            .alias
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty());
        out.push(NodeDisplayConfig {
            instance,
            alias,
            hidden: node.hidden,
            hide_network: node.hide_network,
            alerts: node.alerts,
        });
    }
    out
}

pub fn can_reuse_stored_secret(
    existing: &SourceConfig,
    candidate_normalized_url: &str,
    candidate_auth_type: AuthType,
) -> bool {
    existing.has_secret
        && existing.url == candidate_normalized_url
        && existing.auth_type == candidate_auth_type
}

pub fn upsert_source_in_config(
    cfg: &mut AppConfig,
    input: SourceSaveInput,
    secrets: &dyn SecretStore,
) -> Result<SourceConfig, ConfigError> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(ConfigError::EmptyName);
    }
    let normalized_url = validate_source_url(&input.url)?;
    let username = input
        .username
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty());
    if input.auth_type == AuthType::Basic && username.is_none() {
        return Err(ConfigError::MissingUsername);
    }

    let existing_idx = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .and_then(|id| cfg.sources.iter().position(|s| s.id == id));

    let source_id = match existing_idx {
        Some(idx) => cfg.sources[idx].id.clone(),
        None => generate_source_id(&name, &cfg.sources),
    };
    let secret_key = secret_key_for_source(&source_id);

    let prev_has_secret = existing_idx.is_some_and(|idx| cfg.sources[idx].has_secret);
    let can_reuse = existing_idx.is_some_and(|idx| {
        can_reuse_stored_secret(&cfg.sources[idx], &normalized_url, input.auth_type)
    });
    let trimmed_secret = input
        .secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let has_secret = if input.auth_type == AuthType::None || input.clear_secret {
        secrets.delete(&secret_key)?;
        false
    } else if let Some(secret_val) = trimmed_secret {
        secrets.set(&secret_key, &secret_val)?;
        true
    } else if can_reuse {
        true
    } else {
        if prev_has_secret {
            secrets.delete(&secret_key)?;
        }
        false
    };

    let saved = SourceConfig {
        id: source_id,
        name,
        url: normalized_url,
        enabled: input.enabled,
        auth_type: input.auth_type,
        username: if input.auth_type == AuthType::Basic {
            username
        } else {
            None
        },
        has_secret,
        nodes: sanitize_nodes(input.nodes),
    };

    match existing_idx {
        Some(idx) => cfg.sources[idx] = saved.clone(),
        None => cfg.sources.push(saved.clone()),
    }

    Ok(saved)
}

pub fn delete_source_in_config(
    cfg: &mut AppConfig,
    source_id: &str,
    secrets: &dyn SecretStore,
) -> Result<bool, ConfigError> {
    let before = cfg.sources.len();
    cfg.sources.retain(|s| s.id != source_id);
    let removed = cfg.sources.len() < before;
    if removed {
        secrets.delete(&secret_key_for_source(source_id))?;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{TimeRange, WidgetConfig, WidgetMode};

    #[test]
    fn url_validation_accepts_http_and_strips_trailing_slash() {
        assert_eq!(
            validate_source_url("  http://192.168.50.10:9090/  ").unwrap(),
            "http://192.168.50.10:9090"
        );
        assert_eq!(
            validate_source_url("https://prom.lan.local/prom///").unwrap(),
            "https://prom.lan.local/prom"
        );
    }

    #[test]
    fn url_validation_rejects_bad_schemes_and_embedded_credentials() {
        assert!(validate_source_url("").is_err());
        assert!(validate_source_url("ftp://192.168.50.10:9090").is_err());
        assert!(validate_source_url("http://user:pass@192.168.50.10:9090").is_err());
        assert!(validate_source_url("not-a-url").is_err());
    }

    #[test]
    fn url_validation_rejects_query_and_fragment() {
        assert!(validate_source_url("http://192.168.50.10:9090?foo=bar").is_err());
        assert!(validate_source_url("http://192.168.50.10:9090?").is_err());
        assert!(validate_source_url("https://prom.lan.local/prom#section").is_err());
        assert!(validate_source_url("https://prom.lan.local/prom#").is_err());
    }

    #[test]
    fn upsert_clears_secret_when_url_or_auth_type_changes_without_new_secret() {
        let mut cfg = AppConfig::default();
        let store = MemorySecretStore::new();

        let created = upsert_source_in_config(
            &mut cfg,
            SourceSaveInput {
                id: None,
                name: "LAN".to_string(),
                url: "http://10.0.0.2:9090".to_string(),
                enabled: true,
                auth_type: AuthType::Bearer,
                username: None,
                secret: Some("tok-orig".to_string()),
                clear_secret: false,
                nodes: Vec::new(),
            },
            &store,
        )
        .unwrap();
        assert!(created.has_secret);
        assert!(can_reuse_stored_secret(
            &created,
            "http://10.0.0.2:9090",
            AuthType::Bearer
        ));
        assert!(!can_reuse_stored_secret(
            &created,
            "http://10.0.0.99:9090",
            AuthType::Bearer
        ));
        assert!(!can_reuse_stored_secret(
            &created,
            "http://10.0.0.2:9090",
            AuthType::Basic
        ));

        let url_changed_no_secret = upsert_source_in_config(
            &mut cfg,
            SourceSaveInput {
                id: Some(created.id.clone()),
                name: "LAN Moved".to_string(),
                url: "http://10.0.0.99:9090".to_string(),
                enabled: true,
                auth_type: AuthType::Bearer,
                username: None,
                secret: None,
                clear_secret: false,
                nodes: Vec::new(),
            },
            &store,
        )
        .unwrap();
        assert!(!url_changed_no_secret.has_secret);
        assert_eq!(
            store.get(&secret_key_for_source(&created.id)).unwrap(),
            None
        );

        let url_changed_with_new_secret = upsert_source_in_config(
            &mut cfg,
            SourceSaveInput {
                id: Some(created.id.clone()),
                name: "LAN Moved".to_string(),
                url: "http://10.0.0.100:9090".to_string(),
                enabled: true,
                auth_type: AuthType::Bearer,
                username: None,
                secret: Some("tok-new".to_string()),
                clear_secret: false,
                nodes: Vec::new(),
            },
            &store,
        )
        .unwrap();
        assert!(url_changed_with_new_secret.has_secret);
        assert_eq!(
            store.get(&secret_key_for_source(&created.id)).unwrap(),
            Some("tok-new".to_string())
        );

        let auth_changed_no_secret = upsert_source_in_config(
            &mut cfg,
            SourceSaveInput {
                id: Some(created.id.clone()),
                name: "LAN Basic".to_string(),
                url: "http://10.0.0.100:9090".to_string(),
                enabled: true,
                auth_type: AuthType::Basic,
                username: Some("reader".to_string()),
                secret: None,
                clear_secret: false,
                nodes: Vec::new(),
            },
            &store,
        )
        .unwrap();
        assert!(!auth_changed_no_secret.has_secret);
        assert_eq!(
            store.get(&secret_key_for_source(&created.id)).unwrap(),
            None
        );
    }

    #[test]
    fn load_config_or_recover_backs_up_invalid_json_without_overwriting() {
        let dir = std::env::temp_dir().join(format!(
            "pharos-corrupt-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        fs::write(&path, "{invalid").unwrap();

        let outcome = load_config_or_recover(&path);
        assert_eq!(outcome.config, AppConfig::default());
        assert!(outcome.warning.is_some());
        assert!(!path.exists());

        let backups: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with("config.json.corrupt-"))
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(backups[0].path()).unwrap(), "{invalid");

        save_config(&path, &outcome.config).unwrap();
        assert!(path.exists());
        assert_eq!(fs::read_to_string(backups[0].path()).unwrap(), "{invalid");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_roundtrip_and_clamping() {
        let dir = std::env::temp_dir().join(format!(
            "pharos-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("config.json");

        let mut cfg = AppConfig {
            refresh_interval_sec: 1,
            time_range: TimeRange::H6,
            ..Default::default()
        };
        let store = MemorySecretStore::new();
        let saved_src = upsert_source_in_config(
            &mut cfg,
            SourceSaveInput {
                id: None,
                name: "Prometheus LAN".to_string(),
                url: "http://192.168.50.50:9090/".to_string(),
                enabled: true,
                auth_type: AuthType::Bearer,
                username: None,
                secret: Some("tok-123".to_string()),
                clear_secret: false,
                nodes: vec![NodeDisplayConfig {
                    instance: "arcturus:9100".to_string(),
                    alias: Some("Arcturus".to_string()),
                    hidden: false,
                    hide_network: false,
                    alerts: true,
                }],
            },
            &store,
        )
        .unwrap();

        let written = save_config(&path, &cfg).unwrap();
        assert_eq!(written.refresh_interval_sec, MIN_REFRESH_INTERVAL_SEC);

        let loaded = load_config(&path).unwrap();
        assert_eq!(loaded, written);
        assert_eq!(
            store.get(&secret_key_for_source(&saved_src.id)).unwrap(),
            Some("tok-123".to_string())
        );

        assert!(delete_source_in_config(&mut cfg, &saved_src.id, &store).unwrap());
        assert_eq!(
            store.get(&secret_key_for_source(&saved_src.id)).unwrap(),
            None
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn upsert_keeps_existing_secret_when_input_empty_and_clears_when_requested() {
        let mut cfg = AppConfig::default();
        let store = MemorySecretStore::new();

        let first = upsert_source_in_config(
            &mut cfg,
            SourceSaveInput {
                id: None,
                name: "LAN".to_string(),
                url: "http://10.0.0.2:9090".to_string(),
                enabled: true,
                auth_type: AuthType::Basic,
                username: Some("reader".to_string()),
                secret: Some("secret-1".to_string()),
                clear_secret: false,
                nodes: Vec::new(),
            },
            &store,
        )
        .unwrap();
        assert!(first.has_secret);

        let second = upsert_source_in_config(
            &mut cfg,
            SourceSaveInput {
                id: Some(first.id.clone()),
                name: "LAN Updated".to_string(),
                url: "http://10.0.0.2:9090".to_string(),
                enabled: true,
                auth_type: AuthType::Basic,
                username: Some("reader".to_string()),
                secret: None,
                clear_secret: false,
                nodes: Vec::new(),
            },
            &store,
        )
        .unwrap();
        assert!(second.has_secret);
        assert_eq!(
            store.get(&secret_key_for_source(&first.id)).unwrap(),
            Some("secret-1".to_string())
        );

        let third = upsert_source_in_config(
            &mut cfg,
            SourceSaveInput {
                id: Some(first.id.clone()),
                name: "LAN Updated".to_string(),
                url: "http://10.0.0.2:9090".to_string(),
                enabled: true,
                auth_type: AuthType::None,
                username: None,
                secret: None,
                clear_secret: false,
                nodes: Vec::new(),
            },
            &store,
        )
        .unwrap();
        assert!(!third.has_secret);
        assert_eq!(store.get(&secret_key_for_source(&first.id)).unwrap(), None);
    }

    #[test]
    fn legacy_config_without_widget_field_uses_defaults() {
        let legacy_json = r#"{
            "sources": [],
            "refreshIntervalSec": 15,
            "timeRange": "1h"
        }"#;
        let parsed: AppConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.widget, WidgetConfig::default());
        assert!(!parsed.widget.enabled);
        assert_eq!(parsed.widget.mode, WidgetMode::Light);
        assert!(parsed.widget.show_cpu);
        assert!(parsed.widget.show_memory);
        assert!(parsed.widget.show_disk);
        assert!(parsed.widget.always_on_top);
        assert!(!parsed.widget.locked);
        assert_eq!(parsed.widget.selected_nodes, None);
    }

    #[test]
    fn widget_config_roundtrip_and_sanitizes_selected_nodes() {
        let cfg = AppConfig {
            widget: WidgetConfig {
                enabled: true,
                mode: WidgetMode::Metrics,
                show_cpu: true,
                show_memory: false,
                show_disk: true,
                always_on_top: false,
                locked: true,
                selected_nodes: Some(vec![
                    " lan:arcturus ".to_string(),
                    "".to_string(),
                    "lan:arcturus".to_string(),
                    "lan:srv-alpha".to_string(),
                ]),
                x: Some(1420),
                y: Some(40),
            },
            ..Default::default()
        };
        let clamped = clamp_config(cfg);
        assert_eq!(
            clamped.widget.selected_nodes,
            Some(vec![
                "lan:arcturus".to_string(),
                "lan:srv-alpha".to_string()
            ])
        );

        let raw = serde_json::to_string(&clamped).unwrap();
        let decoded: AppConfig = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, clamped);
    }

    #[test]
    fn language_defaults_to_system_and_tolerates_unknown_values() {
        use crate::models::{Language, Locale};

        let legacy: AppConfig = serde_json::from_str(r#"{"sources": []}"#).unwrap();
        assert_eq!(legacy.language, Language::System);
        let english: AppConfig = serde_json::from_str(r#"{"language": "en"}"#).unwrap();
        assert_eq!(english.language, Language::En);
        let future: AppConfig = serde_json::from_str(r#"{"language": "ja"}"#).unwrap();
        assert_eq!(future.language, Language::System);

        assert_eq!(Language::System.resolve(Some("fr-FR")), Locale::Fr);
        assert_eq!(Language::System.resolve(Some("es_ES.UTF-8")), Locale::Es);
        assert_eq!(Language::System.resolve(Some("ja-JP")), Locale::En);
        for (code, tag, language, locale) in [
            ("de", "de-DE", Language::De, Locale::De),
            ("pt-BR", "pt_BR.UTF-8", Language::PtBr, Locale::PtBr),
            ("it", "it-IT", Language::It, Locale::It),
            ("nl", "nl_BE.UTF-8", Language::Nl, Locale::Nl),
        ] {
            let config: AppConfig =
                serde_json::from_value(serde_json::json!({ "language": code })).unwrap();
            assert_eq!(config.language, language);
            assert_eq!(serde_json::to_value(config).unwrap()["language"], code);
            assert_eq!(Language::System.resolve(Some(tag)), locale);
            assert_eq!(language.resolve(Some("en-US")), locale);
        }
        let previous: AppConfig = serde_json::from_str(r#"{"language": "pt"}"#).unwrap();
        assert_eq!(previous.language, Language::PtBr);
        assert_eq!(Language::System.resolve(Some("pt-PT")), Locale::PtBr);
        assert_eq!(Language::System.resolve(None), Locale::En);
        assert_eq!(Language::Fr.resolve(Some("en-US")), Locale::Fr);
    }

    #[test]
    fn docker_allow_root_defaults_to_false_and_survives_roundtrip() {
        assert!(!AppConfig::default().docker_allow_root);
        assert!(!AppConfig::default().multi_exec_allow_root);

        let legacy_json = r#"{
            "sources": [],
            "refreshIntervalSec": 15,
            "timeRange": "1h"
        }"#;
        let parsed: AppConfig = serde_json::from_str(legacy_json).unwrap();
        assert!(!parsed.docker_allow_root);
        assert!(!parsed.multi_exec_allow_root);

        let enabled = AppConfig {
            docker_allow_root: true,
            ..Default::default()
        };
        let raw = serde_json::to_string(&enabled).unwrap();
        assert!(raw.contains("\"dockerAllowRoot\":true"));
        let decoded: AppConfig = serde_json::from_str(&raw).unwrap();
        assert!(decoded.docker_allow_root);
    }

    fn example_alias() -> CommandAlias {
        CommandAlias {
            id: "status".into(),
            label: "État".into(),
            command: "uptime".into(),
        }
    }

    #[test]
    fn node_alerts_default_to_on_in_legacy_config() {
        let node: NodeDisplayConfig =
            serde_json::from_str(r#"{"instance":"a:9100","alias":null,"hidden":false}"#).unwrap();
        assert!(node.alerts);
    }

    #[test]
    fn command_aliases_default_to_empty_in_legacy_config() {
        let legacy: AppConfig = serde_json::from_str(r#"{"refreshIntervalSec":30}"#).unwrap();
        assert!(legacy.command_aliases.is_empty());
        assert!(legacy.server_groups.is_empty());
        assert_eq!(legacy.refresh_interval_sec, 30);
    }

    #[test]
    fn server_groups_validation_and_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "pharos-groups-{}-{}",
            std::process::id(),
            SOURCE_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        let mut cfg = AppConfig::default();

        let bad_empty = ServerGroup {
            id: "g1".into(),
            name: "   ".into(),
            server_ids: vec![],
        };
        assert_eq!(
            validate_server_groups(&[bad_empty]),
            Err("group_name_empty")
        );

        let bad_long = ServerGroup {
            id: "g1".into(),
            name: "x".repeat(MAX_SERVER_GROUP_NAME_LEN + 1),
            server_ids: vec![],
        };
        assert_eq!(
            validate_server_groups(&[bad_long]),
            Err("group_name_too_long")
        );

        let valid = ServerGroup {
            id: "prod".into(),
            name: "  Production  ".into(),
            server_ids: vec!["s1".into(), "s2".into(), "s1".into()],
        };
        assert_eq!(
            validate_server_groups(&[valid.clone(), valid.clone()]),
            Err("group_duplicate_id")
        );

        let saved = update_server_groups(&path, &mut cfg, vec![valid]).unwrap();
        assert_eq!(saved.server_groups.len(), 1);
        assert_eq!(saved.server_groups[0].name, "Production");
        assert_eq!(saved.server_groups[0].server_ids, vec!["s1", "s2"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn command_alias_validation_returns_stable_error_codes() {
        let alias = example_alias();
        let long_label = "é".repeat(61);
        let long_command = "x".repeat(4097);
        let long_utf8_command = "é".repeat(2049);
        let cases = [
            (" ", "uptime", "alias_label_empty"),
            (&long_label, "uptime", "alias_label_too_long"),
            ("État", " ", "alias_command_empty"),
            ("État", &long_command, "alias_command_too_long"),
            ("État", &long_utf8_command, "alias_command_too_long"),
            ("État", "uptime\n", "alias_command_multi_line"),
            ("État", "uptime\rdate", "alias_command_multi_line"),
            ("État", "uptime\0", "alias_command_multi_line"),
            ("État", "date | /usr/bin/sudo id", "alias_command_sudo"),
        ];
        for (label, command, expected) in cases {
            let invalid = CommandAlias {
                label: label.into(),
                command: command.into(),
                ..alias.clone()
            };
            assert_eq!(validate_command_aliases(&[invalid]), Err(expected));
        }

        assert_eq!(
            validate_command_aliases(&[alias.clone(), alias.clone()]),
            Err("alias_duplicate_id")
        );
        let mut aliases: Vec<_> = (0..50)
            .map(|index| CommandAlias {
                id: index.to_string(),
                label: "é".repeat(60),
                command: "é".repeat(2048),
            })
            .collect();
        assert_eq!(validate_command_aliases(&[]), Ok(()));
        assert_eq!(validate_command_aliases(&aliases), Ok(()));
        aliases.push(alias);
        assert_eq!(validate_command_aliases(&aliases), Err("alias_too_many"));
    }

    #[test]
    fn command_alias_save_publishes_only_after_successful_rename() {
        let dir = std::env::temp_dir().join(format!(
            "pharos-aliases-{}-{}",
            std::process::id(),
            SOURCE_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        let mut cfg = AppConfig {
            refresh_interval_sec: 60,
            ..AppConfig::default()
        };
        let mut alias = example_alias();
        alias.label = " État ".into();
        alias.command = " uptime ".into();
        let saved = update_command_aliases(&path, &mut cfg, vec![alias]).unwrap();
        assert_eq!(saved.command_aliases, vec![example_alias()]);
        assert_eq!(saved.refresh_interval_sec, 60);
        assert_eq!(cfg, saved);
        assert_eq!(load_config(&path).unwrap(), saved);
        let original_file = fs::read_to_string(&path).unwrap();
        let persisted: serde_json::Value = serde_json::from_str(&original_file).unwrap();
        assert_eq!(persisted["commandAliases"][0]["id"], "status");

        let err = update_command_aliases(&path, &mut cfg, vec![example_alias(); 2]).unwrap_err();
        assert_eq!(err.to_string(), "alias_duplicate_id");
        assert_eq!(cfg, saved);
        assert_eq!(fs::read_to_string(&path).unwrap(), original_file);

        let blocked_destination = dir.join("blocked.json");
        fs::create_dir(&blocked_destination).unwrap();
        let err = update_command_aliases(&blocked_destination, &mut cfg, vec![]).unwrap_err();
        assert!(matches!(err, ConfigError::Io(_)));
        assert_eq!(cfg, saved);
        assert_eq!(fs::read_to_string(&path).unwrap(), original_file);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn update_config_leaves_memory_and_disk_unchanged_on_error() {
        let dir = std::env::temp_dir().join(format!(
            "pharos-update-{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let mut cfg = AppConfig::default();
        let before = cfg.clone();

        // A directory as destination makes the write fail.
        let err = update_config(&dir, &mut cfg, |c| {
            c.widget.x = Some(42);
            Ok(())
        });
        assert!(matches!(err, Err(ConfigError::Io(_))));
        assert_eq!(cfg, before);

        // A refused change is dropped, even when it already edited the copy.
        let file = dir.join("config.json");
        let err = update_config(&file, &mut cfg, |c| {
            c.widget.x = Some(42);
            Err::<(), _>(ConfigError::Invalid("server_not_found".into()))
        });
        assert_eq!(err.unwrap_err().to_string(), "server_not_found");
        assert_eq!(cfg, before);
        assert!(!file.exists());

        let saved = update_config(&file, &mut cfg, |c| {
            c.widget.x = Some(42);
            Ok(())
        })
        .unwrap();
        assert_eq!(saved.widget.x, Some(42));
        assert_eq!(cfg, saved);
        assert_eq!(load_config(&file).unwrap(), saved);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn update_general_settings_leaves_memory_unchanged_on_write_error() {
        let dir = std::env::temp_dir().join(format!(
            "pharos-atomic-{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let mut cfg = AppConfig::default();

        // Pointing at an existing directory forces save_config to fail: memory must stay false.
        let err = update_general_settings(
            &dir,
            &mut cfg,
            30,
            TimeRange::H6,
            Thresholds::default(),
            Some(true),
            Some(true),
        );
        assert!(err.is_err());
        assert!(!cfg.docker_allow_root);
        assert!(!cfg.multi_exec_allow_root);
        assert_eq!(cfg.refresh_interval_sec, 15);

        // Valid file succeeds and updates memory.
        let file = dir.join("config.json");
        let saved = update_general_settings(
            &file,
            &mut cfg,
            30,
            TimeRange::H6,
            Thresholds::default(),
            Some(true),
            Some(true),
        )
        .unwrap();
        assert!(saved.docker_allow_root);
        assert!(cfg.docker_allow_root);
        assert!(saved.multi_exec_allow_root);

        // Failed deactivation keeps true in memory.
        let err = update_general_settings(
            &dir,
            &mut cfg,
            15,
            TimeRange::H1,
            Thresholds::default(),
            Some(false),
            Some(false),
        );
        assert!(err.is_err());
        assert!(cfg.docker_allow_root);
        assert!(cfg.multi_exec_allow_root);

        // Saving another setting with None keeps the stored docker_allow_root untouched.
        let saved_other = update_general_settings(
            &file,
            &mut cfg,
            45,
            TimeRange::M15,
            Thresholds::default(),
            None,
            None,
        )
        .unwrap();
        assert_eq!(saved_other.refresh_interval_sec, 45);
        assert!(saved_other.docker_allow_root);
        assert!(saved_other.multi_exec_allow_root);

        fs::remove_dir_all(&dir).unwrap();
    }
}
