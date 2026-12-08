import { areaErrorText } from "./errors";
import type { MessageKey } from "./i18n";
import { t } from "./locale";
import { commandProblem, MAX_COMMAND_LEN } from "./multi-exec";
import type { CommandAlias } from "./types";

export const MAX_ALIASES = 50;
export const MAX_ALIAS_LABEL_LEN = 60;

export interface ExampleCommandSpec {
  readonly id: string;
  readonly labelKey: MessageKey;
  readonly command: string;
}

/** Built-in read-only example commands (UI constants, never persisted in config). */
export const EXAMPLE_COMMAND_SPECS: readonly ExampleCommandSpec[] = [
  { id: "example-uptime", labelKey: "aliases.examples.uptime", command: "uptime" },
  { id: "example-df", labelKey: "aliases.examples.diskSpace", command: "df -h" },
  { id: "example-free", labelKey: "aliases.examples.memory", command: "free -h" },
  { id: "example-uname", labelKey: "aliases.examples.kernel", command: "uname -a" },
  { id: "example-ip", labelKey: "aliases.examples.network", command: "ip -br address" },
  { id: "example-who", labelKey: "aliases.examples.users", command: "who" },
  { id: "example-systemctl", labelKey: "aliases.examples.failedServices", command: "systemctl --failed --no-pager" },
  { id: "example-journalctl", labelKey: "aliases.examples.recentErrors", command: "journalctl -p err -n 20 --no-pager" },
  { id: "example-docker-ps", labelKey: "aliases.examples.dockerPs", command: "docker ps --format '{{.Names}}\\t{{.Status}}'" },
] as const;

export function exampleCommands(): CommandAlias[] {
  return EXAMPLE_COMMAND_SPECS.map((spec) => ({
    id: spec.id,
    label: t(spec.labelKey),
    command: spec.command,
  }));
}

/** Limit shown in each message (`{max}`), when the code has one. */
const ERROR_LIMITS = {
  alias_label_empty: undefined,
  alias_label_too_long: MAX_ALIAS_LABEL_LEN,
  alias_command_empty: undefined,
  alias_command_too_long: MAX_COMMAND_LEN,
  alias_command_multi_line: undefined,
  alias_command_sudo: undefined,
  alias_duplicate_id: undefined,
  alias_too_many: MAX_ALIASES,
};

const COMMAND_PROBLEMS = {
  empty_command: "alias_command_empty",
  command_too_long: "alias_command_too_long",
  multi_line: "alias_command_multi_line",
  sudo_refused: "alias_command_sudo",
} as const;

type AliasProblemCode = keyof typeof ERROR_LIMITS;

export function aliasProblem(alias: Pick<CommandAlias, "label" | "command">): AliasProblemCode | null {
  const label = alias.label.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, "");
  if (!label) return "alias_label_empty";
  if (Array.from(label).length > MAX_ALIAS_LABEL_LEN) return "alias_label_too_long";
  if (/[\r\n\0]/.test(alias.command)) return "alias_command_multi_line";
  return commandProblem(alias.command, COMMAND_PROBLEMS);
}

export function aliasListProblem(aliases: readonly CommandAlias[]): AliasProblemCode | null {
  if (aliases.length > MAX_ALIASES) return "alias_too_many";

  const ids = new Set<string>();
  for (const alias of aliases) {
    const problem = aliasProblem(alias);
    if (problem) return problem;
    if (ids.has(alias.id)) return "alias_duplicate_id";
    ids.add(alias.id);
  }
  return null;
}

export function aliasErrorMessage(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  const max = ERROR_LIMITS[text as AliasProblemCode];
  return areaErrorText("alias", error, max === undefined ? undefined : { max });
}

export function sortAliases(aliases: readonly CommandAlias[]): CommandAlias[] {
  return [...aliases].sort((a, b) => a.label.localeCompare(b.label, "fr", { sensitivity: "base" }));
}

function fold(value: string): string {
  return value.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
}

export function filterAliases(aliases: readonly CommandAlias[], query: string): CommandAlias[] {
  const needle = fold(query.trim());
  const sorted = sortAliases(aliases);
  if (!needle) return sorted;
  return sorted.filter((alias) => fold(alias.label).includes(needle) || fold(alias.command).includes(needle));
}

/** Call once on creation; edits keep the stored id. */
export function newAliasId(aliases: readonly CommandAlias[] = []): string {
  let id: string;
  do {
    const bytes = crypto.getRandomValues(new Uint8Array(8));
    id = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  } while (aliases.some((alias) => alias.id === id));
  return id;
}

/** Saved alias that already runs exactly this command, if any. */
export function aliasForCommand(aliases: readonly CommandAlias[], command: string): CommandAlias | null {
  const wanted = command.trim();
  if (!wanted) return null;
  return aliases.find((alias) => alias.command.trim() === wanted) ?? null;
}

export type AppendAliasResult =
  | { ok: true; id: string; aliases: CommandAlias[] }
  | { ok: false; problem: AliasProblemCode };

/** Adds a new alias at the end of the list, with the same rules as the Commands tab. */
export function appendAlias(aliases: readonly CommandAlias[], label: string, command: string): AppendAliasResult {
  if (aliases.length >= MAX_ALIASES) return { ok: false, problem: "alias_too_many" };
  const entry = { label: label.trim(), command: command.trim() };
  const problem = aliasProblem(entry);
  if (problem) return { ok: false, problem };
  const id = newAliasId(aliases);
  return { ok: true, id, aliases: [...aliases, { id, ...entry }] };
}

export type UpdateAliasResult = { ok: true; aliases: CommandAlias[] } | { ok: false; problem: AliasProblemCode | "alias_not_found" };

/** Replaces the label and command of one alias; its id and position stay. */
export function updateAlias(
  aliases: readonly CommandAlias[],
  id: string,
  label: string,
  command: string,
): UpdateAliasResult {
  if (!aliases.some((alias) => alias.id === id)) return { ok: false, problem: "alias_not_found" };
  const entry = { label: label.trim(), command: command.trim() };
  const problem = aliasProblem(entry);
  if (problem) return { ok: false, problem };
  return { ok: true, aliases: aliases.map((alias) => (alias.id === id ? { ...alias, ...entry } : alias)) };
}

/** List without the given alias (unchanged when the id is unknown). */
export function removeAlias(aliases: readonly CommandAlias[], id: string): CommandAlias[] {
  return aliases.filter((alias) => alias.id !== id);
}
