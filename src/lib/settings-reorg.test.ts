import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

describe("SettingsPanel organization", () => {
  const panel = readFileSync(resolve(import.meta.dir, "../components/SettingsPanel.svelte"), "utf8");
  const tabOrder = ["general", "servers", "monitoring", "terminal"].map((id) => panel.indexOf(`{ id: "${id}"`));

  test("has four tabs: General, SSH servers, Monitoring, Terminal & files", () => {
    expect(tabOrder.every((index) => index > -1)).toBe(true);
    expect([...tabOrder].sort((a, b) => a - b)).toEqual(tabOrder);
    for (const gone of ["sources", "widget", "appearance"]) expect(panel).not.toContain(`{ id: "${gone}"`);
  });

  test("General holds language, appearance, security and import/export, in that order", () => {
    const general = panel.slice(panel.indexOf("  {:else}\n  <div class=\"section-block\">"));
    const order = [
      'h2>{t("settings.general.title")}</h2>',
      "<AppearanceSettings />",
      '<h2>{t("settings.security.title")}</h2>',
      "<SettingsImportExport",
    ].map((marker) => general.indexOf(marker));
    expect(order.every((index) => index > -1)).toBe(true);
    expect([...order].sort((a, b) => a - b)).toEqual(order);
    expect(general).toContain("dockerAllowRoot");
    expect(general).toContain("multiExecAllowRoot");
    expect(general).not.toContain("thresholds-grid");
  });

  test("Monitoring groups the collector, thresholds, widget and per-server alerts", () => {
    const start = panel.indexOf('{:else if category === "monitoring"}');
    const monitoring = panel.slice(start, panel.indexOf('{:else if category === "terminal"}'));
    for (const marker of [
      'settings.monitoring.collectorTitle',
      'class="thresholds-grid"',
      '<span>{t("settings.widget.enable")}</span>',
      '<fieldset class="widget-options" disabled={!config.widget.enabled}>',
      "setNodeAlerts(",
      "serverForNode(",
    ]) expect(monitoring).toContain(marker);
  });

  test("Terminal & files holds the SFTP transfers", () => {
    const terminal = panel.slice(panel.indexOf('{:else if category === "terminal"}'));
    expect(terminal.indexOf("settings.general.transfersTitle")).toBeLessThan(terminal.indexOf("{:else}"));
  });
});
