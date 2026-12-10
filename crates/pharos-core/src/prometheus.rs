use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::Client;
use serde::Deserialize;
use thiserror::Error;

use crate::config::validate_source_url;
use crate::health::evaluate_node_health;
use crate::models::{
    AuthType, DiscoveredNode, DiskMetrics, FleetSnapshot, HealthStatus, NodeDisplayConfig,
    NodeMetrics, SourceConfig, SourceSnapshot, SourceTestResult, SparkPoint, Thresholds, TimeRange,
};

const FS_FILTER: &str = r#"fstype!~"tmpfs|overlay|squashfs|ramfs|devtmpfs|nsfs|autofs|fuse.*""#;
const NET_FILTER: &str = r#"device!~"lo|docker.*|br-.*|veth.*|virbr.*""#;
const EXCLUDED_MOUNT_PREFIXES: [&str; 7] = [
    "/boot",
    "/dev",
    "/proc",
    "/sys",
    "/run",
    "/var/lib/docker",
    "/snap",
];

/// Displayed as `code: detail`; the interface translates the code.
#[derive(Debug, Error)]
pub enum PromError {
    #[error("prom_url: {0}")]
    InvalidUrl(String),
    #[error("prom_network: {0}")]
    Request(#[from] reqwest::Error),
    #[error("prom_http: {0}")]
    HttpStatus(u16),
    #[error("prom_api: {0}")]
    Api(String),
}

#[derive(Debug, Deserialize)]
struct PromApiResponse<T> {
    status: String,
    data: Option<PromApiData<T>>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PromApiData<T> {
    result: Vec<T>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PromVectorSample {
    pub(crate) metric: HashMap<String, String>,
    pub(crate) value: (f64, String),
}

#[derive(Debug, Deserialize)]
struct PromMatrixSample {
    metric: HashMap<String, String>,
    values: Vec<(f64, String)>,
}

#[derive(Clone, Copy)]
pub(crate) struct AuthRef<'a> {
    pub(crate) kind: AuthType,
    pub(crate) username: Option<&'a str>,
    pub(crate) secret: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct PrometheusClient {
    http: Client,
}

impl Default for PrometheusClient {
    fn default() -> Self {
        Self::new()
    }
}

impl PrometheusClient {
    pub fn new() -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(5))
            .user_agent("pharos/0.1")
            .build()
            .expect("HTTP client initialization");
        Self { http }
    }

    pub(crate) async fn query_instant(
        &self,
        base_url: &str,
        promql: &str,
        auth: AuthRef<'_>,
    ) -> Result<Vec<PromVectorSample>, PromError> {
        let endpoint = format!("{}/api/v1/query", base_url.trim_end_matches('/'));
        let mut req = self.http.get(&endpoint).query(&[("query", promql)]);
        req = apply_auth(req, auth);

        let res = req.send().await?;
        if !res.status().is_success() {
            return Err(PromError::HttpStatus(res.status().as_u16()));
        }
        let body: PromApiResponse<PromVectorSample> = res.json().await?;
        if body.status != "success" {
            return Err(PromError::Api(
                body.error.unwrap_or_else(|| "bad status".to_string()),
            ));
        }
        Ok(body.data.map(|d| d.result).unwrap_or_default())
    }

    async fn query_range(
        &self,
        base_url: &str,
        promql: &str,
        start_unix: u64,
        end_unix: u64,
        step_secs: u64,
        auth: AuthRef<'_>,
    ) -> Result<Vec<PromMatrixSample>, PromError> {
        let endpoint = format!("{}/api/v1/query_range", base_url.trim_end_matches('/'));
        let start_s = start_unix.to_string();
        let end_s = end_unix.to_string();
        let step_s = format!("{step_secs}s");
        let mut req = self.http.get(&endpoint).query(&[
            ("query", promql),
            ("start", &start_s),
            ("end", &end_s),
            ("step", &step_s),
        ]);
        req = apply_auth(req, auth);

        let res = req.send().await?;
        if !res.status().is_success() {
            return Err(PromError::HttpStatus(res.status().as_u16()));
        }
        let body: PromApiResponse<PromMatrixSample> = res.json().await?;
        if body.status != "success" {
            return Err(PromError::Api(
                body.error.unwrap_or_else(|| "bad status".to_string()),
            ));
        }
        Ok(body.data.map(|d| d.result).unwrap_or_default())
    }

