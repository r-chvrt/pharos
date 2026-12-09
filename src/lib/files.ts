import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { errorText, toCodedError } from "./errors";
import { dateLocale, t } from "./locale";

export const SFTP_EVENT = "pharos://sftp";

export type EntryKind = "file" | "dir" | "symlink" | "other";

export interface RemoteEntry {
  name: string;
  path: string;
  kind: EntryKind;
  size: number | null;
  modified: number | null;
  permissions: string | null;
  linkTarget: string | null;
  linkAllowed: boolean | null;
  targetKind: EntryKind | null;
}

export interface Listing {
  path: string;
  root: string;
  entries: RemoteEntry[];
  total: number;
  truncated: boolean;
}

export interface SftpRoot {
  label: string;
  path: string;
}

/** Read-only text preview: the backend keeps the first MiB only. */
export interface TextPreview {
  text: string;
  truncated: boolean;
  size: number | null;
}

const TEXT_EXTENSIONS = new Set([
  "env",
  "md",
  "txt",
  "yml",
  "yaml",
  "json",
  "toml",
  "ini",
  "conf",
  "cfg",
  "log",
  "sh",
  "xml",
  "csv",
]);
const TEXT_NAMES = new Set(["Dockerfile", "Caddyfile", "Makefile", ".gitignore", ".dockerignore"]);

/** Files the preview panel may open; exact names and extensions from the contract. */
export function isPreviewablePath(path: string): boolean {
  const name = path.split("/").pop() ?? "";
  if (!name) return false;
  if (TEXT_NAMES.has(name)) return true;
  if (name === ".env" || name.startsWith(".env.")) return true;
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return false;
  return TEXT_EXTENSIONS.has(name.slice(dot + 1).toLowerCase());
}

export function filterPreviewLines(text: string, query: string): string[] {
  const lines = text.replace(/\n$/, "").split("\n");
  const loc = dateLocale();
  const needle = query.trim().toLocaleLowerCase(loc);
  if (!needle) return lines;
  return lines.filter((line) => line.toLocaleLowerCase(loc).includes(needle));
}

export interface FsErrorView {
  code: string;
  /** Raw value (name, path, library message); the code is translated with errors.<code>. */
  detail?: string | null;
}

/** A transfer in either direction. */
export interface DownloadEvent {
  direction: "down" | "up";
  downloadId: number;
  sessionId: number;
  name: string;
  received: number;
  total: number | null;
  state: "queued" | "running" | "done" | "error" | "cancelled";
  error: FsErrorView | null;
}

export type SortKey = "name" | "size" | "modified";

/** Directories (and links to allowed directories) first, then by key. */
export function sortEntries(entries: RemoteEntry[], key: SortKey, ascending: boolean): RemoteEntry[] {
  const dirFirst = (e: RemoteEntry) => (isDirLike(e) ? 0 : 1);
  const factor = ascending ? 1 : -1;
  return [...entries].sort((a, b) => {
    const group = dirFirst(a) - dirFirst(b);
    if (group !== 0) return group;
    let cmp = 0;
    if (key === "size") cmp = (a.size ?? -1) - (b.size ?? -1);
    else if (key === "modified") cmp = (a.modified ?? -1) - (b.modified ?? -1);
    if (cmp === 0) cmp = a.name.localeCompare(b.name, dateLocale(), { numeric: true, sensitivity: "base" });
    return cmp * factor;
  });
}

export function isDirLike(e: RemoteEntry): boolean {
  return e.kind === "dir" || (e.kind === "symlink" && e.targetKind === "dir");
}

/** Navigable: a directory, or a symlink to a directory inside an allowed root. */
export function canOpen(e: RemoteEntry): boolean {
  return e.kind === "dir" || (e.kind === "symlink" && e.targetKind === "dir" && e.linkAllowed === true);
}

export function canDownload(e: RemoteEntry): boolean {
  return e.kind === "file" || (e.kind === "symlink" && e.targetKind === "file" && e.linkAllowed === true);
}

export interface Crumb {
  label: string;
  path: string;
}

/** Breadcrumb from the root (labelled with its own name) down to `path`. */
export function breadcrumb(root: SftpRoot, path: string): Crumb[] {
  const crumbs: Crumb[] = [{ label: root.label, path: root.path }];
  if (path === root.path || !path.startsWith(`${root.path.replace(/\/$/, "")}/`)) return crumbs;
  const rest = path.slice(root.path.replace(/\/$/, "").length + 1).split("/").filter(Boolean);
  let current = root.path.replace(/\/$/, "");
  for (const part of rest) {
    current = `${current}/${part}`;
    crumbs.push({ label: part, path: current });
  }
  return crumbs;
}

