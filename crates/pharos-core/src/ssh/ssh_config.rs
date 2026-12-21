//! Read-only parser for OpenSSH client configuration (`~/.ssh/config`).
//!
//! Produces candidate server sheets for an explicit user-confirmed import:
//! - Wildcard/negated `Host` patterns and `Match` blocks are ignored.
//! - `Host *` values only act as fallback defaults for concrete `Host` entries.
//! - `User` and `Port` set before the first `Host` win over every entry, as in OpenSSH.
//! - `IdentityFile` is accepted only when it points to a direct file inside `~/.ssh`;
//!   arbitrary filesystem paths are ignored.
//! - No secret is ever read or stored here.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::Path;

use serde::Serialize;

use super::DEFAULT_SSH_PORT;

/// Maximum `~/.ssh/config` file size read into memory (256 KiB).
pub const MAX_SSH_CONFIG_BYTES: usize = 256 * 1024;
/// Maximum number of candidate entries returned to the import assistant.
pub const MAX_SSH_CONFIG_CANDIDATES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshConfigCandidate {
    pub alias: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    /// File name inside `~/.ssh` when `IdentityFile` resolves there; never a full path.
    pub key_path: Option<String>,
    pub is_root: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshConfigScan {
    pub found: bool,
    pub candidates: Vec<SshConfigCandidate>,
    pub skipped_wildcards: usize,
}

#[derive(Default)]
struct BlockValues {
    hostname: Option<String>,
    port: Option<u16>,
    user: Option<String>,
    identity_file: Option<String>,
}

enum Section {
    /// Before the first `Host` or `Match`.
    Global,
    Ignored,
    WildcardDefaults,
    Hosts(Vec<String>),
}

/// Reads `<ssh_dir>/config` (if present) and parses candidate server sheets.
pub fn read_ssh_config_from_dir(ssh_dir: &Path) -> Result<SshConfigScan, String> {
    let path = ssh_dir.join("config");
    let file = match fs::File::open(&path) {
        Ok(f) => f,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(SshConfigScan {
                found: false,
                candidates: Vec::new(),
                skipped_wildcards: 0,
            });
        }
        Err(_) => return Err("ssh_config_read_failed".to_string()),
    };

    let mut buf = Vec::new();
    let limit = (MAX_SSH_CONFIG_BYTES + 1) as u64;
    if file.take(limit).read_to_end(&mut buf).is_err() {
        return Err("ssh_config_read_failed".to_string());
    }
    if buf.len() > MAX_SSH_CONFIG_BYTES {
        return Err("ssh_config_too_large".to_string());
    }
    let text = String::from_utf8_lossy(&buf);
    Ok(parse_ssh_config(&text, Some(ssh_dir)))
}

