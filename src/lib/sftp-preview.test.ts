import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { applyLanguage } from "./locale";
import {
  formatJsonPreview,
  formatNumberedLines,
  isJsonPath,
  isTooLargeForPreview,
  MAX_PREVIEW_BYTES,
  searchPreviewLines,
} from "./sftp-preview";

describe("sftp preview helpers", () => {
  test("detects JSON files and pretty-prints valid JSON", () => {
    expect(isJsonPath("/etc/app/config.json")).toBe(true);
    expect(isJsonPath("/etc/app/CONFIG.JSON")).toBe(true);
    expect(isJsonPath("/etc/app/config.yaml")).toBe(false);

    const ok = formatJsonPreview('{"b":1,"a":[true,false]}');
    expect(ok.valid).toBe(true);
    expect(ok.formatted).toBe('{\n  "b": 1,\n  "a": [\n    true,\n    false\n  ]\n}');

    const invalid = formatJsonPreview("{not json}");
    expect(invalid.valid).toBe(false);
    expect(invalid.formatted).toBe("{not json}");

    const truncated = formatJsonPreview('{"a":1}', true);
    expect(truncated.valid).toBe(false);
  });

  test("refuses files larger than MAX_PREVIEW_BYTES", () => {
    expect(isTooLargeForPreview({ size: null })).toBe(false);
    expect(isTooLargeForPreview({ size: MAX_PREVIEW_BYTES })).toBe(false);
    expect(isTooLargeForPreview({ size: MAX_PREVIEW_BYTES + 1 })).toBe(true);
  });

  test("preserves 1-based line numbers and counts matches in long text", () => {
    applyLanguage("fr");
    const text = "alpha\nERROR disk full\nbeta\nerror timeout\n";
    const all = searchPreviewLines(text, "");
    expect(all.totalLines).toBe(4);
    expect(all.matchedLines).toBe(4);
    expect(all.lines[0]).toEqual({ lineNumber: 1, text: "alpha" });

    const filtered = searchPreviewLines(text, "error");
    expect(filtered.totalLines).toBe(4);
    expect(filtered.matchedLines).toBe(2);
    expect(filtered.lines).toEqual([
      { lineNumber: 2, text: "ERROR disk full" },
      { lineNumber: 4, text: "error timeout" },
    ]);
    expect(formatNumberedLines(filtered.lines)).toBe("2 │ ERROR disk full\n4 │ error timeout");
    expect(formatNumberedLines([{ lineNumber: 9, text: "a" }, { lineNumber: 10, text: "b" }])).toBe(
      " 9 │ a\n10 │ b",
    );
  });

  test("sftp_upload uses a Rust drop token and never accepts local paths from the webview", () => {
    const ssh = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/ssh.rs"), "utf8");
    const fnStart = ssh.indexOf("pub async fn sftp_upload");
    expect(fnStart).toBeGreaterThan(-1);
    const body = ssh.slice(fnStart, fnStart + 1500);
    expect(body).toContain("drop_token: Option<String>");
    expect(body).not.toContain("paths: Option<Vec<String>>");
    expect(body).toContain("require_full(&window)");
    expect(body).toContain("take_pending_drop(&console, &token)");
    expect(body).toContain("run_sftp_upload(");
    expect(ssh).toContain("pub fn on_full_drag_drop(");
  });
});
