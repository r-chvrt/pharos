//! Local history of multi-server command runs (`multi-exec-history.json`).
//!
//! Stores the timestamp, command, targeted servers and per-server outcomes on
//! disk, bounded by entry count, per-output size and configurable retention
//! (`retention_days`, `0` = disabled). Any run whose command or any server
//! output looks like it contains a secret is skipped and never written to disk.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::multi_exec::{OutcomeStatus, ServerOutcome};

pub const HISTORY_FILE: &str = "multi-exec-history.json";
pub const DEFAULT_RETENTION_DAYS: u16 = 30;
pub const MAX_RETENTION_DAYS: u16 = 90;
pub const RETENTION_CHOICES: [u16; 5] = [0, 1, 7, 30, 90];
pub const MAX_ENTRIES: usize = 100;
/// Cap stored output per server to keep the local file small.
pub const MAX_ENTRY_OUTPUT_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryOutcome {
    pub server_id: String,
    pub server_label: String,
    pub status: OutcomeStatus,
    pub exit_status: Option<u32>,
    pub output: String,
    pub truncated: bool,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub timestamp_unix: u64,
    pub command: String,
    #[serde(default)]
    pub load_shell_config: bool,
    pub outcomes: Vec<HistoryOutcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordStatus {
    Saved,
    Disabled,
    SkippedSecret,
}

pub fn clamp_retention_days(days: u16) -> u16 {
    days.min(MAX_RETENTION_DAYS)
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Loads history entries from disk. Missing or corrupt files yield an empty
/// list so history never blocks the console.
pub fn load(path: &Path) -> Vec<HistoryEntry> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<HistoryEntry>>(&raw).unwrap_or_default()
}

/// Drops entries older than `retention_days` (or all entries when `0`), keeping
/// the most recent `MAX_ENTRIES` sorted newest-first.
pub fn prune(entries: Vec<HistoryEntry>, retention_days: u16, now: u64) -> Vec<HistoryEntry> {
    if retention_days == 0 {
        return Vec::new();
    }
    let cutoff = now.saturating_sub(u64::from(retention_days) * 86_400);
    let mut kept: Vec<HistoryEntry> = entries
        .into_iter()
        .filter(|e| e.timestamp_unix >= cutoff)
        .collect();
    kept.sort_by(|a, b| {
        b.timestamp_unix
            .cmp(&a.timestamp_unix)
            .then_with(|| b.id.cmp(&a.id))
    });
    kept.truncate(MAX_ENTRIES);
    kept
}

/// Writes the history atomically with owner-only permissions on Unix.
/// When empty, removes the file if it exists so cleared history leaves nothing on disk.
pub fn save(path: &Path, entries: &[HistoryEntry]) -> Result<(), std::io::Error> {
    if entries.is_empty() {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        };
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let payload = serde_json::to_string_pretty(entries).map_err(std::io::Error::other)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(HISTORY_FILE);
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    write_private(&tmp, payload.as_bytes())?;
    fs::rename(&tmp, path)
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), std::io::Error> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), std::io::Error> {
    fs::write(path, bytes)
}

fn cap_output(output: &str, already_truncated: bool) -> (String, bool) {
    if output.len() <= MAX_ENTRY_OUTPUT_BYTES {
        return (output.to_string(), already_truncated);
    }
    // Keep the tail (matching multi_exec), aligned on a UTF-8 char boundary.
    let mut start = output.len() - MAX_ENTRY_OUTPUT_BYTES;
    while !output.is_char_boundary(start) {
        start += 1;
    }
    (output[start..].to_string(), true)
}

/// Records one multi-server run if retention is enabled and neither the command
/// nor any server output looks like it contains a secret.
pub fn record_run(
    path: &Path,
    command: &str,
    load_shell_config: bool,
    outcomes: &[(String, &ServerOutcome)],
    retention_days: u16,
    now: u64,
    id: String,
) -> Result<RecordStatus, std::io::Error> {
    let retention = clamp_retention_days(retention_days);
    if retention == 0 {
        return Ok(RecordStatus::Disabled);
    }
    if contains_secret(command) || outcomes.iter().any(|(_, o)| contains_secret(&o.output)) {
        return Ok(RecordStatus::SkippedSecret);
    }
    let stored_outcomes = outcomes
        .iter()
        .map(|(label, o)| {
            let (output, truncated) = cap_output(&o.output, o.truncated);
            HistoryOutcome {
                server_id: o.server_id.clone(),
                server_label: label.clone(),
                status: o.status,
                exit_status: o.exit_status,
                output,
                truncated,
                duration_ms: o.duration_ms,
            }
        })
        .collect();
    let mut entries = load(path);
    entries.push(HistoryEntry {
        id,
        timestamp_unix: now,
        command: command.to_string(),
        load_shell_config,
        outcomes: stored_outcomes,
    });
    let pruned = prune(entries, retention, now);
    save(path, &pruned)?;
    Ok(RecordStatus::Saved)
}

