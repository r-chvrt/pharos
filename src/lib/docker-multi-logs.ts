// Multi-container Docker log search helpers: parses timestamped log lines from
// multiple containers/servers, merges them chronologically, filters by text and
// source, and formats entries with explicit server + container attribution.
import { isDockerAllowedForServer, type SshDockerContainer } from "./docker-ssh";
import type { TabState } from "./ssh";
import type { SshServerConfig } from "./types";

export const MAX_MULTI_LOG_CONTAINERS = 12;
export const MULTI_LOG_TAIL_OPTIONS = [100, 300, 500] as const;

export interface MultiLogTarget {
  /** Stable key `${serverId}:${containerId}`. */
  key: string;
  serverId: string;
  serverLabel: string;
  containerId: string;
  containerName: string;
  state: SshDockerContainer["state"];
  health: SshDockerContainer["health"];
}

export interface MultiLogEntry {
  id: string;
  targetKey: string;
  serverId: string;
  serverLabel: string;
  containerId: string;
  containerName: string;
  /** Original ISO timestamp when docker logs included one, else null. */
  timestamp: string | null;
  /** Epoch ms for chronological sorting (0 when no valid timestamp). */
  sortTs: number;
  /** Line order within its source container for stable sorting. */
  seq: number;
  message: string;
}

export interface MultiLogFilter {
  query: string;
  serverId?: string | null;
  targetKey?: string | null;
}

const ISO_PREFIX = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2}))\s+(.*)$/;

function fold(value: string): string {
  return value.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
}

/** Connected SSH servers where read-only Docker access is currently allowed. */
export function eligibleDockerServers(
  servers: readonly SshServerConfig[],
  tabStatus: Readonly<Record<string, TabState["status"]>>,
  dockerAllowRoot: boolean | undefined,
  dockerRootConfirmed: boolean,
): SshServerConfig[] {
  return servers.filter((server) => {
    if (tabStatus[server.id] !== "connected") return false;
    if (!isDockerAllowedForServer(server, dockerAllowRoot)) return false;
    if (server.username === "root" && !dockerRootConfirmed) return false;
    return true;
  });
}

/** Parses `docker logs --timestamps` output for one container into attributed entries. */
export function parseDockerLogLines(
  target: Pick<MultiLogTarget, "key" | "serverId" | "serverLabel" | "containerId" | "containerName">,
  text: string,
): MultiLogEntry[] {
  if (!text) return [];
  const rawLines = text.replace(/\r\n/g, "\n").replace(/\n$/, "").split("\n");
  const entries: MultiLogEntry[] = [];
  for (let i = 0; i < rawLines.length; i++) {
    const line = rawLines[i]!;
    if (!line) continue;
    const match = ISO_PREFIX.exec(line);
    let timestamp: string | null = null;
    let sortTs = 0;
    let message = line;
    if (match) {
      timestamp = match[1]!;
      const parsed = Date.parse(timestamp);
      sortTs = Number.isNaN(parsed) ? 0 : parsed;
      message = match[2]!;
    }
    entries.push({
      id: `${target.key}:${i}`,
      targetKey: target.key,
      serverId: target.serverId,
      serverLabel: target.serverLabel,
      containerId: target.containerId,
      containerName: target.containerName,
      timestamp,
      sortTs,
      seq: i,
      message,
    });
  }
  return entries;
}

/** Merges entries chronologically and applies optional server, container and text filters. */
export function mergeAndFilterMultiLogs(
  entries: readonly MultiLogEntry[],
  filter: MultiLogFilter,
): MultiLogEntry[] {
  const needle = fold(filter.query.trim());
  const filtered = entries.filter((entry) => {
    if (filter.serverId && entry.serverId !== filter.serverId) return false;
    if (filter.targetKey && entry.targetKey !== filter.targetKey) return false;
    if (!needle) return true;
    return (
      fold(entry.message).includes(needle) ||
      fold(entry.containerName).includes(needle) ||
      fold(entry.serverLabel).includes(needle)
    );
  });

  return [...filtered].sort((a, b) => {
    if (a.sortTs !== b.sortTs) return a.sortTs - b.sortTs;
    if (a.targetKey !== b.targetKey) return a.targetKey.localeCompare(b.targetKey);
    return a.seq - b.seq;
  });
}

/** Formats filtered multi-container log entries as plain text for clipboard copy. */
export function formatMultiLogsForCopy(entries: readonly MultiLogEntry[]): string {
  return entries
    .map((entry) => {
      const prefix = `[${entry.serverLabel} / ${entry.containerName}]`;
      return entry.timestamp ? `${entry.timestamp} ${prefix} ${entry.message}` : `${prefix} ${entry.message}`;
    })
    .join("\n");
}