export function typeLetter(e: RemoteEntry): string {
  return e.kind === "dir" ? "d" : e.kind === "symlink" ? "l" : e.kind === "file" ? "-" : "?";
}

export function formatDate(unix: number | null): string {
  if (unix === null) return "—";
  return new Date(unix * 1000).toLocaleString(dateLocale(), {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function progressPercent(d: Pick<DownloadEvent, "received" | "total">): number | null {
  if (!d.total) return null;
  return Math.min(100, Math.round((d.received / d.total) * 100));
}

export function isFinished(d: Pick<DownloadEvent, "state">): boolean {
  return d.state === "done" || d.state === "error" || d.state === "cancelled";
}

export function reduceDownloads(
  downloads: Record<number, DownloadEvent>,
  event: DownloadEvent,
): Record<number, DownloadEvent> {
  const previous = downloads[event.downloadId];
  // A late queued/progress event must not undo a final state.
  if (previous && isFinished(previous) && !isFinished(event)) return downloads;
  return { ...downloads, [event.downloadId]: event };
}

/**
 * Remote paths whose download is not finished: the save dialog is open
 * (`pending`) or the backend has not reported a final state yet (`started`).
 */
export function busyPaths(
  pending: string[],
  started: Record<number, string>,
  downloads: Record<number, DownloadEvent>,
): Set<string> {
  const busy = new Set(pending);
  for (const path of Object.values(pruneStarted(started, downloads))) busy.add(path);
  return busy;
}

/** Forgets transfers that reached a final state. */
export function pruneStarted(
  started: Record<number, string>,
  downloads: Record<number, DownloadEvent>,
): Record<number, string> {
  return Object.fromEntries(
    Object.entries(started).filter(([id]) => {
      const event = downloads[Number(id)];
      return !event || !isFinished(event);
    }),
  );
}

export function downloadLabel(d: DownloadEvent): string {
  switch (d.state) {
    case "queued":
      return t("files.transferQueued");
    case "running": {
      const pct = progressPercent(d);
      const verb = d.direction === "up" ? t("files.uploadDirection") : t("files.downloadDirection");
      return pct === null
        ? t("files.transferRunning", { verb })
        : t("files.transferRunningPercent", { verb, percent: pct });
    }
    case "done":
      return t("files.transferDone");
    case "cancelled":
      return t("files.transferCancelled");
    case "error":
      return d.error ? errorText(d.error) : errorText("transfer_failed");
  }
}

export function toFsError(err: unknown): FsErrorView {
  return toCodedError(err);
}

export type SftpDragEvent =
  | { kind: "over" }
  | { kind: "leave" }
  | { kind: "drop"; token: string };

const SFTP_DRAG_EVENT = "pharos://sftp-drag";

/** Listens for drag-and-drop events captured in Rust (no local paths cross IPC). */
export function onSftpDragDrop(handler: (event: SftpDragEvent) => void): Promise<UnlistenFn> {
  return listen<SftpDragEvent>(SFTP_DRAG_EVENT, (e) => handler(e.payload));
}

/**
 * Reading, plus one write: `upload` (refused by the backend unless the server
 * allows it). There is deliberately no rename, delete, mkdir or chmod.
 */
export const filesApi = {
  roots: (sessionId: number) => invoke<SftpRoot[]>("sftp_roots", { sessionId }),
  list: (sessionId: number, path: string) => invoke<Listing>("sftp_list", { sessionId, path }),
  readText: (sessionId: number, path: string) =>
    invoke<TextPreview>("sftp_read_text", { sessionId, path }),
  download: (sessionId: number, path: string) => invoke<number | null>("sftp_download", { sessionId, path }),
  /** Opens the native file picker in the backend, or consumes a single-use Rust drop token (local paths never cross IPC). */
  upload: (sessionId: number, dir: string, dropToken?: string) =>
    invoke<number[]>("sftp_upload", dropToken ? { sessionId, dir, dropToken } : { sessionId, dir }),
  cancel: (downloadId: number) => invoke<void>("sftp_cancel", { downloadId }),
  onDownload: (handler: (event: DownloadEvent) => void): Promise<UnlistenFn> =>
    listen<DownloadEvent>(SFTP_EVENT, (e) => handler(e.payload)),
};
