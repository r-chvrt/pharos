import { beforeEach, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { applyLanguage } from "./locale";
import {
  commandProblem,
  connectBlocker,
  formatDuration,
  multiExecErrorMessage,
  needsShellConfigHint,
  readLoadShellConfig,
  selectableServers,
  summarize,
  writeLoadShellConfig,
  type ServerOutcome,
  failedServerIds,
  retryPlan,
} from "./multi-exec";
import type { SshServerConfig } from "./types";


beforeEach(() => applyLanguage("fr"));

const server = (id: string, username: string): SshServerConfig => ({
  id,
  label: id,
  host: `${id}.example`,
  prometheusLabel: null,
  port: 22,
  username,
  authMethod: "key",
  keyPath: null,
  hostKeyFingerprint: null,
  hasSecret: false,
  sftpRoots: [],
  keepaliveSec: 30,
  allowRoot: false,
  skipRootConfirm: false,
  allowWrites: false,
});

const outcome = (serverId: string, status: ServerOutcome["status"]): ServerOutcome => ({
  serverId,
  status,
  exitStatus: status === "ok" ? 0 : null,
  output: "",
  truncated: false,
  durationMs: 10,
});

describe("commandProblem", () => {
  test("accepts a single-line command", () => {
    expect(commandProblem("  df -h | tail -n 3 ")).toBeNull();
    expect(commandProblem("grep sudoers /etc/group")).toBeNull();
  });

  test("refuses what the backend refuses", () => {
    expect(commandProblem("   ")).toContain("Saisis");
    expect(commandProblem("ls\nrm x")).toContain("Une seule ligne");
    expect(commandProblem("x".repeat(4097))).toContain("trop longue");
    for (const cmd of ["sudo ls", "ls; sudo reboot", "echo x|sudo tee y", "/usr/bin/sudo id"]) {
      expect(commandProblem(cmd)).toContain("sudo");
    }
  });
});

test("root servers are not offered by default", () => {
  const ids = selectableServers([server("arcturus", "deploy"), server("box", "root")]).map((s) => s.id);
  expect(ids).toEqual(["arcturus"]);
});

test("root servers need the setting and the full root policy", () => {
  const ready = { ...server("box", "root"), allowRoot: true, authMethod: "key" as const, hostKeyFingerprint: "SHA256:abc" };
  const ids = (allow: boolean, ...list: ReturnType<typeof server>[]) =>
    selectableServers([server("arcturus", "deploy"), ...list], allow).map((s) => s.id);
  expect(ids(true, ready)).toEqual(["arcturus", "box"]);
  expect(ids(false, ready)).toEqual(["arcturus"]);
  expect(ids(true, { ...ready, allowRoot: false })).toEqual(["arcturus"]);
  expect(ids(true, { ...ready, authMethod: "password" })).toEqual(["arcturus"]);
  expect(ids(true, { ...ready, hostKeyFingerprint: null })).toEqual(["arcturus"]);
});

test("root without an open terminal needs the skip-confirmation option", () => {
  const ready = { ...server("box", "root"), allowRoot: true, hostKeyFingerprint: "SHA256:abc" };
  expect(connectBlocker(ready)).toContain("ouvre d'abord le terminal");
  expect(connectBlocker({ ...ready, skipRootConfirm: true })).toBeNull();
});

test("the backend gates root on the setting, the root policy and the audit", () => {
  const ssh = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/ssh.rs"), "utf8");
  const body = ssh.slice(ssh.indexOf("pub async fn ssh_multi_exec"));
  expect(body).toContain("cfg.multi_exec_allow_root");
  expect(body).toContain("multi_exec::root_allowed(&server, allow_root_setting)");
  const source = ssh.slice(ssh.indexOf("fn multi_exec_source"));
  const fn = source.slice(0, source.indexOf("\n}\n"));
  expect(fn).toContain("!server.skip_root_confirm");
  expect(fn).toContain('audit(app, "root_multi_exec", &server)');
  expect(fn).not.toMatch(/log::|println!|eprintln!|tracing::/);
});

test("summary and durations", () => {
  expect(summarize([outcome("a", "ok"), outcome("b", "timeout"), outcome("c", "ok")])).toBe("2/3 OK");
  expect(formatDuration(420)).toBe("420 ms");
  expect(formatDuration(1530)).toBe("1,5 s");
});

test("backend error codes become sentences", () => {
  expect(multiExecErrorMessage("sudo_refused")).toContain("Exécuter avec sudo");
  expect(multiExecErrorMessage("not_in_sudo_group")).toContain("groupe sudo");
  expect(multiExecErrorMessage(new Error("no_target"))).toBe("Choisis au moins un serveur.");
  expect(multiExecErrorMessage("autre")).toBe("autre");
});

test("the backend registers one multi-server command, limited to the console window", () => {
  const ssh = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/ssh.rs"), "utf8");
  const body = ssh.slice(ssh.indexOf("pub async fn ssh_multi_exec"));
  expect(body.slice(0, body.indexOf("validate_command"))).toContain("require_full(&window)?");
});

test("the sudo command never keeps the password", () => {
  const ssh = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/ssh.rs"), "utf8");
  const body = ssh.slice(ssh.indexOf("pub async fn ssh_sudo_exec"));
  const fn = body.slice(0, body.indexOf("\n}\n"));
  expect(fn).toContain("require_full(&window)");
  expect(fn).toContain("fill(0)");
  expect(fn).not.toMatch(/log::|println!|eprintln!|tracing::/);
});

test("a server without terminal needs a pinned key and, with password auth, a stored password", () => {
  const pinned = { ...server("arcturus", "deploy"), hostKeyFingerprint: "SHA256:abc" };
  expect(connectBlocker(server("arcturus", "deploy"))).toContain("empreinte");
  expect(connectBlocker(pinned)).toBeNull();
  expect(connectBlocker({ ...pinned, authMethod: "password", hasSecret: false })).toContain("mot de passe");
  expect(connectBlocker({ ...pinned, authMethod: "password", hasSecret: true })).toBeNull();
});

describe("shell configuration option", () => {
  const outcome = (exitStatus: number | null): ServerOutcome => ({
    serverId: "srv-alpha",
    status: exitStatus === 0 ? "ok" : "error",
    exitStatus,
    output: "",
    truncated: false,
    durationMs: 10,
  });

  test("hints at the option only for a command not found without it", () => {
    expect(needsShellConfigHint([outcome(0), outcome(127)], false)).toBe(true);
    expect(needsShellConfigHint([outcome(127)], true)).toBe(false);
    expect(needsShellConfigHint([outcome(1), outcome(null)], false)).toBe(false);
  });

  test("is remembered, off by default", () => {
    const data = new Map<string, string>();
    const storage = { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v) };
    expect(readLoadShellConfig(storage)).toBe(false);
    writeLoadShellConfig(true, storage);
    expect(readLoadShellConfig(storage)).toBe(true);
    writeLoadShellConfig(false, storage);
    expect(readLoadShellConfig(storage)).toBe(false);
  });
});

