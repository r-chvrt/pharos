import { beforeEach, describe, expect, test } from "bun:test";
import { applyLanguage } from "./locale";
import {
  linkState,
  needsChangeReview,
  INITIAL_TAB,
  base64ToBytes,
  countdownRemaining,
  bytesToBase64,
  emptyForm,
  encodeInput,
  formFromServer,
  formToInput,
  inputWriter,
  jumpCandidates,
  moveJump,
  MAX_JUMPS,
  needsRootConfirmation,
  reduceTab,
  sshChangeAlert,
  sshChangeSummary,
  statusLabel,
  toErrorView,
  validateForm,
  type SessionEvent,
  type TabState,
} from "./ssh";
import type { SshServerConfig } from "./types";
import { errorText } from "./errors";

beforeEach(() => applyLanguage("fr"));

const base = { sessionId: 1, serverId: "zephyr" };

function run(events: SessionEvent[]): TabState {
  return events.reduce(reduceTab, INITIAL_TAB);
}

describe("terminal tab state", () => {
  test("connecting → connected → closed with exit code", () => {
    const tab = run([
      { ...base, type: "state", state: "connecting" },
      { ...base, type: "state", state: "connected" },
      { ...base, type: "output", data: "JCA=" },
      { ...base, type: "exit", exitStatus: 0 },
      { ...base, type: "state", state: "closed" },
    ]);
    expect(tab.status).toBe("closed");
    expect(statusLabel(tab)).toBe("Session terminée (code 0)");
  });

  test("an error stays visible after the session closes", () => {
    const error = {
      code: "host_key_mismatch",
      message: "Empreinte différente !",
      fingerprint: "SHA256:new",
      expected: "SHA256:old",
    };
    const tab = run([
      { ...base, type: "state", state: "connecting" },
      { ...base, type: "error", error },
      { ...base, type: "state", state: "closed" },
    ]);
    expect(tab.status).toBe("error");
    expect(tab.error).toEqual(error);
  });

  test("reconnecting clears the previous error", () => {
    const tab = run([
      { ...base, type: "error", error: toErrorView("boom") },
      { ...base, type: "state", state: "connecting" },
    ]);
    expect(tab).toEqual({ status: "connecting", error: null, exitStatus: null });
    expect(statusLabel(INITIAL_TAB)).toBe("Non connecté");
  });
});

describe("terminal bytes", () => {
  test("base64 round-trips non-UTF-8 bytes", () => {
    const bytes = new Uint8Array([0, 0xff, 0x1b, 0x5b, 0xc3]);
    expect(base64ToBytes(bytesToBase64(bytes))).toEqual(bytes);
  });

  test("input is UTF-8 encoded, including control keys", () => {
    expect(base64ToBytes(encodeInput("é\u0003"))).toEqual(new Uint8Array([0xc3, 0xa9, 0x03]));
  });

  test("large chunks do not overflow the call stack", () => {
    const big = new Uint8Array(200_000).fill(65);
    expect(base64ToBytes(bytesToBase64(big)).length).toBe(200_000);
  });
});

describe("root guard rails", () => {
  const root = {
    ...emptyForm(),
    label: "Zephyr",
    host: "203.0.113.10",
    username: "root",
    keyPath: "id_ed25519",
  };

  test("root is refused without the switch, and only with a key", () => {
    expect(validateForm(root)?.message).toContain("root refusée");
    expect(validateForm({ ...root, allowRoot: true })).toBeNull();
    expect(validateForm({ ...root, allowRoot: true, authMethod: "password" })?.message).toContain("clé uniquement");
    expect(formToInput({ ...root, allowRoot: true }).allowRoot).toBe(true);
    expect(formToInput({ ...root, username: "alice", allowRoot: true }).allowRoot).toBe(false);
  });

  test("skipping the confirmation only applies to an allowed root login", () => {
    expect(emptyForm().skipRootConfirm).toBe(false);
    expect(formToInput({ ...root, allowRoot: true, skipRootConfirm: true }).skipRootConfirm).toBe(true);
    // Turning the root switch off resets the option.
    expect(formToInput({ ...root, allowRoot: false, skipRootConfirm: true }).skipRootConfirm).toBe(false);
    // A non-root account never carries the option.
    expect(
      formToInput({ ...root, username: "alice", allowRoot: true, skipRootConfirm: true }).skipRootConfirm,
    ).toBe(false);
  });

  test("old configurations without the field still ask for confirmation", () => {
    const legacy = {
      id: "zephyr",
      label: "Zephyr",
      host: "203.0.113.10",
      prometheusLabel: null,
      port: 22,
      username: "root",
      authMethod: "key",
      keyPath: "id_ed25519",
      hostKeyFingerprint: null,
      hasSecret: false,
      sftpRoots: ["~"],
      keepaliveSec: 30,
      allowRoot: true,
      allowWrites: false,
    } as unknown as SshServerConfig;
    expect(formFromServer(legacy).skipRootConfirm).toBe(false);
    expect(needsRootConfirmation({ username: "root", skipRootConfirm: true })).toBe(false);
    expect(needsRootConfirmation({ username: "root", skipRootConfirm: false })).toBe(true);
    expect(needsRootConfirmation({ username: "alice", skipRootConfirm: true })).toBe(false);
  });

  test("the countdown blocks confirmation for 5 full seconds", () => {
    expect(countdownRemaining(1000, 5, 1000)).toBe(5);
    expect(countdownRemaining(1000, 5, 5999)).toBe(1);
    expect(countdownRemaining(1000, 5, 6000)).toBe(0);
    expect(countdownRemaining(1000, 5, 90_000)).toBe(0);
  });

  test("keepalive bounds", () => {
    const user = { ...root, username: "alice" };
    expect(validateForm({ ...user, keepaliveSec: "0" })).toBeNull();
    expect(validateForm({ ...user, keepaliveSec: "5" })?.message).toContain("Keepalive");
    expect(validateForm({ ...user, keepaliveSec: "abc" })?.message).toContain("Keepalive");
  });
});

