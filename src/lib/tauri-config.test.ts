import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

interface TauriWindowConf {
  label: string;
  create?: boolean;
}

describe("tauri.conf.json window initialization", () => {
  test("all configured windows disable auto-creation so AppState is managed first", () => {
    const confPath = resolve(import.meta.dir, "../../src-tauri/tauri.conf.json");
    const parsed = JSON.parse(readFileSync(confPath, "utf8")) as {
      app: { windows: TauriWindowConf[] };
    };

    expect(parsed.app.windows.length).toBeGreaterThanOrEqual(2);
    for (const win of parsed.app.windows) {
      expect(win.create).toBe(false);
    }
  });

  test("full window is a normal hidden taskbar window opened on demand", () => {
    const confPath = resolve(import.meta.dir, "../../src-tauri/tauri.conf.json");
    const parsed = JSON.parse(readFileSync(confPath, "utf8")) as {
      app: { windows: Array<Record<string, unknown>> };
    };
    const full = parsed.app.windows.find((w) => w.label === "full");
    expect(full).toMatchObject({
      url: "index.html?view=full",
      width: 1280,
      height: 800,
      minWidth: 960,
      minHeight: 600,
      resizable: true,
      visible: false,
      decorations: false,
      skipTaskbar: false,
      create: false,
    });
    expect(full?.alwaysOnTop).toBeUndefined();
    const capPath = resolve(import.meta.dir, "../../src-tauri/capabilities/default.json");
    const cap = JSON.parse(readFileSync(capPath, "utf8")) as { windows: string[] };
    expect(cap.windows).toContain("full");

    // The full window draws its own title bar, so the three buttons need their permissions.
    const controlsPath = resolve(import.meta.dir, "../../src-tauri/capabilities/full-window.json");
    const controls = JSON.parse(readFileSync(controlsPath, "utf8")) as {
      windows: string[];
      permissions: string[];
    };
    expect(controls.windows).toEqual(["full"]);
    for (const permission of [
      "core:window:allow-minimize",
      "core:window:allow-toggle-maximize",
      "core:window:allow-close",
      "core:window:allow-start-resize-dragging",
    ]) {
      expect(controls.permissions).toContain(permission);
    }
  });

  test("CSP explicitly allows Tauri v2 IPC connect-src origins", () => {
    const confPath = resolve(import.meta.dir, "../../src-tauri/tauri.conf.json");
    const parsed = JSON.parse(readFileSync(confPath, "utf8")) as {
      app: { security?: { csp?: string } };
    };

    const csp = parsed.app.security?.csp ?? "";
    expect(csp).toContain("connect-src");
    expect(csp).toContain("ipc:");
    expect(csp).toContain("http://ipc.localhost");
  });
});

describe("application version", () => {
  test("package.json, tauri.conf.json and Cargo.toml files carry the same version", () => {
    const read = (path: string) => readFileSync(resolve(import.meta.dir, "../..", path), "utf8");
    const pkg = (JSON.parse(read("package.json")) as { version: string }).version;
    const tauri = (JSON.parse(read("src-tauri/tauri.conf.json")) as { version: string }).version;
    const cargo = /^version = "([^"]+)"/m.exec(read("src-tauri/Cargo.toml"))?.[1];
    const coreCargo = /^version = "([^"]+)"/m.exec(read("crates/pharos-core/Cargo.toml"))?.[1];
    expect(pkg).toMatch(/^\d+\.\d+\.\d+$/);
    // Tauri accepts either a literal version or a path to package.json.
    expect(tauri === "../package.json" ? pkg : tauri).toBe(pkg);
    expect(cargo).toBe(pkg);
    expect(coreCargo).toBe(pkg);
  });
});
