import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { t } from "./locale";
import type { AppConfig, SshAuthMethod, SshServerConfig, SshServerInput } from "./types";
import { toCodedError } from "./errors";

const DEFAULT_SSH_PORT = 22;
const ROOT_USER = "root";
export const MAX_TRANSFER_CONCURRENCY = 8;

/** Mirrors the backend: upload only when switched on, never as root. */
export function mayUpload(server: Pick<SshServerConfig, "allowWrites" | "username">): boolean {
  return server.allowWrites === true && server.username !== ROOT_USER;
}

/** Whole seconds left before a root connection can be confirmed. */
export function countdownRemaining(startedAtMs: number, delaySec: number, nowMs: number): number {
  return Math.max(0, Math.ceil((startedAtMs + delaySec * 1000 - nowMs) / 1000));
}
const SSH_EVENT = "pharos://ssh";

export interface SshErrorView {
  code: string;
  /** Raw value; the code is translated with errors.<code> (see errorText). */
  detail?: string | null;
  fingerprint: string | null;
  expected: string | null;
}

export interface SshKeyFile {
  name: string;
  hasPublicKey: boolean;
}

export interface SshKeyListing {
  dir: string | null;
  keys: SshKeyFile[];
}

export interface SshTestResult {
  ok: boolean;
  fingerprint: string | null;
  error: SshErrorView | null;
}

export type SessionEvent =
  | { sessionId: number; serverId: string; type: "state"; state: "connecting" | "connected" | "closed" }
  | { sessionId: number; serverId: string; type: "output"; data: string }
  | { sessionId: number; serverId: string; type: "error"; error: SshErrorView }
  | { sessionId: number; serverId: string; type: "exit"; exitStatus: number };

export type TabStatus = "idle" | "connecting" | "connected" | "closed" | "error";

export interface TabState {
  status: TabStatus;
  error: SshErrorView | null;
  exitStatus: number | null;
}

export const INITIAL_TAB: TabState = { status: "idle", error: null, exitStatus: null };

/** Sidebar connection bar: connected, connecting, or not connected (never opened, closed, failed). */
export function linkState(status: TabStatus | undefined): "up" | "pending" | "down" {
  if (status === "connected") return "up";
  return status === "connecting" ? "pending" : "down";
}

export interface SshChangeAlert {
  portChange: { previous: number; current: number } | null;
  keyChange: { previous: string; current: string | null } | null;
  keyMismatch: { expected: string | null; received: string | null } | null;
}

/**
 * Compares the current server sheet (and any host-key mismatch error) against
 * the last verified SSH connection. Returns null when nothing changed.
 */
export function sshChangeAlert(
  server: Pick<SshServerConfig, "port" | "hostKeyFingerprint" | "lastKnownPort" | "lastKnownFingerprint">,
  error?: SshErrorView | null,
): SshChangeAlert | null {
  const portChange =
    server.lastKnownPort != null && server.lastKnownPort !== server.port
      ? { previous: server.lastKnownPort, current: server.port }
      : null;
  const currentFp = server.hostKeyFingerprint ?? null;
  const keyChange =
    server.lastKnownFingerprint != null && currentFp !== server.lastKnownFingerprint
      ? { previous: server.lastKnownFingerprint, current: currentFp }
      : null;
  const keyMismatch =
    error?.code === "host_key_mismatch"
      ? { expected: error.expected ?? currentFp, received: error.fingerprint ?? null }
      : null;
  if (!portChange && !keyChange && !keyMismatch) return null;
  return { portChange, keyChange, keyMismatch };
}

/** True when a configured port or host-key change awaits user review before auto-connecting. */
export function needsChangeReview(
  server: Pick<SshServerConfig, "port" | "hostKeyFingerprint" | "lastKnownPort" | "lastKnownFingerprint">,
): boolean {
  const alert = sshChangeAlert(server);
  return alert !== null && (alert.portChange !== null || alert.keyChange !== null);
}

/** Short human summary of all active SSH key/port changes for badges and tooltips. */
export function sshChangeSummary(alert: SshChangeAlert): string {
  const parts: string[] = [];
  if (alert.keyMismatch) parts.push(t("sshChange.keyMismatchTitle"));
  if (alert.portChange) {
    parts.push(t("sshChange.portChanged", { previous: alert.portChange.previous, current: alert.portChange.current }));
  }
  if (alert.keyChange) {
    parts.push(alert.keyChange.current ? t("sshChange.keyChanged") : t("sshChange.keyCleared"));
  }
  return parts.join(" · ");
}

