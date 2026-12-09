//! Per-server metrics panel: range series for the node an SSH sheet is linked
//! to through its Prometheus label. An unlinked sheet makes no request.

use pharos_core::config::{secret_key_for_source, SecretStore};
use pharos_core::docker::current_unix_secs;
use pharos_core::prometheus::{find_probe, MetricsWindow, ProbeLookupError, ServerMetrics};
use tauri::State;

use crate::ssh::require_full;
use crate::AppState;

/// Stable error codes: `not_linked`, `probe_not_found`, `probe_ambiguous`,
/// `source_disabled`, `secret_unavailable`, `prom_unavailable`.
#[tauri::command]
pub async fn server_metrics(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    server_id: String,
    range: MetricsWindow,
) -> Result<ServerMetrics, String> {
    require_full(&window)?;
    // One lock at a time: never hold the config and the snapshot together.
    let label = state
        .config
        .lock()
        .map_err(|_| "config_lock".to_string())?
        .ssh_servers
        .iter()
        .find(|s| s.id == server_id)
        .and_then(|s| s.prometheus_label.clone())
        .filter(|l| !l.trim().is_empty())
        .ok_or_else(|| "not_linked".to_string())?;
    let (source_id, instance) = {
        let snapshot = state
            .snapshot
            .lock()
            .map_err(|_| "snapshot_lock".to_string())?;
        let (src, node) = find_probe(&snapshot, &label).map_err(|e| match e {
            ProbeLookupError::NotFound => "probe_not_found".to_string(),
            ProbeLookupError::Ambiguous => "probe_ambiguous".to_string(),
        })?;
        (src.source_id.clone(), node.instance.clone())
    };
    let source = state
        .config
        .lock()
        .map_err(|_| "config_lock".to_string())?
        .sources
        .iter()
        .find(|s| s.id == source_id && s.enabled)
        .cloned()
        .ok_or_else(|| "source_disabled".to_string())?;
    let secret = if source.has_secret {
        state
            .secrets
            .get(&secret_key_for_source(&source.id))
            .map_err(|_| "secret_unavailable".to_string())?
    } else {
        None
    };
    state
        .prom
        .fetch_server_metrics(
            &source,
            secret.as_deref(),
            &instance,
            range,
            current_unix_secs(),
        )
        .await
        .map_err(|_| "prom_unavailable".to_string())
}
