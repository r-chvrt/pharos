//! Read-only container view built from the cAdvisor metrics an existing
//! Prometheus source may expose.
//!
//! Nothing here can act on a container: there is no Docker socket, no SSH
//! command and no start/stop/restart/log request. Every measured field is
//! optional so the UI can show "non disponible" instead of a fake zero, and a
//! source without cAdvisor is reported as such rather than as an empty host.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::models::SourceConfig;
use crate::prometheus::{AuthRef, PromVectorSample, PrometheusClient};

/// cAdvisor always exports at least the root cgroup, so a positive count means
/// cAdvisor is present even when no application container is running.
pub const PRESENCE_QUERY: &str = "count(container_memory_working_set_bytes)";
pub const CPU_QUERY: &str = r#"sum by (instance, server, job, name, id, image) (rate(container_cpu_usage_seconds_total{name!="",name!~".*[.]slice"}[2m])) * 100"#;
pub const MEMORY_QUERY: &str = r#"sum by (instance, server, job, name, id) (container_memory_working_set_bytes{name!="",name!~".*[.]slice"})"#;
pub const LIMIT_QUERY: &str = r#"max by (instance, server, job, name, id) (container_spec_memory_limit_bytes{name!="",name!~".*[.]slice"})"#;
pub const UPTIME_QUERY: &str = r#"max by (instance, server, job, name, id) (time() - container_start_time_seconds{name!="",name!~".*[.]slice"})"#;
/// Age of the last cAdvisor sighting, in seconds, computed by Prometheus so the
/// PC clock and the server clocks can differ.
pub const LAST_SEEN_QUERY: &str = r#"max by (instance, server, job, name, id, image) (time() - container_last_seen{name!="",name!~".*[.]slice"})"#;
/// cAdvisor does not export a restart counter for plain Docker; the query stays
/// empty there and the UI shows "non disponible".
pub const RESTARTS_QUERY: &str = r#"max by (instance, server, job, name, id) (container_restart_count{name!="",name!~".*[.]slice"})"#;

