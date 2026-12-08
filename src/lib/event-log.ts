// Unified local event log for console alerts: Docker container transitions,
// Prometheus threshold/offline transitions, and SSH port/host-key changes.
// Stored locally in localStorage, capped, never exported, never stores secrets.
import { alertBody, alertTitle, type ContainerAlert } from "./docker-alerts";
import { t } from "./locale";
import { sshChangeAlert, sshChangeSummary, type SshErrorView } from "./ssh";
import type { FleetSnapshot, HealthStatus, SshServerConfig } from "./types";

export type EventSource = "docker" | "prometheus" | "ssh";
export type EventSeverity = "warn" | "critical";

export interface EventEntry {
  id: string;
  /** Stable key used to avoid duplicate entries for the same ongoing incident. */
  dedupeKey: string;
  source: EventSource;
  severity: EventSeverity;
  title: string;
  detail: string;
  serverId?: string;
  detectedAt: number;
  read: boolean;
}

export const EVENT_LOG_KEY = "pharos.eventLog.entries";
export const EVENT_LOG_CLEAR_EVENT = "pharos:event-log-clear";
export const MAX_EVENT_LOG_ENTRIES = 100;

export function readEventLog(storage: Pick<Storage, "getItem"> = localStorage): EventEntry[] {
  try {
    const raw = storage.getItem(EVENT_LOG_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(
        (item): item is EventEntry =>
          typeof item === "object" &&
          item !== null &&
          typeof item.id === "string" &&
          typeof item.dedupeKey === "string" &&
          (item.source === "docker" || item.source === "prometheus" || item.source === "ssh") &&
          (item.severity === "warn" || item.severity === "critical") &&
          typeof item.title === "string" &&
          typeof item.detail === "string" &&
          typeof item.detectedAt === "number" &&
          typeof item.read === "boolean",
      )
      .slice(0, MAX_EVENT_LOG_ENTRIES);
  } catch {
    return [];
  }
}

export function writeEventLog(
  entries: readonly EventEntry[],
  storage: Pick<Storage, "setItem"> = localStorage,
): void {
  try {
    storage.setItem(EVENT_LOG_KEY, JSON.stringify(entries.slice(0, MAX_EVENT_LOG_ENTRIES)));
  } catch {
    // Ignore storage quota failures so alerts never break the console.
  }
}

export function clearEventLog(storage: Pick<Storage, "removeItem"> = localStorage): EventEntry[] {
  try {
    storage.removeItem(EVENT_LOG_KEY);
  } catch {
    // Ignore storage failures.
  }
  return [];
}

/** Adds an event at the top of the log and caps length to `max`. */
export function appendEvent(
  entries: readonly EventEntry[],
  incoming: Omit<EventEntry, "id" | "read">,
  max: number = MAX_EVENT_LOG_ENTRIES,
): EventEntry[] {
  const id = `${incoming.detectedAt}-${incoming.dedupeKey}`;
  const next: EventEntry = { ...incoming, id, read: false };
  return [next, ...entries].slice(0, max);
}

export function markEventRead(entries: readonly EventEntry[], id: string): EventEntry[] {
  return entries.map((entry) => (entry.id === id ? { ...entry, read: true } : entry));
}

export function markAllEventsRead(entries: readonly EventEntry[]): EventEntry[] {
  return entries.map((entry) => (entry.read ? entry : { ...entry, read: true }));
}

export function unreadCount(entries: readonly EventEntry[]): number {
  let count = 0;
  for (const entry of entries) {
    if (!entry.read) count += 1;
  }
  return count;
}

export function dockerAlertToEvent(alert: ContainerAlert): Omit<EventEntry, "id" | "read"> {
  return {
    dedupeKey: `docker:${alert.key}`,
    source: "docker",
    severity: alert.kind === "unhealthy" ? "critical" : "warn",
    title: alertTitle(alert),
    detail: alertBody(alert),
    serverId: alert.serverId,
    detectedAt: alert.detectedAt,
  };
}

function alertSeverity(status: HealthStatus): EventSeverity | null {
  if (status === "critical" || status === "offline") return "critical";
  if (status === "warning") return "warn";
  return null;
}

/**
 * Emits events when a monitored Prometheus node transitions into warning, critical
 * or offline compared to `previous`. The first snapshot establishes the baseline.
 */
export function collectPrometheusThresholdEvents(
  previous: FleetSnapshot | null,
  next: FleetSnapshot,
  now: number = Date.now(),
): Array<Omit<EventEntry, "id" | "read">> {
  if (!previous) return [];
  const prevStatus = new Map<string, HealthStatus>();
  for (const source of previous.sources) {
    for (const node of source.nodes) {
      prevStatus.set(`${source.sourceId}:${node.instance}`, node.status);
    }
  }

  const events: Array<Omit<EventEntry, "id" | "read">> = [];
  for (const source of next.sources) {
    for (const node of source.nodes) {
      if (node.alertsMuted) continue;
      const key = `${source.sourceId}:${node.instance}`;
      const prev = prevStatus.get(key);
      if (prev === node.status) continue;
      const severity = alertSeverity(node.status);
      if (!severity) continue;
      const statusLabel =
        node.status === "offline"
          ? t("eventLog.statusOffline")
          : node.status === "critical"
            ? t("eventLog.statusCritical")
            : t("eventLog.statusWarning");
      events.push({
        dedupeKey: `prom:${key}:${node.status}`,
        source: "prometheus",
        severity,
        title: t("eventLog.promTitle", { server: node.displayName }),
        detail: t("eventLog.promDetail", { server: node.displayName, status: statusLabel }),
        detectedAt: now,
      });
    }
  }
  return events;
}

/**
 * Emits events for SSH port or host-key changes not yet recorded in `seenSignatures`.
 * Never stores raw fingerprints or secrets.
 */
export function collectSshChangeEvents(
  servers: readonly SshServerConfig[],
  tabErrors: Readonly<Record<string, SshErrorView | null | undefined>>,
  seenSignatures: Set<string>,
  now: number = Date.now(),
): Array<Omit<EventEntry, "id" | "read">> {
  const events: Array<Omit<EventEntry, "id" | "read">> = [];
  for (const server of servers) {
    const change = sshChangeAlert(server, tabErrors[server.id]);
    if (!change) continue;
    const signature = [
      server.id,
      change.portChange ? `p:${change.portChange.previous}->${change.portChange.current}` : "",
      change.keyChange ? "k:changed" : "",
      change.keyMismatch ? "k:mismatch" : "",
    ].join("|");
    if (seenSignatures.has(signature)) continue;
    seenSignatures.add(signature);
    events.push({
      dedupeKey: `ssh:${signature}`,
      source: "ssh",
      severity: change.keyMismatch ? "critical" : "warn",
      title: t("eventLog.sshTitle", { server: server.label }),
      detail: sshChangeSummary(change),
      serverId: server.id,
      detectedAt: now,
    });
  }
  return events;
}