    pub async fn discover_source(
        &self,
        raw_url: &str,
        auth_type: AuthType,
        username: Option<&str>,
        secret: Option<&str>,
    ) -> SourceTestResult {
        let normalized_url = match validate_source_url(raw_url) {
            Ok(u) => u,
            Err(err) => {
                return SourceTestResult {
                    ok: false,
                    normalized_url: raw_url.trim().to_string(),
                    latency_ms: 0,
                    error: Some(err.to_string()),
                    nodes: Vec::new(),
                };
            }
        };

        let auth = AuthRef {
            kind: auth_type,
            username,
            secret,
        };
        let started = Instant::now();
        let (uname_res, mem_res, up_res) = tokio::join!(
            self.query_instant(&normalized_url, "node_uname_info", auth),
            self.query_instant(&normalized_url, "node_memory_MemTotal_bytes", auth),
            self.query_instant(&normalized_url, "up", auth),
        );
        let latency_ms = started.elapsed().as_millis() as u64;

        let up_samples = match up_res {
            Ok(samples) => samples,
            Err(err) => {
                return SourceTestResult {
                    ok: false,
                    normalized_url,
                    latency_ms,
                    error: Some(err.to_string()),
                    nodes: Vec::new(),
                };
            }
        };

        let uname_samples = uname_res.unwrap_or_default();
        let mem_samples = mem_res.unwrap_or_default();

        let (node_jobs, hostnames) = extract_node_identity(&uname_samples, &mem_samples);
        let up_lookup = build_up_lookup(&up_samples);

        let mut instances: HashSet<String> = node_jobs.keys().cloned().collect();
        for s in &up_samples {
            let job = s.metric.get("job").map(String::as_str).unwrap_or("");
            if job.contains("node") {
                if let Some(inst) = s.metric.get("instance") {
                    instances.insert(inst.clone());
                }
            }
        }

        let mut nodes: Vec<DiscoveredNode> = instances
            .into_iter()
            .map(|instance| {
                let job = node_jobs
                    .get(&instance)
                    .cloned()
                    .or_else(|| up_lookup.fallback_job(&instance))
                    .unwrap_or_else(|| "node".to_string());
                let hostname = hostnames
                    .get(&instance)
                    .cloned()
                    .unwrap_or_else(|| short_instance_name(&instance));
                let up = up_lookup.is_up(&instance, Some(&job)).unwrap_or(false);
                DiscoveredNode {
                    instance,
                    hostname,
                    job,
                    up,
                }
            })
            .collect();

        nodes.sort_by(|a, b| {
            a.hostname
                .cmp(&b.hostname)
                .then(a.instance.cmp(&b.instance))
        });

        SourceTestResult {
            ok: true,
            normalized_url,
            latency_ms,
            error: None,
            nodes,
        }
    }