describe("retry on failed servers", () => {
  const outcome = (serverId: string, status: ServerOutcome["status"], exitStatus: number | null = null): ServerOutcome => ({
    serverId,
    status,
    exitStatus,
    output: "",
    truncated: false,
    durationMs: 10,
  });
  const outcomes = [
    outcome("ok-1", "ok", 0),
    outcome("exit-1", "error", 1),
    outcome("slow", "timeout"),
    outcome("down", "unavailable"),
    outcome("root", "root_refused"),
    outcome("auth", "auth_failed"),
  ];

  test("every status other than ok counts as a failure", () => {
    expect(failedServerIds(outcomes)).toEqual(["exit-1", "slow", "down", "root", "auth"]);
    expect(failedServerIds([outcome("a", "ok", 0)])).toEqual([]);
  });

  test("only failed servers that can still be sent the command are retried", () => {
    expect(retryPlan(outcomes, ["ok-1", "exit-1", "slow", "down", "auth"])).toEqual({
      retry: ["exit-1", "slow", "down", "auth"],
      skipped: ["root"],
    });
  });

  test("a successful server is never retried, even when sendable", () => {
    expect(retryPlan([outcome("ok-1", "ok", 0)], ["ok-1"])).toEqual({ retry: [], skipped: [] });
  });
});