/// `container_last_seen` older than this is reported as stopped.
const STALE_AFTER_SECS: u64 = 120;
/// Anything at or above this looks like the "no limit" sentinel.
const UNLIMITED_BYTES: f64 = 1e18;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DockerState {
    Running,
    Stopped,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DockerSourceStatus {
    /// cAdvisor answered; the container list may still be empty.
    Ok,
    /// The source answered but exposes no cAdvisor series.
    NoCadvisor,
    /// Some container queries failed; the rows below only carry the others.
    Partial,
    /// Prometheus was unreachable or every container query failed.
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerContainer {
    /// cAdvisor `instance` label: the scrape endpoint that reported the container.
    pub instance: Option<String>,
    /// `server` label, when the scrape config sets one (promxy, several hosts).
    pub server: Option<String>,
    /// `job` label of the scrape config.
    pub job: Option<String>,
    pub name: String,
    pub image: Option<String>,
    pub state: DockerState,
    /// Percent of one CPU core; 250 means 2.5 cores.
    pub cpu_percent: Option<f64>,
    pub memory_used_bytes: Option<u64>,
    /// `None` when cAdvisor reports no limit or the unlimited sentinel.
    pub memory_limit_bytes: Option<u64>,
    pub restarts: Option<u64>,
    pub uptime_seconds: Option<u64>,
    /// Age in seconds, measured by Prometheus (`time() - container_last_seen`).
    pub last_seen_seconds: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerSourceSnapshot {
    pub source_id: String,
    pub source_name: String,
    pub url: String,
    pub status: DockerSourceStatus,
    /// `Some` with `Error` (fatal) and with `Partial` (first failed query, for diagnosis).
    pub error: Option<String>,
    /// Queries that failed on a `Partial` source, by UI label ("CPU", "mémoire"...).
    pub missing: Vec<String>,
    pub containers: Vec<DockerContainer>,
    pub fetched_at_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerSnapshot {
    pub fetched_at_unix: u64,
    pub sources: Vec<DockerSourceSnapshot>,
}

impl DockerSourceSnapshot {
    fn empty(
        source: &SourceConfig,
        now: u64,
        status: DockerSourceStatus,
        error: Option<String>,
    ) -> Self {
        Self {
            source_id: source.id.clone(),
            source_name: source.name.clone(),
            url: source.url.clone(),
            status,
            error,
            missing: Vec::new(),
            containers: Vec::new(),
            fetched_at_unix: now,
        }
    }

    pub fn failed(source: &SourceConfig, now: u64, error: String) -> Self {
        Self::empty(source, now, DockerSourceStatus::Error, Some(error))
    }

    pub fn no_cadvisor(source: &SourceConfig, now: u64) -> Self {
        Self::empty(source, now, DockerSourceStatus::NoCadvisor, None)
    }
}

/// Instant-vector answers of the per-container queries.
#[derive(Default)]
pub(crate) struct RawDockerMetrics<'a> {
    pub(crate) presence: &'a [PromVectorSample],
    pub(crate) cpu: &'a [PromVectorSample],
    pub(crate) memory: &'a [PromVectorSample],
    pub(crate) limit: &'a [PromVectorSample],
    pub(crate) uptime: &'a [PromVectorSample],
    pub(crate) last_seen: &'a [PromVectorSample],
    pub(crate) restarts: &'a [PromVectorSample],
}

#[derive(Default)]
struct Row {
    image: Option<String>,
    image_score: f64,
    cpu: Option<f64>,
    memory_used: Option<u64>,
    memory_limit: Option<u64>,
    restarts: Option<u64>,
    uptime: Option<u64>,
    /// Seconds since Prometheus last saw the container.
    last_seen_age: Option<u64>,
}

fn label<'a>(sample: &'a PromVectorSample, key: &str) -> Option<&'a str> {
    sample
        .metric
        .get(key)
        .map(String::as_str)
        .filter(|v| !v.is_empty())
}

fn value(sample: &PromVectorSample) -> Option<f64> {
    sample.value.1.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn to_u64(value: f64) -> Option<u64> {
    (value.is_finite() && value >= 0.0).then(|| value.round() as u64)
}

fn non_empty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

fn memory_limit(value: f64) -> Option<u64> {
    let bytes = to_u64(value)?;
    (bytes > 0 && (bytes as f64) < UNLIMITED_BYTES).then_some(bytes)
}

/// cAdvisor does not expose Docker's state: only a recent sighting is proof of
/// life. No sighting at all means unknown, never "running".
fn state_of(row: &Row) -> DockerState {
    match row.last_seen_age {
        Some(age) if age <= STALE_AFTER_SECS => DockerState::Running,
        Some(_) => DockerState::Stopped,
        None => DockerState::Unknown,
    }
}

/// `server` and `job` are part of the identity: two hosts scraped at the same
/// `cadvisor:8080` address must not be merged into one row.
type RowKey = (String, String, String, String);

fn row_key(sample: &PromVectorSample, name: &str) -> RowKey {
    (
        label(sample, "instance").unwrap_or("").to_string(),
        label(sample, "server").unwrap_or("").to_string(),
        label(sample, "job").unwrap_or("").to_string(),
        name.to_string(),
    )
}

/// A recreated container keeps its name but gets a new cgroup `id`, and the old
/// series are still returned until Prometheus marks them stale. Per row, keep the
/// most recently seen id, then the youngest one.
fn current_ids(metrics: &RawDockerMetrics<'_>) -> BTreeMap<RowKey, String> {
    let mut seen: BTreeMap<(RowKey, String), (u64, u64)> = BTreeMap::new();
    let mut note = |samples: &[PromVectorSample], last_seen: bool| {
        for sample in samples {
            let (Some(name), Some(id)) = (label(sample, "name"), label(sample, "id")) else {
                continue;
            };
            let entry = seen
                .entry((row_key(sample, name), id.to_string()))
                .or_insert((u64::MAX, u64::MAX));
            if let Some(v) = value(sample).and_then(|v| to_u64(v.max(0.0))) {
                if last_seen {
                    entry.0 = entry.0.min(v);
                } else {
                    entry.1 = entry.1.min(v);
                }
            }
        }
    };
    note(metrics.last_seen, true);
    note(metrics.uptime, false);
    let mut best: BTreeMap<RowKey, ((u64, u64), String)> = BTreeMap::new();
    for ((key, id), score) in seen {
        match best.get(&key) {
            Some((current, _)) if *current <= score => {}
            _ => {
                best.insert(key, (score, id));
            }
        }
    }
    best.into_iter().map(|(key, (_, id))| (key, id)).collect()
}

/// Turns the raw Prometheus answers into the per-container rows sent to the UI.
/// Pure, so the mapping is testable without a server.
pub(crate) fn assemble(
    source: &SourceConfig,
    now_unix: u64,
    metrics: RawDockerMetrics<'_>,
) -> DockerSourceSnapshot {
    let now = if now_unix == 0 {
        current_unix_secs()
    } else {
        now_unix
    };

    let present = metrics
        .presence
        .iter()
        .filter_map(value)
        .any(|count| count > 0.0);
    if !present {
        return DockerSourceSnapshot::no_cadvisor(source, now);
    }

    let current = current_ids(&metrics);
    // Samples without an id, or rows without age/uptime data, are all kept.
    let is_current =
        |sample: &PromVectorSample, key: &RowKey| match (current.get(key), label(sample, "id")) {
            (Some(wanted), Some(id)) => wanted == id,
            _ => true,
        };
    let mut rows: BTreeMap<RowKey, Row> = BTreeMap::new();

    for sample in metrics.cpu {
        let Some(name) = label(sample, "name") else {
            continue;
        };
        let key = row_key(sample, name);
        if !is_current(sample, &key) {
            continue;
        }
        let row = rows.entry(key).or_default();
        if let Some(cpu) = value(sample) {
            let cpu = cpu.max(0.0);
            row.cpu = Some(row.cpu.map_or(cpu, |previous| previous.max(cpu)));
            // During a rollout several images can share a name: keep the image
            // of the busiest series.
            if let Some(image) = label(sample, "image") {
                if row.image.is_none() || cpu >= row.image_score {
                    row.image = Some(image.to_string());
                    row.image_score = cpu;
                }
            }
        }
    }

    for sample in metrics.memory {
        let (Some(name), Some(used)) = (label(sample, "name"), value(sample)) else {
            continue;
        };
        let key = row_key(sample, name);
        if !is_current(sample, &key) {
            continue;
        }
        let row = rows.entry(key).or_default();
        if let Some(used) = to_u64(used) {
            row.memory_used = Some(row.memory_used.map_or(used, |previous| previous.max(used)));
        }
    }

    for sample in metrics.limit {
        let Some(name) = label(sample, "name") else {
            continue;
        };
        let key = row_key(sample, name);
        if !is_current(sample, &key) {
            continue;
        }
        let row = rows.entry(key).or_default();
        // A limit series still means the container exists, even when it has no limit.
        if let Some(limit) = value(sample).and_then(memory_limit) {
            row.memory_limit = Some(limit);
        }
    }

    for sample in metrics.uptime {
        let (Some(name), Some(uptime)) = (label(sample, "name"), value(sample)) else {
            continue;
        };
        if let Some(uptime) = to_u64(uptime) {
            let key = row_key(sample, name);
            if !is_current(sample, &key) {
                continue;
            }
            rows.entry(key).or_default().uptime = Some(uptime);
        }
    }

    for sample in metrics.last_seen {
        let (Some(name), Some(age)) = (label(sample, "name"), value(sample)) else {
            continue;
        };
        let key = row_key(sample, name);
        if !is_current(sample, &key) {
            continue;
        }
        let row = rows.entry(key).or_default();
        if let Some(age) = to_u64(age.max(0.0)) {
            row.last_seen_age = Some(age);
        }
        // CPU is the main image source; keep this one as a fallback so a failed
        // CPU query does not make the image disappear silently.
        if row.image.is_none() {
            if let Some(image) = label(sample, "image") {
                row.image = Some(image.to_string());
            }
        }
    }

    for sample in metrics.restarts {
        let (Some(name), Some(restarts)) = (label(sample, "name"), value(sample)) else {
            continue;
        };
        if let Some(restarts) = to_u64(restarts) {
            let key = row_key(sample, name);
            if !is_current(sample, &key) {
                continue;
            }
            rows.entry(key).or_default().restarts = Some(restarts);
        }
    }

    let containers = rows
        .into_iter()
        .map(|((instance, server, job, name), row)| DockerContainer {
            instance: non_empty(instance),
            server: non_empty(server),
            job: non_empty(job),
            name,
            image: row.image.clone(),
            state: state_of(&row),
            cpu_percent: row.cpu,
            memory_used_bytes: row.memory_used,
            memory_limit_bytes: row.memory_limit,
            restarts: row.restarts,
            uptime_seconds: row.uptime,
            last_seen_seconds: row.last_seen_age,
        })
        .collect();

    DockerSourceSnapshot {
        source_id: source.id.clone(),
        source_name: source.name.clone(),
        url: source.url.clone(),
        status: DockerSourceStatus::Ok,
        error: None,
        missing: Vec::new(),
        containers,
        fetched_at_unix: now,
    }
}

/// Keeps the successful answers and records the failures, so a partial source is
/// reported instead of silently turning into an empty host.
fn collect(
    result: Result<Vec<PromVectorSample>, crate::prometheus::PromError>,
    name: &str,
    missing: &mut Vec<String>,
    first_error: &mut Option<String>,
) -> Vec<PromVectorSample> {
    match result {
        Ok(samples) => samples,
        Err(err) => {
            missing.push(name.to_string());
            if first_error.is_none() {
                *first_error = Some(err.to_string());
            }
            Vec::new()
        }
    }
}

/// Reads one source. A missing cAdvisor is a normal answer (`NoCadvisor`), not
/// an error; failed container queries produce `Partial` (or `Error` when none
/// succeeded), never an empty list presented as a healthy host.
pub async fn fetch_snapshot(
    client: &PrometheusClient,
    source: &SourceConfig,
    secret: Option<&str>,
    now_unix: u64,
) -> DockerSourceSnapshot {
    let now = if now_unix == 0 {
        current_unix_secs()
    } else {
        now_unix
    };
    let auth = AuthRef {
        kind: source.auth_type,
        username: source.username.as_deref(),
        secret,
    };
    let base = source.url.as_str();

    let presence = match client.query_instant(base, PRESENCE_QUERY, auth).await {
        Ok(samples) => samples,
        Err(err) => return DockerSourceSnapshot::failed(source, now, err.to_string()),
    };
    if !presence.iter().filter_map(value).any(|count| count > 0.0) {
        return DockerSourceSnapshot::no_cadvisor(source, now);
    }

    let (cpu, memory, limit, uptime, last_seen, restarts) = tokio::join!(
        client.query_instant(base, CPU_QUERY, auth),
        client.query_instant(base, MEMORY_QUERY, auth),
        client.query_instant(base, LIMIT_QUERY, auth),
        client.query_instant(base, UPTIME_QUERY, auth),
        client.query_instant(base, LAST_SEEN_QUERY, auth),
        client.query_instant(base, RESTARTS_QUERY, auth),
    );

    let mut missing: Vec<String> = Vec::new();
    let mut first_error: Option<String> = None;
    let cpu = collect(cpu, "CPU", &mut missing, &mut first_error);
    let memory = collect(memory, "mémoire", &mut missing, &mut first_error);
    let limit = collect(limit, "limite mémoire", &mut missing, &mut first_error);
    let uptime = collect(uptime, "uptime", &mut missing, &mut first_error);
    let last_seen = collect(last_seen, "dernier vu", &mut missing, &mut first_error);
    let restarts = collect(restarts, "redémarrages", &mut missing, &mut first_error);

    if missing.len() == 6 {
        let detail = first_error.unwrap_or_else(|| "erreur inconnue".to_string());
        return DockerSourceSnapshot::failed(
            source,
            now,
            format!("Métriques des conteneurs illisibles : {detail}"),
        );
    }

    let mut snapshot = assemble(
        source,
        now,
        RawDockerMetrics {
            presence: &presence,
            cpu: &cpu,
            memory: &memory,
            limit: &limit,
            uptime: &uptime,
            last_seen: &last_seen,
            restarts: &restarts,
        },
    );
    if !missing.is_empty() {
        snapshot.status = DockerSourceStatus::Partial;
        snapshot.missing = missing;
        // Keep the first error for diagnosis instead of losing it with the status.
        snapshot.error = first_error;
    }
    snapshot
}

pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn sample(labels: &[(&str, &str)], value: &str) -> PromVectorSample {
        PromVectorSample {
            metric: labels
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<_, _>>(),
            value: (0.0, value.to_string()),
        }
    }

    fn source() -> SourceConfig {
        SourceConfig {
            id: "arcturus".into(),
            name: "Arcturus".into(),
            url: "http://192.168.50.20:9090".into(),
            enabled: true,
            auth_type: crate::models::AuthType::None,
            username: None,
            has_secret: false,
            nodes: Vec::new(),
        }
    }

    fn presence(count: &str) -> Vec<PromVectorSample> {
        vec![sample(&[], count)]
    }

    #[test]
    fn assemble_maps_every_field() {
        let cpu = vec![
            sample(
                &[
                    ("instance", "cadvisor:8080"),
                    ("server", "arcturus"),
                    ("job", "cadvisor"),
                    ("name", "nginx"),
                    ("image", "nginx:1.29"),
                ],
                "12.5",
            ),
            sample(&[("name", "postgres"), ("image", "postgres:17")], "3"),
        ];
        let memory = vec![
            sample(
                &[
                    ("instance", "cadvisor:8080"),
                    ("server", "arcturus"),
                    ("job", "cadvisor"),
                    ("name", "nginx"),
                ],
                "104857600",
            ),
            sample(&[("name", "postgres")], "268435456"),
        ];
        let limit = vec![
            sample(
                &[
                    ("instance", "cadvisor:8080"),
                    ("server", "arcturus"),
                    ("job", "cadvisor"),
                    ("name", "nginx"),
                ],
                "536870912",
            ),
            sample(&[("name", "postgres")], "0"),
        ];
        let uptime = vec![
            sample(
                &[
                    ("instance", "cadvisor:8080"),
                    ("server", "arcturus"),
                    ("job", "cadvisor"),
                    ("name", "nginx"),
                ],
                "3600",
            ),
            sample(&[("name", "postgres")], "86400"),
        ];
        let last_seen = vec![
            sample(
                &[
                    ("instance", "cadvisor:8080"),
                    ("server", "arcturus"),
                    ("job", "cadvisor"),
                    ("name", "nginx"),
                ],
                "10",
            ),
            sample(&[("name", "postgres")], "30"),
        ];
        let restarts = vec![sample(
            &[
                ("instance", "cadvisor:8080"),
                ("server", "arcturus"),
                ("job", "cadvisor"),
                ("name", "nginx"),
            ],
            "2",
        )];

        let listing = assemble(
            &source(),
            1000,
            RawDockerMetrics {
                presence: &presence("4"),
                cpu: &cpu,
                memory: &memory,
                limit: &limit,
                uptime: &uptime,
                last_seen: &last_seen,
                restarts: &restarts,
            },
        );

        assert_eq!(listing.status, DockerSourceStatus::Ok);
        assert!(listing.error.is_none());
        assert!(listing.missing.is_empty());
        assert_eq!(listing.containers.len(), 2);

        let by_name = |wanted: &str| {
            listing
                .containers
                .iter()
                .find(|row| row.name == wanted)
                .unwrap()
        };
        let nginx = by_name("nginx");
        assert_eq!(nginx.name, "nginx");
        assert_eq!(nginx.instance.as_deref(), Some("cadvisor:8080"));
        assert_eq!(nginx.server.as_deref(), Some("arcturus"));
        assert_eq!(nginx.job.as_deref(), Some("cadvisor"));
        assert_eq!(nginx.image.as_deref(), Some("nginx:1.29"));
        assert_eq!(nginx.state, DockerState::Running);
        assert_eq!(nginx.cpu_percent, Some(12.5));
        assert_eq!(nginx.memory_used_bytes, Some(104_857_600));
        assert_eq!(nginx.memory_limit_bytes, Some(536_870_912));
        assert_eq!(nginx.restarts, Some(2));
        assert_eq!(nginx.uptime_seconds, Some(3600));
        assert_eq!(nginx.last_seen_seconds, Some(10));

        let postgres = by_name("postgres");
        assert_eq!(postgres.name, "postgres");
        assert_eq!(postgres.instance, None);
        // Zero limit means "no limit", not zero bytes.
        assert_eq!(postgres.memory_limit_bytes, None);
        // No restart metric for this one: unavailable, not zero.
        assert_eq!(postgres.restarts, None);
    }

    #[test]
    fn presence_zero_reports_no_cadvisor() {
        let listing = assemble(
            &source(),
            1000,
            RawDockerMetrics {
                presence: &presence("0"),
                ..RawDockerMetrics::default()
            },
        );
        assert_eq!(listing.status, DockerSourceStatus::NoCadvisor);
        assert!(listing.containers.is_empty());
        assert!(listing.error.is_none());
    }

    #[test]
    fn unlimited_and_missing_limits_are_not_reported_as_zero() {
        let memory = vec![sample(&[("name", "a")], "1024")];
        let limit = vec![
            sample(&[("name", "a")], "9223372036854771712"),
            sample(&[("name", "b")], "0"),
        ];
        let listing = assemble(
            &source(),
            1000,
            RawDockerMetrics {
                presence: &presence("1"),
                memory: &memory,
                limit: &limit,
                ..RawDockerMetrics::default()
            },
        );
        assert_eq!(listing.containers.len(), 2);
        assert_eq!(listing.containers[0].memory_limit_bytes, None);
        assert_eq!(listing.containers[1].memory_limit_bytes, None);
    }

    #[test]
    fn stale_last_seen_is_stopped_and_missing_sighting_is_unknown() {
        let last_seen = vec![
            sample(&[("name", "fresh")], "10"),
            sample(&[("name", "old")], "3600"),
        ];
        let cpu = vec![sample(&[("name", "blind")], "1")];
        let listing = assemble(
            &source(),
            1000,
            RawDockerMetrics {
                presence: &presence("3"),
                cpu: &cpu,
                last_seen: &last_seen,
                ..RawDockerMetrics::default()
            },
        );
        // Sorted by (instance, server, job, name): all empty then name.
        let by_name = |wanted: &str| {
            listing
                .containers
                .iter()
                .find(|row| row.name == wanted)
                .unwrap()
        };
        assert_eq!(by_name("fresh").state, DockerState::Running);
        assert_eq!(by_name("old").state, DockerState::Stopped);
        // Seen by cAdvisor but no last_seen value: unknown, not running.
        assert_eq!(by_name("blind").state, DockerState::Unknown);
    }

    #[test]
    fn partial_queries_still_list_the_container() {
        let memory = vec![sample(&[("name", "solo")], "2048")];
        let listing = assemble(
            &source(),
            1000,
            RawDockerMetrics {
                presence: &presence("1"),
                memory: &memory,
                ..RawDockerMetrics::default()
            },
        );
        assert_eq!(listing.containers.len(), 1);
        let row = &listing.containers[0];
        assert_eq!(row.cpu_percent, None);
        assert_eq!(row.memory_used_bytes, Some(2048));
        assert_eq!(row.state, DockerState::Unknown);
    }

    #[test]
    fn busiest_series_gives_the_image() {
        let cpu = vec![
            sample(&[("name", "api"), ("image", "api:old")], "0.5"),
            sample(&[("name", "api"), ("image", "api:new")], "8"),
        ];
        let listing = assemble(
            &source(),
            1000,
            RawDockerMetrics {
                presence: &presence("1"),
                cpu: &cpu,
                ..RawDockerMetrics::default()
            },
        );
        assert_eq!(listing.containers[0].image.as_deref(), Some("api:new"));
        assert_eq!(listing.containers[0].cpu_percent, Some(8.0));
    }

    #[test]
    fn two_hosts_with_the_same_instance_and_name_stay_separate() {
        // Both cAdvisors are scraped at the same address; only `server` differs.
        let memory = vec![
            sample(
                &[
                    ("instance", "cadvisor:8080"),
                    ("server", "arcturus"),
                    ("job", "cadvisor"),
                    ("name", "api"),
                ],
                "104857600",
            ),
            sample(
                &[
                    ("instance", "cadvisor:8080"),
                    ("server", "helios"),
                    ("job", "cadvisor"),
                    ("name", "api"),
                ],
                "314572800",
            ),
        ];
        let listing = assemble(
            &source(),
            1000,
            RawDockerMetrics {
                presence: &presence("2"),
                memory: &memory,
                ..RawDockerMetrics::default()
            },
        );
        assert_eq!(listing.containers.len(), 2);
        assert_eq!(listing.containers[0].server.as_deref(), Some("arcturus"));
        assert_eq!(listing.containers[0].memory_used_bytes, Some(104_857_600));
        assert_eq!(listing.containers[1].server.as_deref(), Some("helios"));
        assert_eq!(listing.containers[1].memory_used_bytes, Some(314_572_800));
    }

    #[test]
    fn a_recreated_container_keeps_only_its_current_series() {
        // The old cgroup is still returned until Prometheus marks it stale.
        let old = [("name", "api"), ("id", "/docker/old"), ("image", "api:1")];
        let new = [("name", "api"), ("id", "/docker/new"), ("image", "api:2")];
        let cpu = vec![sample(&old, "9"), sample(&new, "2")];
        let memory = vec![sample(&old, "104857600"), sample(&new, "104857600")];
        let uptime = vec![sample(&old, "86400"), sample(&new, "60")];
        let last_seen = vec![sample(&old, "300"), sample(&new, "5")];
        let listing = assemble(
            &source(),
            1000,
            RawDockerMetrics {
                presence: &presence("2"),
                cpu: &cpu,
                memory: &memory,
                uptime: &uptime,
                last_seen: &last_seen,
                ..RawDockerMetrics::default()
            },
        );
        assert_eq!(listing.containers.len(), 1);
        let row = &listing.containers[0];
        assert_eq!(row.state, DockerState::Running);
        assert_eq!(row.memory_used_bytes, Some(104_857_600));
        assert_eq!(row.image.as_deref(), Some("api:2"));
        assert_eq!(row.cpu_percent, Some(2.0));
        assert_eq!(row.uptime_seconds, Some(60));
        assert_eq!(row.last_seen_seconds, Some(5));
    }

    #[test]
    fn queries_are_accepted_by_prometheus() {
        for query in [
            PRESENCE_QUERY,
            CPU_QUERY,
            MEMORY_QUERY,
            LIMIT_QUERY,
            UPTIME_QUERY,
            LAST_SEEN_QUERY,
            RESTARTS_QUERY,
        ] {
            // Prometheus rejects `\.` ("unknown escape sequence"); `[.]` is safe.
            assert!(!query.contains('\\'), "backslash in {query}");
            if query != PRESENCE_QUERY {
                assert!(query.contains("[.]slice"), "missing filter in {query}");
                assert!(query.contains("server"), "missing server label in {query}");
                assert!(query.contains("job"), "missing job label in {query}");
            }
        }
        assert!(CPU_QUERY.contains("by (instance, server, job, name, id, image)"));
        assert!(LAST_SEEN_QUERY.contains("time() - container_last_seen"));
    }

    #[test]
    fn snapshot_serializes_for_the_frontend() {
        let snapshot = DockerSnapshot {
            fetched_at_unix: 42,
            sources: vec![DockerSourceSnapshot::no_cadvisor(&source(), 42)],
        };
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["fetchedAtUnix"], 42);
        assert_eq!(json["sources"][0]["sourceName"], "Arcturus");
        assert_eq!(json["sources"][0]["status"], "noCadvisor");
        assert!(json["sources"][0]["missing"].as_array().unwrap().is_empty());
    }

    // ---- HTTP mock -------------------------------------------------------

    fn query_of(path: &str) -> String {
        path.split("query=").nth(1).unwrap_or("").to_string()
    }

    fn is_container_query(query: &str) -> bool {
        query.contains("container_cpu_usage_seconds_total")
            || query.contains("container_memory_working_set_bytes")
            || query.contains("container_spec_memory_limit_bytes")
            || query.contains("container_start_time_seconds")
            || query.contains("container_last_seen")
            || query.contains("container_restart_count")
    }

    fn vector(samples: &str) -> String {
        format!(r#"{{"status":"success","data":{{"resultType":"vector","result":[{samples}]}}}}"#)
    }

    fn sample_json(labels: &str, value: &str) -> String {
        format!(r#"{{"metric":{{{labels}}},"value":[1700000000,"{value}"]}}"#)
    }

    /// Mimics Prometheus 3.16: a backslash escape in a matcher is a 400.
    fn healthy(path: &str) -> (u16, String) {
        if path.contains("%5C") {
            return (
                400,
                r#"{"status":"error","errorType":"bad_data","error":"parse error: unknown escape sequence"}"#.to_string(),
            );
        }
        let q = query_of(path);
        if q.starts_with("count") {
            return (200, vector(&sample_json("", "2")));
        }
        if q.contains("container_cpu_usage_seconds_total") {
            return (
                200,
                vector(&sample_json(
                    r#""name":"web","image":"nginx:1.29","instance":"cadvisor:8080","server":"arcturus","job":"cadvisor""#,
                    "25",
                )),
            );
        }
        if q.contains("container_memory_working_set_bytes") {
            return (
                200,
                vector(&sample_json(
                    r#""name":"web","instance":"cadvisor:8080","server":"arcturus","job":"cadvisor""#,
                    "104857600",
                )),
            );
        }
        if q.contains("container_spec_memory_limit_bytes") {
            return (
                200,
                vector(&sample_json(
                    r#""name":"web","instance":"cadvisor:8080","server":"arcturus","job":"cadvisor""#,
                    "536870912",
                )),
            );
        }
        if q.contains("container_start_time_seconds") {
            return (
                200,
                vector(&sample_json(
                    r#""name":"web","instance":"cadvisor:8080","server":"arcturus","job":"cadvisor""#,
                    "3600",
                )),
            );
        }
        if q.contains("container_last_seen") {
            // Age in seconds, computed by Prometheus; image is a fallback source.
            return (
                200,
                vector(&sample_json(
                    r#""name":"web","image":"nginx:1.29","instance":"cadvisor:8080","server":"arcturus","job":"cadvisor""#,
                    "10",
                )),
            );
        }
        (200, vector(""))
    }

    async fn spawn(handler: fn(&str) -> (u16, String)) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let (status, body) = handler(&path);
                let response = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn fetch_snapshot_reads_a_simulated_prometheus() {
        let base = spawn(healthy).await;
        let mut src = source();
        src.url = base;
        let client = PrometheusClient::new();
        let listing = fetch_snapshot(&client, &src, None, 1_700_000_000).await;

        assert_eq!(listing.status, DockerSourceStatus::Ok);
        assert_eq!(listing.containers.len(), 1);
        let web = &listing.containers[0];
        assert_eq!(web.name, "web");
        assert_eq!(web.server.as_deref(), Some("arcturus"));
        assert_eq!(web.job.as_deref(), Some("cadvisor"));
        assert_eq!(web.image.as_deref(), Some("nginx:1.29"));
        assert_eq!(web.cpu_percent, Some(25.0));
        assert_eq!(web.memory_used_bytes, Some(104_857_600));
        assert_eq!(web.memory_limit_bytes, Some(536_870_912));
        assert_eq!(web.uptime_seconds, Some(3600));
        assert_eq!(web.last_seen_seconds, Some(10));
        assert_eq!(web.state, DockerState::Running);
        assert_eq!(web.restarts, None);
    }

    fn cpu_broken(path: &str) -> (u16, String) {
        if query_of(path).contains("container_cpu_usage_seconds_total") {
            return (500, r#"{"status":"error","error":"boom"}"#.to_string());
        }
        healthy(path)
    }

    #[tokio::test]
    async fn a_failed_query_is_reported_as_partial() {
        let base = spawn(cpu_broken).await;
        let mut src = source();
        src.url = base;
        let listing = fetch_snapshot(&PrometheusClient::new(), &src, None, 1).await;

        assert_eq!(listing.status, DockerSourceStatus::Partial);
        assert_eq!(listing.missing, vec!["CPU".to_string()]);
        assert!(listing.error.as_deref().unwrap_or("").contains("500"));
        assert_eq!(listing.containers.len(), 1);
        assert_eq!(listing.containers[0].cpu_percent, None);
        // The image comes from the last-seen query when CPU failed.
        assert_eq!(listing.containers[0].image.as_deref(), Some("nginx:1.29"));
    }

    fn all_broken(path: &str) -> (u16, String) {
        if is_container_query(&query_of(path)) && !query_of(path).starts_with("count") {
            return (500, r#"{"status":"error","error":"boom"}"#.to_string());
        }
        healthy(path)
    }

    #[tokio::test]
    async fn all_container_queries_failing_is_an_error_not_an_empty_host() {
        let base = spawn(all_broken).await;
        let mut src = source();
        src.url = base;
        let listing = fetch_snapshot(&PrometheusClient::new(), &src, None, 1).await;

        assert_eq!(listing.status, DockerSourceStatus::Error);
        assert!(listing.error.as_deref().unwrap_or("").contains("500"));
        assert!(listing.containers.is_empty());
    }
}
