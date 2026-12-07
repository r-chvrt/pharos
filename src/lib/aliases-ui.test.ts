import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { filterAliases } from "./aliases";
import type { CommandAlias } from "./types";

const sample: CommandAlias[] = [
  { id: "uptime", label: "Uptime", command: "uptime -p" },
  { id: "disque", label: "Espace disque", command: "df -h /" },
  { id: "journal", label: "Journaux système", command: "journalctl -n 20 --no-pager" },
];

describe("filterAliases", () => {
  test("sorts in French and filters on label or command ignoring case and accents", () => {
    expect(filterAliases(sample, "").map((a) => a.id)).toEqual(["disque", "journal", "uptime"]);
    expect(filterAliases(sample, "systeme").map((a) => a.id)).toEqual(["journal"]);
    expect(filterAliases(sample, "DF -H").map((a) => a.id)).toEqual(["disque"]);
    expect(filterAliases(sample, "inexistant")).toEqual([]);
    expect(filterAliases([], "uptime")).toEqual([]);
  });
});

describe("CommandView integration, dialogs and accessibility", () => {
  const fullApp = readFileSync(resolve(import.meta.dir, "../components/FullApp.svelte"), "utf8");
  const commandView = readFileSync(resolve(import.meta.dir, "../components/CommandView.svelte"), "utf8");
  const multiExecView = readFileSync(resolve(import.meta.dir, "../components/MultiExecView.svelte"), "utf8");
  const resultsView = readFileSync(resolve(import.meta.dir, "../components/MultiExecResults.svelte"), "utf8");

  test("FullApp mounts the Commande tab between Fichiers and Docker", () => {
    const filesIdx = fullApp.indexOf('toolTab("files", t("full.tabFiles"))');
    const commandsIdx = fullApp.indexOf('toolTab("commands", t("full.tabCommands"))');
    const dockerIdx = fullApp.indexOf('toolTab("docker", t("full.tabDocker"))');
    expect(filesIdx).toBeGreaterThan(-1);
    expect(commandsIdx).toBeGreaterThan(filesIdx);
    expect(dockerIdx).toBeGreaterThan(commandsIdx);
    expect(fullApp).toContain("aliases={config.commandAliases}");
  });

  test("CommandView and MultiExecView share ServerTargetSelector, MultiExecResults and multiExecApi", () => {
    for (const src of [commandView, multiExecView]) {
      expect(src).toContain('import ServerTargetSelector from "./ServerTargetSelector.svelte"');
      expect(src).toContain('import MultiExecResults from "./MultiExecResults.svelte"');
      expect(src).toContain("multiExecApi.run(");
    }
  });

  test("MultiExecResults places aria-live only on the summary heading", () => {
    expect(resultsView).not.toMatch(/<section[^>]*aria-live=/);
    expect(resultsView).toMatch(/<h2[^>]*aria-live="polite"/);
  });

  test("CommandView uses native modal dialogs, focuses Cancel on delete, and restores focus to a live target", () => {
    expect(commandView).toContain("<dialog");
    expect(commandView).toContain("editorDialog.showModal()");
    expect(commandView).toContain("deleteDialog.showModal()");
    expect(commandView).toContain("cancelDeleteBtn?.focus()");
    expect(commandView).toContain("returnEl?.isConnected");
    expect(commandView).toContain("newAliasBtn?.focus()");
    expect(commandView).toContain("config.json");
    expect(commandView).toContain('t("aliases.emptyTitle")');
  });
});
