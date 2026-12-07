import type {
  AppConfig,
  DiskMetrics,
  FleetSnapshot,
  HealthStatus,
  NodeDisplayConfig,
  NodeMetrics,
  SshServerConfig,
  WidgetConfig,
} from "./types";

export interface WidgetNodeEntry {
  key: string;
  sourceId: string;
  sourceName: string;
  node: NodeMetrics;
}

export interface SelectableWidgetNode {
  key: string;
  sourceId: string;
  sourceName: string;
  instance: string;
  label: string;
  /** Host name reported by the exporter, when the snapshot has the node. */
  hostname?: string;
}

/**
 * The SSH server whose Prometheus probe points at this node: its instance
 * (`host:9100`), the instance's host part, or the exporter's host name.
 */
export function serverForNode<T extends Pick<SshServerConfig, "prometheusLabel">>(
  servers: readonly T[],
  node: Pick<SelectableWidgetNode, "instance" | "hostname">,
): T | null {
  const names = new Set([node.instance, node.instance.split(":")[0], node.hostname].filter(Boolean));
  return servers.find((s) => !!s.prometheusLabel && names.has(s.prometheusLabel.trim())) ?? null;
}

/** Alerts are on unless the source's node entry turns them off. */
export function nodeAlertsOn(config: Pick<AppConfig, "sources">, sourceId: string, instance: string): boolean {
  const source = config.sources.find((s) => s.id === sourceId);
  return source?.nodes.find((n) => n.instance === instance)?.alerts !== false;
}

/** The source's node entries with this node's alerts set; adds the entry when the node was only discovered. */
export function withNodeAlerts(nodes: readonly NodeDisplayConfig[], instance: string, alerts: boolean): NodeDisplayConfig[] {
  if (!nodes.some((n) => n.instance === instance)) return [...nodes, { instance, alias: null, hidden: false, alerts }];
  return nodes.map((n) => (n.instance === instance ? { ...n, alerts } : { ...n }));
}

export function widgetNodeKey(sourceId: string, instance: string): string {
  return `${sourceId}:${instance}`;
}

export function lightStatusLabel(status: HealthStatus): "OK" | "WARNING" | "KO" | "—" {
  switch (status) {
    case "ok":
      return "OK";
    case "warning":
      return "WARNING";
    case "critical":
    case "offline":
      return "KO";
    default:
      return "—";
  }
}

export function pickPrimaryDisk(disks: DiskMetrics[]): DiskMetrics | null {
  if (disks.length === 0) return null;
  let best = disks[0];
  for (let i = 1; i < disks.length; i += 1) {
    const candidate = disks[i];
    if (candidate.percent > best.percent) {
      best = candidate;
    } else if (candidate.percent === best.percent) {
      if (candidate.mount === "/" && best.mount !== "/") {
        best = candidate;
      } else if (best.mount !== "/" && candidate.mount.localeCompare(best.mount) < 0) {
        best = candidate;
      }
    }
  }
  return best;
}

export function filterWidgetNodes(
  snapshot: FleetSnapshot | null,
  widget: WidgetConfig,
): WidgetNodeEntry[] {
  if (!snapshot) return [];
  const selected = widget.selectedNodes !== null ? new Set(widget.selectedNodes) : null;
  const entries: WidgetNodeEntry[] = [];
  for (const source of snapshot.sources) {
    for (const node of source.nodes) {
      const key = widgetNodeKey(source.sourceId, node.instance);
      if (selected !== null && !selected.has(key)) {
        continue;
      }
      entries.push({
        key,
        sourceId: source.sourceId,
        sourceName: source.sourceName,
        node,
      });
    }
  }
  return entries;
}

export function collectSelectableWidgetNodes(
  config: AppConfig,
  snapshot: FleetSnapshot | null,
): SelectableWidgetNode[] {
  const byKey = new Map<string, SelectableWidgetNode>();
  const enabledSourceIds = new Set(config.sources.filter((s) => s.enabled).map((s) => s.id));

  if (snapshot) {
    for (const source of snapshot.sources) {
      if (!enabledSourceIds.has(source.sourceId)) continue;
      for (const node of source.nodes) {
        const key = widgetNodeKey(source.sourceId, node.instance);
        byKey.set(key, {
          key,
          sourceId: source.sourceId,
          sourceName: source.sourceName,
          instance: node.instance,
          label: node.displayName,
          hostname: node.hostname,
        });
      }
    }
  }

  for (const source of config.sources) {
    if (!source.enabled) continue;
    for (const node of source.nodes) {
      if (node.hidden) continue;
      const key = widgetNodeKey(source.id, node.instance);
      if (!byKey.has(key)) {
        byKey.set(key, {
          key,
          sourceId: source.id,
          sourceName: source.name,
          instance: node.instance,
          label: node.alias?.trim() || node.instance.split(":")[0] || node.instance,
        });
      }
    }
  }

  return Array.from(byKey.values());
}
