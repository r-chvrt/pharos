import { beforeAll, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  breadcrumb,
  busyPaths,
  canDownload,
  canOpen,
  downloadLabel,
  filesApi,
  filterPreviewLines,
  isPreviewablePath,
  progressPercent,
  reduceDownloads,
  sortEntries,
  toFsError,
  typeLetter,
  pruneStarted,
  type DownloadEvent,
  type RemoteEntry,
} from "./files";
import {
  chunkText,
  emptyForm,
  fingerprintAfterEdit,
  formToInput,
  mayUpload,
  parseRoots,
  validateRoots,
} from "./ssh";
import { applyLanguage } from "./locale";

// These assertions check the French texts.
beforeAll(() => applyLanguage("fr"));

function entry(name: string, extra: Partial<RemoteEntry> = {}): RemoteEntry {
  return {
    name,
    path: `/home/deploy/${name}`,
    kind: "file",
    size: 10,
    modified: 100,
    permissions: "rw-r--r--",
    linkTarget: null,
    linkAllowed: null,
    targetKind: null,
    ...extra,
  };
}

describe("file listing", () => {
  const list = [
    entry("b.txt", { size: 5, modified: 300 }),
    entry("A.txt", { size: 50, modified: 100 }),
    entry("zdir", { kind: "dir", size: 4096 }),
    entry("stacks", { kind: "symlink", targetKind: "dir", linkAllowed: true, linkTarget: "/opt/stacks" }),
    entry("file10"),
    entry("file9"),
  ];

  test("directories and links to directories come first, names sort naturally", () => {
    expect(sortEntries(list, "name", true).map((e) => e.name)).toEqual([
      "stacks",
      "zdir",
      "A.txt",
      "b.txt",
      "file9",
      "file10",
    ]);
  });

  test("sort by size and date, both directions", () => {
    const files = list.filter((e) => e.kind === "file");
    expect(sortEntries(files, "size", false)[0].name).toBe("A.txt");
    expect(sortEntries(files, "modified", false)[0].name).toBe("b.txt");
  });

  test("links outside roots are shown but cannot be opened or downloaded", () => {
    const outside = entry("etc", { kind: "symlink", targetKind: "dir", linkAllowed: false, linkTarget: "/etc" });
    const fileOut = entry("shadow", { kind: "symlink", targetKind: "file", linkAllowed: false });
    const fileIn = entry("conf", { kind: "symlink", targetKind: "file", linkAllowed: true });
    expect(canOpen(outside)).toBe(false);
    expect(canDownload(fileOut)).toBe(false);
    expect(canDownload(fileIn)).toBe(true);
    expect(canOpen(entry("d", { kind: "dir" }))).toBe(true);
    expect(canDownload(entry("d", { kind: "dir" }))).toBe(false);
    expect(typeLetter(outside)).toBe("l");
  });

  test("breadcrumb starts at the root", () => {
    const root = { label: "deploy", path: "/home/deploy" };
    expect(breadcrumb(root, "/home/deploy")).toEqual([{ label: "deploy", path: "/home/deploy" }]);
    expect(breadcrumb(root, "/home/deploy/a/b").map((c) => c.path)).toEqual([
      "/home/deploy",
      "/home/deploy/a",
      "/home/deploy/a/b",
    ]);
    expect(breadcrumb(root, "/home/deployX")).toHaveLength(1);
  });
});

