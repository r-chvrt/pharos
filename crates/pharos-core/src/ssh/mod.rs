//! SSH server configuration, host key pinning and key discovery.
//!
//! Secrets (password or key passphrase) never live here: they go through the
//! [`SecretStore`] under [`secret_key_for_ssh`]. Private key files stay in the
//! user's `.ssh` directory; only their file name is stored.

pub mod docker_exec;
pub mod multi_exec;
pub mod multi_exec_history;
pub mod proxy_jump;
pub mod root;
pub mod russh_transport;
pub mod session;
pub mod session_log;
pub mod sftp;
pub mod ssh_config;
pub mod sudo;
pub mod transfer;
pub mod upload;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{ConfigError, SecretStore};

pub const DEFAULT_SSH_PORT: u16 = 22;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SshAuthMethod {
    #[default]
    Key,
    Password,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshServerConfig {
    pub id: String,
    pub label: String,
    pub host: String,
    /// Exact Prometheus `instance` or `server` label used to filter Docker metrics.
    #[serde(default)]
    pub prometheus_label: Option<String>,
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub auth_method: SshAuthMethod,
    /// File name inside the user's `.ssh` directory (never a full path, never the key itself).
    #[serde(default)]
    pub key_path: Option<String>,
    /// Pinned host key fingerprint, OpenSSH format `SHA256:<base64>`.
    #[serde(default)]
    pub host_key_fingerprint: Option<String>,
    /// Port of the last verified SSH connection (local baseline for port-change alerts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_known_port: Option<u16>,
    /// Host key fingerprint of the last verified SSH connection (local baseline for key-change alerts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_known_fingerprint: Option<String>,
    #[serde(default)]
    pub has_secret: bool,
    /// Read-only SFTP roots: `~` (login home) or absolute paths; never `/` or `/root`.
    #[serde(default = "sftp::default_roots")]
    pub sftp_roots: Vec<String>,
    /// SSH keepalive in seconds (0 = off, otherwise 10–600). Keeps NAT/firewalls
    /// from dropping an idle terminal or Files tab.
    #[serde(default = "default_keepalive_sec")]
    pub keepalive_sec: u16,
    /// Off by default. Required to connect as `root` (key only, 5 s confirmation).
    #[serde(default)]
    pub allow_root: bool,
    /// Root only: no confirmation panel. Key, pinned host key and audit still apply.
    #[serde(default)]
    pub skip_root_confirm: bool,
    #[serde(default)]
    pub allow_writes: bool,
    /// Ordered jump servers (ids of other sheets), as OpenSSH `ProxyJump`.
    /// Empty (the default) means a direct connection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jump_server_ids: Vec<String>,
}

pub const DEFAULT_KEEPALIVE_SEC: u16 = 30;

fn default_keepalive_sec() -> u16 {
    DEFAULT_KEEPALIVE_SEC
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshServerInput {
    #[serde(default)]
    pub id: Option<String>,
    pub label: String,
    pub host: String,
    /// Always supplied by the frontend; `None` clears this value when editing.
    #[serde(default)]
    pub prometheus_label: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    pub username: String,
    #[serde(default)]
    pub auth_method: SshAuthMethod,
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub host_key_fingerprint: Option<String>,
    /// Password or passphrase; write-only, never returned.
    #[serde(default)]
    pub secret: Option<String>,
    #[serde(default)]
    pub clear_secret: bool,
    /// `None` keeps the current roots (defaults for a new server).
    #[serde(default)]
    pub sftp_roots: Option<Vec<String>>,
    #[serde(default)]
    pub keepalive_sec: Option<u16>,
    #[serde(default)]
    pub allow_root: bool,
    #[serde(default)]
    pub skip_root_confirm: bool,
    /// Off by default. Lets the Files tab send files (upload only) into the roots.
    #[serde(default)]
    pub allow_writes: bool,
    /// `None` keeps the current chain (none for a new server).
    #[serde(default)]
    pub jump_server_ids: Option<Vec<String>>,
}

impl SshServerConfig {
    /// Upload is possible only when switched on, and never as root.
    pub fn may_upload(&self) -> bool {
        self.allow_writes && !root::is_root(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshKeyFile {
    pub name: String,
    pub has_public_key: bool,
}

pub fn secret_key_for_ssh(server_id: &str) -> String {
    format!("ssh:{server_id}")
}

fn invalid(msg: &str) -> ConfigError {
    ConfigError::Invalid(msg.to_string())
}

fn validate_host(raw: &str) -> Result<String, ConfigError> {
    let host = raw.trim();
    let ok = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'));
    if !ok {
        return Err(invalid("ssh_host_invalid"));
    }
    Ok(host.to_string())
}

fn validate_username(raw: &str, allow_root: bool) -> Result<String, ConfigError> {
    let user = raw.trim();
    let mut chars = user.chars();
    let ok = user.len() <= 32
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'));
    if !ok {
        return Err(invalid("ssh_user_invalid"));
    }
    if user == root::ROOT_USER && !allow_root {
        return Err(invalid("root_not_allowed"));
    }
    Ok(user.to_string())
}

/// Key files are referenced by bare file name inside the `.ssh` directory.
pub fn validate_key_file_name(raw: &str) -> Result<String, ConfigError> {
    let name = raw.trim();
    let ok = !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.ends_with(".pub");
    if !ok {
        return Err(invalid("ssh_key_file_invalid"));
    }
    Ok(name.to_string())
}

/// Accepts `SHA256:xxx`, `xxx`, with or without base64 padding; returns `SHA256:xxx`.
pub fn normalize_fingerprint(raw: &str) -> Result<String, ConfigError> {
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix("SHA256:").unwrap_or(trimmed);
    let body = body.trim_end_matches('=');
    let ok = body.len() == 43
        && body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/');
    if !ok {
        return Err(invalid("fingerprint_invalid"));
    }
    Ok(format!("SHA256:{body}"))
}

fn generate_ssh_id(label: &str, existing: &[SshServerConfig]) -> String {
    let base: String = label
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if base.is_empty() {
        "serveur".to_string()
    } else {
        base
    };
    let mut candidate = base.clone();
    let mut n = 2;
    while existing.iter().any(|s| s.id == candidate) {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

/// Inserts or updates a server. A stored secret is kept only while the
/// endpoint, user and auth method are unchanged; a pinned host key only while
/// host and port are unchanged (unless a new fingerprint is supplied).
pub fn upsert_ssh_server(
    servers: &mut Vec<SshServerConfig>,
    input: SshServerInput,
    secrets: &dyn SecretStore,
) -> Result<SshServerConfig, ConfigError> {
    let label = input.label.trim().to_string();
    if label.is_empty() || label.chars().count() > 64 {
        return Err(invalid("server_name_invalid"));
    }
    let host = validate_host(&input.host)?;
    let prometheus_label = input
        .prometheus_label
        .as_deref()
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_string);
    if prometheus_label
        .as_ref()
        .is_some_and(|label| label.chars().count() > 128 || label.chars().any(char::is_control))
    {
        return Err(invalid("prometheus_label_invalid"));
    }
    let port = input.port.unwrap_or(DEFAULT_SSH_PORT);
    if port == 0 {
        return Err(invalid("ssh_port_invalid"));
    }
    let username = validate_username(&input.username, input.allow_root)?;
    let is_root = username == root::ROOT_USER;
    if is_root && input.auth_method != SshAuthMethod::Key {
        return Err(invalid("root_key_only"));
    }
    let key_path = match input.auth_method {
        SshAuthMethod::Key => Some(validate_key_file_name(
            input.key_path.as_deref().unwrap_or(""),
        )?),
        SshAuthMethod::Password => None,
    };
    let supplied_fp = input
        .host_key_fingerprint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_fingerprint)
        .transpose()?;

    let existing_idx = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .and_then(|id| servers.iter().position(|s| s.id == id));
    let existing = existing_idx.map(|idx| servers[idx].clone());
    let keepalive_sec = input
        .keepalive_sec
        .or(existing.as_ref().map(|s| s.keepalive_sec))
        .unwrap_or(DEFAULT_KEEPALIVE_SEC);
    if keepalive_sec != 0 && !(10..=600).contains(&keepalive_sec) {
        return Err(invalid("keepalive_invalid"));
    }
    let sftp_roots = match input.sftp_roots.as_deref() {
        Some(raw) => sftp::validate_roots(raw).map_err(|e| invalid(&e))?,
        None => existing
            .as_ref()
            .map(|s| s.sftp_roots.clone())
            .unwrap_or_else(sftp::default_roots),
    };
    let id = match &existing {
        Some(s) => s.id.clone(),
        None => generate_ssh_id(&label, servers),
    };
    let jump_server_ids = match input.jump_server_ids {
        Some(ids) => proxy_jump::check_ids(&ids, &id, servers)?,
        None => existing
            .as_ref()
            .map(|s| s.jump_server_ids.clone())
            .unwrap_or_default(),
    };
    let secret_key = secret_key_for_ssh(&id);

    let same_endpoint = existing
        .as_ref()
        .is_some_and(|s| s.host == host && s.port == port);
    let can_reuse_secret = existing.as_ref().is_some_and(|s| {
        s.has_secret
            && same_endpoint
            && s.username == username
            && s.auth_method == input.auth_method
            && s.key_path == key_path
    });
    let new_secret = input.secret.filter(|s| !s.is_empty());

    let has_secret = if input.clear_secret {
        secrets.delete(&secret_key)?;
        false
    } else if let Some(secret) = new_secret {
        secrets.set(&secret_key, &secret)?;
        true
    } else if can_reuse_secret {
        true
    } else {
        if existing.as_ref().is_some_and(|s| s.has_secret) {
            secrets.delete(&secret_key)?;
        }
        false
    };

    let host_key_fingerprint = supplied_fp.or_else(|| {
        existing
            .as_ref()
            .filter(|_| same_endpoint)
            .and_then(|s| s.host_key_fingerprint.clone())
    });

    let same_host = existing.as_ref().is_some_and(|s| s.host == host);
    let last_known_port = existing
        .as_ref()
        .filter(|_| same_host)
        .and_then(|s| s.last_known_port);
    let last_known_fingerprint = existing
        .as_ref()
        .filter(|_| same_host)
        .and_then(|s| s.last_known_fingerprint.clone());

    let saved = SshServerConfig {
        id,
        label,
        host,
        prometheus_label,
        port,
        username,
        auth_method: input.auth_method,
        key_path,
        host_key_fingerprint,
        last_known_port,
        last_known_fingerprint,
        has_secret,
        sftp_roots,
        keepalive_sec,
        allow_root: input.allow_root && is_root,
        skip_root_confirm: input.skip_root_confirm && input.allow_root && is_root,
        allow_writes: input.allow_writes && !is_root,
        jump_server_ids,
    };
    match existing_idx {
        Some(idx) => servers[idx] = saved.clone(),
        None => servers.push(saved.clone()),
    }
    Ok(saved)
}

pub fn delete_ssh_server(
    servers: &mut Vec<SshServerConfig>,
    id: &str,
    secrets: &dyn SecretStore,
) -> Result<bool, ConfigError> {
    let before = servers.len();
    servers.retain(|s| s.id != id);
    let removed = servers.len() < before;
    if removed {
        // A later sheet may get the same id (same label, or a backup import):
        // it must never join an existing chain without the user choosing it.
        for server in servers.iter_mut() {
            server.jump_server_ids.retain(|hop| hop != id);
        }
        secrets.delete(&secret_key_for_ssh(id))?;
    }
    Ok(removed)
}

/// Pins the fingerprint the user confirmed. Refuses to overwrite a different pin:
/// changing a pinned key must go through the settings form explicitly.
pub fn pin_host_key(server: &mut SshServerConfig, fingerprint: &str) -> Result<(), ConfigError> {
    let fp = normalize_fingerprint(fingerprint)?;
    match &server.host_key_fingerprint {
        Some(existing) if *existing != fp => Err(invalid("fingerprint_already_pinned")),
        _ => {
            server.host_key_fingerprint = Some(fp);
            Ok(())
        }
    }
}

/// Updates the last verified connection baseline (port and host key).
/// Returns `true` when the recorded values changed and need to be persisted.
pub fn record_known_connection(
    server: &mut SshServerConfig,
    port: u16,
    fingerprint: Option<&str>,
) -> bool {
    let mut changed = false;
    if port != 0 && server.last_known_port != Some(port) {
        server.last_known_port = Some(port);
        changed = true;
    }
    if let Some(fp) = fingerprint.and_then(|raw| normalize_fingerprint(raw).ok())
        && server.last_known_fingerprint.as_deref() != Some(fp.as_str())
    {
        server.last_known_fingerprint = Some(fp);
        changed = true;
    }
    changed
}

/// `%USERPROFILE%\.ssh` on Windows, `$HOME/.ssh` elsewhere.
pub fn default_ssh_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join(".ssh"))
}

const SKIPPED_FILES: &[&str] = &[
    "known_hosts",
    "known_hosts.old",
    "config",
    "authorized_keys",
];

fn looks_like_private_key(path: &Path) -> bool {
    let mut head = [0u8; 64];
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let n = file.read(&mut head).unwrap_or(0);
    let text = String::from_utf8_lossy(&head[..n]);
    text.starts_with("-----BEGIN") && text.contains("PRIVATE KEY-----")
}

/// Lists private key files present in `dir` (contents are only sniffed, never returned).
pub fn list_private_keys(dir: &Path) -> Vec<SshKeyFile> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut keys: Vec<SshKeyFile> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if SKIPPED_FILES.contains(&name.as_str()) || validate_key_file_name(&name).is_err() {
                return None;
            }
            if !looks_like_private_key(&e.path()) {
                return None;
            }
            let has_public_key = dir.join(format!("{name}.pub")).is_file();
            Some(SshKeyFile {
                name,
                has_public_key,
            })
        })
        .collect();
    keys.sort_by(|a, b| a.name.cmp(&b.name));
    keys
}

