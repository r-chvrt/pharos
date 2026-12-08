import { beforeEach, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { applyLanguage } from "./locale";
import {
  containerMemoryPercent,
  dockerApi,
  dockerSourceFor,
  filterContainers,
  firstDirection,
  formatAge,
  formatCpu,
  hostDetail,
  hostLabel,
  memoryLimitLabel,
  plural,
  RENDER_LIMIT,
  sortContainers,
  sourceEmptyMessage,
  stateLabel,
  summarize,
  visibleRows,
  type DockerContainer,
  type DockerSourceSnapshot,
} from "./docker";

beforeEach(() => applyLanguage("fr"));

function row(name: string, extra: Partial<DockerContainer> = {}): DockerContainer {
  return {
    instance: "cadvisor:8080",
    server: "arcturus",
    job: "cadvisor",
    name,
    image: `img/${name}:1`,
    state: "running",
    cpuPercent: 1,
    memoryUsedBytes: 1024,
    memoryLimitBytes: 4096,
    restarts: null,
    uptimeSeconds: 100,
    lastSeenSeconds: 10,
    ...extra,
  };
}

describe("filtering", () => {
  const rows = [
    row("nextcloud", { image: "nextcloud:34-fpm" }),
    row("actual-budget", { image: "actual-server:26.11.0-alpine", server: "helios" }),
    row("Grafana", { image: "grafana/grafana:12.3.0" }),
  ];

  test("matches name, image, server or instance, ignoring case and accents", () => {
    expect(filterContainers(rows, "NEXT").map((r) => r.name)).toEqual(["nextcloud"]);
    expect(filterContainers(rows, "budget").map((r) => r.name)).toEqual(["actual-budget"]);
    expect(filterContainers(rows, "helios").map((r) => r.name)).toEqual(["actual-budget"]);
    expect(filterContainers(rows, "cadvisor:8080").length).toBe(3);
    expect(filterContainers(rows, "  ").length).toBe(3);
    expect(filterContainers(rows, "absent")).toEqual([]);
  });
});

describe("sorting", () => {
  const rows = [
    row("b", { cpuPercent: 5, memoryUsedBytes: 10 }),
    row("a", { cpuPercent: null, memoryUsedBytes: null }),
    row("c", { cpuPercent: 50, memoryUsedBytes: 5 }),
  ];

  test("by name, both directions", () => {
    expect(sortContainers(rows, "name", true).map((r) => r.name)).toEqual(["a", "b", "c"]);
    expect(sortContainers(rows, "name", false).map((r) => r.name)).toEqual(["c", "b", "a"]);
  });

  test("by cpu and memory, unavailable values always last", () => {
    expect(sortContainers(rows, "cpu", true).map((r) => r.name)).toEqual(["b", "c", "a"]);
    expect(sortContainers(rows, "cpu", false).map((r) => r.name)).toEqual(["c", "b", "a"]);
    expect(sortContainers(rows, "memory", true).map((r) => r.name)).toEqual(["c", "b", "a"]);
    expect(sortContainers(rows, "memory", false).map((r) => r.name)).toEqual(["b", "c", "a"]);
  });

  test("a new numeric column starts with the largest value", () => {
    expect(firstDirection("name")).toBe(true);
    expect(firstDirection("cpu")).toBe(false);
    expect(firstDirection("memory")).toBe(false);
    expect(firstDirection("restarts")).toBe(false);
    // What the header does on first click: descending.
    const sorted = sortContainers(rows, "cpu", firstDirection("cpu"));
    expect(sorted[0].name).toBe("c");
  });

  test("restarts sort is not faked when the metric is missing", () => {
    const withRestarts = [row("x", { restarts: null }), row("y", { restarts: 3 })];
    expect(sortContainers(withRestarts, "restarts", true).map((r) => r.name)).toEqual(["y", "x"]);
  });
});

describe("rendering limits", () => {
  test("a large host is capped explicitly", () => {
    const rows = Array.from({ length: RENDER_LIMIT + 40 }, (_, i) => row(`c${i}`));
    expect(visibleRows(rows).length).toBe(RENDER_LIMIT);
    expect(visibleRows(rows)[0].name).toBe("c0");
    expect(visibleRows(rows, 5).map((r) => r.name)).toEqual(["c0", "c1", "c2", "c3", "c4"]);
    expect(RENDER_LIMIT).toBeLessThanOrEqual(500);
  });
});

describe("values and labels", () => {
  test("memory percent needs a real limit", () => {
    expect(containerMemoryPercent(row("a", { memoryUsedBytes: 512, memoryLimitBytes: 1024 }))).toBe(50);
    expect(containerMemoryPercent(row("a", { memoryLimitBytes: null }))).toBeNull();
    expect(containerMemoryPercent(row("a", { memoryLimitBytes: 0 }))).toBeNull();
    expect(containerMemoryPercent(row("a", { memoryUsedBytes: null }))).toBeNull();
    expect(containerMemoryPercent(row("a", { memoryUsedBytes: 2048, memoryLimitBytes: 1024 }))).toBe(100);
  });

  test("summary counts running containers and known cpu only", () => {
    const summary = summarize([
      row("a", { cpuPercent: 12.34, state: "running" }),
      row("b", { cpuPercent: null, state: "stopped" }),
      row("c", { cpuPercent: 0.2, state: "running" }),
    ]);
    expect(summary).toEqual({ total: 3, running: 2, known: 3, cpuPercent: 12.5 });
    expect(summarize([row("a", { cpuPercent: null })])).toEqual({
      total: 1,
      running: 1,
      known: 1,
      cpuPercent: null,
    });
    expect(summarize([])).toEqual({ total: 0, running: 0, known: 0, cpuPercent: null });
  });

  test("all-unknown states are not counted as 0 active", () => {
    const summary = summarize([row("a", { state: "unknown" }), row("b", { state: "unknown" })]);
    expect(summary).toEqual({ total: 2, running: 0, known: 0, cpuPercent: 2 });
  });

  test("cpu above 100 % is shown as cores, not clamped", () => {
    expect(formatCpu(250)).toBe("250.0 %");
    expect(formatCpu(null)).toBe("—");
  });

  test("plural does not leave a stray space", () => {
    expect(plural(1, "conteneur", "conteneurs")).toBe("1 conteneur");
    expect(plural(3, "conteneur", "conteneurs")).toBe("3 conteneurs");
    expect(plural(0, "actif", "actifs")).toBe("0 actifs");
    expect(plural(1, "actif", "actifs")).toBe("1 actif");
  });

  test("age comes from Prometheus seconds, unknown stays unknown", () => {
    expect(formatAge(null)).toBe("—");
    expect(formatAge(2)).toBe("à l'instant");
    expect(formatAge(30)).toBe("il y a 30 s");
    expect(formatAge(120)).toBe("il y a 2 min");
    expect(formatAge(7200)).toBe("il y a 2 h");
    expect(formatAge(172800)).toBe("il y a 2 j");
    expect(stateLabel("running")).toBe("actif");
    expect(stateLabel("stopped")).toBe("arrêté");
    expect(stateLabel("unknown")).toBe("inconnu");
  });

  test("host column prefers the server label", () => {
    expect(hostLabel(row("a", { server: "zephyr", instance: "cadvisor:8080" }))).toBe("zephyr");
    expect(hostLabel(row("a", { server: null, instance: "cadvisor:8080" }))).toBe("cadvisor:8080");
    expect(hostLabel(row("a", { server: null, instance: null }))).toBe("—");
    expect(hostDetail(row("a"))).toBe("cadvisor · arcturus · cadvisor:8080");
  });
});

describe("partial source display", () => {
  const source = (overrides: Partial<DockerSourceSnapshot> = {}): DockerSourceSnapshot => ({
    sourceId: "src",
    sourceName: "Source",
    url: "http://localhost:9090",
    status: "partial",
    error: "Prometheus a répondu HTTP 500",
    missing: ["memory_limit"],
    containers: [row("a")],
    fetchedAtUnix: 1000,
    ...overrides,
  });

  test("a filter that hides everything is not 'no data'", () => {
    // Partial source, containers exist, filter matches none.
    expect(sourceEmptyMessage(source(), 0)).toBe("Aucun conteneur ne correspond au filtre.");
    expect(sourceEmptyMessage(source({ status: "ok", missing: [] }), 0)).toBe(
      "Aucun conteneur ne correspond au filtre.",
    );
    // Rows to show: no message.
    expect(sourceEmptyMessage(source(), 1)).toBeNull();
  });

  test("only a source with no row at all says no data could be read", () => {
    expect(sourceEmptyMessage(source({ containers: [] }), 0)).toBe(
      "Aucune donnée de conteneur n'a pu être lue sur cette source.",
    );
    expect(sourceEmptyMessage(source({ status: "ok", missing: [], containers: [] }), 0)).toBe(
      "cAdvisor répond mais ne voit aucun conteneur.",
    );
  });

  test("a failed limit query is unknown, not 'no limit'", () => {
    expect(memoryLimitLabel(row("a", { memoryLimitBytes: null }), true)).toBe("—");
    expect(memoryLimitLabel(row("a", { memoryLimitBytes: null }), false)).toBe("sans limite");
    expect(memoryLimitLabel(row("a", { memoryLimitBytes: 512 }), true)).toBe("512 o");
  });
});

describe("server-specific cAdvisor source", () => {
  const source = (containers = [row("container")], status: DockerSourceSnapshot["status"] = "ok"): DockerSourceSnapshot => ({
    sourceId: "prom",
    sourceName: "Prometheus",
    url: "http://prometheus",
    status,
    error: null,
    missing: [],
    containers,
    fetchedAtUnix: 1000,
  });

  test("matches only the configured Prometheus server or instance label exactly", () => {
    const snapshot = {
      fetchedAtUnix: 1000,
      sources: [
        source([row("a", { server: "arcturus", instance: "cadvisor:8080" })]),
      ],
    };
    expect(dockerSourceFor({ prometheusLabel: "cadvisor:8080" }, snapshot)?.containers.map((r) => r.name)).toEqual(["a"]);
    expect(dockerSourceFor({ prometheusLabel: "arcturus" }, snapshot)?.containers.map((r) => r.name)).toEqual(["a"]);
    expect(dockerSourceFor({ prometheusLabel: "cadvisor" }, snapshot)).toBeNull();
    expect(dockerSourceFor({ prometheusLabel: " Arcturus " }, snapshot)).toBeNull();
  });

  test("empty labels, absent cAdvisor data, and ambiguous sources stay hidden", () => {
    const snapshot = {
      fetchedAtUnix: 1000,
      sources: [
        source([row("a", { server: "arcturus" })]),
        source([row("b", { server: "arcturus" })]),
      ],
    };
    expect(dockerSourceFor({ prometheusLabel: null }, snapshot)).toBeNull();
    expect(dockerSourceFor({ prometheusLabel: "" }, snapshot)).toBeNull();
    expect(dockerSourceFor({ prometheusLabel: "missing" }, snapshot)).toBeNull();
    expect(dockerSourceFor({ prometheusLabel: "arcturus" }, snapshot)).toBeNull();
    expect(dockerSourceFor({ prometheusLabel: "arcturus" }, { ...snapshot, sources: [source([], "noCadvisor")] })).toBeNull();
  });
});

describe("read-only guarantees", () => {
  const FORBIDDEN = /start|stop|restart|logs|exec|kill|remove|pull|create/i;

  test("the docker API exposes one read call only", () => {
    expect(Object.keys(dockerApi).sort()).toEqual(["snapshot"]);
    expect(Object.keys(dockerApi).some((key) => FORBIDDEN.test(key))).toBe(false);
  });

  test("the Tauri backend registers the known docker commands and no destructive one", () => {
    const lib = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/lib.rs"), "utf8");
    const handler = lib.slice(lib.indexOf("generate_handler!["));
    const commands = handler.slice(0, handler.indexOf("]")).match(/[a-z_:]+/g) ?? [];
    const docker = commands.filter((command) => command.includes("docker"));
    expect(docker.sort()).toEqual([
      "docker::docker_snapshot",
      "ssh::ssh_docker_action",
      "ssh::ssh_docker_logs",
      "ssh::ssh_docker_ps",
    ]);
    // start/stop/restart go through ssh_docker_action only, with a fixed verb list in Rust.
    const ACTIONS = /exec|kill|remove|rm|pull|create/i;
    expect(docker.some((command) => ACTIONS.test(command))).toBe(false);
  });
});
