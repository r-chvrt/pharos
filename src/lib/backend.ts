import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { t, tn } from "./locale";
import type {
  AppConfig,
  AuthType,
  CommandAlias,
  FleetSnapshot,
  HealthStatus,
  Language,
  NodeMetrics,
  ServerGroup,
  SourceConfig,
  SourceSaveInput,
  SourceSnapshot,
  SourceTestResult,
  SshServerConfig,
  SparkPoint,
  Thresholds,
  TimeRange,
  WidgetConfig,
} from "./types";
import { errorText } from "./errors";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const STORAGE_KEY = "pharos.mock.config.v1";
const AUTOSTART_KEY = "pharos.mock.autostart.v1";

const DEFAULT_WIDGET_CONFIG: WidgetConfig = {
  enabled: false,
  mode: "light",
  showCpu: true,
  showMemory: true,
  showDisk: true,
  alwaysOnTop: true,
  locked: false,
  selectedNodes: null,
  x: null,
  y: null,
};

function demoServer(id: string, label: string, host: string, username: string, probe: string): SshServerConfig {
  return {
    id,
    label,
    host,
    prometheusLabel: probe,
    port: 22,
    username,
    authMethod: "key",
    keyPath: null,
    hostKeyFingerprint: null,
    hasSecret: false,
    sftpRoots: [],
    keepaliveSec: 30,
    allowRoot: false,
    skipRootConfirm: false,
    allowWrites: false,
  };
}

const DEFAULT_MOCK_CONFIG: AppConfig = {
  sources: [
    {
      id: "lan-arcturus",
      name: "Prometheus LAN",
      url: "http://192.168.50.10:9090",
      enabled: true,
      authType: "none",
      username: null,
      hasSecret: false,
      nodes: [
        { instance: "arcturus:9100", alias: "arcturus (LAN)", hidden: false },
        { instance: "srv-alpha:9100", alias: "Zephyr", hidden: false },
        { instance: "srv-beta:9100", alias: "Hélios", hidden: false },
      ],
    },
  ],
  refreshIntervalSec: 15,
  timeRange: "1h",
  thresholds: {
    cpuWarn: 75,
    cpuCrit: 90,
    memoryWarn: 80,
    memoryCrit: 92,
    diskWarn: 80,
    diskCrit: 90,
  },
  widget: DEFAULT_WIDGET_CONFIG,
  // Labeled preview data (documentation addresses), linked to the demo nodes by their probe.
  sshServers: [
    demoServer("demo-arcturus", "arcturus", "192.0.2.10", "deploy", "arcturus:9100"),
    demoServer("demo-zephyr", "Zephyr", "192.0.2.11", "alice", "srv-alpha:9100"),
  ],
  transferConcurrency: 1,
  dockerAllowRoot: false,
  multiExecAllowRoot: false,
  commandAliases: [],
  language: "system",
};

function readMockConfig(): AppConfig {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Omit<Partial<AppConfig>, "language"> & {
        language?: Language | "pt";
      };
      return {
        ...structuredClone(DEFAULT_MOCK_CONFIG),
        ...parsed,
        language: parsed.language === "pt" ? "pt-BR" : (parsed.language ?? "system"),
        widget: {
          ...DEFAULT_WIDGET_CONFIG,
          ...(parsed.widget ?? {}),
        },
      };
    }
  } catch {
    // Ignore storage read errors in preview mode.
  }
  return structuredClone(DEFAULT_MOCK_CONFIG);
}

function writeMockConfig(cfg: AppConfig): AppConfig {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(cfg));
  } catch {
    // Ignore storage write errors in preview mode.
  }
  return cfg;
}

function mockSeries(base: number, amplitude: number, range: TimeRange): SparkPoint[] {
  const count = range === "15m" ? 20 : range === "1h" ? 28 : 36;
  const step = range === "15m" ? 45 : range === "1h" ? 120 : 600;
  const now = Math.floor(Date.now() / 1000);
  const points: SparkPoint[] = [];
  for (let i = 0; i < count; i += 1) {
    const wave = Math.sin((i + (now % 17)) * 0.45) * amplitude;
    const val = Math.min(100, Math.max(0, Math.round((base + wave) * 10) / 10));
    points.push({ ts: now - (count - i) * step, value: val });
  }
  return points;
}