    pub async fn fetch_source(
        &self,
        source: &SourceConfig,
        secret: Option<&str>,
        range: TimeRange,
        thresholds: &Thresholds,
        now_unix: Option<u64>,
    ) -> SourceSnapshot {
        let now = now_unix.unwrap_or_else(current_unix_secs);
        let auth = AuthRef {
            kind: source.auth_type,
            username: source.username.as_deref(),
            secret,
        };
        let base = &source.url;

        let cpu_q =
            r#"100 - (avg by (instance) (rate(node_cpu_seconds_total{mode="idle"}[2m])) * 100)"#;
        let mem_pct_q = "(1 - (node_memory_MemAvailable_bytes / node_memory_MemTotal_bytes)) * 100";
        let fs_size_q = format!("node_filesystem_size_bytes{{{FS_FILTER}}}");
        let fs_avail_q = format!("node_filesystem_avail_bytes{{{FS_FILTER}}}");
        let net_rx_q = format!(
            "sum by (instance) (rate(node_network_receive_bytes_total{{{NET_FILTER}}}[2m]))"
        );
        let net_tx_q = format!(
            "sum by (instance) (rate(node_network_transmit_bytes_total{{{NET_FILTER}}}[2m]))"
        );

        let start = now.saturating_sub(range.duration_secs());
        let step = range.step_secs();

        let (
            up_res,
            uname_res,
            cpu_res,
            mem_total_res,
            mem_avail_res,
            load1_res,
            load5_res,
            load15_res,
            uptime_res,
            fs_size_res,
            fs_avail_res,
            net_rx_res,
            net_tx_res,
            cpu_hist_res,
            mem_hist_res,
        ) = tokio::join!(
            self.query_instant(base, "up", auth),
            self.query_instant(base, "node_uname_info", auth),
            self.query_instant(base, cpu_q, auth),
            self.query_instant(base, "node_memory_MemTotal_bytes", auth),
            self.query_instant(base, "node_memory_MemAvailable_bytes", auth),
            self.query_instant(base, "node_load1", auth),
            self.query_instant(base, "node_load5", auth),
            self.query_instant(base, "node_load15", auth),
            self.query_instant(base, "time() - node_boot_time_seconds", auth),
            self.query_instant(base, &fs_size_q, auth),
            self.query_instant(base, &fs_avail_q, auth),
            self.query_instant(base, &net_rx_q, auth),
            self.query_instant(base, &net_tx_q, auth),
            self.query_range(base, cpu_q, start, now, step, auth),
            self.query_range(base, mem_pct_q, start, now, step, auth),
        );

        let up_samples = match up_res {
            Ok(samples) => samples,
            Err(err) => {
                return SourceSnapshot {
                    source_id: source.id.clone(),
                    source_name: source.name.clone(),
                    url: source.url.clone(),
                    status: HealthStatus::Offline,
                    error: Some(err.to_string()),
                    fetched_at_unix: now,
                    nodes: Vec::new(),
                };
            }
        };

        let uname_samples = uname_res.unwrap_or_default();
        let mem_total_samples = mem_total_res.unwrap_or_default();
        let (node_jobs, hostnames) = extract_node_identity(&uname_samples, &mem_total_samples);
        let up_lookup = build_up_lookup(&up_samples);

        let cpu_map = map_by_instance(&cpu_res.unwrap_or_default());
        let mem_total_map = map_by_instance(&mem_total_samples);
        let mem_avail_map = map_by_instance(&mem_avail_res.unwrap_or_default());
        let load1_map = map_by_instance(&load1_res.unwrap_or_default());
        let load5_map = map_by_instance(&load5_res.unwrap_or_default());
        let load15_map = map_by_instance(&load15_res.unwrap_or_default());
        let uptime_map = map_by_instance(&uptime_res.unwrap_or_default());
        let net_rx_map = map_by_instance(&net_rx_res.unwrap_or_default());
        let net_tx_map = map_by_instance(&net_tx_res.unwrap_or_default());
        let disks_map = build_disks_map(
            &fs_size_res.unwrap_or_default(),
            &fs_avail_res.unwrap_or_default(),
        );
        let cpu_hist_map = map_history(&cpu_hist_res.unwrap_or_default(), true);
        let mem_hist_map = map_history(&mem_hist_res.unwrap_or_default(), true);

        let cfg_by_instance: HashMap<&str, &NodeDisplayConfig> = source
            .nodes
            .iter()
            .map(|n| (n.instance.as_str(), n))
            .collect();

        let mut all_instances: HashSet<String> = node_jobs.keys().cloned().collect();
        for s in &up_samples {
            let job = s.metric.get("job").map(String::as_str).unwrap_or("");
            if job.contains("node") {
                if let Some(inst) = s.metric.get("instance") {
                    all_instances.insert(inst.clone());
                }
            }
        }
        for n in &source.nodes {
            all_instances.insert(n.instance.clone());
        }

        let mut nodes = Vec::new();
        for instance in all_instances {
            let display_cfg = cfg_by_instance.get(instance.as_str()).copied();
            if display_cfg.is_some_and(|c| c.hidden) {
                continue;
            }

            let job = node_jobs.get(&instance).map(String::as_str);
            let up = up_lookup.is_up(&instance, job).unwrap_or(false);
            let hostname = hostnames
                .get(&instance)
                .cloned()
                .unwrap_or_else(|| short_instance_name(&instance));
            let display_name = display_cfg
                .and_then(|c| c.alias.clone())
                .filter(|a| !a.trim().is_empty())
                .unwrap_or_else(|| hostname.clone());

            let cpu_percent = cpu_map.get(&instance).map(|v| clamp_percent(*v));
            let mem_total = mem_total_map
                .get(&instance)
                .and_then(|v| to_u64_positive(*v));
            let mem_avail = mem_avail_map.get(&instance).and_then(|v| to_u64_nonneg(*v));
            let (memory_used_bytes, memory_percent) = match (mem_total, mem_avail) {
                (Some(total), Some(avail)) if total > 0 => {
                    let used = total.saturating_sub(avail);
                    let pct = clamp_percent((used as f64 / total as f64) * 100.0);
                    (Some(used), Some(pct))
                }
                _ => (None, None),
            };

            let network_metrics_valid = !display_cfg.is_some_and(|c| c.hide_network);
            let mut node = NodeMetrics {
                instance: instance.clone(),
                display_name,
                hostname,
                up,
                status: HealthStatus::Unknown,
                cpu_percent,
                memory_used_bytes,
                memory_total_bytes: mem_total,
                memory_percent,
                load1: load1_map.get(&instance).map(|v| round_two(*v)),
                load5: load5_map.get(&instance).map(|v| round_two(*v)),
                load15: load15_map.get(&instance).map(|v| round_two(*v)),
                uptime_seconds: uptime_map.get(&instance).and_then(|v| to_u64_nonneg(*v)),
                net_rx_bytes_per_sec: net_rx_map
                    .get(&instance)
                    .filter(|_| network_metrics_valid)
                    .map(|v| v.max(0.0)),
                net_tx_bytes_per_sec: net_tx_map
                    .get(&instance)
                    .filter(|_| network_metrics_valid)
                    .map(|v| v.max(0.0)),
                disks: disks_map.get(&instance).cloned().unwrap_or_default(),
                cpu_history: cpu_hist_map.get(&instance).cloned().unwrap_or_default(),
                memory_history: mem_hist_map.get(&instance).cloned().unwrap_or_default(),
                alerts_muted: display_cfg.is_some_and(|c| !c.alerts),
            };
            node.status = evaluate_node_health(&node, thresholds);
            nodes.push(node);
        }

        // Preserve explicit config ordering for known instances, then alphabetical for newly discovered ones.
        let order_index: HashMap<&str, usize> = source
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.instance.as_str(), i))
            .collect();
        nodes.sort_by(|a, b| {
            let ia = order_index
                .get(a.instance.as_str())
                .copied()
                .unwrap_or(usize::MAX);
            let ib = order_index
                .get(b.instance.as_str())
                .copied()
                .unwrap_or(usize::MAX);
            ia.cmp(&ib).then_with(|| {
                a.display_name
                    .to_lowercase()
                    .cmp(&b.display_name.to_lowercase())
            })
        });

        let source_status = nodes
            .iter()
            .map(|n| n.status)
            .max()
            .unwrap_or(HealthStatus::Unknown);

        SourceSnapshot {
            source_id: source.id.clone(),
            source_name: source.name.clone(),
            url: source.url.clone(),
            status: source_status,
            error: None,
            fetched_at_unix: now,
            nodes,
        }
    }
}

