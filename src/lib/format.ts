import { t } from "./locale";
import type { HealthStatus, SparkPoint } from "./types";

const SIZE_UNIT_KEYS = [
  "common.units.byte",
  "common.units.kib",
  "common.units.mib",
  "common.units.gib",
  "common.units.tib",
] as const;

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes < 0) {
    return "—";
  }
  if (bytes < 1024) {
    return `${Math.round(bytes)} ${t(SIZE_UNIT_KEYS[0])}`;
  }
  let val = bytes;
  let unitIdx = 0;
  while (val >= 1024 && unitIdx < SIZE_UNIT_KEYS.length - 1) {
    val /= 1024;
    unitIdx += 1;
  }
  const precision = val >= 100 ? 0 : 1;
  return `${val.toFixed(precision)} ${t(SIZE_UNIT_KEYS[unitIdx])}`;
}

export function formatRate(bytesPerSec: number | null | undefined): string {
  if (bytesPerSec === null || bytesPerSec === undefined || !Number.isFinite(bytesPerSec) || bytesPerSec < 0) {
    return "—";
  }
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatUptime(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
    return "—";
  }
  const total = Math.floor(seconds);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const mins = Math.floor((total % 3600) / 60);

  if (days > 0) return `${days}${t("common.units.dayShort")} ${hours}h`;
  if (hours > 0) return `${hours}h ${mins}m`;
  return `${mins}m`;
}

export function formatPercent(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return "—";
  }
  const clamped = Math.min(100, Math.max(0, value));
  return `${clamped.toFixed(1)} %`;
}

export function statusLabel(status: HealthStatus): string {
  switch (status) {
    case "ok":
      return t("common.status.ok");
    case "warning":
      return t("common.status.warning");
    case "critical":
      return t("common.status.critical");
    case "offline":
      return t("common.status.offline");
    default:
      return t("common.status.unknown");
  }
}

export interface SparklineGeometry {
  polyline: string;
  areaPath: string;
  latest: number | null;
}

export function buildSparklineGeometry(
  points: SparkPoint[],
  width: number,
  height: number,
  padding = 2,
): SparklineGeometry {
  const valid = points.filter((p) => Number.isFinite(p.value));
  if (valid.length === 0 || width <= padding * 2 || height <= padding * 2) {
    return { polyline: "", areaPath: "", latest: null };
  }

  const innerW = width - padding * 2;
  const innerH = height - padding * 2;
  const maxVal = 100;
  const minVal = 0;

  const coords =
    valid.length === 1
      ? [
          { x: padding, y: mapY(valid[0].value, minVal, maxVal, padding, innerH) },
          { x: padding + innerW, y: mapY(valid[0].value, minVal, maxVal, padding, innerH) },
        ]
      : valid.map((pt, idx) => {
          const x = padding + (idx / (valid.length - 1)) * innerW;
          const y = mapY(pt.value, minVal, maxVal, padding, innerH);
          return { x, y };
        });

  const polyline = coords.map((c) => `${c.x.toFixed(1)},${c.y.toFixed(1)}`).join(" ");
  const baseline = (padding + innerH).toFixed(1);
  const first = coords[0];
  const last = coords[coords.length - 1];
  const linePart = coords.map((c) => `L ${c.x.toFixed(1)} ${c.y.toFixed(1)}`).join(" ");
  const areaPath = `M ${first.x.toFixed(1)} ${baseline} ${linePart} L ${last.x.toFixed(1)} ${baseline} Z`;

  return {
    polyline,
    areaPath,
    latest: valid[valid.length - 1].value,
  };
}

function mapY(value: number, min: number, max: number, padding: number, innerH: number): number {
  const clamped = Math.min(max, Math.max(min, value));
  const ratio = (clamped - min) / (max - min);
  return padding + innerH - ratio * innerH;
}
