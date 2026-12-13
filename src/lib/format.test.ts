import { beforeEach, describe, expect, test } from "bun:test";
import { applyLanguage } from "./locale";
import {
  buildSparklineGeometry,
  formatBytes,
  formatPercent,
  formatRate,
  formatUptime,
  statusLabel,
} from "./format";

beforeEach(() => applyLanguage("fr"));

describe("formatters", () => {
  test("formatBytes handles edge cases and binary prefixes", () => {
    expect(formatBytes(null)).toBe("—");
    expect(formatBytes(-5)).toBe("—");
    expect(formatBytes(512)).toBe("512 o");
    expect(formatBytes(2048)).toBe("2.0 Kio");
    expect(formatBytes(16 * 1024 ** 3)).toBe("16.0 Gio");
    expect(formatBytes(1.5 * 1024 ** 4)).toBe("1.5 Tio");
  });

  test("formatRate appends /s", () => {
    expect(formatRate(undefined)).toBe("—");
    expect(formatRate(1536)).toBe("1.5 Kio/s");
  });

  test("formatUptime formats days, hours, minutes", () => {
    expect(formatUptime(null)).toBe("—");
    expect(formatUptime(450)).toBe("7m");
    expect(formatUptime(3 * 3600 + 12 * 60)).toBe("3h 12m");
    expect(formatUptime(42 * 86400 + 5 * 3600)).toBe("42j 5h");
  });

  test("formatPercent clamps to [0, 100]", () => {
    expect(formatPercent(null)).toBe("—");
    expect(formatPercent(-3)).toBe("0.0 %");
    expect(formatPercent(38.44)).toBe("38.4 %");
    expect(formatPercent(112)).toBe("100.0 %");
  });

  test("statusLabel returns French labels", () => {
    expect(statusLabel("ok")).toBe("OK");
    expect(statusLabel("warning")).toBe("Attention");
    expect(statusLabel("critical")).toBe("Critique");
    expect(statusLabel("offline")).toBe("Hors ligne");
    expect(statusLabel("unknown")).toBe("Inconnu");
  });
});

describe("buildSparklineGeometry", () => {
  test("handles empty and single-point series", () => {
    expect(buildSparklineGeometry([], 120, 28)).toEqual({
      polyline: "",
      areaPath: "",
      latest: null,
    });

    const single = buildSparklineGeometry([{ ts: 1, value: 50 }], 120, 28, 2);
    expect(single.latest).toBe(50);
    expect(single.polyline).toBe("2.0,14.0 118.0,14.0");
    expect(single.areaPath.startsWith("M 2.0 26.0")).toBe(true);
  });

  test("scales multiple points within bounds", () => {
    const geom = buildSparklineGeometry(
      [
        { ts: 1, value: 0 },
        { ts: 2, value: 50 },
        { ts: 3, value: 100 },
      ],
      104,
      24,
      2,
    );
    expect(geom.polyline).toBe("2.0,22.0 52.0,12.0 102.0,2.0");
    expect(geom.latest).toBe(100);
  });
});