pub fn delete_entry(
    path: &Path,
    entry_id: &str,
    retention_days: u16,
    now: u64,
) -> Result<Vec<HistoryEntry>, std::io::Error> {
    let mut entries = prune(load(path), clamp_retention_days(retention_days), now);
    entries.retain(|e| e.id != entry_id);
    save(path, &entries)?;
    Ok(entries)
}

pub fn clear(path: &Path) -> Result<(), std::io::Error> {
    save(path, &[])
}

/// Conservative heuristic: detects private keys, common API/VCS tokens, JWTs,
/// credentials embedded in URLs, CLI secret flags and `KEY=value` secret pairs.
pub fn contains_secret(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("-----begin ") && lower.contains("private key-----") {
        return true;
    }
    if has_known_token_prefix(text)
        || has_aws_access_key(text)
        || has_jwt(text)
        || has_url_credentials(&lower)
        || has_auth_header(&lower)
        || has_cli_secret_flag(&lower)
        || has_sensitive_kv(text)
    {
        return true;
    }
    false
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn has_known_token_prefix(text: &str) -> bool {
    const PREFIXES: &[(&str, usize)] = &[
        ("ghp_", 10),
        ("gho_", 10),
        ("ghu_", 10),
        ("ghs_", 10),
        ("ghr_", 10),
        ("github_pat_", 10),
        ("glpat-", 8),
        ("glrt-", 8),
        ("gldt-", 8),
        ("gloas-", 8),
        ("xoxb-", 8),
        ("xoxp-", 8),
        ("xoxa-", 8),
        ("xoxr-", 8),
        ("xoxs-", 8),
        ("sk-", 20),
    ];
    let bytes = text.as_bytes();
    for &(prefix, min_tail) in PREFIXES {
        let mut offset = 0;
        while let Some(pos) = text[offset..].find(prefix) {
            let start = offset + pos;
            let boundary_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let after = start + prefix.len();
            let tail_len = bytes[after..]
                .iter()
                .take_while(|&&b| is_token_char(b))
                .count();
            if boundary_ok && tail_len >= min_tail {
                return true;
            }
            offset = after;
        }
    }
    false
}

fn has_aws_access_key(text: &str) -> bool {
    let bytes = text.as_bytes();
    for prefix in ["AKIA", "ASIA"] {
        let mut offset = 0;
        while let Some(pos) = text[offset..].find(prefix) {
            let start = offset + pos;
            let boundary_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let after = start + 4;
            if boundary_ok
                && bytes.len() >= after + 16
                && bytes[after..after + 16]
                    .iter()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                let end = after + 16;
                let end_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
                if end_ok {
                    return true;
                }
            }
            offset = after;
        }
    }
    false
}

fn has_jwt(text: &str) -> bool {
    let mut offset = 0;
    while let Some(pos) = text[offset..].find("eyJ") {
        let start = offset + pos;
        let rest = &text[start..];
        let token_end = rest
            .bytes()
            .take_while(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            .count();
        let candidate = &rest[..token_end];
        let parts: Vec<&str> = candidate.split('.').collect();
        if parts.len() == 3
            && parts[0].len() >= 10
            && parts[1].starts_with("eyJ")
            && parts[1].len() >= 10
            && parts[2].len() >= 10
        {
            return true;
        }
        offset = start + 3;
    }
    false
}

fn has_url_credentials(lower: &str) -> bool {
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find("://") {
        let after = offset + pos + 3;
        let authority = lower[after..]
            .split(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '\'' | '"'))
            .next()
            .unwrap_or("");
        if let Some((userinfo, host)) = authority.split_once('@') {
            if !host.is_empty() {
                if let Some((user, pass)) = userinfo.split_once(':') {
                    if !user.is_empty() && !pass.is_empty() {
                        return true;
                    }
                }
            }
        }
        offset = after;
    }
    false
}

