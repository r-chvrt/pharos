import { describe, expect, test } from "bun:test";
import { cycle, orderedSessions, shortcutFor, type ShortcutKey } from "./session-shortcuts";

const key = (patch: Partial<ShortcutKey>): ShortcutKey => ({
  key: "",
  code: "",
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  ...patch,
});

describe("shortcutFor", () => {
  test("Ctrl+Tab and Ctrl+PageDown go to the next session", () => {
    expect(shortcutFor(key({ key: "Tab", code: "Tab", ctrlKey: true }))).toEqual({ kind: "session", step: 1 });
    expect(shortcutFor(key({ key: "PageDown", code: "PageDown", ctrlKey: true }))).toEqual({ kind: "session", step: 1 });
  });

  test("Ctrl+Shift+Tab and Ctrl+PageUp go to the previous session", () => {
    expect(shortcutFor(key({ key: "Tab", code: "Tab", ctrlKey: true, shiftKey: true }))).toEqual({ kind: "session", step: -1 });
    expect(shortcutFor(key({ key: "PageUp", code: "PageUp", ctrlKey: true }))).toEqual({ kind: "session", step: -1 });
  });

  test("Ctrl+Shift+PageDown/PageUp switch tool tabs", () => {
    expect(shortcutFor(key({ key: "PageDown", ctrlKey: true, shiftKey: true }))).toEqual({ kind: "tool", step: 1 });
    expect(shortcutFor(key({ key: "PageUp", ctrlKey: true, shiftKey: true }))).toEqual({ kind: "tool", step: -1 });
  });

  test("Ctrl+Shift+digit uses the physical key, on QWERTY and AZERTY", () => {
    expect(shortcutFor(key({ key: "!", code: "Digit1", ctrlKey: true, shiftKey: true }))).toEqual({ kind: "sessionIndex", index: 0 });
    expect(shortcutFor(key({ key: "9", code: "Digit9", ctrlKey: true, shiftKey: true }))).toEqual({ kind: "sessionIndex", index: 8 });
    expect(shortcutFor(key({ key: "0", code: "Digit0", ctrlKey: true, shiftKey: true }))).toBeNull();
  });

  test("leaves shell keys alone", () => {
    expect(shortcutFor(key({ key: "Tab", code: "Tab" }))).toBeNull();
    expect(shortcutFor(key({ key: "c", code: "KeyC", ctrlKey: true }))).toBeNull();
    expect(shortcutFor(key({ key: "C", code: "KeyC", ctrlKey: true, shiftKey: true }))).toBeNull();
    expect(shortcutFor(key({ key: "1", code: "Digit1", ctrlKey: true }))).toBeNull();
    expect(shortcutFor(key({ key: "PageDown", code: "PageDown", shiftKey: true }))).toBeNull();
  });

  test("ignores AltGr (Ctrl+Alt) and Meta combinations", () => {
    expect(shortcutFor(key({ key: "#", code: "Digit3", ctrlKey: true, altKey: true }))).toBeNull();
    expect(shortcutFor(key({ key: "Tab", code: "Tab", ctrlKey: true, altKey: true }))).toBeNull();
    expect(shortcutFor(key({ key: "Tab", code: "Tab", ctrlKey: true, metaKey: true }))).toBeNull();
  });
});

describe("cycle", () => {
  test("wraps both ways", () => {
    expect(cycle(["a", "b", "c"], "c", 1)).toBe("a");
    expect(cycle(["a", "b", "c"], "a", -1)).toBe("c");
    expect(cycle(["a", "b", "c"], "b", 1)).toBe("c");
  });

  test("starts at an end when the current item is absent", () => {
    expect(cycle(["a", "b"], null, 1)).toBe("a");
    expect(cycle(["a", "b"], "z", -1)).toBe("b");
    expect(cycle([], "a", 1)).toBeNull();
  });
});

test("orderedSessions follows the sidebar order", () => {
  expect(orderedSessions(["s1", "s2", "s3", "s4"], ["s4", "s1", "s3"])).toEqual(["s1", "s3", "s4"]);
});
