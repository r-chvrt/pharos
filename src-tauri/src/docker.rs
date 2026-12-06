//! Read-only Docker view: reads cAdvisor metrics from the configured
//! Prometheus sources. No Docker socket, no SSH command, no container action.

use pharos_core::config::{secret_key_for_source, SecretStore};
use pharos_core::docker::{
    current_unix_secs, fetch_snapshot, DockerSnapshot, DockerSourceSnapshot,
};
use pharos_core::models::SourceConfig;
use tauri::State;

use crate::AppState;

struct Spawned {
    index: usize,
    source: SourceConfig,
    handle: tokio::task::JoinHandle<DockerSourceSnapshot>,
}

/// Reads every enabled Prometheus source in parallel. Sources are independent:
/// one unreachable host does not hide the others.
#[tauri::command]
pub async fn docker_snapshot(state: State<'_, AppState>) -> Result<DockerSnapshot, String> {
    let now = current_unix_secs();
    let sources: Vec<SourceConfig> = {
        let config = state
            .config
            .lock()
            .map_err(|_| "Verrou configuration indisponible".to_string())?;
        config
            .sources
            .iter()
            .filter(|source| source.enabled)
            .cloned()
            .collect()
    };

    let client = state.prom.clone();
    let mut spawned: Vec<Spawned> = Vec::with_capacity(sources.len());
    let mut rows: Vec<(usize, DockerSourceSnapshot)> = Vec::new();

    for (index, source) in sources.into_iter().enumerate() {
        let secret = if source.has_secret {
            match state.secrets.get(&secret_key_for_source(&source.id)) {
                Ok(secret) => secret,
                Err(err) => {
                    rows.push((
                        index,
                        DockerSourceSnapshot::failed(
                            &source,
                            now,
                            format!("Coffre de secrets indisponible : {err}"),
                        ),
                    ));
                    continue;
                }
            }
        } else {
            None
        };

        let client = client.clone();
        let owned = source.clone();
        let handle =
            tokio::spawn(
                async move { fetch_snapshot(&client, &owned, secret.as_deref(), now).await },
            );
        spawned.push(Spawned {
            index,
            source,
            handle,
        });
    }

    for task in spawned {
        match task.handle.await {
            Ok(snapshot) => rows.push((task.index, snapshot)),
            Err(err) => rows.push((
                task.index,
                DockerSourceSnapshot::failed(
                    &task.source,
                    now,
                    format!("Lecture interrompue : {err}"),
                ),
            )),
        }
    }

    rows.sort_by_key(|(index, _)| *index);

    Ok(DockerSnapshot {
        fetched_at_unix: now,
        sources: rows.into_iter().map(|(_, snapshot)| snapshot).collect(),
    })
}
