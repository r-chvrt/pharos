import { describe, expect, test } from "bun:test";
import {
  eligibleDockerServers,
  formatMultiLogsForCopy,
  mergeAndFilterMultiLogs,
  parseDockerLogLines,
} from "./docker-multi-logs";
import type { SshServerConfig } from "./types";

function makeServer(overrides: Partial<SshServerConfig> = {}): SshServerConfig {
  return {
    id: "srv-1",
    label: "web-01",
    host: "192.0.2.10",
    port: 22,
    username: "ops",
    authMethod: "key",
    keyPath: null,
    hasSecret: false,
    allowRoot: false,
    skipRootConfirm: false,
    hostKeyFingerprint: "SHA256:abc",
    keepaliveSec: 30,
    sftpRoots: [],
    allowWrites: false,
    prometheusLabel: null,
    ...overrides,
  };
}

describe("docker multi-container logs", () => {
  test("parses timestamps, merges across servers chronologically, and filters accents/case", () => {
    const a = parseDockerLogLines(
      { key: "s1:c1", serverId: "s1", serverLabel: "web-01", containerId: "c1", containerName: "nginx" },
      "2026-12-09T10:00:02Z Requête reçue\n2026-12-09T10:00:05Z timeout upstream\n",
    );
    const b = parseDockerLogLines(
      { key: "s2:c2", serverId: "s2", serverLabel: "db-01", containerId: "c2", containerName: "postgres" },
      "2026-12-09T10:00:01Z ready\n2026-12-09T10:00:03Z ERROR connexion refusée\n",
    );

    const merged = mergeAndFilterMultiLogs([...a, ...b], { query: "" });
    expect(merged.map((e) => `${e.serverLabel}/${e.containerName}:${e.message}`)).toEqual([
      "db-01/postgres:ready",
      "web-01/nginx:Requête reçue",
      "db-01/postgres:ERROR connexion refusée",
      "web-01/nginx:timeout upstream",
    ]);

    const accentFiltered = mergeAndFilterMultiLogs([...a, ...b], { query: "requete" });
    expect(accentFiltered).toHaveLength(1);
    expect(accentFiltered[0]!.containerName).toBe("nginx");

    const serverFiltered = mergeAndFilterMultiLogs([...a, ...b], { query: "", serverId: "s2" });
    expect(serverFiltered).toHaveLength(2);
    expect(serverFiltered.every((e) => e.serverId === "s2")).toBe(true);
  });

  test("formats copied output with timestamp, server and container labels", () => {
    const entries = parseDockerLogLines(
      { key: "s1:c1", serverId: "s1", serverLabel: "web-01", containerId: "c1", containerName: "api" },
      "2026-12-09T10:00:01Z started\nplain line without ts\n",
    );
    expect(formatMultiLogsForCopy(entries)).toBe(
      "2026-12-09T10:00:01Z [web-01 / api] started\n[web-01 / api] plain line without ts",
    );
  });

  test("eligibleDockerServers requires connected status and root confirmation", () => {
    const servers = [
      makeServer({ id: "s1", username: "ops" }),
      makeServer({ id: "s2", username: "ops" }),
      makeServer({ id: "s3", username: "root", allowRoot: true }),
    ];
    const status = { s1: "connected" as const, s2: "idle" as const, s3: "connected" as const };

    expect(eligibleDockerServers(servers, status, true, false).map((s) => s.id)).toEqual(["s1"]);
    expect(eligibleDockerServers(servers, status, true, true).map((s) => s.id)).toEqual(["s1", "s3"]);
    expect(eligibleDockerServers(servers, status, false, true).map((s) => s.id)).toEqual(["s1"]);
  });
});
