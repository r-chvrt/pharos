import { describe, expect, test } from "bun:test";
import { CHECK_INTERVAL_MS, aptCommand, checkNow, isCheckDue, pendingUpdate, readLastCheck, progressPercent, readUpdateCheckEnabled, shellQuote, type LastCheck } from "./update-check";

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

describe("checkNow", () => {
  const memory = (values: Record<string, string>) => ({
    getItem: (key: string) => values[key] ?? null,
    setItem: (key: string, value: string) => void (values[key] = value),
  });
  const status = { current: "0.5.0", latest: "0.6.0", updateAvailable: true };

  test("concurrent calls share one request", async () => {
    let calls = 0;
    let release!: () => void;
    const values: Record<string, string> = { "pharos.updateCheck.enabled": "1" };
    const deps = {
      check: () => {
        calls += 1;
        return new Promise<typeof status>((resolve) => (release = () => resolve(status)));
      },
      storage: memory(values),
      now: () => 42,
      notify: () => {},
    };
    const first = checkNow(deps);
    const second = checkNow(deps);
    release();
    expect(await first).toEqual(await second);
    expect(calls).toBe(1);
    expect(JSON.parse(values["pharos.updateCheck.last"])).toEqual({ checkedAt: 42, status });
  });

  test("does not store a result that arrives after the option was turned off", async () => {
    let release!: () => void;
    const values: Record<string, string> = { "pharos.updateCheck.enabled": "1" };
    let notified = false;
    const pending = checkNow({
      check: () => new Promise<typeof status>((resolve) => (release = () => resolve(status))),
      storage: memory(values),
      now: () => 42,
      notify: () => (notified = true),
    });
    delete values["pharos.updateCheck.enabled"];
    release();
    await pending;
    expect(values["pharos.updateCheck.last"]).toBeUndefined();
    expect(notified).toBe(false);
  });
});

describe("in-app update helpers", () => {
  test("apt command quotes the path for the shell", () => {
    expect(aptCommand("/home/ana/Downloads/Pharos_0.8.0_amd64.deb")).toBe(
      "sudo apt install '/home/ana/Downloads/Pharos_0.8.0_amd64.deb'",
    );
    expect(shellQuote("/tmp/it's here $(id).deb")).toBe("'/tmp/it'\\''s here $(id).deb'");
  });

  test("progress is a clamped whole percentage", () => {
    expect(progressPercent(null)).toBe(0);
    expect(progressPercent({ received: 5, total: 0 })).toBe(0);
    expect(progressPercent({ received: 512, total: 1024 })).toBe(50);
    expect(progressPercent({ received: 1023, total: 1024 })).toBe(99);
    expect(progressPercent({ received: 2048, total: 1024 })).toBe(100);
  });
});