function evaluateMockNodeStatus(node: NodeMetrics, thresholds: Thresholds): HealthStatus {
  if (!node.up) return "offline";
  let worst: HealthStatus = "ok";
  const rank: Record<HealthStatus, number> = {
    unknown: 0,
    ok: 1,
    warning: 2,
    critical: 3,
    offline: 4,
  };
  const bump = (next: HealthStatus) => {
    if (rank[next] > rank[worst]) worst = next;
  };
  if (node.cpuPercent !== null) {
    if (node.cpuPercent >= thresholds.cpuCrit) bump("critical");
    else if (node.cpuPercent >= thresholds.cpuWarn) bump("warning");
  }
  if (node.memoryPercent !== null) {
    if (node.memoryPercent >= thresholds.memoryCrit) bump("critical");
    else if (node.memoryPercent >= thresholds.memoryWarn) bump("warning");
  }
  for (const d of node.disks) {
    if (d.percent >= thresholds.diskCrit) bump("critical");
    else if (d.percent >= thresholds.diskWarn) bump("warning");
  }
  return worst;
}

function buildMockSourceSnapshot(source: SourceConfig, cfg: AppConfig): SourceSnapshot {
  const now = Math.floor(Date.now() / 1000);
  const presets: Record<string, () => NodeMetrics> = {
    "arcturus:9100": () => ({
      instance: "arcturus:9100",
      displayName: "arcturus",
      hostname: "arcturus",
      up: true,
      status: "ok",
      cpuPercent: 18.4,
      memoryUsedBytes: 18.2 * 1024 ** 3,
      memoryTotalBytes: 32 * 1024 ** 3,
      memoryPercent: 56.9,
      load1: 0.42,
      load5: 0.38,
      load15: 0.31,
      uptimeSeconds: 34 * 86400 + 7 * 3600,
      netRxBytesPerSec: 1.8 * 1024 ** 2,
      netTxBytesPerSec: 640 * 1024,
      disks: [
        { mount: "/", usedBytes: 84 * 1024 ** 3, totalBytes: 220 * 1024 ** 3, percent: 38.2 },
        { mount: "/data", usedBytes: 612 * 1024 ** 3, totalBytes: 916 * 1024 ** 3, percent: 66.8 },
      ],
      cpuHistory: mockSeries(18.4, 6.2, cfg.timeRange),
      memoryHistory: mockSeries(56.9, 2.4, cfg.timeRange),
    }),
    "srv-alpha:9100": () => ({
      instance: "srv-alpha:9100",
      displayName: "srv-alpha",
      hostname: "srv-alpha",
      up: true,
      status: "ok",
      cpuPercent: 34.7,
      memoryUsedBytes: 12.1 * 1024 ** 3,
      memoryTotalBytes: 16 * 1024 ** 3,
      memoryPercent: 75.6,
      load1: 1.15,
      load5: 0.94,
      load15: 0.88,
      uptimeSeconds: 19 * 86400 + 14 * 3600,
      netRxBytesPerSec: null,
      netTxBytesPerSec: null,
      disks: [
        { mount: "/", usedBytes: 412 * 1024 ** 3, totalBytes: 490 * 1024 ** 3, percent: 84.1 },
      ],
      cpuHistory: mockSeries(34.7, 11.5, cfg.timeRange),
      memoryHistory: mockSeries(75.6, 3.1, cfg.timeRange),
    }),
  };

  const configuredByInst = new Map(source.nodes.map((n) => [n.instance, n]));
  const instances =
    source.nodes.length > 0
      ? source.nodes.filter((n) => !n.hidden).map((n) => n.instance)
      : ["arcturus:9100", "srv-alpha:9100", "srv-beta:9100"];

  const nodes: NodeMetrics[] = instances.map((instance) => {
    const baseNode = presets[instance]
      ? presets[instance]()
      : {
          instance,
          displayName: instance.split(":")[0] || instance,
          hostname: instance.split(":")[0] || instance,
          up: true,
          status: "ok" as HealthStatus,
          cpuPercent: 11.2,
          memoryUsedBytes: 3.2 * 1024 ** 3,
          memoryTotalBytes: 8 * 1024 ** 3,
          memoryPercent: 40.0,
          load1: 0.18,
          load5: 0.21,
          load15: 0.19,
          uptimeSeconds: 9 * 86400,
          netRxBytesPerSec: 256 * 1024,
          netTxBytesPerSec: 128 * 1024,
          disks: [{ mount: "/", usedBytes: 30 * 1024 ** 3, totalBytes: 80 * 1024 ** 3, percent: 37.5 }],
          cpuHistory: mockSeries(11.2, 4.0, cfg.timeRange),
          memoryHistory: mockSeries(40.0, 1.5, cfg.timeRange),
        };

    const disp = configuredByInst.get(instance);
    if (disp?.alias) {
      baseNode.displayName = disp.alias;
    }
    baseNode.status = evaluateMockNodeStatus(baseNode, cfg.thresholds);
    baseNode.alertsMuted = disp?.alerts === false;
    return baseNode;
  });

  const rank: Record<HealthStatus, number> = {
    unknown: 0,
    ok: 1,
    warning: 2,
    critical: 3,
    offline: 4,
  };
  let status: HealthStatus = "unknown";
  for (const n of nodes) {
    if (rank[n.status] > rank[status]) status = n.status;
  }

  return {
    sourceId: source.id,
    sourceName: source.name,
    url: source.url,
    status,
    error: null,
    fetchedAtUnix: now,
    nodes,
  };
}

