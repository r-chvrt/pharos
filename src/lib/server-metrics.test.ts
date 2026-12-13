import { describe, expect, test } from "bun:test";
import { metricsErrorKey, metricsPollMs, summarize } from "./server-metrics";

describe("server metrics", () => {
  test("summarizes last, average and max", () => {
    expect(summarize([])).toBeNull();
    expect(
      summarize([
        { ts: 1, value: 10 },
        { ts: 2, value: 30 },
        { ts: 3, value: 20 },
      ]),
    ).toEqual({ last: 20, avg: 20, max: 30 });
  });

  test("maps backend codes to messages", () => {
    expect(metricsErrorKey("not_linked")).toBe("serverMetrics.errorNotLinked");
    expect(metricsErrorKey(new Error("probe_ambiguous"))).toBe("serverMetrics.errorProbeAmbiguous");
    expect(metricsErrorKey("something else")).toBe("serverMetrics.errorPromUnavailable");
  });

  test("never polls faster than once a minute", () => {
    expect(metricsPollMs(15)).toBe(60_000);
    expect(metricsPollMs(120)).toBe(120_000);
  });

  test("the Tauri backend registers the metrics command", async () => {
    const { readFileSync } = await import("node:fs");
    const { resolve } = await import("node:path");
    const lib = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/lib.rs"), "utf8");
    expect(lib).toContain("server_metrics::server_metrics");
  });
});
