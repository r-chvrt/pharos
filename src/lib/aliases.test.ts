import { beforeAll, expect, test } from "bun:test";
import {
  aliasErrorMessage,
  aliasForCommand,
  aliasListProblem,
  aliasProblem,
  appendAlias,
  removeAlias,
  updateAlias,
  EXAMPLE_COMMAND_SPECS,
  exampleCommands,
  filterAliases,
  MAX_ALIASES,
  newAliasId,
  sortAliases,
} from "./aliases";
import { commandProblem } from "./multi-exec";
import type { CommandAlias } from "./types";
import { applyLanguage } from "./locale";

// These assertions check the French texts.
beforeAll(() => applyLanguage("fr"));

const alias: CommandAlias = { id: "status", label: "État", command: "uptime" };

test.each([
  [{ label: "  " }, "alias_label_empty"],
  [{ label: "é".repeat(61) }, "alias_label_too_long"],
  [{ command: "  " }, "alias_command_empty"],
  [{ command: "x".repeat(4097) }, "alias_command_too_long"],
  [{ command: "é".repeat(2049) }, "alias_command_too_long"],
  [{ command: "uptime\n" }, "alias_command_multi_line"],
  [{ command: "uptime\rdate" }, "alias_command_multi_line"],
  [{ command: "uptime\0" }, "alias_command_multi_line"],
  [{ command: "date | /usr/bin/sudo id" }, "alias_command_sudo"],
] as const)("validates alias fields (%j)", (patch, code) => {
  expect(aliasListProblem([{ ...alias, ...patch }])).toBe(code);
  expect(aliasErrorMessage(code)).not.toBe(code);
});

test("accepts the boundaries and rejects duplicate ids and a 51st alias", () => {
  const aliases = Array.from({ length: 50 }, (_, index) => ({
    id: String(index),
    label: "é".repeat(60),
    command: "é".repeat(2048),
  }));
  expect(aliasListProblem([])).toBeNull();
  expect(aliasListProblem([alias, { ...alias, id: "other", command: "grep sudoers /etc/group" }])).toBeNull();
  expect(aliasListProblem(aliases)).toBeNull();
  expect(aliasListProblem([alias, { ...alias, label: "Autre" }])).toBe("alias_duplicate_id");
  expect(aliasListProblem([...aliases, alias])).toBe("alias_too_many");
});

test("sorts by French label without changing ids or the input order", () => {
  const aliases = [{ ...alias, label: "Zèbre" }, { ...alias, id: "echo", label: "Écho" }];
  expect(sortAliases(aliases).map(({ id }) => id)).toEqual(["echo", "status"]);
  expect(aliases.map(({ id }) => id)).toEqual(["status", "echo"]);
});

test("generates short ids independently of the label", () => {
  const first = newAliasId();
  const next = newAliasId([{ ...alias, id: first }]);
  expect(first).toMatch(/^[a-f0-9]{16}$/);
  expect(next).toMatch(/^[a-f0-9]{16}$/);
  expect(first).not.toBe(next);
});

test("built-in example commands pass commandProblem and aliasProblem in fr, en and es", () => {
  expect(EXAMPLE_COMMAND_SPECS.map((s) => s.command)).toEqual([
    "uptime",
    "df -h",
    "free -h",
    "uname -a",
    "ip -br address",
    "who",
    "systemctl --failed --no-pager",
    "journalctl -p err -n 20 --no-pager",
    "docker ps --format '{{.Names}}\\t{{.Status}}'",
  ]);
  for (const lang of ["fr", "en", "es"] as const) {
    applyLanguage(lang);
    const items = exampleCommands();
    expect(items).toHaveLength(9);
    for (const item of items) {
      expect(commandProblem(item.command)).toBeNull();
      expect(aliasProblem(item)).toBeNull();
    }
    expect(filterAliases(items, "docker").map((i) => i.command)).toEqual([
      "docker ps --format '{{.Names}}\\t{{.Status}}'",
    ]);
  }
  applyLanguage("fr");
});

test("appendAlias adds a trimmed alias with a fresh id", () => {
  const result = appendAlias([alias], "  Disque ", "  df -h  ");
  expect(result.ok).toBe(true);
  if (!result.ok) return;
  expect(result.aliases).toHaveLength(2);
  expect(result.aliases[0]).toEqual(alias);
  expect(result.aliases[1]).toEqual({ id: result.id, label: "Disque", command: "df -h" });
  expect(result.id).not.toBe(alias.id);
});

test("appendAlias applies the Commands tab rules", () => {
  expect(appendAlias([], " ", "uptime")).toEqual({ ok: false, problem: "alias_label_empty" });
  expect(appendAlias([], "x", "")).toEqual({ ok: false, problem: "alias_command_empty" });
  expect(appendAlias([], "x", "sudo reboot")).toEqual({ ok: false, problem: "alias_command_sudo" });
  expect(appendAlias([], "x", "a\nb")).toEqual({ ok: false, problem: "alias_command_multi_line" });
  const full = Array.from({ length: MAX_ALIASES }, (_, i) => ({ id: `a${i}`, label: `A${i}`, command: "uptime" }));
  expect(appendAlias(full, "x", "df -h")).toEqual({ ok: false, problem: "alias_too_many" });
});

test("aliasForCommand finds an alias running the same command", () => {
  expect(aliasForCommand([alias], " uptime ")).toEqual(alias);
  expect(aliasForCommand([alias], "df -h")).toBeNull();
  expect(aliasForCommand([alias], "  ")).toBeNull();
});

test("updateAlias keeps id and position and applies the same rules", () => {
  const other: CommandAlias = { id: "disk", label: "Disque", command: "df -h" };
  const result = updateAlias([alias, other], "status", " Charge ", " uptime -p ");
  expect(result).toEqual({ ok: true, aliases: [{ id: "status", label: "Charge", command: "uptime -p" }, other] });
  expect(updateAlias([alias], "status", "x", "sudo reboot")).toEqual({ ok: false, problem: "alias_command_sudo" });
  expect(updateAlias([alias], "status", "", "uptime")).toEqual({ ok: false, problem: "alias_label_empty" });
  expect(updateAlias([alias], "missing", "x", "uptime")).toEqual({ ok: false, problem: "alias_not_found" });
});

test("removeAlias drops only the matching alias", () => {
  const other: CommandAlias = { id: "disk", label: "Disque", command: "df -h" };
  expect(removeAlias([alias, other], "status")).toEqual([other]);
  expect(removeAlias([alias, other], "missing")).toEqual([alias, other]);
});
