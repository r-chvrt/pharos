import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

const ssh = readFileSync(new URL("../../src-tauri/src/ssh.rs", import.meta.url), "utf8");

// Opening the window is what shows the lock screen: it must work while locked.
const ALLOWED = ["open_full_window"];

test("every console command of ssh.rs checks the console lock", () => {
  const commands = ssh.split("#[tauri::command]").slice(1).map((block) => {
    const body = block.slice(0, block.indexOf("\n}\n"));
    return { name: /pub (?:async )?fn (\w+)/.exec(body)?.[1] ?? "?", guarded: body.includes("require_full(&window)") };
  });
  expect(commands.length).toBeGreaterThan(10);
  expect(commands.filter((c) => !c.guarded && !ALLOWED.includes(c.name)).map((c) => c.name)).toEqual([]);
});