function buildMockFleet(cfg: AppConfig): FleetSnapshot {
  const enabled = cfg.sources.filter((s) => s.enabled);
  const sources = enabled.map((s) => buildMockSourceSnapshot(s, cfg));
  // Like the backend: a node with alerts turned off never changes the overall status.
  const counted = sources.flatMap((s) => s.nodes).filter((n) => !n.alertsMuted);
  const totalNodes = counted.length;
  const warnCount = counted.filter((n) => n.status === "warning").length;
  const critCount = counted.filter((n) => n.status === "critical").length;
  const offlineCount = counted.filter((n) => n.status === "offline").length;

  let status: HealthStatus = "ok";
  let summary = `Pharos — ${totalNodes}/${totalNodes} serveurs OK`;
  if (sources.length === 0) {
    status = "unknown";
    summary = t("flyout.mockNoSource");
  } else if (offlineCount > 0) {
    status = "offline";
    summary = tn("flyout.mockOffline", offlineCount);
  } else if (critCount > 0) {
    status = "critical";
    summary = tn("flyout.mockCritical", critCount);
  } else if (warnCount > 0) {
    status = "warning";
    summary = tn("flyout.mockWarning", warnCount);
  }

  return {
    status,
    summary,
    timeRange: cfg.timeRange,
    fetchedAtUnix: Math.floor(Date.now() / 1000),
    sources,
  };
}

export async function getConfig(): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("get_config");
  }
  return readMockConfig();
}

export async function getStartupWarning(): Promise<string | null> {
  if (isTauriRuntime()) {
    return invoke<string | null>("get_startup_warning");
  }
  return null;
}

export async function saveGeneralSettings(params: {
  refreshIntervalSec: number;
  timeRange: TimeRange;
  thresholds: Thresholds;
  dockerAllowRoot?: boolean;
  multiExecAllowRoot?: boolean;
}): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("save_general_settings", params);
  }
  const cfg = readMockConfig();
  cfg.refreshIntervalSec = Math.min(300, Math.max(5, Math.round(params.refreshIntervalSec)));
  cfg.timeRange = params.timeRange;
  cfg.thresholds = params.thresholds;
  if (params.dockerAllowRoot !== undefined) {
    cfg.dockerAllowRoot = params.dockerAllowRoot;
  }
  if (params.multiExecAllowRoot !== undefined) {
    cfg.multiExecAllowRoot = params.multiExecAllowRoot;
  }
  localStorage.setItem(STORAGE_KEY, JSON.stringify(cfg));
  return cfg;
}

