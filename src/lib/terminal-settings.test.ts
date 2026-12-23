import { describe, expect, test } from "bun:test";
import { DEFAULT_TERMINAL_SETTINGS, closesOnExit, enablesMouseReporting, parseTerminalSettings, terminalFontStack, terminalMouseAction, terminalTheme, type TerminalMouseMode, type TerminalSettings } from "./terminal-settings";

describe("terminal settings", () => {
  test("invalid stored values fall back without affecting the app theme", () => {
    expect(parseTerminalSettings({ scheme: "unknown", fontSize: 999, scrollback: -1, cursorBlink: "yes", mouseMode: "mac", copyOnSelect: 1, bell: "loud", closeOnExit: true, backspaceKey: 8, wordSeparators: 4 }))
      .toEqual(DEFAULT_TERMINAL_SETTINGS);
  });

  test("valid preferences survive parsing", () => {
    const stored = { scheme: "solarizedLight", fontFamily: "Consolas", fontSize: 18, cursorStyle: "bar", cursorBlink: false, scrollback: 10000, mouseMode: "windows", copyOnSelect: false, remoteMouse: false, wordSeparators: ":;", boldBright: false, backspaceKey: "ctrlH", scrollOnKey: false, scrollOnOutput: true, bell: "visual", closeOnExit: "clean", warnOnClose: true } satisfies TerminalSettings;
    expect(parseTerminalSettings(stored)).toEqual(stored);
  });

  test("defaults to Cascadia Mono NF and accepts Powerlevel10k fonts", () => {
    expect(DEFAULT_TERMINAL_SETTINGS.fontFamily).toBe("Cascadia Mono NF");
    expect(parseTerminalSettings({ fontFamily: "MesloLGS NF" }).fontFamily).toBe("MesloLGS NF");
    expect(parseTerminalSettings({ fontFamily: "Cascadia Mono NF" }).fontFamily).toBe("Cascadia Mono NF");
    expect(terminalFontStack("Cascadia Mono NF")).toBe('"Cascadia Mono NF", "MesloLGS NF", Consolas, monospace');
    expect(terminalFontStack("MesloLGS NF")).toBe('"MesloLGS NF", "Cascadia Mono NF", Consolas, monospace');
  });

  test("mouse buttons follow the PuTTY layouts", () => {
    const click = (button: number, keys = {}) => ({ button, shiftKey: false, ctrlKey: false, ...keys });
    const actions = (mode: TerminalMouseMode) => [0, 1, 2].map((button) => terminalMouseAction(mode, click(button), false));
    expect(actions("xterm")).toEqual([null, "paste", "extend"]);
    expect(actions("compromise")).toEqual([null, "extend", "paste"]);
    expect(actions("windows")).toEqual([null, "extend", null]);
    expect(terminalMouseAction("compromise", click(2, { ctrlKey: true }), false)).toBeNull();
    expect(terminalMouseAction("xterm", click(1), true)).toBeNull();
    expect(terminalMouseAction("xterm", click(1, { shiftKey: true }), true)).toBe("paste");
  });

  test("word separators keep no whitespace and may be empty", () => {
    expect(parseTerminalSettings({ wordSeparators: " : ;\t" }).wordSeparators).toBe(":;");
    expect(parseTerminalSettings({ wordSeparators: "" }).wordSeparators).toBe("");
  });

  test("only pure mouse reporting requests are recognised", () => {
    expect(enablesMouseReporting([1000])).toBe(true);
    expect(enablesMouseReporting([1006, 1000])).toBe(true);
    expect(enablesMouseReporting([1049])).toBe(false);
    expect(enablesMouseReporting([1000, 2004])).toBe(false);
    expect(enablesMouseReporting([])).toBe(false);
  });

  test("a session closes by itself only after the shell exits", () => {
    const ended = (exitStatus: number | null) => ({ status: "closed" as const, exitStatus });
    const modes = ["never", "clean", "always"] as const;
    expect(modes.map((mode) => closesOnExit(mode, ended(0)))).toEqual([false, true, true]);
    expect(modes.map((mode) => closesOnExit(mode, ended(130)))).toEqual([false, false, true]);
    expect(modes.map((mode) => closesOnExit(mode, ended(null)))).toEqual([false, false, false]);
    expect(closesOnExit("always", { status: "error", exitStatus: 0 })).toBe(false);
  });

  test("color schemes give xterm its own background and foreground", () => {
    expect(terminalTheme("oneHalfLight").background).toBe("#fafafa");
    expect(terminalTheme("oneHalfDark").background).toBe("#282c34");
  });
});
