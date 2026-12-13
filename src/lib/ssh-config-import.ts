// Assistant helpers for user-confirmed import from ~/.ssh/config (#23).
// Never imports automatically and never copies secrets into configuration.

import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./backend";
import type { SshServerConfig, SshServerInput } from "./types";

export interface SshConfigCandidate {
  alias: string;
  host: string;
  port: number;
  username: string | null;
  keyPath: string | null;
  isRoot: boolean;
}

export interface SshConfigScan {
  found: boolean;
  candidates: SshConfigCandidate[];
  skippedWildcards: number;
}

const PREVIEW_SCAN: SshConfigScan = {
  found: true,
  skippedWildcards: 1,
  candidates: [
    {
      alias: "app-prod",
      host: "203.0.113.10",
      port: 22,
      username: "deploy",
      keyPath: "id_ed25519",
      isRoot: false,
    },
    {
      alias: "db-staging",
      host: "198.51.100.20",
      port: 2222,
      username: "ops",
      keyPath: null,
      isRoot: false,
    },
  ],
};

/** Reads candidate server sheets from `~/.ssh/config` via the backend. */
export async function readSshConfigCandidates(): Promise<SshConfigScan> {
  if (!isTauriRuntime()) return PREVIEW_SCAN;
  return invoke<SshConfigScan>("read_ssh_config_candidates");
}

/** True when a server with the same host, port and username already exists. */
export function isDuplicateCandidate(
  candidate: SshConfigCandidate,
  username: string,
  existing: readonly Pick<SshServerConfig, "host" | "port" | "username">[],
): boolean {
  const host = candidate.host.trim().toLowerCase();
  const user = username.trim();
  return existing.some(
    (s) => s.host.trim().toLowerCase() === host && s.port === candidate.port && s.username.trim() === user,
  );
}

/**
 * Converts a confirmed candidate into a safe new-server input.
 * Secrets are never populated here; `allowRoot` and `allowWrites` stay off.
 */
export function candidateToServerInput(
  candidate: SshConfigCandidate,
  usernameOverride?: string,
): SshServerInput {
  const username = (usernameOverride ?? candidate.username ?? "").trim();
  return {
    id: null,
    label: candidate.alias.trim() || candidate.host.trim(),
    host: candidate.host.trim(),
    prometheusLabel: null,
    port: candidate.port,
    username,
    authMethod: candidate.keyPath ? "key" : "password",
    keyPath: candidate.keyPath,
    hostKeyFingerprint: null,
    secret: null,
    clearSecret: false,
    sftpRoots: null,
    keepaliveSec: 30,
    allowRoot: false,
    skipRootConfirm: false,
    allowWrites: false,
  };
}
