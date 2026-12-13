import { describe, expect, test } from "bun:test";
import {
  collectSelectableWidgetNodes,
  filterWidgetNodes,
  lightStatusLabel,
  pickPrimaryDisk,
  widgetNodeKey,
  nodeAlertsOn,
  serverForNode,
  withNodeAlerts,
} from "./widget";
import type { AppConfig, FleetSnapshot, NodeMetrics, WidgetConfig } from "./types";

function makeNode(instance: string, displayName: string, status: NodeMetrics["status"]): NodeMetrics {
  return {
    instance,
    displayName,
    hostname: displayName,
    up: status !== "offline",
    status,
    cpuPercent: 18,
    memoryUsedBytes: 4e9,
    memoryTotalBytes: 16e9,
    memoryPercent: 25,
    load1: 0.2,
    load5: 0.2,
    load15: 0.2,
    uptimeSeconds: 1000,
    netRxBytesPerSec: 100,
    netTxBytesPerSec: 50,
    disks: [],
    cpuHistory: [],
    memoryHistory: [],
  };
}

const DEFAULT_WIDGET: WidgetConfig = {
  enabled: true,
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

describe("widget helpers", () => {
  test("lightStatusLabel maps statuses to OK / WARNING / KO", () => {
    expect(lightStatusLabel("ok")).toBe("OK");
    expect(lightStatusLabel("warning")).toBe("WARNING");
    expect(lightStatusLabel("critical")).toBe("KO");
    expect(lightStatusLabel("offline")).toBe("KO");
    expect(lightStatusLabel("unknown")).toBe("—");
  });

  test("pickPrimaryDisk chooses fullest mount and breaks ties deterministically", () => {
    expect(pickPrimaryDisk([])).toBeNull();
    expect(
      pickPrimaryDisk([
        { mount: "/", usedBytes: 10, totalBytes: 100, percent: 40 },
        { mount: "/data", usedBytes: 80, totalBytes: 100, percent: 80 },
      ])?.mount,
    ).toBe("/data");
    expect(
      pickPrimaryDisk([
        { mount: "/data", usedBytes: 50, totalBytes: 100, percent: 50 },
        { mount: "/", usedBytes: 50, totalBytes: 100, percent: 50 },
      ])?.mount,
    ).toBe("/");
  });

  test("filterWidgetNodes shows all when selectedNodes is null and filters when explicit", () => {
    const snap: FleetSnapshot = {
      status: "warning",
      summary: "1 alerte",
      timeRange: "1h",
      fetchedAtUnix: 1000,
      sources: [
        {
          sourceId: "lan",
          sourceName: "LAN",
          url: "http://192.168.50.20:9095",
          status: "warning",
          error: null,
          fetchedAtUnix: 1000,
          nodes: [makeNode("arcturus", "arcturus", "ok"), makeNode("srv-alpha", "srv-alpha", "warning")],
        },
      ],
    };

    expect(filterWidgetNodes(snap, DEFAULT_WIDGET).map((n) => n.key)).toEqual([
      "lan:arcturus",
      "lan:srv-alpha",
    ]);

    expect(
      filterWidgetNodes(snap, {
        ...DEFAULT_WIDGET,
        selectedNodes: [widgetNodeKey("lan", "srv-alpha")],
      }).map((n) => n.node.displayName),
    ).toEqual(["srv-alpha"]);

    expect(
      filterWidgetNodes(snap, {
        ...DEFAULT_WIDGET,
        selectedNodes: [],
      }),
    ).toEqual([]);
  });

  test("collectSelectableWidgetNodes merges live snapshot and configured non-hidden nodes", () => {
    const cfg: AppConfig = {
      sources: [
        {
          id: "lan",
          name: "LAN",
          url: "http://192.168.50.20:9095",
          enabled: true,
          authType: "basic",
          username: "pharos",
          hasSecret: true,
          nodes: [
            { instance: "arcturus", alias: "Arcturus", hidden: false },
            { instance: "hidden-node", alias: null, hidden: true },
            { instance: "offline-node:9100", alias: "Backup", hidden: false },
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
      widget: DEFAULT_WIDGET,
      sshServers: [],
      transferConcurrency: 1,
      dockerAllowRoot: false,
      multiExecAllowRoot: false,
      commandAliases: [],
      language: "system",
    };
    const snap: FleetSnapshot = {
      status: "ok",
      summary: "OK",
      timeRange: "1h",
      fetchedAtUnix: 1000,
      sources: [
        {
          sourceId: "lan",
          sourceName: "LAN",
          url: "http://192.168.50.20:9095",
          status: "ok",
          error: null,
          fetchedAtUnix: 1000,
          nodes: [makeNode("arcturus", "Arcturus", "ok")],
        },
      ],
    };

    const selectable = collectSelectableWidgetNodes(cfg, snap);
    expect(selectable.map((s) => [s.key, s.label])).toEqual([
      ["lan:arcturus", "Arcturus"],
      ["lan:offline-node:9100", "Backup"],
    ]);
  });
});

describe("servers and alerts in Monitoring", () => {
  const servers = [
    { id: "a", prometheusLabel: "srv-alpha:9100" },
    { id: "b", prometheusLabel: "beta" },
    { id: "c", prometheusLabel: null },
  ];

  test("links a node to the SSH server whose probe names it", () => {
    expect(serverForNode(servers, { instance: "srv-alpha:9100" })?.id).toBe("a");
    expect(serverForNode(servers, { instance: "beta:9100" })?.id).toBe("b");
    expect(serverForNode(servers, { instance: "10.0.0.5:9100", hostname: "beta" })?.id).toBe("b");
    expect(serverForNode(servers, { instance: "gamma:9100", hostname: "gamma" })).toBeNull();
  });

  test("alerts are on by default and set per node", () => {
    const nodes = [{ instance: "a:9100", alias: "A", hidden: false }];
    const config = { sources: [{ id: "lan", nodes }] } as unknown as Pick<AppConfig, "sources">;
    expect(nodeAlertsOn(config, "lan", "a:9100")).toBe(true);
    expect(nodeAlertsOn(config, "lan", "discovered:9100")).toBe(true);

    const muted = withNodeAlerts(nodes, "a:9100", false);
    expect(muted).toEqual([{ instance: "a:9100", alias: "A", hidden: false, alerts: false }]);
    expect(nodes[0]).not.toHaveProperty("alerts");
    expect(withNodeAlerts(nodes, "b:9100", false)).toEqual([
      { instance: "a:9100", alias: "A", hidden: false },
      { instance: "b:9100", alias: null, hidden: false, alerts: false },
    ]);
  });
});