describe("server form", () => {
  const valid = {
    ...emptyForm(),
    label: "Zephyr",
    host: "203.0.113.10",
    username: "deploy",
    keyPath: "id_ed25519",
  };

  test("validation identifies the field that needs attention", () => {
    expect(validateForm({ ...valid, host: "bad host" })?.field).toBe("host");
    expect(validateForm({ ...valid, port: "0" })?.field).toBe("port");
    expect(validateForm({ ...valid, sftpRoots: "/root" })?.field).toBe("sftpRoots");
    expect(validateForm({ ...valid, username: "root" })?.field).toBe("allowRoot");
  });

  test("defaults to key auth on port 22", () => {
    expect(emptyForm().authMethod).toBe("key");
    expect(emptyForm().port).toBe("22");
    expect(validateForm(valid)).toBeNull();
  });

  test("rejects root, bad host, bad port, missing key, bad fingerprint", () => {
    expect(validateForm({ ...valid, username: "root" })?.message).toContain("root");
    expect(validateForm({ ...valid, host: "deploy@zephyr" })?.message).toContain("Hôte");
    expect(validateForm({ ...valid, port: "0" })?.message).toContain("Port");
    expect(validateForm({ ...valid, keyPath: "" })?.message).toContain("clé");
    expect(validateForm({ ...valid, hostKeyFingerprint: "MD5:aa" })?.message).toContain("Empreinte");
    expect(
      validateForm({ ...valid, hostKeyFingerprint: "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU" }),
    ).toBeNull();
  });

  test("Prometheus label defaults empty, trims on save, and rejects invalid values", () => {
    expect(emptyForm().prometheusLabel).toBe("");
    expect(formToInput({ ...valid, prometheusLabel: " srv-alpha " }).prometheusLabel).toBe("srv-alpha");
    expect(formToInput({ ...valid, prometheusLabel: "  " }).prometheusLabel).toBeNull();
    expect(validateForm({ ...valid, prometheusLabel: "x".repeat(129) })).not.toBeNull();
    expect(validateForm({ ...valid, prometheusLabel: "bad\nlabel" })).not.toBeNull();
  });

  test("password auth drops the key and an empty secret is not sent", () => {
    const input = formToInput({ ...valid, authMethod: "password", secret: "" });
    expect(input.keyPath).toBeNull();
    expect(input.secret).toBeNull();
    expect(input.port).toBe(22);
  });

  test("editing a server never pre-fills its secret", () => {
    const form = formFromServer({
      id: "zephyr",
      label: "Zephyr",
      host: "203.0.113.10",
      prometheusLabel: null,
      port: 22,
      username: "deploy",
      authMethod: "key",
      keyPath: "id_ed25519",
      hostKeyFingerprint: null,
      hasSecret: true,
      sftpRoots: ["~", "/opt/stacks"],
      keepaliveSec: 30,
      allowRoot: false,
      skipRootConfirm: false,
      allowWrites: false,
    });
    expect(form.secret).toBe("");
    expect(formToInput(form).secret).toBeNull();
  });

  test("backend errors keep their code, strings become generic errors", () => {
    const view = { code: "auth_rejected", message: "Authentification refusée", fingerprint: null, expected: null };
    expect(toErrorView(view)).toEqual(view);
    expect(toErrorView("Session fermée").code).toBe("unknown");
  });
});

describe("sidebar connection bar", () => {
  test("is green only when connected, amber while connecting, red otherwise", () => {
    expect(linkState("connected")).toBe("up");
    expect(linkState("connecting")).toBe("pending");
    for (const status of ["idle", "closed", "error", undefined] as const) expect(linkState(status)).toBe("down");
  });
});

