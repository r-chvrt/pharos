import { invoke } from "@tauri-apps/api/core";
import { formatBytes } from "./format";
import { isTauriRuntime } from "./backend";
import { dateLocale, t } from "./locale";
import type { SshServerConfig } from "./types";

/** One row of the read-only container view. */
export interface DockerContainer {
  /** cAdvisor `instance` label: the scrape endpoint that reported the row. */
  instance: string | null;
  /** `server` label, when the scrape config sets one (promxy, several hosts). */
  server: string | null;
  /** `job` label of the scrape config. */
  job: string | null;
  name: string;
  image: string | null;
  state: "running" | "stopped" | "unknown";
  cpuPercent: number | null;
  memoryUsedBytes: number | null;
  memoryLimitBytes: number | null;
  restarts: number | null;
  uptimeSeconds: number | null;
  /** Age in seconds, measured by Prometheus (`time() - container_last_seen`). */
  lastSeenSeconds: number | null;
}

export interface DockerSourceSnapshot {
  sourceId: string;
  sourceName: string;
  url: string;
  /**
   * `ok`: every query answered; `partial`: some did; `noCadvisor`: the source
   * exposes no cAdvisor series; `error`: the source or every query failed.
   */
  status: "ok" | "partial" | "noCadvisor" | "error";
  /** Fatal error, only with `error`. */
  error: string | null;
  /** Codes of the queries that failed on a `partial` source ("cpu", "memory_limit"...). */
  missing: string[];
  containers: DockerContainer[];
  fetchedAtUnix: number;
}

export interface DockerSnapshot {
  fetchedAtUnix: number;
  sources: DockerSourceSnapshot[];
}

export function dockerSourceFor(
  server: Pick<SshServerConfig, "prometheusLabel">,
  snapshot: DockerSnapshot,
): DockerSourceSnapshot | null {
  const label = server.prometheusLabel;
  if (!label) return null;

  const matches = snapshot.sources.flatMap((source) => {
    if (source.status !== "ok" && source.status !== "partial") return [];
    const containers = source.containers.filter(
      (row) => row.server === label || row.instance === label,
    );
    return containers.length > 0 ? [{ ...source, containers }] : [];
  });
  return matches.length === 1 ? matches[0] : null;
}

export type DockerSortKey = "name" | "cpu" | "memory" | "restarts";

/** Rows rendered per source; beyond that the UI asks the user to filter. */
export const RENDER_LIMIT = 250;

function deaccent(value: string): string {
  return value.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
}

export function filterContainers(rows: DockerContainer[], query: string): DockerContainer[] {
  const needle = deaccent(query.trim());
  if (!needle) return rows;
  return rows.filter(
    (row) =>
      deaccent(row.name).includes(needle) ||
      deaccent(row.image ?? "").includes(needle) ||
      deaccent(row.server ?? "").includes(needle) ||
      deaccent(row.instance ?? "").includes(needle),
  );
}

function sortValue(row: DockerContainer, key: DockerSortKey): number | null {
  if (key === "cpu") return row.cpuPercent;
  if (key === "memory") return row.memoryUsedBytes;
  if (key === "restarts") return row.restarts;
  return null;
}

/** Name sorts A→Z first; numbers (CPU, memory, restarts) sort largest first. */
export function firstDirection(key: DockerSortKey): boolean {
  return key === "name";
}

/** Sorts by the chosen column; unavailable values always go last. */
export function sortContainers(
  rows: DockerContainer[],
  key: DockerSortKey,
  ascending: boolean,
): DockerContainer[] {
  const factor = ascending ? 1 : -1;
  return [...rows].sort((a, b) => {
    if (key !== "name") {
      const av = sortValue(a, key);
      const bv = sortValue(b, key);
      if (av === null || bv === null) {
        if (av === null && bv === null) {
          // Fall through to the name tie-break.
        } else {
          return av === null ? 1 : -1;
        }
      } else if (av !== bv) {
        return (av - bv) * factor;
      }
    }
    return a.name.localeCompare(b.name, dateLocale(), { numeric: true, sensitivity: "base" }) * factor;
  });
}

/** Caps what is painted for a very large host; the filter narrows the list. */
export function visibleRows(rows: DockerContainer[], limit = RENDER_LIMIT): DockerContainer[] {
  return rows.slice(0, limit);
}

export function hostLabel(row: DockerContainer): string {
  return row.server ?? row.instance ?? "—";
}

export function hostDetail(row: DockerContainer): string {
  return [row.job, row.server, row.instance].filter(Boolean).join(" · ") || "—";
}

/**
 * Message shown when nothing is listed. `null` when rows remain to display.
 * A filter that hides everything is not the same as a source with no row.
 */
export function sourceEmptyMessage(
  source: DockerSourceSnapshot,
  filteredCount: number,
): string | null {
  if (filteredCount > 0) return null;
  if (source.containers.length === 0) {
    return source.status === "partial"
      ? t("docker.emptyPartial")
      : t("docker.emptyNoContainer");
  }
  return t("docker.emptyFiltered");
}

/** A failed limit query is unknown, not "no limit". */
export function memoryLimitLabel(
  row: DockerContainer,
  limitQueryFailed: boolean,
): string {
  if (row.memoryLimitBytes !== null) return formatBytes(row.memoryLimitBytes);
  return limitQueryFailed ? "—" : t("docker.noLimit");
}