export async function saveCommandAliases({ aliases }: { aliases: CommandAlias[] }): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("save_command_aliases", { aliases });
  }
  const cfg = { ...readMockConfig(), commandAliases: aliases };
  localStorage.setItem(STORAGE_KEY, JSON.stringify(cfg));
  return cfg;
}

export async function saveServerGroups(groups: ServerGroup[]): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("save_server_groups", { groups });
  }
  const cfg = { ...readMockConfig(), serverGroups: groups };
  localStorage.setItem(STORAGE_KEY, JSON.stringify(cfg));
  return cfg;
}

export async function upsertSource(input: SourceSaveInput): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("upsert_source", { input });
  }
  const cfg = readMockConfig();
  const id = input.id?.trim() || `src-${Date.now().toString(36)}`;
  const idx = cfg.sources.findIndex((s) => s.id === id);
  const existing = idx >= 0 ? cfg.sources[idx] : null;
  const normalizedUrl = input.url.trim().replace(/\/+$/, "");
  const canReuseSecret =
    existing !== null &&
    existing.hasSecret &&
    existing.url === normalizedUrl &&
    existing.authType === input.authType;
  const hasSecret =
    input.authType === "none" || input.clearSecret
      ? false
      : Boolean(input.secret?.trim()) || canReuseSecret;

  const saved: SourceConfig = {
    id,
    name: input.name.trim(),
    url: normalizedUrl,
    enabled: input.enabled,
    authType: input.authType,
    username: input.authType === "basic" ? input.username?.trim() || null : null,
    hasSecret,
    nodes: input.nodes,
  };
  if (idx >= 0) {
    cfg.sources[idx] = saved;
  } else {
    cfg.sources.push(saved);
  }
  return writeMockConfig(cfg);
}

export async function deleteSource(sourceId: string): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("delete_source", { sourceId });
  }
  const cfg = readMockConfig();
  cfg.sources = cfg.sources.filter((s) => s.id !== sourceId);
  return writeMockConfig(cfg);
}

export async function testSource(params: {
  sourceId: string | null;
  url: string;
  authType: AuthType;
  username: string | null;
  secret: string | null;
}): Promise<SourceTestResult> {
  if (isTauriRuntime()) {
    return invoke<SourceTestResult>("test_source", params);
  }
  const raw = params.url.trim();
  try {
    const parsed = new URL(raw);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      throw new Error("schéma http ou https requis");
    }
    if (parsed.search || parsed.hash || raw.includes("?") || raw.includes("#")) {
      throw new Error("les paramètres (?…) et fragments (#…) ne sont pas autorisés dans l'URL");
    }
    return {
      ok: true,
      normalizedUrl: raw.replace(/\/+$/, ""),
      latencyMs: 14,
      error: null,
      nodes: [
        { instance: "arcturus:9100", hostname: "arcturus", job: "node", up: true },
        { instance: "srv-alpha:9100", hostname: "srv-alpha", job: "node", up: true },
        { instance: "srv-beta:9100", hostname: "srv-beta", job: "node", up: true },
      ],
    };
  } catch (err) {
    return {
      ok: false,
      normalizedUrl: raw,
      latencyMs: 0,
      error: err instanceof Error ? err.message : "url_parse",
      nodes: [],
    };
  }
}

export async function getSnapshot(): Promise<FleetSnapshot> {
  if (isTauriRuntime()) {
    return invoke<FleetSnapshot>("get_snapshot");
  }
  return buildMockFleet(readMockConfig());
}

export async function refreshNow(): Promise<FleetSnapshot> {
  if (isTauriRuntime()) {
    return invoke<FleetSnapshot>("refresh_now");
  }
  return buildMockFleet(readMockConfig());
}

export async function getAutostart(): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>("get_autostart");
  }
  return localStorage.getItem(AUTOSTART_KEY) === "1";
}

