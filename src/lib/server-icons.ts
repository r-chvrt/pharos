// Icon shown for each SSH server in the side bar. A display preference only, kept in
// localStorage like the terminal settings: no backend field, no effect on the connection.

import { dateLocale } from "./locale";

export const SERVER_ICONS = ["🖥️", "🏠", "☁️", "🗄️", "🐳", "🔥", "⚡", "🛰️", "🌐", "🔒", "🧪", "📦"] as const;
export type ServerIcon = (typeof SERVER_ICONS)[number];
export type ServerIcons = Record<string, ServerIcon>;

export const SERVER_ICONS_KEY = "pharos.server.icons";
export const SERVER_ICONS_EVENT = "pharos://server-icons";

export function parseServerIcons(value: unknown): ServerIcons {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  const icons: ServerIcons = {};
  for (const [id, icon] of Object.entries(value)) {
    if (id && (SERVER_ICONS as readonly unknown[]).includes(icon)) icons[id] = icon as ServerIcon;
  }
  return icons;
}

export function withServerIcon(icons: ServerIcons, serverId: string, icon: ServerIcon | null): ServerIcons {
  const { [serverId]: _previous, ...others } = icons;
  return icon ? { ...others, [serverId]: icon } : others;
}

export function readServerIcons(): ServerIcons {
  try {
    return parseServerIcons(JSON.parse(localStorage.getItem(SERVER_ICONS_KEY) ?? "null"));
  } catch {
    return {};
  }
}

export function saveServerIcon(serverId: string, icon: ServerIcon | null): void {
  localStorage.setItem(SERVER_ICONS_KEY, JSON.stringify(withServerIcon(readServerIcons(), serverId, icon)));
  window.dispatchEvent(new Event(SERVER_ICONS_EVENT));
}

/** Fallback when no icon is chosen: up to two letters from the label. */
export function serverInitials(label: string): string {
  const words = label.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return "?";
  const letters = words.length > 1 ? [...words[0]][0] + [...words[1]][0] : [...words[0]].slice(0, 2).join("");
  return letters.toLocaleUpperCase(dateLocale());
}
