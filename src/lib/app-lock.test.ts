import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { AUTO_LOCK_CHOICES, newPasswordProblem, readAutoLockMinutes, shouldAutoLock, writeAutoLockMinutes } from "./app-lock";

describe("console lock", () => {
  test("auto-lock fires only after the chosen inactivity, never at 0", () => {
    expect(shouldAutoLock(0, 4 * 60_000, 5)).toBe(false);
    expect(shouldAutoLock(0, 5 * 60_000, 5)).toBe(true);
    expect(shouldAutoLock(0, 10 ** 9, 0)).toBe(false);
  });

  test("auto-lock delay is remembered and limited to the offered choices", () => {
    const data = new Map<string, string>();
    const storage = { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v) };
    expect(readAutoLockMinutes(storage)).toBe(0);
    writeAutoLockMinutes(15, storage);
    expect(readAutoLockMinutes(storage)).toBe(15);
    writeAutoLockMinutes(7, storage);
    expect(readAutoLockMinutes(storage)).toBe(0);
  });

  test("offers the same delays as the backend", () => {
    const rust = readFileSync(resolve(import.meta.dir, "../../crates/pharos-core/src/app_lock.rs"), "utf8");
    expect(rust).toContain(`AUTO_LOCK_CHOICES: [u32; ${AUTO_LOCK_CHOICES.length}] = [${AUTO_LOCK_CHOICES.join(", ")}];`);
  });

  test("new passwords: 8 characters minimum and confirmed", () => {
    expect(newPasswordProblem("short", "short")).toBe("settings.security.minLength");
    expect(newPasswordProblem("éééééééé", "éééééééé")).toBeNull();
    expect(newPasswordProblem("long enough", "long enougH")).toBe("settings.security.mismatch");
  });

  test("the console is inert behind the lock screen", () => {
    const app = readFileSync(resolve(import.meta.dir, "../components/FullApp.svelte"), "utf8");
    expect(app).toContain('<div class="full-shell" inert={lock.locked}');
    expect(app).toContain("<LockScreen onunlocked=");
  });
});
