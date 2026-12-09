// One command sent to several servers, or with sudo to a single one. The Rust side validates
// the command (single line, no typed sudo: a guard against mistakes, not a security boundary),
// refuses root accounts unless the root setting is on (and the server meets the root policy), uses the terminal's connection when open or a dedicated one otherwise,
// three servers at a time, with a timeout per server. sudo goes through `sudo -S` with the
// password on stdin, asked each time. This module prepares the request and labels results.
import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./backend";
import { areaErrorText, errorText } from "./errors";
import { dateLocale, t } from "./locale";
import type { SshServerConfig } from "./types";

export type OutcomeStatus = "ok" | "error" | "timeout" | "unavailable" | "root_refused" | "auth_failed";

export interface ServerOutcome {
  serverId: string;
  status: OutcomeStatus;
  exitStatus: number | null;
  /** stdout + stderr merged, last 256 KiB at most. */
  output: string;
  truncated: boolean;
  durationMs: number;
}

export const MAX_COMMAND_LEN = 4096;
export const MAX_TARGETS = 50;
export const CONCURRENCY = 3;
export const TIMEOUT_OPTIONS = [10, 30, 60, 120, 300] as const;
export const DEFAULT_TIMEOUT = 30;

export function outcomeStatusLabel(status: OutcomeStatus): string {
  return t(`multiExec.status.${status}`);
}

/** Limit shown in each message (`{max}`), when the code has one. */
const ERROR_LIMITS: Record<string, number> = {
  command_too_long: MAX_COMMAND_LEN,
  too_many_targets: MAX_TARGETS,
};
const ERROR_CODES = [
  "empty_command",
  "command_too_long",
  "multi_line",
  "sudo_refused",
  "no_target",
  "too_many_targets",
  "empty_password",
  "invalid_password",
  "not_in_sudo_group",
  "ssh_unavailable",
  "root_refused",
  "timeout",
] as const;

function codeMessage(code: string): string {
  const max = ERROR_LIMITS[code];
  return areaErrorText("multiExec", code, max === undefined ? undefined : { max });
}

/** Default messages for commandProblem, in the current language. */
function commandMessages(): CommandProblems<string> {
  return {
    empty_command: codeMessage("empty_command"),
    command_too_long: codeMessage("command_too_long"),
    multi_line: codeMessage("multi_line"),
    sudo_refused: codeMessage("sudo_refused"),
  };
}

type CommandProblems<T> = Record<"empty_command" | "command_too_long" | "multi_line" | "sudo_refused", T>;