fn has_auth_header(lower: &str) -> bool {
    for line in lower.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("authorization:") {
            if !rest.trim().is_empty() {
                return true;
            }
        }
    }
    for scheme in ["bearer ", "basic "] {
        let mut offset = 0;
        while let Some(pos) = lower[offset..].find(scheme) {
            let start = offset + pos;
            let boundary_ok = start == 0 || !lower.as_bytes()[start - 1].is_ascii_alphanumeric();
            let after = start + scheme.len();
            let token_len = lower.as_bytes()[after..]
                .iter()
                .take_while(|&&b| is_token_char(b))
                .count();
            if boundary_ok && token_len >= 12 {
                return true;
            }
            offset = after;
        }
    }
    false
}

fn has_cli_secret_flag(lower: &str) -> bool {
    const SECRET_FLAGS: &[&str] = &[
        "--password",
        "--passwd",
        "--passphrase",
        "--secret",
        "--token",
        "--api-key",
        "--apikey",
        "--bearer",
        "--auth-token",
    ];
    let words: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&'))
        .filter(|w| !w.is_empty())
        .collect();
    for (idx, word) in words.iter().enumerate() {
        if *word == "sshpass" || word.ends_with("/sshpass") {
            return true;
        }
        for flag in SECRET_FLAGS {
            if *word == *flag && words.get(idx + 1).is_some() {
                return true;
            }
            if let Some(val) = word.strip_prefix(&format!("{flag}=")) {
                if !is_placeholder(val) {
                    return true;
                }
            }
        }
        if matches!(*word, "-u" | "--user") {
            if let Some(arg) = words.get(idx + 1) {
                let cleaned = arg.trim_matches(|c| c == '\'' || c == '"');
                if let Some((u, p)) = cleaned.split_once(':') {
                    if !u.is_empty() && !p.is_empty() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn is_sensitive_key(raw_key: &str) -> bool {
    let key = raw_key
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .to_ascii_lowercase();
    if key.is_empty() || key.len() > 64 {
        return false;
    }
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return false;
    }
    const EXACT: &[&str] = &[
        "password",
        "passwd",
        "passphrase",
        "secret",
        "token",
        "apikey",
        "api_key",
        "api-key",
        "access_key",
        "private_key",
        "client_secret",
        "auth_token",
        "access_token",
        "refresh_token",
        "db_pass",
        "db_password",
        "pgpassword",
        "mysql_pwd",
        "jwt_secret",
        "webhook_secret",
        "signing_key",
        "encryption_key",
        "master_key",
        "cookie",
        "set-cookie",
    ];
    if EXACT.contains(&key.as_str()) {
        return true;
    }
    const SUFFIXES: &[&str] = &[
        "_password",
        "-password",
        "_passwd",
        "_passphrase",
        "_secret",
        "-secret",
        "_token",
        "-token",
        "_api_key",
        "-api-key",
        "_apikey",
        "_private_key",
        "_access_key",
        "_auth_key",
    ];
    SUFFIXES.iter().any(|suffix| key.ends_with(suffix))
}

fn is_placeholder(raw: &str) -> bool {
    let v = raw
        .trim()
        .trim_end_matches([',', ';', '}', ']'])
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .to_ascii_lowercase();
    v.is_empty()
        || matches!(
            v.as_str(),
            "null" | "none" | "false" | "true" | "0" | "<redacted>" | "redacted" | "***" | "..."
        )
        || v.chars().all(|c| c == '*' || c == '•')
}

fn has_sensitive_kv(text: &str) -> bool {
    for line in text.lines() {
        // Split on whitespace for inline `KEY=value` shell commands, and also check full lines for `key: value`.
        for token in line.split_whitespace() {
            if let Some((k, v)) = token.split_once('=') {
                let k = k.strip_prefix("export ").unwrap_or(k);
                if is_sensitive_key(k) && !is_placeholder(v) {
                    return true;
                }
            }
        }
        let trimmed = line.trim();
        let trimmed = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        for sep in ['=', ':'] {
            if let Some((k, v)) = trimmed.split_once(sep) {
                let k_clean = k.trim().trim_start_matches(['-', '{', ',']).trim();
                if is_sensitive_key(k_clean) && !is_placeholder(v) {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_outcome(server_id: &str, output: &str) -> ServerOutcome {
        ServerOutcome {
            server_id: server_id.into(),
            status: OutcomeStatus::Ok,
            exit_status: Some(0),
            output: output.into(),
            truncated: false,
            duration_ms: 42,
        }
    }

    #[test]
    fn benign_commands_and_outputs_are_not_flagged_as_secrets() {
        for text in [
            "uptime",
            "df -h",
            "free -h",
            "docker ps --format '{{.Names}}\\t{{.Status}}'",
            "journalctl -p err -n 20 --no-pager",
            "systemctl --failed --no-pager",
            "19:05:12 up 14 days, 2 users, load average: 0.12, 0.10, 0.09",
            "sshd[123]: Failed password for invalid user admin from 203.0.113.5",
            "TOKEN_COUNT=0",
            "password: null",
            "api_key: <redacted>",
        ] {
            assert!(!contains_secret(text), "unexpected secret match: {text}");
        }
    }

    #[test]
    fn sensitive_commands_and_outputs_are_detected() {
        for text in [
            "export API_TOKEN=supersecret12345",
            "curl -H 'Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123def456' https://example.test",
            "curl -u admin:hunter2 https://example.test",
            "curl https://alice:s3cr3t@example.test/api",
            "sshpass -p hunter2 ssh user@host",
            "mytool --password secretvalue",
            "DB_PASSWORD=my-prod-pass",
            "{\"client_secret\": \"abc123456\"}",
            "ghp_1234567890abcdef123456",
            "glpat-abcdef12345678",
            "AKIAIOSFODNN7EXAMPLE",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjE=",
        ] {
            assert!(contains_secret(text), "missed secret: {text}");
        }
    }

    #[test]
    fn record_prune_delete_and_clear_round_trip() {
        let dir = std::env::temp_dir().join(format!("pharos-hist-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join(HISTORY_FILE);
        let ok = sample_outcome("zephyr", "up 5 days\n");
        let now = 1_700_000_000u64;

        // Disabled retention records nothing.
        assert_eq!(
            record_run(
                &path,
                "uptime",
                false,
                &[("Zephyr".into(), &ok)],
                0,
                now,
                "1".into()
            )
            .unwrap(),
            RecordStatus::Disabled
        );
        assert!(!path.exists());

        // Secret in command or output is skipped.
        assert_eq!(
            record_run(
                &path,
                "DB_PASSWORD=hunter2 ./migrate",
                false,
                &[("Zephyr".into(), &ok)],
                30,
                now,
                "2".into()
            )
            .unwrap(),
            RecordStatus::SkippedSecret
        );
        let leaky = sample_outcome("zephyr", "GITLAB_TOKEN=glpat-abcdef12345678\n");
        assert_eq!(
            record_run(
                &path,
                "env",
                false,
                &[("Zephyr".into(), &leaky)],
                30,
                now,
                "3".into()
            )
            .unwrap(),
            RecordStatus::SkippedSecret
        );
        assert!(!path.exists());

        // Normal runs are stored newest first and pruned by retention.
        assert_eq!(
            record_run(
                &path,
                "uptime",
                false,
                &[("Zephyr".into(), &ok)],
                30,
                now - 10 * 86_400,
                "old".into()
            )
            .unwrap(),
            RecordStatus::Saved
        );
        assert_eq!(
            record_run(
                &path,
                "df -h",
                true,
                &[("Zephyr".into(), &ok)],
                30,
                now,
                "recent".into()
            )
            .unwrap(),
            RecordStatus::Saved
        );
        let loaded = prune(load(&path), 30, now);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, "recent");
        assert_eq!(loaded[1].id, "old");

        // Tighter retention drops the 10-day-old entry.
        let seven = prune(load(&path), 7, now);
        assert_eq!(seven.len(), 1);
        assert_eq!(seven[0].id, "recent");

        // Delete one entry, then clear removes the file.
        let after_del = delete_entry(&path, "recent", 30, now).unwrap();
        assert_eq!(after_del.len(), 1);
        clear(&path).unwrap();
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_outputs_are_capped_on_utf8_boundaries() {
        let mut big = "é".repeat(MAX_ENTRY_OUTPUT_BYTES);
        big.push_str("\nend");
        let (capped, truncated) = cap_output(&big, false);
        assert!(truncated);
        assert!(capped.len() <= MAX_ENTRY_OUTPUT_BYTES);
        assert!(capped.ends_with("\nend"));
    }
}
