// Per-server Docker view over SSH: container list with health, logs on demand, and
// start/stop/restart after confirmation. The Rust side runs fixed `docker` commands
// (no sudo, no shell, actions never as root); this module displays what it returns
// and joins cAdvisor metrics by exact container name.
import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./backend";
import type { DockerContainer } from "./docker";
import type { SshServerConfig } from "./types";
import { areaErrorText, errorText } from "./errors";

export interface SshDockerContainer {
  /** 12 hex characters. */
  id: string;
  /** Without the leading "/". */
  name: string;
  image: string;
  state: "running" | "exited" | "paused" | "restarting" | "created" | "dead" | "removing";
  /** Raw docker status text, display only (never parsed here). */
  status: string;
  health: "healthy" | "unhealthy" | "starting" | "none";
}

export interface DockerLogs {
  /** stdout + stderr, timestamped, at most 1 MiB. */
  text: string;
  truncated: boolean;
}

export interface ContainerRow extends SshDockerContainer {
  /** cAdvisor row with the same name, or null when none matches. */
  metrics: DockerContainer | null;
}

export interface ContainerCounts {
  total: number;
  running: number;
  stopped: number;
  healthy: number;
  unhealthy: number;
  starting: number;
  noHealthcheck: number;
}

export type ContainerAction = "start" | "stop" | "restart";

/** Actions offered for a container in this state; none on root accounts. */
export function actionsFor(state: SshDockerContainer["state"], username: string): ContainerAction[] {
  if (username === "root") return [];
  if (state === "running" || state === "restarting" || state === "paused") return ["restart", "stop"];
  if (state === "exited" || state === "created") return ["start"];
  return [];
}

/** The exact command the Rust side runs, shown in the confirmation. */
export function actionCommand(action: ContainerAction, containerId: string): string {
  return `docker ${action} ${containerId}`;
}

export const LOG_TAIL_OPTIONS = [100, 500, 1000] as const;
const MIN_POLL_MS = 30_000;

export function countContainers(rows: SshDockerContainer[]): ContainerCounts {
  const counts: ContainerCounts = { total: rows.length, running: 0, stopped: 0, healthy: 0, unhealthy: 0, starting: 0, noHealthcheck: 0 };
  for (const row of rows) {
    if (row.state === "running") counts.running++;
    else counts.stopped++;
    if (row.health === "none") counts.noHealthcheck++;
    else counts[row.health]++;
  }
  return counts;
}

export function mergeMetrics(rows: SshDockerContainer[], metrics: DockerContainer[] | null): ContainerRow[] {
  const byName = new Map((metrics ?? []).map((metric) => [metric.name, metric]));
  return rows.map((row) => ({ ...row, metrics: byName.get(row.name) ?? null }));
}

export function isDockerAllowedForServer(
  server: Pick<SshServerConfig, "username" | "allowRoot"> | undefined,
  dockerAllowRoot: boolean | undefined,
): boolean {
  if (!server) return false;
  if (server.username !== "root") return true;
  return Boolean(dockerAllowRoot) && server.allowRoot;
}

/**
 * Returns the explicit `dockerAllowRoot` value to send on save, or `undefined`
 * when the user did not change the checkbox so an inherited value from disk is
 * never confirmed by saving another setting.
 */
export function dockerAllowRootPatch(value: boolean, touched: boolean): boolean | undefined {
  return touched ? value : undefined;
}

const ERROR_CODES = ["docker_unavailable", "root_refused", "ssh_unavailable", "invalid_argument", "timeout"];

export function dockerErrorMessage(err: unknown): string {
  const text = err instanceof Error ? err.message : String(err);
  const code = ERROR_CODES.find((key) => text.includes(key));
  return code ? areaErrorText("docker", code) : errorText(err);
}

function fold(value: string): string {
  return value.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

export function filterLogLines(text: string, query: string): string[] {
  if (!text) return [];
  const lines = text.replace(/\n$/, "").split("\n");
  const needle = fold(query.trim());
  return needle ? lines.filter((line) => fold(line).includes(needle)) : lines;
}

export function pollIntervalMs(refreshIntervalSec: number): number {
  return Math.max(MIN_POLL_MS, refreshIntervalSec * 1000);
}

// Labeled example for the browser preview only; never returned inside the app.
const PREVIEW_CONTAINERS: SshDockerContainer[] = [
  { id: "a1b2c3d4e5f6", name: "traefik", image: "traefik:v3.2", state: "running", status: "Up 3 days (healthy)", health: "healthy" },
  { id: "b2c3d4e5f6a1", name: "nextcloud", image: "nextcloud:34-fpm", state: "running", status: "Up 5 hours (unhealthy)", health: "unhealthy" },
  { id: "c3d4e5f6a1b2", name: "actual-budget", image: "actual-server:26.11.0-alpine", state: "running", status: "Up 2 days", health: "none" },
  { id: "d4e5f6a1b2c3", name: "backup-job", image: "alpine:3.20", state: "exited", status: "Exited (0) 6 hours ago", health: "none" },
];

export const sshDockerApi = {
  ps(serverId: string): Promise<SshDockerContainer[]> {
    if (!isTauriRuntime()) return Promise.resolve(structuredClone(PREVIEW_CONTAINERS));
    return invoke<SshDockerContainer[]>("ssh_docker_ps", { serverId });
  },
  logs(serverId: string, containerId: string, tail: number): Promise<DockerLogs> {
    if (!isTauriRuntime()) {
      const name = PREVIEW_CONTAINERS.find((c) => c.id === containerId)?.name ?? containerId;
      return Promise.resolve({
        text: `2026-11-29T20:00:00Z [démo] ${name} démarré\n2026-11-29T20:00:01Z [démo] erreur simulée\n`,
        truncated: false,
      });
    }
    return invoke<DockerLogs>("ssh_docker_logs", { serverId, containerId, tail });
  },
  action(serverId: string, containerId: string, action: ContainerAction): Promise<void> {
    if (!isTauriRuntime()) {
      const row = PREVIEW_CONTAINERS.find((c) => c.id === containerId);
      if (row) {
        const running = action !== "stop";
        row.state = running ? "running" : "exited";
        row.status = running ? "Up 1 second" : "Exited (0) 1 second ago";
      }
      return Promise.resolve();
    }
    return invoke<void>("ssh_docker_action", { serverId, containerId, action });
  },
};