export function containerMemoryPercent(row: DockerContainer): number | null {
  if (row.memoryUsedBytes === null || row.memoryLimitBytes === null) return null;
  if (row.memoryLimitBytes <= 0) return null;
  return Math.min(100, (row.memoryUsedBytes / row.memoryLimitBytes) * 100);
}

export interface DockerSummary {
  total: number;
  running: number;
  /** Rows whose state is known (running or stopped), excluding "unknown". */
  known: number;
  /** Sum of the known CPU percentages, or null when none is known. */
  cpuPercent: number | null;
}

export function summarize(rows: DockerContainer[]): DockerSummary {
  let running = 0;
  let known = 0;
  let cpuPercent: number | null = null;
  for (const row of rows) {
    if (row.state !== "unknown") known += 1;
    if (row.state === "running") running += 1;
    if (row.cpuPercent !== null && Number.isFinite(row.cpuPercent)) {
      cpuPercent = (cpuPercent ?? 0) + row.cpuPercent;
    }
  }
  return {
    total: rows.length,
    running,
    known,
    cpuPercent: cpuPercent === null ? null : Math.round(cpuPercent * 10) / 10,
  };
}

export function plural(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}

export function formatAge(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds) || seconds < 0) return "—";
  const age = Math.floor(seconds);
  if (age < 5) return t("docker.ageJustNow");
  if (age < 60) return t("docker.ageSeconds", { count: age });
  if (age < 3600) return t("docker.ageMinutes", { count: Math.floor(age / 60) });
  if (age < 86_400) return t("docker.ageHours", { count: Math.floor(age / 3600) });
  return t("docker.ageDays", { count: Math.floor(age / 86_400) });
}

/** CPU is not a percentage of the host: 250 % means 2.5 cores. */
export function formatCpu(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "—";
  return `${value.toFixed(1)} %`;
}

export function stateLabel(state: DockerContainer["state"]): string {
  switch (state) {
    case "running":
      return t("docker.stateRunning");
    case "stopped":
      return t("docker.stateStopped");
    default:
      return t("docker.stateUnknownShort");
  }
}

export function isPreview(): boolean {
  return !isTauriRuntime();
}

/**
 * Labeled example used only in the browser preview (no Tauri host). It is never
 * returned when the app runs for real: the values are invented on purpose.
 */
function mockDockerSnapshot(): DockerSnapshot {
  const now = Math.floor(Date.now() / 1000);
  const host = { instance: "cadvisor:8080", server: "arcturus", job: "cadvisor" };
  return {
    fetchedAtUnix: now,
    sources: [
      {
        sourceId: "lan-arcturus",
        sourceName: "Prometheus LAN",
        url: "https://prometheus.example.test:9090",
        status: "ok",
        error: null,
        missing: [],
        fetchedAtUnix: now,
        containers: [
          {
            ...host,
            name: "nextcloud",
            image: "nextcloud:34-fpm",
            state: "running",
            cpuPercent: 4.2,
            memoryUsedBytes: 512 * 1024 ** 2,
            memoryLimitBytes: 1024 ** 3,
            restarts: null,
            uptimeSeconds: 5 * 86400 + 2 * 3600,
            lastSeenSeconds: 12,
          },
          {
            ...host,
            name: "actual-budget",
            image: "actual-server:26.11.0-alpine",
            state: "running",
            cpuPercent: 0.3,
            memoryUsedBytes: 42 * 1024 ** 2,
            memoryLimitBytes: 256 * 1024 ** 2,
            restarts: null,
            uptimeSeconds: 3 * 3600 + 12 * 60,
            lastSeenSeconds: 9,
          },
          {
            ...host,
            name: "grafana",
            image: "grafana/grafana:12.3.0",
            state: "stopped",
            cpuPercent: null,
            memoryUsedBytes: null,
            memoryLimitBytes: null,
            restarts: null,
            uptimeSeconds: null,
            lastSeenSeconds: 7200,
          },
          {
            ...host,
            name: "cadvisor",
            image: "gcr.io/cadvisor/cadvisor:v0.53.0",
            state: "running",
            cpuPercent: 1.1,
            memoryUsedBytes: 88 * 1024 ** 2,
            memoryLimitBytes: null,
            restarts: null,
            uptimeSeconds: 12 * 86400,
            lastSeenSeconds: 4,
          },
        ],
      },
      {
        sourceId: "remote-promxy",
        sourceName: "Promxy distant",
        url: "https://promxy.example.test:9095",
        status: "partial",
        error: null,
        missing: ["cpu", "last_seen"],
        fetchedAtUnix: now,
        containers: [
          {
            instance: "cadvisor:8080",
            server: "zephyr",
            job: "cadvisor",
            name: "webapp",
            image: "webapp:1.4",
            state: "unknown",
            cpuPercent: null,
            memoryUsedBytes: 128 * 1024 ** 2,
            memoryLimitBytes: 512 * 1024 ** 2,
            restarts: null,
            uptimeSeconds: 2 * 86400,
            lastSeenSeconds: null,
          },
        ],
      },
      {
        sourceId: "beta",
        sourceName: "Prometheus beta",
        url: "https://prometheus-beta.example.test:9099",
        status: "error",
        error: "Requête réseau impossible : connexion refusée",
        missing: [],
        containers: [],
        fetchedAtUnix: now,
      },
    ],
  };
}

/** Read-only API: one snapshot call, no action of any kind. */
export const dockerApi = {
  snapshot: (): Promise<DockerSnapshot> =>
    isTauriRuntime() ? invoke<DockerSnapshot>("docker_snapshot") : Promise.resolve(mockDockerSnapshot()),
};
