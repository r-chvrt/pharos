import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  candidateToServerInput,
  isDuplicateCandidate,
  type SshConfigCandidate,
} from "./ssh-config-import";

const sample: SshConfigCandidate = {
  alias: "prod-web",
  host: "203.0.113.10",
  port: 2222,
  username: "deploy",
  keyPath: "id_ed25519",
  isRoot: false,
};

describe("ssh config import helpers", () => {
  test("detects already configured servers by host, port and username", () => {
    const existing = [{ host: "203.0.113.10", port: 2222, username: "deploy" }];
    expect(isDuplicateCandidate(sample, "deploy", existing)).toBe(true);
    expect(isDuplicateCandidate(sample, "other", existing)).toBe(false);
    expect(isDuplicateCandidate({ ...sample, port: 22 }, "deploy", existing)).toBe(false);
  });

  test("builds safe server inputs with no secrets, no root opt-in and no upload opt-in", () => {
    const input = candidateToServerInput(sample);
    expect(input.id).toBeNull();
    expect(input.label).toBe("prod-web");
    expect(input.host).toBe("203.0.113.10");
    expect(input.port).toBe(2222);
    expect(input.username).toBe("deploy");
    expect(input.authMethod).toBe("key");
    expect(input.keyPath).toBe("id_ed25519");
    expect(input.secret).toBeNull();
    expect(input.allowRoot).toBe(false);
    expect(input.skipRootConfirm).toBe(false);
    expect(input.allowWrites).toBe(false);

    const noKey = candidateToServerInput({ ...sample, keyPath: null, username: null }, "alice");
    expect(noKey.authMethod).toBe("password");
    expect(noKey.username).toBe("alice");
    expect(noKey.allowRoot).toBe(false);
  });

  test("read_ssh_config_candidates is registered and restricted to the full window", () => {
    const lib = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/lib.rs"), "utf8");
    expect(lib).toContain("ssh::read_ssh_config_candidates");

    const ssh = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/ssh.rs"), "utf8");
    const fnStart = ssh.indexOf("pub fn read_ssh_config_candidates");
    expect(fnStart).toBeGreaterThan(-1);
    const body = ssh.slice(fnStart, fnStart + 450);
    expect(body).toContain("require_full(&window)");
    expect(body).toContain("read_ssh_config_from_dir");
  });
});
