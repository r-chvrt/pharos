import { beforeAll, describe, expect, test } from "bun:test";
import { errorText, toCodedError } from "./errors";
import { MAX_RECENT_ERRORS, installGlobalErrorNet, recentErrors } from "./global-errors";
import { applyLanguage } from "./locale";

beforeAll(() => applyLanguage("en"));

function rejection(reason: unknown): Event {
  const event = new Event("unhandledrejection", { cancelable: true });
  Object.assign(event, { reason });
  return event;
}

function exception(message: string, error?: unknown): Event {
  const event = new Event("error");
  Object.assign(event, { message, error });
  return event;
}

describe("global error net", () => {
  test("logs an unhandled rejection once, with a readable message, and suppresses the default report", () => {
    const target = new EventTarget();
    const logged: unknown[][] = [];
    const remove = installGlobalErrorNet(target, { error: (...data) => logged.push(data) }, () => 42);
    const event = rejection(new Error("config_lock"));
    target.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    expect(logged).toHaveLength(1);
    expect(logged[0][1]).toBe(errorText("config_lock"));
    expect(recentErrors().at(-1)).toEqual({ kind: "rejection", message: errorText("config_lock"), at: 42 });
    remove();
  });

  test("logs uncaught exceptions but ignores resource load errors without a message", () => {
    const target = new EventTarget();
    const logged: unknown[][] = [];
    const remove = installGlobalErrorNet(target, { error: (...data) => logged.push(data) });
    target.dispatchEvent(new Event("error"));
    target.dispatchEvent(exception("boom", new Error("boom")));
    expect(logged).toHaveLength(1);
    expect(recentErrors().at(-1)?.kind).toBe("exception");
    remove();
  });

  test("installing twice keeps a single listener; remove detaches it", () => {
    const target = new EventTarget();
    const logged: unknown[][] = [];
    const log = { error: (...data: unknown[]) => logged.push(data) };
    const remove = installGlobalErrorNet(target, log);
    expect(installGlobalErrorNet(target, log)).toBe(remove);
    target.dispatchEvent(rejection("x"));
    expect(logged).toHaveLength(1);
    remove();
    target.dispatchEvent(rejection("y"));
    expect(logged).toHaveLength(1);
  });

  test("keeps only the most recent errors", () => {
    const target = new EventTarget();
    const remove = installGlobalErrorNet(target, { error: () => {} });
    for (let i = 0; i < MAX_RECENT_ERRORS + 5; i++) target.dispatchEvent(rejection(`raw ${i}`));
    expect(recentErrors()).toHaveLength(MAX_RECENT_ERRORS);
    expect(recentErrors().at(-1)?.message).toBe(`raw ${MAX_RECENT_ERRORS + 4}`);
    remove();
  });
});

describe("unknown errors", () => {
  test("a raw message passed through toCodedError is shown as is, without a {code} placeholder", () => {
    const raw = "Cannot read properties of undefined (reading 'invoke')";
    const text = errorText(toCodedError(new Error(raw)));
    expect(text).toBe(raw);
    expect(text).not.toContain("{code}");
  });
});
