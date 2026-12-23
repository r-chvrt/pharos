import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const dialog = read("../components/RecordingConfirm.svelte");
const app = read("../components/FullApp.svelte");
const lib = read("../../src-tauri/src/lib.rs");

test("a recording needs the warning to be acknowledged each time", () => {
  expect(dialog).toContain("let acknowledged = $state(false)");
  expect(dialog).toContain("disabled={!acknowledged} onclick={onconfirm}");
  // The only way to start one is the confirm button of that dialog.
  expect(app.match(/startRecording\(/g)?.length).toBe(2);
  expect(app).toContain("onconfirm={() => void startRecording(server)}");
});

test("the recording commands are registered", () => {
  expect(lib).toContain("ssh::ssh_record_start,");
  expect(lib).toContain("ssh::ssh_record_stop,");
});