fn apply_auth(req: reqwest::RequestBuilder, auth: AuthRef<'_>) -> reqwest::RequestBuilder {
    match auth.kind {
        AuthType::None => req,
        AuthType::Bearer => match auth.secret.filter(|s| !s.is_empty()) {
            Some(token) => req.bearer_auth(token),
            None => req,
        },
        AuthType::Basic => match auth.username.filter(|u| !u.is_empty()) {
            Some(user) => req.basic_auth(user, auth.secret.filter(|s| !s.is_empty())),
            None => req,
        },
    }
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn parse_sample_value(raw: &str) -> Option<f64> {
    let parsed = raw.parse::<f64>().ok()?;
    if parsed.is_finite() {
        Some(parsed)
    } else {
        None
    }
}

fn to_u64_nonneg(val: f64) -> Option<u64> {
    if val.is_finite() && val >= 0.0 {
        Some(val.round() as u64)
    } else {
        None
    }
}

fn to_u64_positive(val: f64) -> Option<u64> {
    if val.is_finite() && val > 0.0 {
        Some(val.round() as u64)
    } else {
        None
    }
}

fn clamp_percent(val: f64) -> f64 {
    (val.clamp(0.0, 100.0) * 10.0).round() / 10.0
}

fn round_two(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

fn short_instance_name(instance: &str) -> String {
    instance
        .split(':')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(instance)
        .to_string()
}

fn is_excluded_mount(mount: &str) -> bool {
    EXCLUDED_MOUNT_PREFIXES
        .iter()
        .any(|prefix| mount == *prefix || mount.starts_with(&format!("{prefix}/")))
}

fn extract_node_identity(
    uname_samples: &[PromVectorSample],
    mem_samples: &[PromVectorSample],
) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut jobs = HashMap::new();
    let mut hostnames = HashMap::new();

    for s in uname_samples {
        if let Some(instance) = s.metric.get("instance") {
            if let Some(job) = s.metric.get("job") {
                jobs.entry(instance.clone()).or_insert_with(|| job.clone());
            }
            if let Some(nodename) = s.metric.get("nodename").filter(|n| !n.is_empty()) {
                hostnames
                    .entry(instance.clone())
                    .or_insert_with(|| nodename.clone());
            }
        }
    }

    for s in mem_samples {
        if let Some(instance) = s.metric.get("instance") {
            if let Some(job) = s.metric.get("job") {
                jobs.entry(instance.clone()).or_insert_with(|| job.clone());
            }
        }
    }

    (jobs, hostnames)
}

struct UpLookup {
    by_pair: HashMap<(String, String), bool>,
    by_instance: HashMap<String, Vec<(String, bool)>>,
}

impl UpLookup {
    fn is_up(&self, instance: &str, job: Option<&str>) -> Option<bool> {
        if let Some(job_name) = job {
            if let Some(&val) = self
                .by_pair
                .get(&(instance.to_string(), job_name.to_string()))
            {
                return Some(val);
            }
        }
        let entries = self.by_instance.get(instance)?;
        if let Some((_, val)) = entries.iter().find(|(j, _)| j.contains("node")) {
            return Some(*val);
        }
        if entries.len() == 1 {
            return Some(entries[0].1);
        }
        None
    }

    fn fallback_job(&self, instance: &str) -> Option<String> {
        let entries = self.by_instance.get(instance)?;
        entries
            .iter()
            .find(|(j, _)| j.contains("node"))
            .or_else(|| entries.first())
            .map(|(j, _)| j.clone())
    }
}

fn build_up_lookup(samples: &[PromVectorSample]) -> UpLookup {
    let mut by_pair = HashMap::new();
    let mut by_instance: HashMap<String, Vec<(String, bool)>> = HashMap::new();

    for s in samples {
        let Some(instance) = s.metric.get("instance") else {
            continue;
        };
        let job = s
            .metric
            .get("job")
            .cloned()
            .unwrap_or_else(|| "node".to_string());
        let up = parse_sample_value(&s.value.1).is_some_and(|v| v >= 1.0);
        by_pair.insert((instance.clone(), job.clone()), up);
        by_instance
            .entry(instance.clone())
            .or_default()
            .push((job, up));
    }

    UpLookup {
        by_pair,
        by_instance,
    }
}

fn map_by_instance(samples: &[PromVectorSample]) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    for s in samples {
        let Some(instance) = s.metric.get("instance") else {
            continue;
        };
        if let Some(val) = parse_sample_value(&s.value.1) {
            out.entry(instance.clone()).or_insert(val);
        }
    }
    out
}

fn build_disks_map(
    size_samples: &[PromVectorSample],
    avail_samples: &[PromVectorSample],
) -> HashMap<String, Vec<DiskMetrics>> {
    let mut avail_by_key: HashMap<(String, String), u64> = HashMap::new();
    for s in avail_samples {
        let (Some(inst), Some(mount)) = (s.metric.get("instance"), s.metric.get("mountpoint"))
        else {
            continue;
        };
        if let Some(val) = parse_sample_value(&s.value.1).and_then(to_u64_nonneg) {
            avail_by_key.insert((inst.clone(), mount.clone()), val);
        }
    }

    let mut per_instance: HashMap<String, BTreeMap<String, DiskMetrics>> = HashMap::new();
    for s in size_samples {
        let (Some(inst), Some(mount)) = (s.metric.get("instance"), s.metric.get("mountpoint"))
        else {
            continue;
        };
        if is_excluded_mount(mount) {
            continue;
        }
        let Some(total_bytes) = parse_sample_value(&s.value.1).and_then(to_u64_positive) else {
            continue;
        };
        let Some(&avail_bytes) = avail_by_key.get(&(inst.clone(), mount.clone())) else {
            continue;
        };
        let used_bytes = total_bytes.saturating_sub(avail_bytes);
        let percent = clamp_percent((used_bytes as f64 / total_bytes as f64) * 100.0);

        per_instance
            .entry(inst.clone())
            .or_default()
            .entry(mount.clone())
            .or_insert(DiskMetrics {
                mount: mount.clone(),
                used_bytes,
                total_bytes,
                percent,
            });
    }

    per_instance
        .into_iter()
        .map(|(inst, map)| (inst, map.into_values().collect()))
        .collect()
}