/** Mirrors the Rust checks, to explain a refusal before anything is sent. */
export function commandProblem(command: string): string | null;
export function commandProblem<T>(command: string, problems: CommandProblems<T>): T | null;
export function commandProblem(command: string, problems: CommandProblems<unknown> = commandMessages()): unknown {
  const text = command.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, "");
  if (!text) return problems.empty_command;
  if (new TextEncoder().encode(text).length > MAX_COMMAND_LEN) return problems.command_too_long;
  if (/[\r\n\0]/.test(text)) return problems.multi_line;
  const words = text.split(/[\p{White_Space};|&()`$]+/u);
  if (words.some((word) => word === "sudo" || word.endsWith("/sudo"))) return problems.sudo_refused;
  return null;
}

export function multiExecErrorMessage(err: unknown): string {
  const text = err instanceof Error ? err.message : String(err);
  const code = ERROR_CODES.find((candidate) => text.includes(candidate));
  return code ? codeMessage(code) : errorText(err);
}

/**
 * Why Pharos cannot open its own connection to this server (no terminal open),
 * or null when it can. Mirrors the checks of the terminal's first connection.
 */
export function connectBlocker(server: SshServerConfig): string | null {
  if (!server.hostKeyFingerprint) return t("multiExec.blocker.fingerprint");
  // Root keeps the terminal's 5 s confirmation unless the server skips it.
  if (server.username === "root" && !server.skipRootConfirm) return t("multiExec.blocker.rootTerminal");
  if (server.authMethod === "password" && !server.hasSecret) return t("multiExec.blocker.noPassword");
  return null;
}

/**
 * Mirrors the backend: a root server is offered only when the setting is on
 * and the server satisfies the root policy (allowRoot, key only, pinned host key).
 */
export function rootAllowed(server: SshServerConfig, allowRootSetting: boolean): boolean {
  if (server.username !== "root") return true;
  return allowRootSetting && server.allowRoot && server.authMethod === "key" && !!server.hostKeyFingerprint;
}

export function selectableServers(servers: SshServerConfig[], allowRootSetting = false): SshServerConfig[] {
  return servers.filter((server) => rootAllowed(server, allowRootSetting));
}

/** Exit status 127: the shell did not find the command. */
export const COMMAND_NOT_FOUND = 127;

const SHELL_CONFIG_KEY = "pharos.multiExec.loadShellConfig";

/** Remembered per machine, off by default. */
export function readLoadShellConfig(storage: Pick<Storage, "getItem"> = localStorage): boolean {
  return storage.getItem(SHELL_CONFIG_KEY) === "1";
}

export function writeLoadShellConfig(value: boolean, storage: Pick<Storage, "setItem"> = localStorage): void {
  storage.setItem(SHELL_CONFIG_KEY, value ? "1" : "0");
}

/** A "not found" without the startup files may be an alias or a function of ~/.zshrc or ~/.bashrc. */
export function needsShellConfigHint(outcomes: readonly ServerOutcome[], loadShellConfig: boolean): boolean {
  return !loadShellConfig && outcomes.some((o) => o.exitStatus === COMMAND_NOT_FOUND);
}

export function summarize(outcomes: ServerOutcome[]): string {
  const ok = outcomes.filter((o) => o.status === "ok").length;
  return `${ok}/${outcomes.length} OK`;
}

export function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  const formatted = new Intl.NumberFormat(dateLocale(), {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  }).format(ms / 1000);
  return `${formatted} s`;
}

export const multiExecApi = {
  /** `loadShellConfig`: run in an interactive shell so ~/.zshrc or ~/.bashrc aliases and functions exist. */
  run(serverIds: string[], command: string, timeoutSec: number, loadShellConfig = false): Promise<ServerOutcome[]> {
    if (!isTauriRuntime()) {
      // Labeled example for the browser preview only; never returned inside the app.
      return Promise.resolve(
        serverIds.map((serverId, index) => ({
          serverId,
          status: index === 1 ? "error" : "ok",
          exitStatus: index === 1 ? 1 : 0,
          output: `[démo] ${command.trim()} sur ${serverId}\n`,
          truncated: false,
          durationMs: 420 + index * 130,
        })),
      );
    }
    return invoke<ServerOutcome[]>("ssh_multi_exec", { serverIds, command, timeoutSec, loadShellConfig });
  },
  /** Read-only `id -nG` check: true when the account is in sudo or wheel. */
  sudoAvailable(serverId: string): Promise<boolean> {
    if (!isTauriRuntime()) return Promise.resolve(true);
    return invoke<boolean>("ssh_sudo_available", { serverId });
  },
  /** One server only. The caller clears its password field right after this call. */
  sudoRun(serverId: string, command: string, password: string, timeoutSec: number): Promise<ServerOutcome> {
    if (!isTauriRuntime()) {
      return Promise.resolve({
        serverId,
        status: "ok",
        exitStatus: 0,
        output: `[démo] sudo ${command.trim()} sur ${serverId}\n`,
        truncated: false,
        durationMs: 610,
      });
    }
    return invoke<ServerOutcome>("ssh_sudo_exec", { serverId, command, password, timeoutSec });
  },
};

/** Servers whose run did not end with status `ok` (non-zero exit, timeout, unreachable, refused). */
export function failedServerIds(outcomes: readonly ServerOutcome[]): string[] {
  return outcomes.filter((outcome) => outcome.status !== "ok").map((outcome) => outcome.serverId);
}

/**
 * Splits failed servers into those that can be sent the command again right now
 * (same selection rules as a normal run) and those that cannot (root not allowed,
 * missing pinned key or password, server deleted).
 */
export function retryPlan(
  outcomes: readonly ServerOutcome[],
  sendableIds: readonly string[],
): { retry: string[]; skipped: string[] } {
  const sendable = new Set(sendableIds);
  const failed = failedServerIds(outcomes);
  return {
    retry: failed.filter((id) => sendable.has(id)),
    skipped: failed.filter((id) => !sendable.has(id)),
  };
}