export async function saveLanguage(language: Language): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("save_language", { language });
  }
  const cfg = readMockConfig();
  cfg.language = language;
  return writeMockConfig(cfg);
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  if (isTauriRuntime()) {
    return invoke<boolean>("set_autostart", { enabled });
  }
  localStorage.setItem(AUTOSTART_KEY, enabled ? "1" : "0");
  return enabled;
}

export async function setAutoHide(enabled: boolean): Promise<void> {
  if (isTauriRuntime()) {
    await invoke<void>("set_auto_hide", { enabled });
  }
}

export async function hideWindow(): Promise<void> {
  if (isTauriRuntime()) {
    await invoke<void>("hide_window");
  }
}

export async function onSnapshotEvent(
  handler: (snapshot: FleetSnapshot) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<FleetSnapshot>("pharos://snapshot", (event) => {
    handler(event.payload);
  });
}

export async function onOpenSettingsEvent(handler: () => void): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<void>("pharos://open-settings", () => {
    handler();
  });
}

export async function saveWidgetSettings(widget: WidgetConfig): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("save_widget_settings", { widget });
  }
  const cfg = readMockConfig();
  cfg.widget = widget;
  return writeMockConfig(cfg);
}

export async function resetWidgetPosition(): Promise<AppConfig> {
  if (isTauriRuntime()) {
    return invoke<AppConfig>("reset_widget_position");
  }
  const cfg = readMockConfig();
  cfg.widget = { ...cfg.widget, x: null, y: null };
  return writeMockConfig(cfg);
}

export async function resizeWidget(width: number, height: number): Promise<void> {
  if (isTauriRuntime()) {
    await invoke<void>("resize_widget", { width, height });
  }
}

export async function openFlyout(openSettings = false): Promise<void> {
  if (isTauriRuntime()) {
    await invoke<void>("open_flyout", { openSettings });
  }
}

export async function openFullWindow(): Promise<void> {
  if (isTauriRuntime()) {
    await invoke<void>("open_full_window");
  }
}

export async function returnToCompanion(): Promise<void> {
  if (isTauriRuntime()) await invoke<void>("return_to_companion");
}

export async function quitPharos(): Promise<void> {
  if (isTauriRuntime()) await invoke<void>("quit_pharos");
}

export async function onConfigEvent(handler: (config: AppConfig) => void): Promise<() => void> {
  if (!isTauriRuntime()) {
    const onStorage = (event: StorageEvent) => {
      if (event.key === STORAGE_KEY) {
        handler(readMockConfig());
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }
  return listen<AppConfig>("pharos://config", (event) => {
    handler(event.payload);
  });
}

// ---- Settings export / import ----------------------------------------------
// Native dialogs open on the Rust side; no secret is ever exported, and an
// import never grants root or upload rights (see crates/pharos-core/src/config_io.rs).

export type SettingsScope = "servers" | "app" | "all";
export type SettingsFormat = "json" | "yaml" | "text";
export type ImportMode = "merge" | "replace";

export interface ImportReport {
  servers: number;
  sources: number;
  aliases: number;
  /** Root servers not already allowed on this PC: left out, to add by hand. */
  skippedRootServers: string[];
}

export interface ImportResult {
  config: AppConfig;
  report: ImportReport;
}

/** Turns a backend error (`code` or `code: detail`) into a sentence. */
export function settingsIoErrorMessage(error: unknown): string {
  return errorText(error);
}

/** Returns the saved path, or null when the dialog was cancelled. */
export async function exportSettings(scope: SettingsScope, format: SettingsFormat): Promise<string | null> {
  if (isTauriRuntime()) return invoke<string | null>("export_settings", { scope, format });
  return t("settings.importExport.mockExportPath", { ext: format === "text" ? "txt" : format });
}

/** Returns null when the dialog was cancelled. */
export async function importSettings(scope: SettingsScope, mode: ImportMode): Promise<ImportResult | null> {
  if (isTauriRuntime()) return invoke<ImportResult | null>("import_settings", { scope, mode });
  return null;
}