/** Pure state machine for a terminal tab; output events do not change state. */
export function reduceTab(tab: TabState, event: SessionEvent): TabState {
  switch (event.type) {
    case "state":
      if (event.state === "connecting") return { status: "connecting", error: null, exitStatus: null };
      if (event.state === "connected") return { ...tab, status: "connected" };
      // A closed session keeps a previous error visible.
      return { ...tab, status: tab.status === "error" ? "error" : "closed" };
    case "error":
      return { ...tab, status: "error", error: event.error };
    case "exit":
      return { ...tab, exitStatus: event.exitStatus };
    default:
      return tab;
  }
}

export function statusLabel(tab: TabState): string {
  switch (tab.status) {
    case "idle":
      return t("terminal.status.idle");
    case "connecting":
      return t("terminal.status.connecting");
    case "connected":
      return t("terminal.status.connected");
    case "closed":
      return tab.exitStatus === null
        ? t("terminal.status.disconnected")
        : t("terminal.status.exited", { code: tab.exitStatus });
    case "error":
      return t("terminal.status.error");
  }
}

const encoder = new TextEncoder();

export function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

export function base64ToBytes(b64: string): Uint8Array {
  const binary = atob(b64);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

export function encodeInput(text: string): string {
  return bytesToBase64(encoder.encode(text));
}

export interface ServerForm {
  id: string | null;
  label: string;
  host: string;
  prometheusLabel: string;
  port: string;
  username: string;
  authMethod: SshAuthMethod;
  keyPath: string;
  hostKeyFingerprint: string;
  secret: string;
  clearSecret: boolean;
  /** One SFTP root per line: `~` or an absolute path. */
  sftpRoots: string;
  keepaliveSec: string;
  allowRoot: boolean;
  skipRootConfirm: boolean;
  allowWrites: boolean;
  /** Jump server ids, in connection order. */
  jumpServerIds: string[];
}

const DEFAULT_SFTP_ROOTS = ["~", "/opt/stacks"];

export function emptyForm(): ServerForm {
  return {
    id: null,
    label: "",
    host: "",
    prometheusLabel: "",
    port: String(DEFAULT_SSH_PORT),
    username: "",
    authMethod: "key",
    keyPath: "",
    hostKeyFingerprint: "",
    secret: "",
    clearSecret: false,
    sftpRoots: DEFAULT_SFTP_ROOTS.join("\n"),
    keepaliveSec: "30",
    allowRoot: false,
    skipRootConfirm: false,
    allowWrites: false,
    jumpServerIds: [],
  };
}

export function formFromServer(server: SshServerConfig): ServerForm {
  return {
    id: server.id,
    label: server.label,
    host: server.host,
    prometheusLabel: server.prometheusLabel ?? "",
    port: String(server.port),
    username: server.username,
    authMethod: server.authMethod,
    keyPath: server.keyPath ?? "",
    hostKeyFingerprint: server.hostKeyFingerprint ?? "",
    secret: "",
    clearSecret: false,
    sftpRoots: (server.sftpRoots?.length ? server.sftpRoots : DEFAULT_SFTP_ROOTS).join("\n"),
    keepaliveSec: String(server.keepaliveSec ?? 30),
    allowRoot: server.allowRoot ?? false,
    skipRootConfirm: server.skipRootConfirm ?? false,
    allowWrites: server.allowWrites ?? false,
    jumpServerIds: [...(server.jumpServerIds ?? [])],
  };
}

export function parseRoots(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((r) => r.trim())
    .filter(Boolean);
}

export function validateRoots(roots: string[]): string | null {
  for (const root of roots) {
    if (root === "~") continue;
    if (!root.startsWith("/")) return t("servers.validation.rootPathAbsolute", { root });
    if (root.split("/").includes("..")) return t("servers.validation.rootPathTraversal", { root });
    const normalized = `/${root.split("/").filter((p) => p && p !== ".").join("/")}`;
    if (normalized === "/" || normalized === "/root" || normalized.startsWith("/root/")) {
      return t("servers.validation.rootPathForbidden", { root });
    }
  }
  return roots.length > 10 ? t("servers.validation.tooManyRoots") : null;
}

/**
 * A pinned fingerprint belongs to one host:port. When either changes in the
 * form, drop the old pin instead of silently re-pinning it to the new host.
 */
export function fingerprintAfterEdit(
  original: SshServerConfig | null,
  form: Pick<ServerForm, "host" | "port" | "hostKeyFingerprint">,
): string {
  if (!original) return form.hostKeyFingerprint;
  const moved = form.host.trim() !== original.host || Number(form.port) !== original.port;
  if (moved && form.hostKeyFingerprint.trim() === (original.hostKeyFingerprint ?? "")) return "";
  return form.hostKeyFingerprint;
}

/** Splits a large paste into chunks the backend accepts (64 KiB max per write). */
export function chunkText(text: string, maxChars = 16 * 1024): string[] {
  const chunks: string[] = [];
  let i = 0;
  while (i < text.length) {
    let end = Math.min(i + maxChars, text.length);
    // Never split a surrogate pair (emoji…) across two writes.
    const last = text.charCodeAt(end - 1);
    if (end < text.length && last >= 0xd800 && last <= 0xdbff) end -= 1;
    chunks.push(text.slice(i, end));
    i = end;
  }
  return chunks;
}

/**
 * Sends terminal input one write at a time: the backend runs commands
 * concurrently, so parallel writes could reach the shell out of order.
 */
export function inputWriter(
  write: (sessionId: number, data: string) => Promise<unknown>,
): (sessionId: number, text: string) => Promise<void> {
  let last = Promise.resolve();
  return (sessionId, text) => {
    // Large pastes are split so none exceeds the backend's 64 KiB limit.
    for (const chunk of chunkText(text)) {
      last = last.then(() => write(sessionId, encodeInput(chunk))).then(() => {}, () => {});
    }
    return last;
  };
}

/** Client-side checks mirroring the backend; the backend stays authoritative. */
export function validateForm(form: ServerForm): { field: keyof ServerForm; message: string } | null {
  if (!form.label.trim()) return { field: "label", message: t("servers.validation.labelRequired") };
  if (!/^[A-Za-z0-9.:_-]+$/.test(form.host.trim())) return { field: "host", message: t("servers.validation.hostInvalid") };
  const prometheusLabel = form.prometheusLabel.trim();
  // eslint-disable-next-line no-control-regex -- control characters are exactly what is refused
  if (prometheusLabel.length > 128 || /[\x00-\x1f\x7f-\x9f]/.test(prometheusLabel)) {
    return { field: "prometheusLabel", message: t("servers.validation.prometheusLabelInvalid") };
  }
  const port = Number(form.port);
  if (!Number.isInteger(port) || port < 1 || port > 65535) return { field: "port", message: t("servers.validation.portInvalid") };
  const user = form.username.trim();
  if (!/^[a-z_][a-z0-9_.-]{0,31}$/.test(user)) return { field: "username", message: t("servers.validation.userInvalid") };
  if (user === ROOT_USER) {
    if (!form.allowRoot) return { field: "allowRoot", message: t("servers.validation.rootRefused") };
    if (form.authMethod !== "key") return { field: "authMethod", message: t("servers.validation.rootKeyOnly") };
  }
  const keepalive = Number(form.keepaliveSec);
  if (!Number.isInteger(keepalive) || (keepalive !== 0 && (keepalive < 10 || keepalive > 600))) {
    return { field: "keepaliveSec", message: t("servers.validation.keepaliveInvalid") };
  }
  if (form.authMethod === "key" && !form.keyPath) return { field: "keyPath", message: t("servers.validation.keyRequired") };
  const fp = form.hostKeyFingerprint.trim();
  if (fp && !/^(SHA256:)?[A-Za-z0-9+/]{43}=?$/.test(fp)) return { field: "hostKeyFingerprint", message: t("servers.validation.fingerprintInvalid") };
  const message = validateRoots(parseRoots(form.sftpRoots));
  return message ? { field: "sftpRoots", message } : null;
}

export function formToInput(form: ServerForm): SshServerInput {
  return {
    id: form.id,
    label: form.label.trim(),
    host: form.host.trim(),
    prometheusLabel: form.prometheusLabel.trim() || null,
    port: Number(form.port),
    username: form.username.trim(),
    authMethod: form.authMethod,
    keyPath: form.authMethod === "key" ? form.keyPath : null,
    hostKeyFingerprint: form.hostKeyFingerprint.trim() || null,
    secret: form.secret ? form.secret : null,
    clearSecret: form.clearSecret,
    sftpRoots: parseRoots(form.sftpRoots),
    keepaliveSec: Number(form.keepaliveSec),
    allowRoot: form.allowRoot && form.username.trim() === ROOT_USER,
    skipRootConfirm:
      form.skipRootConfirm && form.allowRoot && form.username.trim() === ROOT_USER,
    allowWrites: form.allowWrites && form.username.trim() !== ROOT_USER,
    jumpServerIds: [...form.jumpServerIds],
  };
}

/** Same limit as the backend (`proxy_jump::MAX_JUMPS`). */
export const MAX_JUMPS = 4;

/** Servers that can be added to the chain: not this one, not already used, never root. */
export function jumpCandidates(servers: SshServerConfig[], ownId: string | null, chain: string[]): SshServerConfig[] {
  if (chain.length >= MAX_JUMPS) return [];
  return servers.filter((s) => s.id !== ownId && !chain.includes(s.id) && s.username !== ROOT_USER);
}

/** Moves one hop up (-1) or down (+1); out-of-range moves leave the chain unchanged. */
export function moveJump(chain: string[], index: number, delta: -1 | 1): string[] {
  const to = index + delta;
  if (index < 0 || index >= chain.length || to < 0 || to >= chain.length) return chain;
  const next = [...chain];
  [next[index], next[to]] = [next[to], next[index]];
  return next;
}

/** A root login still asks for confirmation unless the server opted out. */
export function needsRootConfirmation(
  server: Pick<SshServerConfig, "username" | "skipRootConfirm">,
): boolean {
  return server.username === ROOT_USER && server.skipRootConfirm !== true;
}

export function secretLabel(method: SshAuthMethod): string {
  return method === "key" ? t("servers.secretKeyPassphrase") : t("servers.secretSshPassword");
}

/** Thrown values from Tauri commands are either a string or an SshErrorView. */
export function toErrorView(err: unknown): SshErrorView {
  if (err && typeof err === "object" && "code" in err) return err as SshErrorView;
  return { ...toCodedError(err), fingerprint: null, expected: null };
}

// ---- Tauri bindings -------------------------------------------------------

export const sshApi = {
  listKeys: () => invoke<SshKeyListing>("list_ssh_keys"),
  upsert: (input: SshServerInput) => invoke<AppConfig>("upsert_ssh_server", { input }),
  remove: (serverId: string) => invoke<AppConfig>("delete_ssh_server", { serverId }),
  trust: (serverId: string, fingerprint: string) =>
    invoke<AppConfig>("trust_ssh_host_key", { serverId, fingerprint }),
  test: (serverId: string) => invoke<SshTestResult>("test_ssh_server", { serverId }),
  rootChallenge: (serverId: string) =>
    invoke<{ token: string; delaySec: number }>("ssh_root_challenge", { serverId }),
  open: (serverId: string, cols: number, rows: number, rootToken: string | null = null) =>
    invoke<number>("ssh_open", { serverId, cols, rows, rootToken }),
  setTransferConcurrency: (value: number) => invoke<AppConfig>("set_transfer_concurrency", { value }),
  write: (sessionId: number, data: string) => invoke<void>("ssh_write", { sessionId, data }),
  resize: (sessionId: number, cols: number, rows: number) =>
    invoke<void>("ssh_resize", { sessionId, cols, rows }),
  close: (sessionId: number) => invoke<void>("ssh_close", { sessionId }),
  /** Opens the native save dialog; returns the file path, or null when cancelled. */
  recordStart: (sessionId: number, cols: number, suggestedName: string) =>
    invoke<string | null>("ssh_record_start", { sessionId, cols, suggestedName }),
  recordStop: (sessionId: number) => invoke<void>("ssh_record_stop", { sessionId }),
  /** A recording stopped because its file could not be written. */
  onRecordingFailed: (handler: (sessionId: number) => void): Promise<UnlistenFn> =>
    listen<number>("pharos://ssh-recording-failed", (e) => handler(e.payload)),
  onEvent: (handler: (event: SessionEvent) => void): Promise<UnlistenFn> =>
    listen<SessionEvent>(SSH_EVENT, (e) => handler(e.payload)),
};