describe("SSH key and port change alerts", () => {
  const FP_OLD = "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU";
  const FP_NEW = "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s";

  test("no alert before any verified connection or when port and key match", () => {
    expect(sshChangeAlert({ port: 22, hostKeyFingerprint: FP_OLD })).toBeNull();
    expect(
      sshChangeAlert({
        port: 22,
        hostKeyFingerprint: FP_OLD,
        lastKnownPort: 22,
        lastKnownFingerprint: FP_OLD,
      }),
    ).toBeNull();
    expect(
      needsChangeReview({
        port: 22,
        hostKeyFingerprint: FP_OLD,
        lastKnownPort: 22,
        lastKnownFingerprint: FP_OLD,
      }),
    ).toBe(false);
  });

  test("flags configured port and key changes and requires review before auto-connect", () => {
    const edited = {
      port: 2222,
      hostKeyFingerprint: FP_NEW,
      lastKnownPort: 22,
      lastKnownFingerprint: FP_OLD,
    };
    const alert = sshChangeAlert(edited);
    expect(alert).toEqual({
      portChange: { previous: 22, current: 2222 },
      keyChange: { previous: FP_OLD, current: FP_NEW },
      keyMismatch: null,
    });
    expect(needsChangeReview(edited)).toBe(true);
    expect(sshChangeSummary(alert!)).toContain("22 → 2222");
    expect(sshChangeSummary(alert!)).toContain("Empreinte");
  });

  test("flags cleared fingerprint and detected host key mismatch", () => {
    const cleared = {
      port: 2222,
      hostKeyFingerprint: null,
      lastKnownPort: 22,
      lastKnownFingerprint: FP_OLD,
    };
    const clearedAlert = sshChangeAlert(cleared);
    expect(clearedAlert?.keyChange).toEqual({ previous: FP_OLD, current: null });
    expect(needsChangeReview(cleared)).toBe(true);

    const mismatch = sshChangeAlert(
      { port: 22, hostKeyFingerprint: FP_OLD, lastKnownPort: 22, lastKnownFingerprint: FP_OLD },
      { code: "host_key_mismatch", fingerprint: FP_NEW, expected: FP_OLD },
    );
    expect(mismatch).toEqual({
      portChange: null,
      keyChange: null,
      keyMismatch: { expected: FP_OLD, received: FP_NEW },
    });
    expect(sshChangeSummary(mismatch!)).toContain("connexion refusée");
  });
});

describe("jump chain", () => {
  const srv = (id: string, username = "deploy"): SshServerConfig => ({
    ...formToInput({ ...emptyForm(), id, label: id, host: `${id}.lan`, username }),
    id,
    hasSecret: false,
    sftpRoots: [],
  } as SshServerConfig);

  test("round-trips through the form and stays off by default", () => {
    expect(formToInput(emptyForm()).jumpServerIds).toEqual([]);
    const server = { ...srv("db"), jumpServerIds: ["bastion"] };
    expect(formToInput(formFromServer(server)).jumpServerIds).toEqual(["bastion"]);
    expect(formFromServer(srv("db")).jumpServerIds).toEqual([]);
  });

  test("candidates exclude this server, used hops and root accounts", () => {
    const all = [srv("db"), srv("bastion"), srv("edge"), srv("admin", "root")];
    expect(jumpCandidates(all, "db", ["edge"]).map((s) => s.id)).toEqual(["bastion"]);
    expect(jumpCandidates(all, null, ["a", "b", "c", "d"].slice(0, MAX_JUMPS))).toEqual([]);
  });

  test("moves keep the chain inside its bounds", () => {
    expect(moveJump(["a", "b", "c"], 2, -1)).toEqual(["a", "c", "b"]);
    expect(moveJump(["a", "b"], 0, -1)).toEqual(["a", "b"]);
    expect(moveJump(["a", "b"], 1, 1)).toEqual(["a", "b"]);
  });

  test("a failing hop names its position and reason", () => {
    expect(errorText("jump_failed: 2: jump_host_key")).toBe("Rebond 2 : l'empreinte ne correspond pas à celle épinglée.");
    expect(errorText({ code: "jump_failed", detail: "1: auth_rejected" })).toBe(
      "Rebond 1 : Authentification refusée par le serveur.",
    );
    expect(errorText("ssh_jump_pin")).toBe("Chaque rebond et ce serveur doivent avoir une empreinte épinglée.");
  });
});

test("terminal input keeps its order when a write is slow, and a failed write does not block the next", async () => {
  const sent: string[] = [];
  const write = inputWriter(async (_id, data) => {
    if (data === encodeInput("a")) await new Promise((r) => setTimeout(r, 20));
    if (data === encodeInput("b")) throw new Error("write_failed");
    sent.push(data);
  });
  void write(1, "a");
  void write(1, "b");
  await write(1, "c");
  expect(sent).toEqual([encodeInput("a"), encodeInput("c")]);
});
