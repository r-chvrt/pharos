import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const panel = readFileSync(resolve(import.meta.dir, "../components/SettingsPanel.svelte"), "utf8");

test("each settings domain has a tab and its own panel", () => {
  const sections = {
    general: "language.label",
    servers: "<SshConfigImport",
    monitoring: "thresholds-grid",
    terminal: "<TerminalSettings",
    transfers: "settings.general.simultaneousTransfers",
    appearance: "<AppearanceSettings",
    security: "<AppLockSettings",
    companion: "settings.widget.enable",
    backup: "<SettingsImportExport",
  };
  for (const [id, marker] of Object.entries(sections)) {
    expect(panel.includes(`{ id: "${id}"`)).toBe(true);
    const start = panel.indexOf(`category === "${id}"}`);
    expect(start).toBeGreaterThan(-1);
    expect(panel.slice(start).split("{:else if category")[0].includes(marker)).toBe(true);
  }
  expect(panel.includes('disabled={!config.widget.enabled}')).toBe(true);
  expect(panel.includes("setNodeAlerts(")).toBe(true);
  expect(panel.includes("serverForNode(")).toBe(true);
});