fn map_history(samples: &[PromMatrixSample], clamp_pct: bool) -> HashMap<String, Vec<SparkPoint>> {
    let mut out = HashMap::new();
    for s in samples {
        let Some(instance) = s.metric.get("instance") else {
            continue;
        };
        if out.contains_key(instance) {
            continue;
        }
        let points: Vec<SparkPoint> = s
            .values
            .iter()
            .filter_map(|(ts, raw)| {
                let val = parse_sample_value(raw)?;
                Some(SparkPoint {
                    ts: ts.max(0.0).round() as u64,
                    value: if clamp_pct { clamp_percent(val) } else { val },
                })
            })
            .collect();
        out.insert(instance.clone(), points);
    }
    out
}

// ---- Per-server metrics panel ----------------------------------------------
// Reads a few range series for the one node linked to an SSH sheet through its
// Prometheus label (the 0.5 probe). Nothing is queried for an unlinked sheet.

/// Time windows offered by the per-server panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
pub enum MetricsWindow {
    #[serde(rename = "1h")]
    H1,
    #[serde(rename = "6h")]
    H6,
    #[serde(rename = "24h")]
    H24,
}

impl MetricsWindow {
    pub fn duration_secs(self) -> u64 {
        match self {
            Self::H1 => 3600,
            Self::H6 => 6 * 3600,
            Self::H24 => 24 * 3600,
        }
    }

