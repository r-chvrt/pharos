import { describe, expect, test } from "bun:test";
import { DEFAULT_TERMINAL_SETTINGS, parseTerminalSettings, terminalFontStack, terminalTheme } from "./terminal-settings";

describe("terminal settings", () => {
  test("invalid stored values fall back without affecting the app theme", () => {
    expect(parseTerminalSettings({ scheme: "unknown", fontSize: 999, scrollback: -1, cursorBlink: "yes" }))
      .toEqual(DEFAULT_TERMINAL_SETTINGS);
  });

  test("valid preferences survive parsing", () => {
    expect(parseTerminalSettings({ scheme: "solarizedLight", fontFamily: "Consolas", fontSize: 18, cursorStyle: "bar", cursorBlink: false, scrollback: 10000 }))
      .toEqual({ scheme: "solarizedLight", fontFamily: "Consolas", fontSize: 18, cursorStyle: "bar", cursorBlink: false, scrollback: 10000 });
  });

  test("defaults to Cascadia Mono NF and accepts Powerlevel10k fonts", () => {
    expect(DEFAULT_TERMINAL_SETTINGS.fontFamily).toBe("Cascadia Mono NF");
    expect(parseTerminalSettings({ fontFamily: "MesloLGS NF" }).fontFamily).toBe("MesloLGS NF");
    expect(parseTerminalSettings({ fontFamily: "Cascadia Mono NF" }).fontFamily).toBe("Cascadia Mono NF");
    expect(terminalFontStack("Cascadia Mono NF")).toBe('"Cascadia Mono NF", "MesloLGS NF", Consolas, monospace');
    expect(terminalFontStack("MesloLGS NF")).toBe('"MesloLGS NF", "Cascadia Mono NF", Consolas, monospace');
  });

  test("color schemes give xterm its own background and foreground", () => {
    expect(terminalTheme("oneHalfLight").background).toBe("#fafafa");
    expect(terminalTheme("oneHalfDark").background).toBe("#282c34");
  });
});