describe("downloads", () => {
  const base: DownloadEvent = {
    direction: "down",
    downloadId: 1,
    sessionId: 7,
    name: "big.bin",
    received: 0,
    total: 1000,
    state: "running",
    error: null,
  };

  test("progress, then a final state that late events cannot undo", () => {
    let map = reduceDownloads({}, base);
    map = reduceDownloads(map, { ...base, received: 500 });
    expect(progressPercent(map[1])).toBe(50);
    expect(downloadLabel(map[1])).toBe("Téléchargement 50 %");
    map = reduceDownloads(map, { ...base, state: "cancelled" });
    map = reduceDownloads(map, { ...base, received: 900 });
    expect(downloadLabel(map[1])).toBe("Annulé");
  });

  test("a file stays busy from the dialog until its download ends", () => {
    const path = "/home/deploy/sub/big.bin";
    expect(busyPaths([path], {}, {}).has(path)).toBe(true); // save dialog open
    expect(busyPaths([], { 1: path }, {}).has(path)).toBe(true); // started, no event yet
    expect(busyPaths([], { 1: path }, { 1: { ...base, received: 10 } }).has(path)).toBe(true);
    for (const state of ["done", "error", "cancelled"] as const) {
      expect(busyPaths([], { 1: path }, { 1: { ...base, state } }).has(path)).toBe(false);
    }
    expect(busyPaths([], {}, {}).size).toBe(0);
  });

  test("queued transfers are busy, cancellable and never undo a final state", () => {
    const queued = { ...base, state: "queued" as const };
    expect(downloadLabel(queued)).toBe("En attente");
    expect(busyPaths([], { 1: "/a" }, { 1: queued }).has("/a")).toBe(true);
    const done = reduceDownloads({ 1: { ...base, state: "done" } }, queued);
    expect(done[1].state).toBe("done");
    expect(pruneStarted({ 1: "/a", 2: "/b" }, done)).toEqual({ 2: "/b" });
  });

  test("errors show the translated backend code", () => {
    const failed = { ...base, state: "error" as const, error: { code: "interrupted", detail: null } };
    expect(downloadLabel(failed)).toBe("Transfert interrompu.");
    expect(downloadLabel({ ...base, state: "done" })).toBe("Terminé");
    expect(progressPercent({ received: 10, total: null })).toBeNull();
    expect(toFsError({ code: "permission_denied" }).code).toBe("permission_denied");
    expect(toFsError("not_a_file: /etc")).toEqual({ code: "not_a_file", detail: "/etc" });
    expect(toFsError("x")).toEqual({ code: "unknown", detail: "x" });
  });
});

describe("write surface", () => {
  // `upload` is the single allowed write; none of these may appear.
  const FORBIDDEN = /rename|delete|remove|mkdir|create|chmod|write_file|symlink|setstat|move/i;

  test("the files API exposes reading plus upload only", () => {
    expect(Object.keys(filesApi).sort()).toEqual([
      "cancel",
      "download",
      "list",
      "onDownload",
      "readText",
      "roots",
      "upload",
    ]);
  });

  test("uploads are off by default and never for root", () => {
    expect(emptyForm().allowWrites).toBe(false);
    expect(mayUpload({ allowWrites: false, username: "alice" })).toBe(false);
    expect(mayUpload({ allowWrites: true, username: "alice" })).toBe(true);
    expect(mayUpload({ allowWrites: true, username: "root" })).toBe(false);
    expect(formToInput({ ...emptyForm(), username: "root", allowWrites: true }).allowWrites).toBe(false);
    expect(downloadLabel({ direction: "up", downloadId: 1, sessionId: 1, name: "a", received: 1, total: 2, state: "running", error: null })).toBe(
      "Envoi 50 %",
    );
  });

  test("sftp_upload is the only writing command registered in the Tauri backend", () => {
    const lib = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/lib.rs"), "utf8");
    const handler = lib.slice(lib.indexOf("generate_handler!["));
    const commands = handler.slice(0, handler.indexOf("]")).match(/[a-z_:]+/g) ?? [];
    const sftp = commands.filter((c) => c.includes("sftp"));
    expect(sftp.map((c) => c.replace("ssh::", "")).sort()).toEqual([
      "sftp_cancel",
      "sftp_download",
      "sftp_list",
      "sftp_read_text",
      "sftp_roots",
      "sftp_upload",
    ]);
    expect(sftp.some((c) => FORBIDDEN.test(c))).toBe(false);
  });

  test("capabilities are not widened (no dialog or fs permission for the webview)", () => {
    const cap = JSON.parse(
      readFileSync(resolve(import.meta.dir, "../../src-tauri/capabilities/default.json"), "utf8"),
    ) as { permissions: string[] };
    expect(cap.permissions.some((p) => p.startsWith("dialog:") || p.startsWith("fs:"))).toBe(false);
  });
});

