// Detects state and health transitions for Docker containers (stopped or
// unhealthy) without repeating alerts while a container stays in the same
// state, and dispatches local desktop notifications when supported.
import type { SshDockerContainer } from "./docker-ssh";
import { t } from "./locale";

export type ContainerAlertKind = "stopped" | "unhealthy";

export interface ContainerAlert {
  /** Stable key for deduplication in UI and OS notification tags. */
  key: string;
  serverId: string;
  serverLabel: string;
  containerId: string;
  containerName: string;
  kind: ContainerAlertKind;
  state: SshDockerContainer["state"];
  health: SshDockerContainer["health"];
  detectedAt: number;
}

interface ObservedContainer {
  state: SshDockerContainer["state"];
  health: SshDockerContainer["health"];
  /** True once a "stopped" alert was emitted for the current non-running episode. */
  stoppedAlerted: boolean;
  /** True once an "unhealthy" alert was emitted for the current unhealthy episode. */
  unhealthyAlerted: boolean;
}

const ALERTS_ENABLED_KEY = "pharos.docker.alertsEnabled";

/** Enabled by default so connected servers report container failures without extra setup. */
export function readDockerAlertsEnabled(storage: Pick<Storage, "getItem"> = localStorage): boolean {
  return storage.getItem(ALERTS_ENABLED_KEY) !== "0";
}

export function writeDockerAlertsEnabled(value: boolean, storage: Pick<Storage, "setItem"> = localStorage): void {
  storage.setItem(ALERTS_ENABLED_KEY, value ? "1" : "0");
}

/**
 * Tracks container state/health per server and emits alerts only on transitions
 * into a stopped or unhealthy state.
 */
export class DockerAlertTracker {
  private readonly servers = new Map<string, Map<string, ObservedContainer>>();

  /**
   * Records a fresh `docker ps -a` list for `serverId`.
   * The first snapshot for a server establishes the baseline without emitting alerts;
   * subsequent snapshots emit an alert only when a container transitions to stopped
   * or unhealthy, never repeating while the condition persists.
   */
  observe(
    serverId: string,
    serverLabel: string,
    containers: readonly SshDockerContainer[],
    now: number = Date.now(),
  ): ContainerAlert[] {
    const previous = this.servers.get(serverId);
    const next = new Map<string, ObservedContainer>();

    if (!previous) {
      for (const c of containers) {
        next.set(c.name, {
          state: c.state,
          health: c.health,
          stoppedAlerted: c.state !== "running",
          unhealthyAlerted: c.health === "unhealthy",
        });
      }
      this.servers.set(serverId, next);
      return [];
    }

    const alerts: ContainerAlert[] = [];

    for (const c of containers) {
      const prev = previous.get(c.name);
      const isStopped = c.state !== "running";
      const isUnhealthy = c.health === "unhealthy";

      let stoppedAlerted = prev?.stoppedAlerted ?? false;
      let unhealthyAlerted = prev?.unhealthyAlerted ?? false;

      if (!isStopped) {
        stoppedAlerted = false;
      } else if (prev && prev.state === "running" && !stoppedAlerted) {
        stoppedAlerted = true;
        alerts.push({
          key: `${serverId}:${c.name}:stopped`,
          serverId,
          serverLabel,
          containerId: c.id,
          containerName: c.name,
          kind: "stopped",
          state: c.state,
          health: c.health,
          detectedAt: now,
        });
      } else if (!prev) {
        // Newly discovered container already stopped: record without firing a false transition.
        stoppedAlerted = true;
      }

      if (!isUnhealthy) {
        unhealthyAlerted = false;
      } else if (!unhealthyAlerted && (!prev || prev.health !== "unhealthy")) {
        unhealthyAlerted = true;
        alerts.push({
          key: `${serverId}:${c.name}:unhealthy`,
          serverId,
          serverLabel,
          containerId: c.id,
          containerName: c.name,
          kind: "unhealthy",
          state: c.state,
          health: c.health,
          detectedAt: now,
        });
      }

      next.set(c.name, {
        state: c.state,
        health: c.health,
        stoppedAlerted,
        unhealthyAlerted,
      });
    }

    this.servers.set(serverId, next);
    return alerts;
  }

  /** Clears baseline state for a server (e.g. on disconnect or removal). */
  resetServer(serverId: string): void {
    this.servers.delete(serverId);
  }

  /** Clears every tracked server. */
  clear(): void {
    this.servers.clear();
  }
}

export function alertTitle(alert: ContainerAlert): string {
  return alert.kind === "unhealthy"
    ? t("docker.alertUnhealthyTitle", { container: alert.containerName })
    : t("docker.alertStoppedTitle", { container: alert.containerName });
}

export function alertBody(alert: ContainerAlert): string {
  return alert.kind === "unhealthy"
    ? t("docker.alertUnhealthyBody", { server: alert.serverLabel, container: alert.containerName })
    : t("docker.alertStoppedBody", {
        server: alert.serverLabel,
        container: alert.containerName,
        state: alert.state,
      });
}

export interface NotificationLike {
  permission: NotificationPermission;
  requestPermission?: () => Promise<NotificationPermission>;
  new (title: string, options?: NotificationOptions): unknown;
}

/** Asks for browser/WebView notification permission when still undecided. */
export async function ensureNotificationPermission(
  ctor: NotificationLike | undefined = typeof Notification !== "undefined" ? Notification : undefined,
): Promise<boolean> {
  if (!ctor) return false;
  if (ctor.permission === "granted") return true;
  if (ctor.permission === "denied" || !ctor.requestPermission) return false;
  try {
    return (await ctor.requestPermission()) === "granted";
  } catch {
    return false;
  }
}

/** Sends a local OS notification when the WebView supports it and permission is granted. */
export function sendLocalContainerNotification(
  alert: ContainerAlert,
  ctor: NotificationLike | undefined = typeof Notification !== "undefined" ? Notification : undefined,
): boolean {
  if (!ctor || ctor.permission !== "granted") return false;
  try {
    new ctor(alertTitle(alert), {
      body: alertBody(alert),
      tag: alert.key,
    });
    return true;
  } catch {
    return false;
  }
}
