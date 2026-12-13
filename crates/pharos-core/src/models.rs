use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthType {
    #[default]
    None,
    Bearer,
    Basic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TimeRange {
    #[serde(rename = "15m")]
    M15,
    #[default]
    #[serde(rename = "1h")]
    H1,
    #[serde(rename = "6h")]
    H6,
}

impl TimeRange {
    pub fn duration_secs(self) -> u64 {
        match self {
            Self::M15 => 15 * 60,
            Self::H1 => 60 * 60,
            Self::H6 => 6 * 60 * 60,
        }
    }

    pub fn step_secs(self) -> u64 {
        match self {
            Self::M15 => 30,
            Self::H1 => 60,
            Self::H6 => 300,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeDisplayConfig {
    pub instance: String,
    pub alias: Option<String>,
    pub hidden: bool,
    /// Drop the network rates of this node (e.g. an exporter that reports
    /// container interfaces instead of the host's).
    #[serde(default)]
    pub hide_network: bool,
    /// Counted in the overall status (tray, flyout, widget). Off: the node
    /// still shows its metrics but never raises an alert.
    #[serde(default = "default_true")]
    pub alerts: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceConfig {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    #[serde(default)]
    pub auth_type: AuthType,
    pub username: Option<String>,
    #[serde(default)]
    pub has_secret: bool,
    #[serde(default)]
    pub nodes: Vec<NodeDisplayConfig>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thresholds {
    pub cpu_warn: f64,
    pub cpu_crit: f64,
    pub memory_warn: f64,
    pub memory_crit: f64,
    pub disk_warn: f64,
    pub disk_crit: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            cpu_warn: 75.0,
            cpu_crit: 90.0,
            memory_warn: 80.0,
            memory_crit: 92.0,
            disk_warn: 80.0,
            disk_crit: 90.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WidgetMode {
    #[default]
    Light,
    Metrics,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub mode: WidgetMode,
    #[serde(default = "default_true")]
    pub show_cpu: bool,
    #[serde(default = "default_true")]
    pub show_memory: bool,
    #[serde(default = "default_true")]
    pub show_disk: bool,
    #[serde(default = "default_true")]
    pub always_on_top: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub selected_nodes: Option<Vec<String>>,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: WidgetMode::Light,
            show_cpu: true,
            show_memory: true,
            show_disk: true,
            always_on_top: true,
            locked: false,
            selected_nodes: None,
            x: None,
            y: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandAlias {
    pub id: String,
    pub label: String,
    /// Saved in plain text. Must not contain credentials.
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub server_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub sources: Vec<SourceConfig>,
    #[serde(default = "default_refresh_interval_sec")]
    pub refresh_interval_sec: u64,
    #[serde(default)]
    pub time_range: TimeRange,
    #[serde(default)]
    pub thresholds: Thresholds,
    #[serde(default)]
    pub widget: WidgetConfig,
    /// SSH endpoints for the full window, kept apart from Prometheus sources.
    #[serde(default)]
    pub ssh_servers: Vec<crate::ssh::SshServerConfig>,
    /// Simultaneous SFTP transfers (1–8, default 1).
    #[serde(default = "default_transfer_concurrency")]
    pub transfer_concurrency: u8,
    /// Opt-in: allow read-only Docker over SSH on root sessions (off by default).
    #[serde(default)]
    pub docker_allow_root: bool,
    /// Opt-in: allow group commands and aliases on root servers that satisfy
    /// the root policy (off by default). Every send is still confirmed.
    #[serde(default)]
    pub multi_exec_allow_root: bool,
    #[serde(default)]
    pub command_aliases: Vec<CommandAlias>,
    /// Named reusable groups of SSH server IDs for multi-server commands.
    #[serde(default)]
    pub server_groups: Vec<ServerGroup>,
    /// Interface language; `system` follows the OS language.
    #[serde(default)]
    pub language: Language,
    /// A console password is set (its hash is in the vault). Decides the
    /// lock at startup, even when the vault cannot be read.
    #[serde(default)]
    pub app_lock: bool,
    /// Local retention in days for multi-server command history (`0` = disabled).
    #[serde(default = "default_multi_exec_history_days")]
    pub multi_exec_history_days: u16,
}

/// Language setting saved in the config. Unknown values fall back to `system`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Fr,
    En,
    Es,
    De,
    #[serde(rename = "pt-BR", alias = "pt")]
    PtBr,
    It,
    Nl,
    // serde requires the catch-all variant to come last.
    #[default]
    #[serde(other)]
    System,
}

/// A language the interface is actually translated into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    Fr,
    En,
    Es,
    De,
    PtBr,
    It,
    Nl,
}

impl Language {
    /// Resolves `system` with the OS locale tag (such as `fr-FR`); English otherwise.
    pub fn resolve(self, system_locale: Option<&str>) -> Locale {
        match self {
            Language::Fr => Locale::Fr,
            Language::En => Locale::En,
            Language::Es => Locale::Es,
            Language::De => Locale::De,
            Language::PtBr => Locale::PtBr,
            Language::It => Locale::It,
            Language::Nl => Locale::Nl,
            Language::System => {
                let tag = system_locale.unwrap_or("").to_ascii_lowercase();
                match tag.split(['-', '_', '.', '@']).next() {
                    Some("fr") => Locale::Fr,
                    Some("es") => Locale::Es,
                    Some("de") => Locale::De,
                    Some("pt") => Locale::PtBr,
                    Some("it") => Locale::It,
                    Some("nl") => Locale::Nl,
                    _ => Locale::En,
                }
            }
        }
    }
}

fn default_transfer_concurrency() -> u8 {
    crate::ssh::transfer::DEFAULT_CONCURRENCY
}

fn default_multi_exec_history_days() -> u16 {
    crate::ssh::multi_exec_history::DEFAULT_RETENTION_DAYS
}

pub const MIN_REFRESH_INTERVAL_SEC: u64 = 5;
pub const MAX_REFRESH_INTERVAL_SEC: u64 = 300;
pub const DEFAULT_REFRESH_INTERVAL_SEC: u64 = 15;

fn default_refresh_interval_sec() -> u64 {
    DEFAULT_REFRESH_INTERVAL_SEC
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            refresh_interval_sec: DEFAULT_REFRESH_INTERVAL_SEC,
            time_range: TimeRange::default(),
            thresholds: Thresholds::default(),
            widget: WidgetConfig::default(),
            ssh_servers: Vec::new(),
            transfer_concurrency: crate::ssh::transfer::DEFAULT_CONCURRENCY,
            docker_allow_root: false,
            multi_exec_allow_root: false,
            command_aliases: Vec::new(),
            server_groups: Vec::new(),
            language: Language::System,
            app_lock: false,
            multi_exec_history_days: default_multi_exec_history_days(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSaveInput {
    pub id: Option<String>,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    #[serde(default)]
    pub auth_type: AuthType,
    pub username: Option<String>,
    pub secret: Option<String>,
    #[serde(default)]
    pub clear_secret: bool,
    #[serde(default)]
    pub nodes: Vec<NodeDisplayConfig>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealthStatus {
    #[default]
    Unknown,
    Ok,
    Warning,
    Critical,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskMetrics {
    pub mount: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SparkPoint {
    pub ts: u64,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeMetrics {
    pub instance: String,
    pub display_name: String,
    pub hostname: String,
    pub up: bool,
    pub status: HealthStatus,
    pub cpu_percent: Option<f64>,
    pub memory_used_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    pub memory_percent: Option<f64>,
    pub load1: Option<f64>,
    pub load5: Option<f64>,
    pub load15: Option<f64>,
    pub uptime_seconds: Option<u64>,
    pub net_rx_bytes_per_sec: Option<f64>,
    pub net_tx_bytes_per_sec: Option<f64>,
    pub disks: Vec<DiskMetrics>,
    pub cpu_history: Vec<SparkPoint>,
    pub memory_history: Vec<SparkPoint>,
    /// Alerts turned off for this node: left out of the overall status.
    #[serde(default)]
    pub alerts_muted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSnapshot {
    pub source_id: String,
    pub source_name: String,
    pub url: String,
    pub status: HealthStatus,
    pub error: Option<String>,
    pub fetched_at_unix: u64,
    pub nodes: Vec<NodeMetrics>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetSnapshot {
    pub status: HealthStatus,
    pub summary: String,
    pub time_range: TimeRange,
    pub fetched_at_unix: u64,
    pub sources: Vec<SourceSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredNode {
    pub instance: String,
    pub hostname: String,
    pub job: String,
    pub up: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceTestResult {
    pub ok: bool,
    pub normalized_url: String,
    pub latency_ms: u64,
    pub error: Option<String>,
    pub nodes: Vec<DiscoveredNode>,
}
