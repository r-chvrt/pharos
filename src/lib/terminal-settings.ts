import type { ITheme } from "@xterm/xterm";

export const TERMINAL_SCHEMES = {
  campbell: { label: "Campbell", background: "#0c0c0c", foreground: "#cccccc", cursor: "#ffffff", selectionBackground: "#ffffff40", black: "#0c0c0c", red: "#c50f1f", green: "#13a10e", yellow: "#c19c00", blue: "#0037da", magenta: "#881798", cyan: "#3a96dd", white: "#cccccc", brightBlack: "#767676", brightRed: "#e74856", brightGreen: "#16c60c", brightYellow: "#f9f1a5", brightBlue: "#3b78ff", brightMagenta: "#b4009e", brightCyan: "#61d6d6", brightWhite: "#f2f2f2" },
  oneHalfDark: { label: "One Half Dark", background: "#282c34", foreground: "#dcdfe4", cursor: "#a3b3cc", selectionBackground: "#ffffff40", black: "#282c34", red: "#e06c75", green: "#98c379", yellow: "#e5c07b", blue: "#61afef", magenta: "#c678dd", cyan: "#56b6c2", white: "#dcdfe4", brightBlack: "#5a6374", brightRed: "#e06c75", brightGreen: "#98c379", brightYellow: "#e5c07b", brightBlue: "#61afef", brightMagenta: "#c678dd", brightCyan: "#56b6c2", brightWhite: "#ffffff" },
  oneHalfLight: { label: "One Half Light", background: "#fafafa", foreground: "#383a42", cursor: "#526eff", selectionBackground: "#526eff40", black: "#383a42", red: "#e45649", green: "#50a14f", yellow: "#c18401", blue: "#0184bc", magenta: "#a626a4", cyan: "#0997b3", white: "#fafafa", brightBlack: "#696c77", brightRed: "#e45649", brightGreen: "#50a14f", brightYellow: "#c18401", brightBlue: "#0184bc", brightMagenta: "#a626a4", brightCyan: "#0997b3", brightWhite: "#ffffff" },
  solarizedDark: { label: "Solarized Dark", background: "#002b36", foreground: "#839496", cursor: "#93a1a1", selectionBackground: "#93a1a140", black: "#073642", red: "#dc322f", green: "#859900", yellow: "#b58900", blue: "#268bd2", magenta: "#d33682", cyan: "#2aa198", white: "#eee8d5", brightBlack: "#002b36", brightRed: "#cb4b16", brightGreen: "#586e75", brightYellow: "#657b83", brightBlue: "#839496", brightMagenta: "#6c71c4", brightCyan: "#93a1a1", brightWhite: "#fdf6e3" },
  solarizedLight: { label: "Solarized Light", background: "#fdf6e3", foreground: "#657b83", cursor: "#586e75", selectionBackground: "#586e7540", black: "#073642", red: "#dc322f", green: "#859900", yellow: "#b58900", blue: "#268bd2", magenta: "#d33682", cyan: "#2aa198", white: "#eee8d5", brightBlack: "#002b36", brightRed: "#cb4b16", brightGreen: "#586e75", brightYellow: "#657b83", brightBlue: "#839496", brightMagenta: "#6c71c4", brightCyan: "#93a1a1", brightWhite: "#fdf6e3" },
} as const;

export const TERMINAL_FONTS = [
  "Cascadia Mono NF",
  "MesloLGS NF",
  "JetBrains Mono",
  "Consolas",
  "Courier New",
] as const;

export type TerminalScheme = keyof typeof TERMINAL_SCHEMES;
export type TerminalFont = (typeof TERMINAL_FONTS)[number];
export type TerminalCursor = "block" | "bar" | "underline";
export interface TerminalSettings {
  scheme: TerminalScheme;
  fontFamily: TerminalFont;
  fontSize: number;
  cursorStyle: TerminalCursor;
  cursorBlink: boolean;
  scrollback: number;
}

export const DEFAULT_TERMINAL_SETTINGS: TerminalSettings = {
  scheme: "campbell", fontFamily: "Cascadia Mono NF", fontSize: 14,
  cursorStyle: "block", cursorBlink: true, scrollback: 5000,
};
export const TERMINAL_SETTINGS_KEY = "pharos.terminal.settings";
export const TERMINAL_SETTINGS_EVENT = "pharos://terminal-settings";

export function parseTerminalSettings(value: unknown): TerminalSettings {
  if (!value || typeof value !== "object") return { ...DEFAULT_TERMINAL_SETTINGS };
  const input = value as Record<string, unknown>;
  const oneOf = <T extends string>(candidate: unknown, options: readonly T[], fallback: T): T =>
    typeof candidate === "string" && options.includes(candidate as T) ? candidate as T : fallback;
  const bounded = (candidate: unknown, min: number, max: number, fallback: number) =>
    typeof candidate === "number" && Number.isInteger(candidate) && candidate >= min && candidate <= max ? candidate : fallback;
  return {
    scheme: oneOf(input.scheme, Object.keys(TERMINAL_SCHEMES) as TerminalScheme[], DEFAULT_TERMINAL_SETTINGS.scheme),
    fontFamily: oneOf(input.fontFamily, TERMINAL_FONTS, DEFAULT_TERMINAL_SETTINGS.fontFamily),
    fontSize: bounded(input.fontSize, 10, 32, DEFAULT_TERMINAL_SETTINGS.fontSize),
    cursorStyle: oneOf(input.cursorStyle, ["block", "bar", "underline"], DEFAULT_TERMINAL_SETTINGS.cursorStyle),
    cursorBlink: typeof input.cursorBlink === "boolean" ? input.cursorBlink : DEFAULT_TERMINAL_SETTINGS.cursorBlink,
    scrollback: bounded(input.scrollback, 100, 50000, DEFAULT_TERMINAL_SETTINGS.scrollback),
  };
}

export function readTerminalSettings(): TerminalSettings {
  try { return parseTerminalSettings(JSON.parse(localStorage.getItem(TERMINAL_SETTINGS_KEY) ?? "null")); }
  catch { return { ...DEFAULT_TERMINAL_SETTINGS }; }
}

export function saveTerminalSettings(settings: TerminalSettings): void {
  const valid = parseTerminalSettings(settings);
  localStorage.setItem(TERMINAL_SETTINGS_KEY, JSON.stringify(valid));
  window.dispatchEvent(new Event(TERMINAL_SETTINGS_EVENT));
}

export function terminalTheme(scheme: TerminalScheme): ITheme {
  const { label: _label, ...colors } = TERMINAL_SCHEMES[scheme];
  return colors;
}

/** Builds a quoted CSS font-family stack for xterm, with Powerlevel10k and system fallbacks. */
export function terminalFontStack(font: TerminalFont): string {
  const fallbacks = font === "MesloLGS NF" ? ['"Cascadia Mono NF"', "Consolas", "monospace"] : ['"MesloLGS NF"', "Consolas", "monospace"];
  return [`"${font}"`, ...fallbacks].join(", ");
}
