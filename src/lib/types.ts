export type AuthType = "none" | "bearer" | "basic";

export type TimeRange = "15m" | "1h" | "6h";

export type HealthStatus = "unknown" | "ok" | "warning" | "critical" | "offline";

export type WidgetMode = "light" | "metrics";

export interface WidgetConfig {
  enabled: boolean;
  mode: WidgetMode;
  showCpu: boolean;
  showMemory: boolean;
  showDisk: boolean;
  alwaysOnTop: boolean;
  locked: boolean;
  selectedNodes: string[] | null;
  x: number | null;
  y: number | null;
}

export interface NodeDisplayConfig {
  instance: string;
  alias: string | null;
  hidden: boolean;
  /** Drop this node's network rates (exporter reporting container interfaces). */
  hideNetwork?: boolean;
  /** Counted in the overall status; absent means on. */
  alerts?: boolean;
}

export interface SourceConfig {
  id: string;
  name: string;
  url: string;
  enabled: boolean;
  authType: AuthType;
  username: string | null;
  hasSecret: boolean;
  nodes: NodeDisplayConfig[];
}

export interface Thresholds {
  cpuWarn: number;
  cpuCrit: number;
  memoryWarn: number;
  memoryCrit: number;
  diskWarn: number;
  diskCrit: number;
}

export interface CommandAlias {
  id: string;
  label: string;
  command: string;
}

export interface ServerGroup {
  id: string;
  name: string;
  serverIds: string[];
}

export interface AppConfig {
  sources: SourceConfig[];
  refreshIntervalSec: number;
  timeRange: TimeRange;
  thresholds: Thresholds;
  widget: WidgetConfig;
  sshServers: SshServerConfig[];
  /** Simultaneous SFTP transfers (1–8). */
  transferConcurrency: number;
  /** Opt-in: allow read-only Docker over SSH on root sessions (off by default). */
  dockerAllowRoot: boolean;
  /** Opt-in: group commands and aliases on root servers that satisfy the root policy (off by default). */
  multiExecAllowRoot: boolean;
  commandAliases: CommandAlias[];
  serverGroups?: ServerGroup[];
  /** Interface language; "system" follows the OS language. */
  language: Language;
  /** Local retention in days for multi-server command history (0 = disabled). */
  multiExecHistoryDays?: number;
}

export type Language = "system" | "fr" | "en" | "es" | "de" | "pt-BR" | "it" | "nl";

export type SshAuthMethod = "key" | "password";

export interface SshServerConfig {
  id: string;
  label: string;
  host: string;
  prometheusLabel: string | null;
  port: number;
  username: string;
  authMethod: SshAuthMethod;
  keyPath: string | null;
  hostKeyFingerprint: string | null;
  lastKnownPort?: number | null;
  lastKnownFingerprint?: string | null;
  hasSecret: boolean;
  sftpRoots: string[];
  keepaliveSec: number;
  allowRoot: boolean;
  /** Root only: connect without the five-second confirmation panel. */
  skipRootConfirm: boolean;
  /** Upload only; off by default, never for root. */
  allowWrites: boolean;
  /** Jump servers, in connection order (ProxyJump); absent or empty = direct. */
  jumpServerIds?: string[];
}

export interface SshServerInput {
  id: string | null;
  label: string;
  host: string;
  prometheusLabel: string | null;
  port: number;
  username: string;
  authMethod: SshAuthMethod;
  keyPath: string | null;
  hostKeyFingerprint: string | null;
  secret: string | null;
  clearSecret: boolean;
  sftpRoots: string[] | null;
  keepaliveSec: number;
  allowRoot: boolean;
  skipRootConfirm: boolean;
  allowWrites: boolean;
  /** Null keeps the saved chain. */
  jumpServerIds?: string[] | null;
}

export interface SourceSaveInput {
  id: string | null;
  name: string;
  url: string;
  enabled: boolean;
  authType: AuthType;
  username: string | null;
  secret: string | null;
  clearSecret: boolean;
  nodes: NodeDisplayConfig[];
}

export interface DiskMetrics {
  mount: string;
  usedBytes: number;
  totalBytes: number;
  percent: number;
}

export interface SparkPoint {
  ts: number;
  value: number;
}

export interface NodeMetrics {
  instance: string;
  displayName: string;
  hostname: string;
  up: boolean;
  status: HealthStatus;
  cpuPercent: number | null;
  memoryUsedBytes: number | null;
  memoryTotalBytes: number | null;
  memoryPercent: number | null;
  load1: number | null;
  load5: number | null;
  load15: number | null;
  uptimeSeconds: number | null;
  netRxBytesPerSec: number | null;
  netTxBytesPerSec: number | null;
  disks: DiskMetrics[];
  cpuHistory: SparkPoint[];
  memoryHistory: SparkPoint[];
  /** Alerts turned off for this node: left out of the overall status. */
  alertsMuted?: boolean;
}

export interface SourceSnapshot {
  sourceId: string;
  sourceName: string;
  url: string;
  status: HealthStatus;
  error: string | null;
  fetchedAtUnix: number;
  nodes: NodeMetrics[];
}

export interface FleetSnapshot {
  status: HealthStatus;
  summary: string;
  timeRange: TimeRange;
  fetchedAtUnix: number;
  sources: SourceSnapshot[];
}

export interface DiscoveredNode {
  instance: string;
  hostname: string;
  job: string;
  up: boolean;
}

export interface SourceTestResult {
  ok: boolean;
  normalizedUrl: string;
  latencyMs: number;
  error: string | null;
  nodes: DiscoveredNode[];
}
