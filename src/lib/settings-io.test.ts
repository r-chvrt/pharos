import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { settingsIoErrorMessage } from "./backend";

test("settings import and export errors become sentences", () => {
  expect(settingsIoErrorMessage("import_too_large")).toContain("1 Mio");
  expect(settingsIoErrorMessage("import_invalid: ligne 3 : valeur JSON attendue")).toBe(
    "Fichier invalide : ligne 3 : valeur JSON attendue",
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
