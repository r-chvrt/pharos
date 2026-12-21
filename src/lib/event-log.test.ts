import { describe, expect, test } from "bun:test";
import {
  appendEvent,
  clearEventLog,
  collectPrometheusThresholdEvents,
  collectSshChangeEvents,
  dockerAlertToEvent,
  markAllEventsRead,
  markEventRead,
  MAX_EVENT_LOG_ENTRIES,
  readEventLog,
  unreadCount,
  writeEventLog,
  type EventEntry,
} from "./event-log";
import { applyLanguage } from "./locale";
import type { FleetSnapshot, HealthStatus, NodeMetrics, SshServerConfig } from "./types";

function makeNode(overrides: Partial<NodeMetrics> = {}): NodeMetrics {
  return {
    instance: "node-1:9100",
    displayName: "web-01",
    hostname: "web-01",
    up: true,
    status: "ok",
    cpuPercent: 20,
    memoryUsedBytes: 1,
    memoryTotalBytes: 4,
    memoryPercent: 30,
    load1: 0.2,
    load5: 0.2,
    load15: 0.2,
    uptimeSeconds: 1000,
    netRxBytesPerSec: 0,
    netTxBytesPerSec: 0,
    disks: [],
    cpuHistory: [],
    memoryHistory: [],
    alertsMuted: false,
    ...overrides,
  };
}

function makeSnapshot(nodes: NodeMetrics[]): FleetSnapshot {
  return {
    status: "ok",
    summary: "OK",
    timeRange: "1h",
    fetchedAtUnix: 1000,
    sources: [
      {
        sourceId: "src-1",
        sourceName: "prom",
        url: "http://localhost:9090",
        status: "ok",
        error: null,
        fetchedAtUnix: 1000,
        nodes,
      },
    ],
  };
}

describe("event log storage and read state", () => {
  test("appends, caps to MAX_EVENT_LOG_ENTRIES, marks read, persists and clears", () => {
    const store = new Map<string, string>();
    const storage = {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => {
        store.set(k, v);
      },
      removeItem: (k: string) => {
        store.delete(k);
      },
    };

    let log: EventEntry[] = [];
    for (let i = 0; i < MAX_EVENT_LOG_ENTRIES + 10; i++) {
      log = appendEvent(log, {
        dedupeKey: `k-${i}`,
        source: "docker",
        severity: "warn",
        title: `Event ${i}`,
        detail: "detail",
        detectedAt: 1000 + i,
      });
    }
    expect(log).toHaveLength(MAX_EVENT_LOG_ENTRIES);
    expect(unreadCount(log)).toBe(MAX_EVENT_LOG_ENTRIES);

    const firstId = log[0]!.id;
    log = markEventRead(log, firstId);
    expect(unreadCount(log)).toBe(MAX_EVENT_LOG_ENTRIES - 1);

    writeEventLog(log, storage);
    const restored = readEventLog(storage);
    expect(restored).toHaveLength(MAX_EVENT_LOG_ENTRIES);
    expect(restored[0]!.read).toBe(true);

    log = markAllEventsRead(restored);
    expect(unreadCount(log)).toBe(0);

    const cleared = clearEventLog(storage);
    expect(cleared).toEqual([]);
    expect(readEventLog(storage)).toEqual([]);
  });

  test("converts docker container alerts into event entries", () => {
    applyLanguage("fr");
    const ev = dockerAlertToEvent({
      key: "srv-1:nginx:unhealthy",
      serverId: "srv-1",
      serverLabel: "web-01",
      containerId: "a1b2c3d4e5f6",
      containerName: "nginx",
      kind: "unhealthy",
      state: "running",
      health: "unhealthy",
      detectedAt: 4200,
    });
    expect(ev.source).toBe("docker");
    expect(ev.severity).toBe("critical");
    expect(ev.serverId).toBe("srv-1");
    expect(ev.title).toContain("nginx");
  });
});

describe("Prometheus and SSH event collectors", () => {
  const node = (status: NodeMetrics["status"], alertsMuted = false) =>
    makeNode({ instance: "n1", displayName: "web-01", status, alertsMuted });

  test("collects Prometheus transitions only after baseline and respects node.alerts=false", () => {
    applyLanguage("fr");
    const known = new Map<string, HealthStatus>();
    const muted = (status: NodeMetrics["status"]) =>
      makeNode({ instance: "n2", displayName: "lab-01", status, alertsMuted: true });
    expect(collectPrometheusThresholdEvents(known, makeSnapshot([node("ok"), muted("ok")]), 1000)).toEqual([]);

    const degraded = makeSnapshot([node("critical"), muted("critical")]);
    const events = collectPrometheusThresholdEvents(known, degraded, 2000);
    expect(events).toHaveLength(1);
    expect(events[0]!.source).toBe("prometheus");
    expect(events[0]!.severity).toBe("critical");
    expect(events[0]!.title).toContain("web-01");

    // Same status on next poll: no duplicate.
    expect(collectPrometheusThresholdEvents(known, degraded, 3000)).toEqual([]);
  });

  test("a Prometheus outage does not log ongoing incidents again", () => {
    const known = new Map<string, HealthStatus>();
    collectPrometheusThresholdEvents(known, makeSnapshot([node("ok")]));
    expect(collectPrometheusThresholdEvents(known, makeSnapshot([node("warning")]))).toHaveLength(1);
    // The source fails once: it reports no node at all.
    expect(collectPrometheusThresholdEvents(known, makeSnapshot([]))).toEqual([]);
    expect(collectPrometheusThresholdEvents(known, makeSnapshot([node("warning")]))).toEqual([]);
    // A change that happened during an outage is still reported.
    collectPrometheusThresholdEvents(known, makeSnapshot([]));
    expect(collectPrometheusThresholdEvents(known, makeSnapshot([node("critical")]))).toHaveLength(1);
  });

  test("collects SSH port/key change events once per signature without leaking fingerprints", () => {
    applyLanguage("fr");
    const server: SshServerConfig = {
      id: "srv-1",
      label: "web-01",
      host: "192.0.2.10",
      port: 2222,
      username: "ops",
      authMethod: "key",
      keyPath: null,
      hasSecret: false,
      allowRoot: false,
      skipRootConfirm: false,
      hostKeyFingerprint: "SHA256:newfp",
      lastKnownPort: 22,
      lastKnownFingerprint: "SHA256:oldfp",
      keepaliveSec: 30,
      sftpRoots: [],
      allowWrites: false,
      prometheusLabel: null,
    };
    const seen = new Set<string>();
    const first = collectSshChangeEvents([server], {}, seen, 1000);
    expect(first).toHaveLength(1);
    expect(first[0]!.source).toBe("ssh");
    expect(first[0]!.detail).toContain("22 → 2222");
    expect(first[0]!.detail).not.toContain("SHA256:");

    // Second pass with same state: deduplicated.
    expect(collectSshChangeEvents([server], {}, seen, 2000)).toEqual([]);
  });
});
