import { beforeAll, describe, expect, test } from "bun:test";
import type { DockerContainer } from "./docker";
import {
  actionCommand,
  actionsFor,
  countContainers,
  dockerAllowRootPatch,
  dockerErrorMessage,
  filterLogLines,
  isDockerAllowedForServer,
  mergeMetrics,
  pollIntervalMs,
  type SshDockerContainer,
} from "./docker-ssh";
import { applyLanguage } from "./locale";

// These assertions check the French texts.
beforeAll(() => applyLanguage("fr"));

const row = (name: string, state: SshDockerContainer["state"], health: SshDockerContainer["health"]): SshDockerContainer => ({
  id: name.padEnd(12, "0").replace(/[^0-9a-f]/g, "a").slice(0, 12),
  name,
  image: `${name}:latest`,
  state,
  status: "Up 2 hours",
  health,
});

const metric = (name: string, cpu: number): DockerContainer => ({
  instance: "cadvisor:8080",
  server: null,
  job: "cadvisor",
  name,
  image: null,
  state: "running",
  cpuPercent: cpu,
  memoryUsedBytes: 1024,
  memoryLimitBytes: null,
  restarts: 0,
  uptimeSeconds: 60,
  lastSeenSeconds: 1,
});

describe("ssh docker view", () => {
  test("counts running, stopped and each health state", () => {
    const counts = countContainers([
      row("web", "running", "healthy"),
      row("db", "running", "unhealthy"),
      row("job", "exited", "none"),
      row("cache", "restarting", "starting"),
      row("api", "running", "none"),
    ]);
    expect(counts).toEqual({ total: 5, running: 3, stopped: 2, healthy: 1, unhealthy: 1, starting: 1, noHealthcheck: 2 });
  });

  test("metrics are joined by exact name only", () => {
    const merged = mergeMetrics([row("web", "running", "healthy"), row("Web2", "running", "none")], [metric("web", 12), metric("web2", 3)]);
    expect(merged[0].metrics?.cpuPercent).toBe(12);
    expect(merged[1].metrics).toBeNull();
  });

  test("without cAdvisor every container stays, without metrics", () => {
    const merged = mergeMetrics([row("web", "running", "healthy")], null);
    expect(merged).toHaveLength(1);
    expect(merged[0].metrics).toBeNull();
  });

  test("stable backend codes become readable messages", () => {
    expect(dockerErrorMessage("docker_unavailable")).toBe("Docker non accessible pour ce compte.");
    expect(dockerErrorMessage(new Error("root_refused"))).toContain("root");
    expect(dockerErrorMessage("timeout")).toContain("15 s");
    expect(dockerErrorMessage("boom")).toBe("boom");
  });

  test("log filter keeps matching lines, accent and case insensitive", () => {
    const text = "2026-11-29 Démarrage OK\n2026-11-29 erreur disque\n2026-11-29 ERREUR réseau";
    expect(filterLogLines(text, "erreur")).toEqual(["2026-11-29 erreur disque", "2026-11-29 ERREUR réseau"]);
    expect(filterLogLines(text, "demarrage")).toEqual(["2026-11-29 Démarrage OK"]);
    expect(filterLogLines(text, " ")).toHaveLength(3);
    expect(filterLogLines("", "")).toEqual([]);
  });

  test("polling never goes below 30 s", () => {
    expect(pollIntervalMs(15)).toBe(30_000);
    expect(pollIntervalMs(60)).toBe(60_000);
  });

  test("Docker tab visibility enforces the global opt-in and server allowRoot", () => {
    expect(isDockerAllowedForServer(undefined, true)).toBe(false);
    expect(isDockerAllowedForServer({ username: "deploy", allowRoot: false }, false)).toBe(true);
    expect(isDockerAllowedForServer({ username: "deploy", allowRoot: false }, undefined)).toBe(true);
    expect(isDockerAllowedForServer({ username: "root", allowRoot: true }, false)).toBe(false);
    expect(isDockerAllowedForServer({ username: "root", allowRoot: true }, undefined)).toBe(false);
    expect(isDockerAllowedForServer({ username: "root", allowRoot: false }, true)).toBe(false);
    expect(isDockerAllowedForServer({ username: "root", allowRoot: true }, true)).toBe(true);
  });

  test("FullApp delegates Docker tab visibility to isDockerAllowedForServer", async () => {
    const { readFileSync } = await import("node:fs");
    const { resolve } = await import("node:path");
    const source = readFileSync(resolve(import.meta.dir, "../components/FullApp.svelte"), "utf8");
    expect(source).toContain("isDockerAllowedForServer(server, config?.dockerAllowRoot)");
  });

  test("editing another general setting does not send or confirm inherited dockerAllowRoot", async () => {
    expect(dockerAllowRootPatch(true, false)).toBeUndefined();
    expect(dockerAllowRootPatch(false, false)).toBeUndefined();
    expect(dockerAllowRootPatch(true, true)).toBe(true);
    expect(dockerAllowRootPatch(false, true)).toBe(false);

    const { readFileSync } = await import("node:fs");
    const { resolve } = await import("node:path");
    const panel = readFileSync(resolve(import.meta.dir, "../components/SettingsPanel.svelte"), "utf8");
    expect(panel).toContain("dockerAllowRootPatch(dockerAllowRoot, dockerAllowRootTouched)");
    expect(panel).toContain("if (dockerRootPatch !== undefined)");
  });
});

describe("container actions", () => {
  test("offers stop/restart on a live container and start on a stopped one", () => {
    expect(actionsFor("running", "deploy")).toEqual(["restart", "stop"]);
    expect(actionsFor("paused", "deploy")).toEqual(["restart", "stop"]);
    expect(actionsFor("exited", "deploy")).toEqual(["start"]);
    expect(actionsFor("created", "deploy")).toEqual(["start"]);
    expect(actionsFor("dead", "deploy")).toEqual([]);
    expect(actionsFor("removing", "deploy")).toEqual([]);
  });

  test("offers nothing on root, whatever the state", () => {
    expect(actionsFor("running", "root")).toEqual([]);
    expect(actionsFor("exited", "root")).toEqual([]);
  });

  test("shows the exact command run by the Rust side", () => {
    expect(actionCommand("restart", "a1b2c3d4e5f6")).toBe("docker restart a1b2c3d4e5f6");
  });
});