    /// 60 to 96 points per series.
    pub fn step_secs(self) -> u64 {
        match self {
            Self::H1 => 60,
            Self::H6 => 300,
            Self::H24 => 900,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerMetrics {
    pub source_name: String,
    pub instance: String,
    pub window: MetricsWindow,
    pub fetched_at_unix: u64,
    pub cpu: Vec<SparkPoint>,
    pub memory: Vec<SparkPoint>,
    pub net_rx: Vec<SparkPoint>,
    pub net_tx: Vec<SparkPoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeLookupError {
    NotFound,
    Ambiguous,
}

/// Finds the node a server label points to, with the same rule as the
/// frontend: instance, instance without port, or hostname. Exactly one match.
pub fn find_probe<'a>(
    snapshot: &'a FleetSnapshot,
    label: &str,
) -> Result<(&'a SourceSnapshot, &'a NodeMetrics), ProbeLookupError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(ProbeLookupError::NotFound);
    }
    let mut found = snapshot.sources.iter().flat_map(|source| {
        source
            .nodes
            .iter()
            .filter(move |node| {
                node.instance == label
                    || node.instance.split(':').next() == Some(label)
                    || (!node.hostname.is_empty() && node.hostname == label)
            })
            .map(move |node| (source, node))
    });
    let first = found.next().ok_or(ProbeLookupError::NotFound)?;
    if found.next().is_some() {
        return Err(ProbeLookupError::Ambiguous);
    }
    Ok(first)
}

/// Escapes a value for a PromQL double-quoted label matcher.
pub fn promql_label_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

fn first_series(samples: Vec<PromMatrixSample>, clamp_pct: bool) -> Vec<SparkPoint> {
    samples
        .into_iter()
        .next()
        .map(|s| {
            s.values
                .iter()
                .filter_map(|(ts, raw)| {
                    let val = parse_sample_value(raw)?;
                    Some(SparkPoint {
                        ts: ts.max(0.0).round() as u64,
                        value: if clamp_pct { clamp_percent(val) } else { val },
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

impl PrometheusClient {
    /// CPU %, memory % and network in/out for one instance over `window`.
    /// Fails only when every query fails; a missing series comes back empty.
    pub async fn fetch_server_metrics(
        &self,
        source: &SourceConfig,
        secret: Option<&str>,
        instance: &str,
        window: MetricsWindow,
        now_unix: u64,
    ) -> Result<ServerMetrics, PromError> {
        let auth = AuthRef {
            kind: source.auth_type,
            username: source.username.as_deref(),
            secret,
        };
        let base = &source.url;
        let inst = format!(r#"instance="{}""#, promql_label_value(instance));
        let step = window.step_secs();
        let rate = step.max(120);
        let cpu_q = format!(
            r#"100 - (avg by (instance) (rate(node_cpu_seconds_total{{mode="idle",{inst}}}[{rate}s])) * 100)"#
        );
        let mem_q = format!(
            "(1 - (node_memory_MemAvailable_bytes{{{inst}}} / node_memory_MemTotal_bytes{{{inst}}})) * 100"
        );
        let rx_q = format!(
            "sum by (instance) (rate(node_network_receive_bytes_total{{{NET_FILTER},{inst}}}[{rate}s]))"
        );
        let tx_q = format!(
            "sum by (instance) (rate(node_network_transmit_bytes_total{{{NET_FILTER},{inst}}}[{rate}s]))"
        );
        let start = now_unix.saturating_sub(window.duration_secs());
        let (cpu, mem, rx, tx) = tokio::join!(
            self.query_range(base, &cpu_q, start, now_unix, step, auth),
            self.query_range(base, &mem_q, start, now_unix, step, auth),
            self.query_range(base, &rx_q, start, now_unix, step, auth),
            self.query_range(base, &tx_q, start, now_unix, step, auth),
        );
        if mem.is_err() && rx.is_err() && tx.is_err() {
            if let Err(err) = cpu {
                return Err(err);
            }
        }
        Ok(ServerMetrics {
            source_name: source.name.clone(),
            instance: instance.to_string(),
            window,
            fetched_at_unix: now_unix,
            cpu: first_series(cpu.unwrap_or_default(), true),
            memory: first_series(mem.unwrap_or_default(), true),
            net_rx: first_series(rx.unwrap_or_default(), false),
            net_tx: first_series(tx.unwrap_or_default(), false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_prom<F>(handler: F) -> (String, Arc<Mutex<Vec<Option<String>>>>)
    where
        F: Fn(&str) -> (u16, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = Arc::clone(&recorded);
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let rec = Arc::clone(&rec_clone);
                let h = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req_text = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req_text.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let auth = req_text
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
                        .map(|l| {
                            l.split_once(':')
                                .map(|x| x.1.trim().to_string())
                                .unwrap_or_default()
                        });
                    rec.lock().unwrap().push(auth);

                    let (status, body) = h(path);
                    let status_text = if status == 200 { "OK" } else { "Error" };
                    let resp = format!(
                        "HTTP/1.1 {status} {status_text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        (format!("http://{addr}"), recorded)
    }

    fn url_decode_query_param(path: &str, key: &str) -> String {
        let parsed = url::Url::parse(&format!("http://localhost{path}")).unwrap();
        parsed
            .query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn discover_and_fetch_multi_nodes_filters_mounts_and_handles_offline() {
        let (base_url, recorded) = spawn_mock_prom(|path| {
            let query = url_decode_query_param(path, "query");
            if path.starts_with("/api/v1/query_range") {
                let body = r#"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"instance":"arcturus:9100"},"values":[[1000,"21.5"],[1060,"24.0"]]}]}}"#;
                return (200, body.to_string());
            }
            let body = match query.as_str() {
                "up" => r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"job":"node-lan","instance":"arcturus:9100"},"value":[1000,"1"]},{"metric":{"job":"node-remote","instance":"srv-alpha:9100"},"value":[1000,"0"]},{"metric":{"job":"cadvisor","instance":"arcturus:8080"},"value":[1000,"1"]}]}}"#,
                "node_uname_info" => r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"job":"node-lan","instance":"arcturus:9100","nodename":"arcturus"},"value":[1000,"1"]},{"metric":{"job":"node-remote","instance":"srv-alpha:9100","nodename":"srv-alpha"},"value":[1000,"1"]}]}}"#,
                q if q.contains("node_cpu_seconds_total") => r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"instance":"arcturus:9100"},"value":[1000,"32.46"]}]}}"#,
                "node_memory_MemTotal_bytes" => r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"job":"node-lan","instance":"arcturus:9100"},"value":[1000,"1000"]}]}}"#,
                "node_memory_MemAvailable_bytes" => r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"instance":"arcturus:9100"},"value":[1000,"250"]}]}}"#,
                q if q.starts_with("node_filesystem_size_bytes") => r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"instance":"arcturus:9100","mountpoint":"/"},"value":[1000,"1000"]},{"metric":{"instance":"arcturus:9100","mountpoint":"/boot/efi"},"value":[1000,"500"]},{"metric":{"instance":"arcturus:9100","mountpoint":"/var/lib/docker/overlay2"},"value":[1000,"1000"]}]}}"#,
                q if q.starts_with("node_filesystem_avail_bytes") => r#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{"instance":"arcturus:9100","mountpoint":"/"},"value":[1000,"400"]},{"metric":{"instance":"arcturus:9100","mountpoint":"/boot/efi"},"value":[1000,"200"]}]}}"#,
                _ => r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#,
            };
            (200, body.to_string())
        })
        .await;

        let client = PrometheusClient::new();
        let disc = client
            .discover_source(&base_url, AuthType::Bearer, None, Some("secret-tok"))
            .await;
        assert!(disc.ok);
        assert_eq!(disc.nodes.len(), 2);
        assert!(disc.nodes.iter().any(|n| n.hostname == "arcturus" && n.up));
        assert!(
            disc.nodes
                .iter()
                .any(|n| n.hostname == "srv-alpha" && !n.up)
        );

        // Ensure Bearer header was sent
        assert!(
            recorded
                .lock()
                .unwrap()
                .iter()
                .all(|auth| auth.as_deref() == Some("Bearer secret-tok"))
        );

        let source = SourceConfig {
            id: "lan".to_string(),
            name: "LAN".to_string(),
            url: base_url,
            enabled: true,
            auth_type: AuthType::Bearer,
            username: None,
            has_secret: true,
            nodes: vec![
                NodeDisplayConfig {
                    instance: "arcturus:9100".to_string(),
                    alias: Some("Arcturus Home".to_string()),
                    hidden: false,
                    hide_network: false,
                    alerts: true,
                },
                NodeDisplayConfig {
                    instance: "srv-alpha:9100".to_string(),
                    alias: None,
                    hidden: false,
                    hide_network: false,
                    alerts: true,
                },
                NodeDisplayConfig {
                    instance: "secret-hidden:9100".to_string(),
                    alias: None,
                    hidden: true,
                    hide_network: false,
                    alerts: true,
                },
            ],
        };

        let snap = client
            .fetch_source(
                &source,
                Some("secret-tok"),
                TimeRange::H1,
                &Thresholds::default(),
                Some(2000),
            )
            .await;
        assert!(snap.error.is_none());
        assert_eq!(snap.nodes.len(), 2);
        assert_eq!(snap.nodes[0].display_name, "Arcturus Home");
        assert!(snap.nodes[0].up);
        assert_eq!(snap.nodes[0].cpu_percent, Some(32.5));
        assert_eq!(snap.nodes[0].memory_percent, Some(75.0));
        assert_eq!(snap.nodes[0].disks.len(), 1);
        assert_eq!(snap.nodes[0].disks[0].mount, "/");
        assert_eq!(snap.nodes[0].disks[0].percent, 60.0);
        assert_eq!(snap.nodes[0].cpu_history.len(), 2);

        assert_eq!(snap.nodes[1].instance, "srv-alpha:9100");
        assert!(!snap.nodes[1].up);
        assert_eq!(snap.nodes[1].status, HealthStatus::Offline);
    }

    #[tokio::test]
    async fn fetch_reports_http_error_as_offline_source() {
        let (base_url, recorded) =
            spawn_mock_prom(|_| (503, "Service Unavailable".to_string())).await;
        let client = PrometheusClient::new();
        let source = SourceConfig {
            id: "s1".to_string(),
            name: "S1".to_string(),
            url: base_url,
            enabled: true,
            auth_type: AuthType::Basic,
            username: Some("deploy".to_string()),
            has_secret: true,
            nodes: Vec::new(),
        };

        let snap = client
            .fetch_source(
                &source,
                Some("pw"),
                TimeRange::M15,
                &Thresholds::default(),
                Some(1234),
            )
            .await;
        assert_eq!(snap.status, HealthStatus::Offline);
        assert!(snap.error.as_deref().unwrap_or("").contains("503"));
        assert!(
            recorded
                .lock()
                .unwrap()
                .iter()
                .any(|auth| auth.as_deref().unwrap_or("").starts_with("Basic "))
        );
    }
    #[tokio::test]
    async fn topology_discovers_three_exporters_and_preserves_custom_aliases() {
        let (base_url, _) = spawn_mock_prom(|path| {
            let query = url_decode_query_param(path, "query");
            let result = match query.as_str() {
                "up" => serde_json::json!([
                    {"metric":{"job":"node","instance":"arcturus"},"value":[1000,"1"]},
                    {"metric":{"job":"node","instance":"srv-alpha"},"value":[1000,"1"]},
                    {"metric":{"job":"node","instance":"srv-beta"},"value":[1000,"0"]},
                    {"metric":{"job":"cadvisor","instance":"srv-beta"},"value":[1000,"1"]}
                ]),
                "node_uname_info" => serde_json::json!([
                    {"metric":{"job":"node","instance":"arcturus","nodename":"arcturus"},"value":[1000,"1"]},
                    {"metric":{"job":"node","instance":"srv-alpha","nodename":"srv-alpha"},"value":[1000,"1"]},
                    {"metric":{"job":"node","instance":"srv-beta","nodename":"srv-beta"},"value":[1000,"1"]}
                ]),
                q if q.contains("node_network_") => serde_json::json!([
                    {"metric":{"instance":"arcturus"},"value":[1000,"512"]},
                    {"metric":{"instance":"srv-alpha"},"value":[1000,"2048"]}
                ]),
                _ => serde_json::json!([]),
            };
            (200, serde_json::json!({"status":"success","data":{"result":result}}).to_string())
        }).await;
        let client = PrometheusClient::new();
        let discovered = client
            .discover_source(&base_url, AuthType::None, None, None)
            .await;
        assert_eq!(discovered.nodes.len(), 3);
        let zephyr = discovered
            .nodes
            .iter()
            .find(|n| n.instance == "srv-alpha")
            .unwrap();
        assert_eq!(zephyr.hostname, "srv-alpha");
        let helios = discovered
            .nodes
            .iter()
            .find(|n| n.instance == "srv-beta")
            .unwrap();
        assert!(!helios.up);
        let mut source = SourceConfig {
            id: "fleet".into(),
            name: "Fleet".into(),
            url: base_url,
            enabled: true,
            auth_type: AuthType::None,
            username: None,
            has_secret: false,
            nodes: vec![],
        };
        let snapshot = client
            .fetch_source(
                &source,
                None,
                TimeRange::H1,
                &Thresholds::default(),
                Some(2000),
            )
            .await;
        assert_eq!(snapshot.nodes.len(), 3);
        assert!(
            snapshot
                .nodes
                .iter()
                .any(|n| n.instance == "srv-alpha" && n.net_rx_bytes_per_sec == Some(2048.0))
        );
        assert!(
            snapshot
                .nodes
                .iter()
                .any(|n| n.instance == "arcturus" && n.net_rx_bytes_per_sec == Some(512.0))
        );
        assert!(
            snapshot
                .nodes
                .iter()
                .any(|n| n.instance == "srv-alpha" && n.display_name == "srv-alpha")
        );
        assert!(
            snapshot
                .nodes
                .iter()
                .any(|n| n.instance == "srv-beta" && n.display_name == "srv-beta" && !n.up)
        );
        source.nodes.push(NodeDisplayConfig {
            instance: "srv-alpha".into(),
            alias: Some("My server".into()),
            hidden: false,
            hide_network: true,
            alerts: true,
        });
        let snapshot = client
            .fetch_source(
                &source,
                None,
                TimeRange::H1,
                &Thresholds::default(),
                Some(2000),
            )
            .await;
        assert!(snapshot.nodes.iter().any(|n| n.instance == "srv-alpha"
            && n.display_name == "My server"
            && n.net_rx_bytes_per_sec.is_none()
            && n.net_tx_bytes_per_sec.is_none()));
    }

    fn node(instance: &str, hostname: &str) -> NodeMetrics {
        NodeMetrics {
            instance: instance.into(),
            display_name: instance.into(),
            hostname: hostname.into(),
            up: true,
            status: HealthStatus::Ok,
            cpu_percent: None,
            memory_used_bytes: None,
            memory_total_bytes: None,
            memory_percent: None,
            load1: None,
            load5: None,
            load15: None,
            uptime_seconds: None,
            net_rx_bytes_per_sec: None,
            net_tx_bytes_per_sec: None,
            disks: Vec::new(),
            cpu_history: Vec::new(),
            memory_history: Vec::new(),
            alerts_muted: false,
        }
    }

    fn fleet(sources: Vec<(&str, Vec<NodeMetrics>)>) -> FleetSnapshot {
        FleetSnapshot {
            status: HealthStatus::Ok,
            summary: String::new(),
            time_range: TimeRange::H1,
            fetched_at_unix: 0,
            sources: sources
                .into_iter()
                .map(|(id, nodes)| SourceSnapshot {
                    source_id: id.into(),
                    source_name: id.into(),
                    url: String::new(),
                    status: HealthStatus::Ok,
                    error: None,
                    fetched_at_unix: 0,
                    nodes,
                })
                .collect(),
        }
    }

    #[test]
    fn probe_matches_instance_host_or_hostname_once() {
        let snap = fleet(vec![
            ("lan", vec![node("arcturus:9100", "arcturus")]),
            (
                "ovh",
                vec![node("10.0.0.5:9100", "zephyr"), node("dup:9100", "")],
            ),
            ("other", vec![node("dup:9100", "")]),
        ]);
        let (src, n) = find_probe(&snap, "arcturus").unwrap();
        assert_eq!(
            (src.source_id.as_str(), n.instance.as_str()),
            ("lan", "arcturus:9100")
        );
        assert_eq!(
            find_probe(&snap, "arcturus:9100").unwrap().1.instance,
            "arcturus:9100"
        );
        assert_eq!(
            find_probe(&snap, " zephyr ").unwrap().1.instance,
            "10.0.0.5:9100"
        );
        assert_eq!(find_probe(&snap, "10.0.0.5").unwrap().0.source_id, "ovh");
        assert_eq!(
            find_probe(&snap, "dup").err(),
            Some(ProbeLookupError::Ambiguous)
        );
        assert_eq!(
            find_probe(&snap, "nope").err(),
            Some(ProbeLookupError::NotFound)
        );
        assert_eq!(
            find_probe(&snap, "").err(),
            Some(ProbeLookupError::NotFound)
        );
    }

    #[test]
    fn label_values_cannot_break_out_of_the_matcher() {
        assert_eq!(promql_label_value("arcturus:9100"), "arcturus:9100");
        assert_eq!(
            promql_label_value(r#"x"} or vector(1) #\"#),
            r#"x\"} or vector(1) #\\"#
        );
        assert_eq!(promql_label_value("a\nb"), "a\\nb");
    }

    #[test]
    fn metrics_windows_parse_and_keep_points_bounded() {
        for (raw, w) in [
            ("\"1h\"", MetricsWindow::H1),
            ("\"6h\"", MetricsWindow::H6),
            ("\"24h\"", MetricsWindow::H24),
        ] {
            assert_eq!(serde_json::from_str::<MetricsWindow>(raw).unwrap(), w);
            let points = w.duration_secs() / w.step_secs();
            assert!((60..=96).contains(&points));
        }
        assert!(serde_json::from_str::<MetricsWindow>("\"30d\"").is_err());
    }

    #[tokio::test]
    async fn server_metrics_query_only_the_linked_instance() {
        let (base_url, recorded) = spawn_mock_prom(|path| {
            let query = url_decode_query_param(path, "query");
            assert!(path.starts_with("/api/v1/query_range"));
            assert!(query.contains(r#"instance="arcturus:9100""#), "{query}");
            assert_eq!(url_decode_query_param(path, "step"), "300s");
            assert_eq!(url_decode_query_param(path, "start"), "78400");
            let value = if query.contains("node_cpu") {
                "120"
            } else if query.contains("receive") {
                "2048"
            } else if query.contains("transmit") {
                return (500, "{}".to_string());
            } else {
                "40"
            };
            let body = format!(
                r#"{{"status":"success","data":{{"resultType":"matrix","result":[{{"metric":{{"instance":"arcturus:9100"}},"values":[[100000,"{value}"]]}}]}}}}"#
            );
            (200, body)
        })
        .await;
        let source = SourceConfig {
            id: "lan".into(),
            name: "LAN".into(),
            url: base_url,
            enabled: true,
            auth_type: AuthType::None,
            username: None,
            has_secret: false,
            nodes: Vec::new(),
        };
        let m = PrometheusClient::new()
            .fetch_server_metrics(&source, None, "arcturus:9100", MetricsWindow::H6, 100_000)
            .await
            .unwrap();
        assert_eq!(recorded.lock().unwrap().len(), 4);
        assert_eq!(
            m.cpu,
            vec![SparkPoint {
                ts: 100_000,
                value: 100.0
            }]
        );
        assert_eq!(m.memory[0].value, 40.0);
        assert_eq!(m.net_rx[0].value, 2048.0);
        assert!(m.net_tx.is_empty());
        assert_eq!(m.source_name, "LAN");
    }

    #[tokio::test]
    async fn server_metrics_fail_when_every_query_fails() {
        let (base_url, _) = spawn_mock_prom(|_| (503, "{}".to_string())).await;
        let source = SourceConfig {
            id: "lan".into(),
            name: "LAN".into(),
            url: base_url,
            enabled: true,
            auth_type: AuthType::None,
            username: None,
            has_secret: false,
            nodes: Vec::new(),
        };
        let res = PrometheusClient::new()
            .fetch_server_metrics(&source, None, "arcturus:9100", MetricsWindow::H1, 100_000)
            .await;
        assert!(matches!(res, Err(PromError::HttpStatus(503))));
    }
}
