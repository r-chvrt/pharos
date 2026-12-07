import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

describe("SettingsPanel organization", () => {
  const panel = readFileSync(resolve(import.meta.dir, "../components/SettingsPanel.svelte"), "utf8");

  test("moves Transfers into General and groups root options under Security", () => {
    expect(panel).not.toContain('{ id: "transfers"');
    const generalIdx = panel.indexOf('<h2>{t("settings.general.title")}</h2>');
    const securityIdx = panel.indexOf('<legend>{t("settings.general.securityLegend")}</legend>');
    const transfersIdx = panel.indexOf('<h2>{t("settings.general.transfersTitle")}</h2>');
    expect(generalIdx).toBeGreaterThan(-1);
    expect(securityIdx).toBeGreaterThan(generalIdx);
    expect(transfersIdx).toBeGreaterThan(securityIdx);
    expect(panel).toContain("dockerAllowRoot");
    expect(panel).toContain("multiExecAllowRoot");
  });

  test("disables widget sub-options when the widget is off", () => {
    expect(panel).toContain('<span>{t("settings.widget.enable")}</span>');
    expect(panel).toContain('<fieldset class="widget-options" disabled={!config.widget.enabled}>');
  });
});