/// Resolves a stored key file name to a path inside `dir`.
pub fn resolve_key_path(dir: &Path, name: &str) -> Result<PathBuf, ConfigError> {
    let name = validate_key_file_name(name)?;
    let path = dir.join(name);
    if !path.is_file() {
        return Err(invalid("ssh_key_not_found"));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MemorySecretStore;

    const FP: &str = "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU";
    const FP2: &str = "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s";

    fn input(label: &str) -> SshServerInput {
        SshServerInput {
            label: label.into(),
            host: "203.0.113.10".into(),
            port: None,
            username: "deploy".into(),
            auth_method: SshAuthMethod::Key,
            key_path: Some("id_ed25519".into()),
            ..Default::default()
        }
    }

    #[test]
    fn fingerprint_normalization() {
        assert_eq!(normalize_fingerprint(FP).unwrap(), FP);
        assert_eq!(
            normalize_fingerprint(&format!(" {}= ", &FP[7..])).unwrap(),
            FP
        );
        assert!(normalize_fingerprint("MD5:aa:bb").is_err());
        assert!(normalize_fingerprint("SHA256:short").is_err());
        assert!(
            normalize_fingerprint("SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSu!U").is_err()
        );
    }

    #[test]
    fn validation_rejects_root_bad_host_and_paths() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut i = input("Zephyr");
        i.username = "root".into();
        assert!(upsert_ssh_server(&mut servers, i, &store).is_err());
        let mut i = input("Zephyr");
        i.host = "deploy@zephyr".into();
        assert!(upsert_ssh_server(&mut servers, i, &store).is_err());
        for bad in ["../id_rsa", "C:\\keys\\id", "id_ed25519.pub", ".hidden", ""] {
            let mut i = input("Zephyr");
            i.key_path = Some(bad.into());
            assert!(upsert_ssh_server(&mut servers, i, &store).is_err(), "{bad}");
        }
        let mut i = input("Zephyr");
        i.port = Some(0);
        assert!(upsert_ssh_server(&mut servers, i, &store).is_err());
        assert!(servers.is_empty());
    }

    #[test]
    fn jump_chain_is_saved_kept_and_validated() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let hop = upsert_ssh_server(&mut servers, input("Bastion"), &store).unwrap();
        let mut i = input("Interne");
        assert!(
            upsert_ssh_server(&mut servers, i.clone(), &store)
                .unwrap()
                .jump_server_ids
                .is_empty(),
            "direct by default"
        );
        let target_id = servers[1].id.clone();
        i.id = Some(target_id.clone());
        i.jump_server_ids = Some(vec![hop.id.clone()]);
        let saved = upsert_ssh_server(&mut servers, i.clone(), &store).unwrap();
        assert_eq!(saved.jump_server_ids, std::slice::from_ref(&hop.id));
        // An edit that does not send the chain keeps it.
        i.jump_server_ids = None;
        let kept = upsert_ssh_server(&mut servers, i.clone(), &store).unwrap();
        assert_eq!(kept.jump_server_ids, std::slice::from_ref(&hop.id));
        for bad in [
            vec![target_id.clone()],
            vec!["inconnu".to_string()],
            vec![hop.id.clone(), hop.id.clone()],
            vec!["a b".to_string()],
            vec![hop.id.clone(); proxy_jump::MAX_JUMPS + 1],
        ] {
            i.jump_server_ids = Some(bad);
            assert!(upsert_ssh_server(&mut servers, i.clone(), &store).is_err());
        }
        assert_eq!(servers[1].jump_server_ids, [hop.id]);
        // An empty list switches back to a direct connection.
        i.jump_server_ids = Some(Vec::new());
        assert!(
            upsert_ssh_server(&mut servers, i, &store)
                .unwrap()
                .jump_server_ids
                .is_empty()
        );
    }

    #[test]
    fn deleting_a_jump_server_removes_it_from_every_chain() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let first = upsert_ssh_server(&mut servers, input("Bastion"), &store).unwrap();
        let second = upsert_ssh_server(&mut servers, input("Relais"), &store).unwrap();
        let mut target = input("Interne");
        target.jump_server_ids = Some(vec![first.id.clone(), second.id.clone()]);
        let target = upsert_ssh_server(&mut servers, target, &store).unwrap();

        assert!(delete_ssh_server(&mut servers, &first.id, &store).unwrap());
        let chain = |servers: &[SshServerConfig]| {
            servers
                .iter()
                .find(|s| s.id == target.id)
                .unwrap()
                .jump_server_ids
                .clone()
        };
        assert_eq!(chain(&servers), std::slice::from_ref(&second.id));

        // A new sheet with the same label gets the freed id back, but stays
        // out of the chain until the user adds it.
        let again = upsert_ssh_server(&mut servers, input("Bastion"), &store).unwrap();
        assert_eq!(again.id, first.id);
        assert_eq!(chain(&servers), std::slice::from_ref(&second.id));

        assert!(delete_ssh_server(&mut servers, &second.id, &store).unwrap());
        assert!(chain(&servers).is_empty(), "back to a direct connection");
    }

    #[test]
    fn upsert_defaults_port_and_generates_unique_ids() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let a = upsert_ssh_server(&mut servers, input("Hélios"), &store).unwrap();
        let b = upsert_ssh_server(&mut servers, input("Hélios"), &store).unwrap();
        assert_eq!(a.port, DEFAULT_SSH_PORT);
        assert_eq!(a.prometheus_label, None);
        assert_ne!(a.id, b.id);
        assert_eq!(servers.len(), 2);
    }

    #[test]
    fn prometheus_label_is_trimmed_validated_and_cleared_when_empty() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut i = input("Zephyr");
        i.prometheus_label = Some(" srv-alpha ".into());
        let saved = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert_eq!(saved.prometheus_label.as_deref(), Some("srv-alpha"));

        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        i.prometheus_label = Some("  ".into());
        let saved = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert_eq!(saved.prometheus_label, None);

        for bad in ["x".repeat(129), "ns309\n1913".to_string()] {
            let mut i = input("Zephyr");
            i.prometheus_label = Some(bad);
            assert!(upsert_ssh_server(&mut servers, i, &store).is_err());
        }
    }

    #[test]
    fn old_server_config_without_prometheus_label_loads_as_empty() {
        let json = r#"{"id":"zephyr","label":"Zephyr","host":"203.0.113.10","port":22,"username":"deploy","sftpRoots":["~"],"keepaliveSec":30}"#;
        let server: SshServerConfig = serde_json::from_str(json).unwrap();
        assert_eq!(server.prometheus_label, None);
    }

    #[test]
    fn password_method_drops_key_path() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut i = input("arcturus");
        i.auth_method = SshAuthMethod::Password;
        let saved = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert_eq!(saved.key_path, None);
    }

    #[test]
    fn secrets_are_per_server_and_never_in_config() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut i = input("Zephyr");
        i.secret = Some("hunter2-pass".into());
        let zephyr = upsert_ssh_server(&mut servers, i, &store).unwrap();
        let mut i = input("arcturus");
        i.secret = Some("other-pass".into());
        let arcturus = upsert_ssh_server(&mut servers, i, &store).unwrap();

        assert!(zephyr.has_secret && arcturus.has_secret);
        assert_eq!(
            store
                .get(&secret_key_for_ssh(&zephyr.id))
                .unwrap()
                .as_deref(),
            Some("hunter2-pass")
        );
        assert_eq!(
            store
                .get(&secret_key_for_ssh(&arcturus.id))
                .unwrap()
                .as_deref(),
            Some("other-pass")
        );
        let json = serde_json::to_string(&servers).unwrap();
        assert!(!json.contains("hunter2") && !json.contains("other-pass"));
    }

    #[test]
    fn secret_is_dropped_when_auth_or_endpoint_changes() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut i = input("Zephyr");
        i.secret = Some("pp".into());
        let saved = upsert_ssh_server(&mut servers, i, &store).unwrap();
        let key = secret_key_for_ssh(&saved.id);

        // unchanged edit keeps it
        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        assert!(
            upsert_ssh_server(&mut servers, i, &store)
                .unwrap()
                .has_secret
        );
        assert!(store.get(&key).unwrap().is_some());

        // switching to password without a new secret: no silent reuse of the passphrase
        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        i.auth_method = SshAuthMethod::Password;
        assert!(
            !upsert_ssh_server(&mut servers, i, &store)
                .unwrap()
                .has_secret
        );
        assert!(store.get(&key).unwrap().is_none());
    }

    #[test]
    fn clear_secret_and_delete_remove_from_store() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut i = input("Zephyr");
        i.secret = Some("pp".into());
        let saved = upsert_ssh_server(&mut servers, i, &store).unwrap();
        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        i.clear_secret = true;
        assert!(
            !upsert_ssh_server(&mut servers, i, &store)
                .unwrap()
                .has_secret
        );

        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        i.secret = Some("pp".into());
        upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert!(delete_ssh_server(&mut servers, &saved.id, &store).unwrap());
        assert!(store.get(&secret_key_for_ssh(&saved.id)).unwrap().is_none());
        assert!(!delete_ssh_server(&mut servers, &saved.id, &store).unwrap());
    }

    #[test]
    fn pinned_fingerprint_survives_edits_but_not_host_change() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut i = input("Zephyr");
        i.host_key_fingerprint = Some(FP.into());
        let saved = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert_eq!(saved.host_key_fingerprint.as_deref(), Some(FP));

        let mut i = input("Zephyr 2");
        i.id = Some(saved.id.clone());
        let renamed = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert_eq!(renamed.host_key_fingerprint.as_deref(), Some(FP));

        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        i.host = "203.0.113.20".into();
        let moved = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert_eq!(moved.host_key_fingerprint, None);
    }

    #[test]
    fn sftp_roots_default_validate_and_persist() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let saved = upsert_ssh_server(&mut servers, input("Zephyr"), &store).unwrap();
        assert_eq!(saved.sftp_roots, sftp::default_roots());
        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        i.sftp_roots = Some(vec!["~".into(), "/srv/backups".into()]);
        let edited = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert_eq!(edited.sftp_roots, vec!["~", "/srv/backups"]);
        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        let kept = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert_eq!(kept.sftp_roots, vec!["~", "/srv/backups"]);
        let mut i = input("Zephyr");
        i.id = Some(saved.id.clone());
        i.sftp_roots = Some(vec!["/root".into()]);
        assert!(upsert_ssh_server(&mut servers, i, &store).is_err());
        // Configs saved by M1 (no sftpRoots field) get the defaults.
        let old: SshServerConfig =
            serde_json::from_str(r#"{"id":"a","label":"a","host":"h","port":22,"username":"u"}"#)
                .unwrap();
        assert_eq!(old.sftp_roots, sftp::default_roots());
    }

    #[test]
    fn keepalive_defaults_and_bounds() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let saved = upsert_ssh_server(&mut servers, input("Zephyr"), &store).unwrap();
        assert_eq!(saved.keepalive_sec, DEFAULT_KEEPALIVE_SEC);
        for (value, ok) in [(0, true), (10, true), (600, true), (5, false), (601, false)] {
            let mut i = input("Zephyr");
            i.id = Some(saved.id.clone());
            i.keepalive_sec = Some(value);
            assert_eq!(
                upsert_ssh_server(&mut servers, i, &store).is_ok(),
                ok,
                "{value}"
            );
        }
    }

    #[test]
    fn uploads_are_off_by_default_and_never_for_root() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let saved = upsert_ssh_server(&mut servers, input("Zephyr"), &store).unwrap();
        assert!(!saved.allow_writes && !saved.may_upload());
        let mut i = input("arcturus");
        i.allow_writes = true;
        assert!(
            upsert_ssh_server(&mut servers, i, &store)
                .unwrap()
                .may_upload()
        );
        let mut i = input("root box");
        i.username = "root".into();
        i.allow_root = true;
        i.allow_writes = true;
        let root = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert!(!root.allow_writes && !root.may_upload());
        // A hand-edited config cannot enable it for root either.
        let mut forged = root.clone();
        forged.allow_writes = true;
        assert!(!forged.may_upload());
    }

    #[test]
    fn root_needs_the_switch_and_a_key() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut i = input("Zephyr");
        i.username = "root".into();
        assert!(upsert_ssh_server(&mut servers, i.clone(), &store).is_err());
        i.allow_root = true;
        let saved = upsert_ssh_server(&mut servers, i.clone(), &store).unwrap();
        assert!(saved.allow_root);
        i.id = Some(saved.id.clone());
        i.auth_method = SshAuthMethod::Password;
        i.secret = Some("root-password".into());
        assert!(upsert_ssh_server(&mut servers, i, &store).is_err());
        assert!(store.get(&secret_key_for_ssh(&saved.id)).unwrap().is_none());
        // The switch means nothing for a non-root user.
        let mut i = input("arcturus");
        i.allow_root = true;
        i.skip_root_confirm = true;
        let user = upsert_ssh_server(&mut servers, i, &store).unwrap();
        assert!(!user.allow_root && !user.skip_root_confirm);
        // Skipping the confirmation needs root and the root switch.
        let mut i = input("root box");
        i.username = "root".into();
        i.allow_root = true;
        i.skip_root_confirm = true;
        assert!(
            upsert_ssh_server(&mut servers, i.clone(), &store)
                .unwrap()
                .skip_root_confirm
        );
        i.allow_root = false;
        assert!(upsert_ssh_server(&mut servers, i, &store).is_err());
    }

    #[test]
    fn pin_host_key_refuses_to_overwrite_a_different_pin() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut server = upsert_ssh_server(&mut servers, input("Zephyr"), &store).unwrap();
        pin_host_key(&mut server, FP).unwrap();
        pin_host_key(&mut server, FP).unwrap();
        assert!(pin_host_key(&mut server, FP2).is_err());
        assert_eq!(server.host_key_fingerprint.as_deref(), Some(FP));
    }

    #[test]
    fn known_connection_baseline_persists_across_port_or_key_edits_and_resets_on_host_change() {
        let store = MemorySecretStore::new();
        let mut servers = Vec::new();
        let mut init = input("Zephyr");
        init.host_key_fingerprint = Some(FP.into());
        let saved = upsert_ssh_server(&mut servers, init, &store).unwrap();
        assert_eq!(saved.last_known_port, None);
        assert_eq!(saved.last_known_fingerprint, None);

        // Recording the first verified connection sets both fields once.
        assert!(record_known_connection(&mut servers[0], 22, Some(FP)));
        assert!(!record_known_connection(&mut servers[0], 22, Some(FP)));
        assert_eq!(servers[0].last_known_port, Some(22));
        assert_eq!(servers[0].last_known_fingerprint.as_deref(), Some(FP));

        // Changing port and key on the same host preserves the old baseline so the UI can flag it.
        let mut edited = input("Zephyr");
        edited.id = Some(saved.id.clone());
        edited.port = Some(2222);
        edited.host_key_fingerprint = Some(FP2.into());
        let after_edit = upsert_ssh_server(&mut servers, edited, &store).unwrap();
        assert_eq!(after_edit.port, 2222);
        assert_eq!(after_edit.host_key_fingerprint.as_deref(), Some(FP2));
        assert_eq!(after_edit.last_known_port, Some(22));
        assert_eq!(after_edit.last_known_fingerprint.as_deref(), Some(FP));

        // Pointing the sheet to another host clears the previous host's baseline.
        let mut moved = input("Zephyr");
        moved.id = Some(saved.id);
        moved.host = "203.0.113.99".into();
        let after_move = upsert_ssh_server(&mut servers, moved, &store).unwrap();
        assert_eq!(after_move.last_known_port, None);
        assert_eq!(after_move.last_known_fingerprint, None);
    }

    #[test]
    fn lists_only_private_keys_from_ssh_dir() {
        let dir = std::env::temp_dir().join(format!("pharos-ssh-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("id_ed25519"),
            "-----BEGIN OPENSSH PRIVATE KEY-----\nxxx\n",
        )
        .unwrap();
        fs::write(dir.join("id_ed25519.pub"), "ssh-ed25519 AAAA test").unwrap();
        fs::write(dir.join("legacy_rsa"), "-----BEGIN RSA PRIVATE KEY-----\n").unwrap();
        fs::write(dir.join("known_hosts"), "host ssh-ed25519 AAAA").unwrap();
        fs::write(dir.join("config"), "Host *").unwrap();
        fs::write(dir.join("notes.txt"), "hello").unwrap();

        let keys = list_private_keys(&dir);
        assert_eq!(
            keys,
            vec![
                SshKeyFile {
                    name: "id_ed25519".into(),
                    has_public_key: true
                },
                SshKeyFile {
                    name: "legacy_rsa".into(),
                    has_public_key: false
                },
            ]
        );
        assert!(resolve_key_path(&dir, "id_ed25519").is_ok());
        assert!(resolve_key_path(&dir, "absent").is_err());
        assert!(resolve_key_path(&dir, "../etc/passwd").is_err());
        fs::remove_dir_all(&dir).unwrap();
        assert!(list_private_keys(&dir).is_empty());
    }
}