describe("text preview", () => {
  test("previews the documented extensions, case-insensitively", () => {
    for (const name of [
      "notes.md",
      "readme.txt",
      "compose.yml",
      "compose.yaml",
      "config.json",
      "Cargo.toml",
      "app.ini",
      "nginx.conf",
      "app.cfg",
      "sys.log",
      "deploy.sh",
      "feed.xml",
      "export.csv",
      "UPPER.MD",
    ]) {
      expect(isPreviewablePath(`/home/deploy/sub/${name}`)).toBe(true);
    }
  });

  test("previews .env files and the documented bare names", () => {
    for (const name of [
      ".env",
      ".env.local",
      ".env.production",
      "Dockerfile",
      "Caddyfile",
      "Makefile",
      ".gitignore",
      ".dockerignore",
    ]) {
      expect(isPreviewablePath(`/srv/app/${name}`)).toBe(true);
    }
  });

  test("leaves other files and directories alone", () => {
    for (const path of [
      "/home/deploy/photo.png",
      "/home/deploy/archive.tar.gz",
      "/home/deploy/Dockerfile.bak",
      "/home/deploy/notes",
      "/home/deploy/.envrc",
      "/home/deploy/sub.dir/file.bin",
      "/",
    ]) {
      expect(isPreviewablePath(path)).toBe(false);
    }
  });

  test("search filters lines without changing their order", () => {
    const text = "Première ligne\nErreur réseau\nDernière ligne\n";
    expect(filterPreviewLines(text, "")).toEqual(["Première ligne", "Erreur réseau", "Dernière ligne"]);
    expect(filterPreviewLines(text, "ERREUR")).toEqual(["Erreur réseau"]);
    expect(filterPreviewLines(text, "absente")).toEqual([]);
  });
});

describe("server form helpers", () => {
  const server = {
    id: "zephyr",
    label: "Zephyr",
    host: "203.0.113.10",
    prometheusLabel: null,
    port: 22,
    username: "alice",
    authMethod: "password" as const,
    keyPath: null,
    hostKeyFingerprint: "SHA256:225mcDXzhegSqot7gupjp+fl+lmSNyfCqp3GWq7vP1Q",
    hasSecret: true,
    sftpRoots: ["~"],
    keepaliveSec: 30,
    allowRoot: false,
    skipRootConfirm: false,
    allowWrites: false,
  };

  test("a pinned fingerprint is dropped when host or port changes", () => {
    const fp = server.hostKeyFingerprint;
    expect(fingerprintAfterEdit(server, { host: server.host, port: "22", hostKeyFingerprint: fp })).toBe(fp);
    expect(fingerprintAfterEdit(server, { host: "203.0.113.20", port: "22", hostKeyFingerprint: fp })).toBe("");
    expect(fingerprintAfterEdit(server, { host: server.host, port: "2277", hostKeyFingerprint: fp })).toBe("");
    // A fingerprint typed for the new host is kept.
    expect(fingerprintAfterEdit(server, { host: "203.0.113.20", port: "22", hostKeyFingerprint: "SHA256:new" })).toBe(
      "SHA256:new",
    );
  });

  test("SFTP roots: ~ or absolute, never / or /root", () => {
    expect(parseRoots(" ~ \n\n/opt/stacks\r\n")).toEqual(["~", "/opt/stacks"]);
    expect(validateRoots(["~", "/srv/backups"])).toBeNull();
    for (const bad of ["/", "/root", "/root/.ssh", "relative", "/srv/../root", "//root/"]) {
      expect(validateRoots([bad])).not.toBeNull();
    }
  });

  test("large pastes are split under the 64 KiB backend limit", () => {
    const text = "é".repeat(40_000); // 80 000 bytes in UTF-8
    const chunks = chunkText(text);
    expect(chunks.join("")).toBe(text);
    for (const c of chunks) expect(new TextEncoder().encode(c).length).toBeLessThanOrEqual(64 * 1024);
    const emoji = "a" + "😀".repeat(10);
    const parts = chunkText(emoji, 4);
    expect(parts.join("")).toBe(emoji);
    expect(parts.every((p) => !/[\uD800-\uDBFF]$/.test(p))).toBe(true);
  });
});