/// Parses OpenSSH config text into concrete candidate server sheets.
pub fn parse_ssh_config(text: &str, ssh_dir: Option<&Path>) -> SshConfigScan {
    let mut blocks: Vec<(Vec<String>, BlockValues)> = Vec::new();
    let mut globals = BlockValues::default();
    let mut defaults = BlockValues::default();
    let mut skipped_wildcards = 0usize;
    let mut current = Section::Global;
    let mut current_values = BlockValues::default();

    let flush = |section: &mut Section,
                 values: &mut BlockValues,
                 blocks: &mut Vec<(Vec<String>, BlockValues)>,
                 globals: &mut BlockValues,
                 defaults: &mut BlockValues| {
        let taken_section = std::mem::replace(section, Section::Ignored);
        let taken_values = std::mem::take(values);
        match taken_section {
            Section::Hosts(aliases) => blocks.push((aliases, taken_values)),
            Section::WildcardDefaults => {
                if defaults.port.is_none() {
                    defaults.port = taken_values.port;
                }
                if defaults.user.is_none() {
                    defaults.user = taken_values.user;
                }
                if defaults.identity_file.is_none() {
                    defaults.identity_file = taken_values.identity_file;
                }
            }
            Section::Global => *globals = taken_values,
            Section::Ignored => {}
        }
    };

    for raw_line in text.lines() {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        let Some((keyword, value)) = split_directive(line) else {
            continue;
        };
        let key = keyword.to_ascii_lowercase();
        match key.as_str() {
            "host" => {
                flush(
                    &mut current,
                    &mut current_values,
                    &mut blocks,
                    &mut globals,
                    &mut defaults,
                );
                let patterns = split_tokens(value);
                let mut concrete = Vec::new();
                let mut has_star_only = false;
                for pat in patterns {
                    if pat == "*" {
                        has_star_only = true;
                        skipped_wildcards += 1;
                    } else if is_wildcard_or_negated(&pat) {
                        skipped_wildcards += 1;
                    } else if !pat.is_empty() {
                        concrete.push(pat);
                    }
                }
                if !concrete.is_empty() {
                    current = Section::Hosts(concrete);
                } else if has_star_only {
                    current = Section::WildcardDefaults;
                } else {
                    current = Section::Ignored;
                }
            }
            "match" => {
                flush(
                    &mut current,
                    &mut current_values,
                    &mut blocks,
                    &mut globals,
                    &mut defaults,
                );
                current = Section::Ignored;
            }
            "hostname" => {
                if current_values.hostname.is_none() {
                    let v = unquote(value.trim());
                    if !v.is_empty() && !v.contains('%') {
                        current_values.hostname = Some(v.to_string());
                    }
                }
            }
            "port" => {
                if current_values.port.is_none()
                    && let Ok(port) = unquote(value.trim()).parse::<u16>()
                    && port > 0
                {
                    current_values.port = Some(port);
                }
            }
            "user" => {
                if current_values.user.is_none() {
                    let v = unquote(value.trim());
                    if !v.is_empty() && !v.contains('%') {
                        current_values.user = Some(v.to_string());
                    }
                }
            }
            "identityfile" if current_values.identity_file.is_none() => {
                if let Some(name) = resolve_identity_file(value.trim(), ssh_dir) {
                    current_values.identity_file = Some(name);
                }
            }
            _ => {}
        }
    }
    flush(
        &mut current,
        &mut current_values,
        &mut blocks,
        &mut globals,
        &mut defaults,
    );

    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for (aliases, values) in blocks {
        for alias in aliases {
            if candidates.len() >= MAX_SSH_CONFIG_CANDIDATES {
                break;
            }
            let dedup_key = alias.to_ascii_lowercase();
            if !seen.insert(dedup_key) {
                continue;
            }
            let host = values.hostname.clone().unwrap_or_else(|| alias.clone());
            let port = globals
                .port
                .or(values.port)
                .or(defaults.port)
                .unwrap_or(DEFAULT_SSH_PORT);
            let username = globals
                .user
                .clone()
                .or_else(|| values.user.clone())
                .or_else(|| defaults.user.clone());
            // OpenSSH tries every key; the sheet holds one, so the closest wins.
            let key_path = values
                .identity_file
                .clone()
                .or_else(|| globals.identity_file.clone())
                .or_else(|| defaults.identity_file.clone());
            let is_root = username.as_deref() == Some("root");
            candidates.push(SshConfigCandidate {
                alias,
                host,
                port,
                username,
                key_path,
                is_root,
            });
        }
    }

    SshConfigScan {
        found: true,
        candidates,
        skipped_wildcards,
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn split_directive(line: &str) -> Option<(&str, &str)> {
    let mut idx = None;
    for (i, ch) in line.char_indices() {
        if ch.is_whitespace() || ch == '=' {
            idx = Some(i);
            break;
        }
    }
    let i = idx?;
    let key = &line[..i];
    let rest = line[i..].trim_start();
    let val = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    if key.is_empty() || val.is_empty() {
        return None;
    }
    Some((key, val))
}

fn split_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn unquote(s: &str) -> &str {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn is_wildcard_or_negated(pattern: &str) -> bool {
    pattern.starts_with('!') || pattern.contains('*') || pattern.contains('?')
}

/// Extracts a safe private-key filename only when `raw` points to a direct file
/// inside `~/.ssh` (or `<ssh_dir>`). Paths outside `~/.ssh` return `None`.
fn resolve_identity_file(raw: &str, ssh_dir: Option<&Path>) -> Option<String> {
    let cleaned = unquote(raw.trim());
    if cleaned.is_empty() || cleaned.contains('%') {
        return None;
    }
    let normalized = cleaned.replace('\\', "/");
    let candidate = if let Some(rest) = normalized
        .strip_prefix("~/.ssh/")
        .or_else(|| normalized.strip_prefix("%d/.ssh/"))
    {
        rest.to_string()
    } else {
        let dir = ssh_dir?;
        let dir_norm = dir.to_string_lossy().replace('\\', "/");
        let prefix = format!("{}/", dir_norm.trim_end_matches('/'));
        normalized.strip_prefix(&prefix)?.to_string()
    };

    if candidate.is_empty()
        || candidate == "."
        || candidate == ".."
        || candidate.contains('/')
        || candidate.contains('\\')
        || candidate.ends_with(".pub")
    {
        return None;
    }
    Some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_concrete_hosts_defaults_and_skips_wildcards() {
        let cfg = r#"
# Global defaults
Host *
    User deploy
    Port 2222
    IdentityFile ~/.ssh/id_ed25519

Host prod-web
    HostName 203.0.113.10
    Port 2200
    IdentityFile "~/.ssh/id_prod"

Host staging-a staging-b
    HostName=198.51.100.5
    User=alice

Host *.internal !bastion
    User ops

Match host *.example.org
    User matchuser

Host root-box
    HostName 192.0.2.15
    User root
    IdentityFile /etc/outside/key
"#;
        let scan = parse_ssh_config(cfg, None);
        assert!(scan.found);
        assert_eq!(scan.skipped_wildcards, 3);
        assert_eq!(scan.candidates.len(), 4);

        assert_eq!(
            scan.candidates[0],
            SshConfigCandidate {
                alias: "prod-web".into(),
                host: "203.0.113.10".into(),
                port: 2200,
                username: Some("deploy".into()),
                key_path: Some("id_prod".into()),
                is_root: false,
            }
        );
        assert_eq!(scan.candidates[1].alias, "staging-a");
        assert_eq!(scan.candidates[1].host, "198.51.100.5");
        assert_eq!(scan.candidates[1].port, 2222);
        assert_eq!(scan.candidates[1].username.as_deref(), Some("alice"));
        assert_eq!(scan.candidates[1].key_path.as_deref(), Some("id_ed25519"));

        assert_eq!(scan.candidates[2].alias, "staging-b");

        assert_eq!(scan.candidates[3].alias, "root-box");
        assert!(scan.candidates[3].is_root);
        // Key outside ~/.ssh is ignored; falls back to global ~/.ssh/id_ed25519.
        assert_eq!(scan.candidates[3].key_path.as_deref(), Some("id_ed25519"));
    }

    #[test]
    fn values_before_the_first_host_apply_to_every_entry() {
        let cfg = "User deploy\nIdentityFile ~/.ssh/id_global\n\nHost web\n  HostName 203.0.113.10\n  User alice\n\nHost db\n  IdentityFile ~/.ssh/id_db\n\nHost *\n  User fallback\n  Port 2222\n";
        let found = parse_ssh_config(cfg, None).candidates;
        let user = |i: usize| found[i].username.as_deref();
        let key = |i: usize| found[i].key_path.as_deref();
        // OpenSSH keeps the first value it reads: the global one.
        assert_eq!((user(0), key(0)), (Some("deploy"), Some("id_global")));
        assert_eq!((user(1), key(1)), (Some("deploy"), Some("id_db")));
        assert_eq!((found[0].port, found[1].port), (2222, 2222));
    }

    #[test]
    fn reads_fake_ssh_config_from_temp_dir_and_handles_missing_file() {
        let dir =
            std::env::temp_dir().join(format!("pharos-ssh-config-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let missing = read_ssh_config_from_dir(&dir).unwrap();
        assert!(!missing.found);
        assert!(missing.candidates.is_empty());

        let key_full = dir.join("id_custom");
        let content = format!(
            "Host app\n  HostName 203.0.113.42\n  User bob\n  IdentityFile {}\n",
            key_full.display()
        );
        fs::write(dir.join("config"), content).unwrap();

        let found = read_ssh_config_from_dir(&dir).unwrap();
        assert!(found.found);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].alias, "app");
        assert_eq!(found.candidates[0].key_path.as_deref(), Some("id_custom"));

        // Oversized file is rejected.
        fs::write(dir.join("config"), vec![b'a'; MAX_SSH_CONFIG_BYTES + 10]).unwrap();
        assert_eq!(
            read_ssh_config_from_dir(&dir).unwrap_err(),
            "ssh_config_too_large"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
