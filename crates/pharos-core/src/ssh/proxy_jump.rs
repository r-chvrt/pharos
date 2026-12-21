//! Preflight for one explicit, ordered SSH route. No network or secret access.
use std::{collections::HashSet, net::IpAddr, path::Path};

use serde::{Deserialize, Serialize};

use super::{
    ConfigError, SshServerConfig, invalid, normalize_fingerprint, root, validate_host,
    validate_username,
};

/// Longest chain accepted (OpenSSH has no limit; four hops is already unusual).
pub const MAX_JUMPS: usize = 4;

fn id_is_valid(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Save-time check of a sheet's chain: known, distinct sheets other than itself.
/// Hosts, accounts and pins are checked again by [`JumpRoute::resolve`] at
/// every connection, so a later edit of a hop sheet can never be skipped.
pub fn check_ids(
    ids: &[String],
    own_id: &str,
    servers: &[SshServerConfig],
) -> Result<Vec<String>, ConfigError> {
    if ids.len() > MAX_JUMPS {
        return Err(invalid("ssh_jump_too_many"));
    }
    let mut seen = HashSet::new();
    for id in ids {
        if !id_is_valid(id) || id == own_id || !seen.insert(id.as_str()) {
            return Err(invalid("ssh_jump_id"));
        }
        if !servers.iter().any(|s| &s.id == id) {
            return Err(invalid("ssh_jump_missing"));
        }
    }
    Ok(ids.to_vec())
}

/// Per-destination selection. Never infer hops from host names or shell commands.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JumpRoute {
    #[serde(default)]
    pub jump_server_ids: Vec<String>,
}

fn endpoint(server: &SshServerConfig) -> Result<(String, u16), ConfigError> {
    let host = validate_host(&server.host)?;
    if host != server.host
        || server.port == 0
        || validate_username(&server.username, server.allow_root)? != server.username
    {
        return Err(invalid("ssh_jump_endpoint"));
    }
    root::check_root_policy(server).map_err(ConfigError::Invalid)?;
    let pin = server
        .host_key_fingerprint
        .as_deref()
        .ok_or_else(|| invalid("ssh_jump_pin"))?;
    if normalize_fingerprint(pin)? != pin {
        return Err(invalid("ssh_jump_pin"));
    }
    let canonical = if let Ok(ip) = host.parse::<IpAddr>() {
        ip.to_canonical().to_string()
    } else {
        let name = host.strip_suffix('.').unwrap_or(&host);
        if name.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            || name.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err(invalid("ssh_jump_endpoint"));
        }
        name.to_ascii_lowercase()
    };
    Ok((canonical, server.port))
}

impl JumpRoute {
    /// Chain stored on a server sheet.
    pub fn of(server: &SshServerConfig) -> Self {
        Self {
            jump_server_ids: server.jump_server_ids.clone(),
        }
    }

    /// An error must abort the connection, never retry it directly.
    pub fn resolve<'a>(
        &self,
        target: &SshServerConfig,
        servers: &'a [SshServerConfig],
    ) -> Result<Vec<&'a SshServerConfig>, ConfigError> {
        if self.jump_server_ids.is_empty() {
            return Ok(Vec::new());
        }
        if self.jump_server_ids.len() > MAX_JUMPS {
            return Err(invalid("ssh_jump_too_many"));
        }
        let mut seen = HashSet::from([endpoint(target)?]);
        let mut hops = Vec::new();
        for id in &self.jump_server_ids {
            if !id_is_valid(id) || id == &target.id {
                return Err(invalid("ssh_jump_id"));
            }
            let mut matches = servers.iter().filter(|s| &s.id == id);
            let hop = matches.next().ok_or_else(|| invalid("ssh_jump_missing"))?;
            // No implicit privileged session on an intermediate host.
            if matches.next().is_some() || root::is_root(hop) || !seen.insert(endpoint(hop)?) {
                return Err(invalid("ssh_jump_invalid"));
            }
            hops.push(hop);
        }
        Ok(hops)
    }

    /// Audit the preflight outcome, not a successful connection.
    pub fn prepare<'a>(
        &self,
        target: &SshServerConfig,
        servers: &'a [SshServerConfig],
        log: &Path,
    ) -> Result<Vec<&'a SshServerConfig>, ConfigError> {
        let result = self.resolve(target, servers);
        if !self.jump_server_ids.is_empty() {
            let event = if result.is_ok() {
                "jump_validated"
            } else {
                "jump_rejected"
            };
            root::append_audit(log, event, target).map_err(|_| invalid("ssh_jump_audit"))?;
        }
        result
    }
}
