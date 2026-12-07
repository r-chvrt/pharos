import { beforeAll, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { settingsIoErrorMessage } from "./backend";
import { applyLanguage } from "./locale";

// These assertions check the French texts.
beforeAll(() => applyLanguage("fr"));
import { fr } from "./i18n/fr";

test("settings import and export errors become sentences", () => {
  expect(settingsIoErrorMessage("import_unreadable")).toContain("illisible");
  expect(settingsIoErrorMessage("import_too_large")).toContain("1 Mio");
  expect(settingsIoErrorMessage("import_invalid: line 3: expected value")).toBe(
    "Fichier invalide. (line 3: expected value)",
  );
  expect(settingsIoErrorMessage(new Error("export_failed"))).toContain("Export impossible");
  expect(settingsIoErrorMessage("autre")).toBe("autre");
});

test("both commands are registered and limited to the console window", () => {
  const lib = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/lib.rs"), "utf8");
  expect(lib).toContain("settings_io::export_settings");
  expect(lib).toContain("settings_io::import_settings");
  const io = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/settings_io.rs"), "utf8");
  expect(io.match(/require_full\(&window\)\?/g)?.length).toBe(2);
  expect(io).not.toMatch(/\blog::|println!|eprintln!|tracing::/);
});

test("SettingsImportExport wires exportSettings, importSettings, skippedRootServers and no-secret notice", () => {
  const view = readFileSync(resolve(import.meta.dir, "../components/SettingsImportExport.svelte"), "utf8");
  const panel = readFileSync(resolve(import.meta.dir, "../components/SettingsPanel.svelte"), "utf8");
  expect(view).toContain("exportSettings(exportScope, exportFormat)");
  expect(view).toContain("importSettings(importScope, importMode)");
  expect(view).toContain("skippedRootServers");
  expect(view).toContain('t("settings.importExport.hint")');
  expect(fr.settings.importExport.hint).toContain("Aucun secret ni clé SSH");
  expect(view).toContain('t("settings.importExport.replaceWarning")');
  expect(fr.settings.importExport.replaceWarning).toContain("Remplacer supprime aussi");
  expect(panel).toContain("<SettingsImportExport {onConfigSaved} />");
});
