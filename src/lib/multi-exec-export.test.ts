import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { applyLanguage } from "./locale";
import type { ServerOutcome } from "./multi-exec";
import { defaultMultiExecExportFilename, formatMultiExecExport } from "./multi-exec-export";
import type { SshServerConfig } from "./types";

const SERVERS: SshServerConfig[] = [
  {
    id: "srv-1",
    label: "web-01",
    host: "192.0.2.10",
    port: 22,
    username: "ops",
    authMethod: "key",
    keyPath: null,
    hasSecret: false,
    allowRoot: false,
    skipRootConfirm: false,
    hostKeyFingerprint: "SHA256:abc",
    keepaliveSec: 30,
    sftpRoots: [],
    allowWrites: false,
    prometheusLabel: null,
  },
  {
    id: "srv-2",
    label: "db-01",
    host: "192.0.2.20",
    port: 22,
    username: "ops",
    authMethod: "key",
    keyPath: null,
    hasSecret: false,
    allowRoot: false,
    skipRootConfirm: false,
    hostKeyFingerprint: "SHA256:def",
    keepaliveSec: 30,
    sftpRoots: [],
    allowWrites: false,
    prometheusLabel: null,
  },
];

describe("multi-exec export", () => {
  test("formats header, review notice, ok and failed servers clearly", () => {
    applyLanguage("fr");
    const outcomes: ServerOutcome[] = [
      {
        serverId: "srv-1",
        status: "ok",
        exitStatus: 0,
        output: "up 12 days\n",
        truncated: false,
        durationMs: 240,
      },
      {
        serverId: "srv-2",
        status: "error",
        exitStatus: 2,
        output: "permission denied\n",
        truncated: true,
        durationMs: 1450,
      },
      {
        serverId: "srv-unknown",
        status: "timeout",
        exitStatus: null,
        output: "",
        truncated: false,
        durationMs: 30000,
      },
    ];

    const text = formatMultiExecExport({
      command: "uptime",
      outcomes,
      servers: SERVERS,
      generatedAt: new Date("2026-12-07T18:30:00Z"),
    });

    expect(text).toContain("Commande : uptime");
    expect(text).toContain("1/3 OK (2 échecs)");
    expect(text).toContain("Relis les sorties avant de les partager");
    expect(text).toContain("=== web-01 — OK — code 0 — 240 ms ===");
    expect(text).toContain("up 12 days");
    expect(text).toContain("=== db-01 — [ÉCHEC] — Erreur — code 2 —");
    expect(text).toContain("[Sortie tronquée : dernières lignes seulement.]");
    expect(text).toContain("permission denied");
    expect(text).toContain("=== srv-unknown — [ÉCHEC] — Délai dépassé —");
    expect(text).toContain("Aucune sortie.");
    expect(text.endsWith("\n")).toBe(true);
  });

  test("omits failure tag and failure count when every server succeeded", () => {
    applyLanguage("en");
    const outcomes: ServerOutcome[] = [
      {
        serverId: "srv-1",
        status: "ok",
        exitStatus: 0,
        output: "ok",
        truncated: false,
        durationMs: 100,
      },
    ];
    const text = formatMultiExecExport({
      command: "uname -a",
      outcomes,
      servers: SERVERS,
      generatedAt: new Date("2026-12-07T18:30:00Z"),
    });
    expect(text).toContain("Summary: 1/1 OK\n");
    expect(text).not.toContain("[FAILED]");
    expect(text).toContain("Review the output before sharing");
  });

  test("generates a safe timestamped .txt filename", () => {
    const name = defaultMultiExecExportFilename(new Date(2026, 11, 7, 9, 5, 4));
    expect(name).toBe("pharos-command-20261207-090504.txt");
  });

  test("export_multi_exec_results command is registered and restricted to the console window", () => {
    const lib = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/lib.rs"), "utf8");
    const mod = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/multi_exec_export.rs"), "utf8");
    expect(lib).toContain("multi_exec_export::export_multi_exec_results");
    expect(mod).toContain("pub async fn export_multi_exec_results");
    const fnStart = mod.indexOf("pub async fn export_multi_exec_results");
    expect(mod.slice(fnStart, fnStart + 600)).toContain("require_full(&window)?");
  });
});
