import { describe, expect, test } from "bun:test";
import { CHECK_INTERVAL_MS, isCheckDue, pendingUpdate, readLastCheck, readUpdateCheckEnabled, type LastCheck } from "./update-check";

const store = (values: Record<string, string>) => ({ getItem: (key: string) => values[key] ?? null });
const check = (patch: Partial<LastCheck["status"]> = {}, checkedAt = 1_000): LastCheck => ({
  checkedAt,
  status: { current: "0.5.0", latest: "0.6.0", updateAvailable: true, ...patch },
});

describe("update check settings", () => {
  test("off unless explicitly enabled", () => {
    expect(readUpdateCheckEnabled(store({}))).toBe(false);
    expect(readUpdateCheckEnabled(store({ "pharos.updateCheck.enabled": "1" }))).toBe(true);
    expect(readUpdateCheckEnabled(store({ "pharos.updateCheck.enabled": "true" }))).toBe(false);
  });

  test("ignores a missing or malformed stored result", () => {
    expect(readLastCheck(store({}))).toBeNull();
    expect(readLastCheck(store({ "pharos.updateCheck.last": "{not json" }))).toBeNull();
    expect(readLastCheck(store({ "pharos.updateCheck.last": JSON.stringify({ checkedAt: "x", status: {} }) }))).toBeNull();
    const valid = check();
    expect(readLastCheck(store({ "pharos.updateCheck.last": JSON.stringify(valid) }))).toEqual(valid);
  });
});

describe("isCheckDue", () => {
  test("checks at most once a day", () => {
    expect(isCheckDue(null, 5)).toBe(true);
    expect(isCheckDue(check({}, 1_000), 1_000 + CHECK_INTERVAL_MS - 1)).toBe(false);
    expect(isCheckDue(check({}, 1_000), 1_000 + CHECK_INTERVAL_MS)).toBe(true);
  });

  test("checks again when the clock went backwards", () => {
    expect(isCheckDue(check({}, 10_000), 9_000)).toBe(true);
  });
});

describe("pendingUpdate", () => {
  test("shows the badge only for a newer release", () => {
    expect(pendingUpdate(check(), "0.5.0")?.latest).toBe("0.6.0");
    expect(pendingUpdate(check({ updateAvailable: false, latest: "0.5.0" }), "0.5.0")).toBeNull();
    expect(pendingUpdate(null, "0.5.0")).toBeNull();
  });

  test("drops a result stored by an older Pharos", () => {
    expect(pendingUpdate(check({ current: "0.4.0" }), "0.6.0")).toBeNull();
  });
});
