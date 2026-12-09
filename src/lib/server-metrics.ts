// Per-server metrics panel: CPU, memory and network over 1 h / 6 h / 24 h for the
// node an SSH sheet is linked to (its Prometheus label). The Rust side picks the
// source and the instance; nothing is requested for an unlinked sheet.
import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./backend";
import type { MessageKey } from "./i18n";
import type { SparkPoint } from "./types";

export type MetricsWindow = "1h" | "6h" | "24h";
export const METRICS_WINDOWS: readonly MetricsWindow[] = ["1h", "6h", "24h"];

export interface ServerMetrics {
  sourceName: string;
  instance: string;
  window: MetricsWindow;
  fetchedAtUnix: number;
  cpu: SparkPoint[];
  memory: SparkPoint[];
  netRx: SparkPoint[];
  netTx: SparkPoint[];
}

export interface SeriesSummary {
  last: number;
  avg: number;
  max: number;
}

export function summarize(points: readonly SparkPoint[]): SeriesSummary | null {
  if (points.length === 0) return null;
  let sum = 0;
  let max = -Infinity;
  for (const p of points) {
    sum += p.value;
    if (p.value > max) max = p.value;
  }
  return { last: points[points.length - 1].value, avg: sum / points.length, max };
}

const ERROR_KEYS: Record<string, MessageKey> = {
  not_linked: "serverMetrics.errorNotLinked",
  probe_not_found: "serverMetrics.errorProbeNotFound",
  probe_ambiguous: "serverMetrics.errorProbeAmbiguous",
  source_disabled: "serverMetrics.errorSourceDisabled",
  secret_unavailable: "serverMetrics.errorSecretUnavailable",
  prom_unavailable: "serverMetrics.errorPromUnavailable",
};

/** Translation key for a backend error code; unknown codes read as Prometheus unavailable. */
export function metricsErrorKey(err: unknown): MessageKey {
  const text = err instanceof Error ? err.message : String(err);
  return ERROR_KEYS[text.trim()] ?? "serverMetrics.errorPromUnavailable";
}

/** At least a minute between two reads, never faster than the app refresh. */
export function metricsPollMs(refreshIntervalSec: number): number {
  return Math.max(60_000, refreshIntervalSec * 1000);
}

// Labeled example for the browser preview only; never returned inside the app.
function previewSeries(base: number, swing: number, now: number, step: number): SparkPoint[] {
  return Array.from({ length: 60 }, (_, i) => ({
    ts: now - (59 - i) * step,
    value: Math.max(0, base + swing * Math.sin(i / 6)),
  }));
}

export const serverMetricsApi = {
  fetch(serverId: string, range: MetricsWindow): Promise<ServerMetrics> {
    if (!isTauriRuntime()) {
      const now = Math.floor(Date.now() / 1000);
      const step = range === "1h" ? 60 : range === "6h" ? 360 : 1440;
      return Promise.resolve({
        sourceName: "demo",
        instance: "192.0.2.10:9100",
        window: range,
        fetchedAtUnix: now,
        cpu: previewSeries(22, 12, now, step),
        memory: previewSeries(58, 4, now, step),
        netRx: previewSeries(180_000, 90_000, now, step),
        netTx: previewSeries(60_000, 30_000, now, step),
      });
    }
    return invoke<ServerMetrics>("server_metrics", { serverId, range });
  },
};
