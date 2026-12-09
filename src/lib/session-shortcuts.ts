// Keyboard shortcuts of the console: switch SSH sessions and server tool tabs.
// Only Ctrl/Ctrl+Shift combinations that a remote shell does not need are used:
// no Alt (AltGr on AZERTY types ~ # { [ …), no Ctrl+Shift+C/V (copy/paste).

export type ToolView = "terminal" | "files" | "commands" | "docker" | "metrics";

export type ShortcutAction =
  | { kind: "session"; step: 1 | -1 }
  | { kind: "sessionIndex"; index: number }
  | { kind: "tool"; step: 1 | -1 }
  | { kind: "closeSession" };

export interface ShortcutKey {
  key: string;
  code: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

/** Maps a keydown to a console action, or null to let the key through (terminal, inputs). */
export function shortcutFor(event: ShortcutKey): ShortcutAction | null {
  if (!event.ctrlKey || event.altKey || event.metaKey) return null;
  if (event.key === "Tab") return { kind: "session", step: event.shiftKey ? -1 : 1 };
  if (event.key === "PageDown") return { kind: event.shiftKey ? "tool" : "session", step: 1 };
  if (event.key === "PageUp") return { kind: event.shiftKey ? "tool" : "session", step: -1 };
  // `code` keeps the physical digit row, whatever the layout (AZERTY digits need Shift).
  // Ctrl+W alone stays with the shell (readline deletes the previous word).
  // The printed letter counts here, so AZERTY users press the key marked W.
  if (event.shiftKey && event.key.toLowerCase() === "w") return { kind: "closeSession" };
  const digit = /^Digit([1-9])$/.exec(event.code);
  if (event.shiftKey && digit) return { kind: "sessionIndex", index: Number(digit[1]) - 1 };
  return null;
}

/** Next item in a circular list; the first (or last) one when `current` is absent. */
export function cycle<T>(items: readonly T[], current: T | null | undefined, step: 1 | -1): T | null {
  if (items.length === 0) return null;
  const index = current === null || current === undefined ? -1 : items.indexOf(current);
  if (index === -1) return step === 1 ? items[0] : items[items.length - 1];
  return items[(index + step + items.length) % items.length];
}

/** Open sessions in sidebar order, so Ctrl+Tab follows what the user sees. */
export function orderedSessions(serverIds: readonly string[], openIds: readonly string[]): string[] {
  const open = new Set(openIds);
  return serverIds.filter((id) => open.has(id));
}

/**
 * Open sessions after closing `closing`, and the session to show next:
 * the active one stays, else the right neighbour, else the left one.
 */
export function afterClose(
  openIds: readonly string[],
  activeId: string | null,
  closing: string,
): { open: string[]; active: string | null } {
  const index = openIds.indexOf(closing);
  const open = openIds.filter((id) => id !== closing);
  if (index === -1 || activeId !== closing) return { open, active: activeId };
  return { open, active: open[index] ?? open[index - 1] ?? null };
}

/** Displayed shortcut list, as [keys, message key] pairs (keys stay untranslated). */
export const SHORTCUT_LIST = [
  ["Ctrl+Tab · Ctrl+PageDown", "shortcuts.nextSession"],
  ["Ctrl+Shift+Tab · Ctrl+PageUp", "shortcuts.previousSession"],
  ["Ctrl+Shift+1 … 9", "shortcuts.serverByIndex"],
  ["Ctrl+Shift+W", "shortcuts.closeSession"],
  ["Ctrl+Shift+PageDown", "shortcuts.nextTool"],
  ["Ctrl+Shift+PageUp", "shortcuts.previousTool"],
  ["Ctrl+Shift+C · Ctrl+Shift+V", "shortcuts.copyPaste"],
] as const;
