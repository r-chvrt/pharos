import { beforeEach, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { applyLanguage } from "./locale";
import {
  HISTORY_RETENTION_CHOICES,
  formatHistoryDate,
  historyApi,
  resetPreviewHistory,
  retentionLabel,
} from "./multi-exec-history";

beforeEach(() => applyLanguage("fr"));

describe("multi-exec history", () => {
  test("offers the same retention choices as the Rust backend", () => {
    const core = readFileSync(
      resolve(import.meta.dir, "../../crates/pharos-core/src/ssh/multi_exec_history.rs"),
      "utf8",
    );
    const match = core.match(/RETENTION_CHOICES:\s*\[u16;\s*\d+\]\s*=\s*\[([^\]]+)\]/);
    expect(match).not.toBeNull();
    const backendChoices = match![1].split(",").map((s) => Number(s.trim()));
    expect<number[]>([...HISTORY_RETENTION_CHOICES]).toEqual(backendChoices);
    expect(retentionLabel(0)).toBe("Désactivé");
    expect(retentionLabel(1)).toBe("1 jour");
    expect(retentionLabel(30)).toBe("30 jours");
  });

  test("preview history API supports list, retention pruning, delete and clear", async () => {
    const now = Math.floor(Date.now() / 1000);
    resetPreviewHistory({
      retentionDays: 30,
      lastSkippedSecret: true,
      entries: [
        {
          id: "recent",
          timestampUnix: now - 60,
          command: "uptime",
          loadShellConfig: false,
          outcomes: [
            {
              serverId: "s1",
              serverLabel: "Zephyr",
              status: "ok",
              exitStatus: 0,
              output: "up 2 days\n",
              truncated: false,
              durationMs: 25,
            },
          ],
        },
        {
          id: "old",
          timestampUnix: now - 10 * 86_400,
          command: "df -h",
          loadShellConfig: false,
          outcomes: [],
        },
      ],
    });

    const initial = await historyApi.list();
    expect(initial.entries).toHaveLength(2);
    expect(initial.lastSkippedSecret).toBe(true);
    expect(formatHistoryDate(now).length).toBeGreaterThan(0);

    const pruned = await historyApi.setRetention(7);
    expect(pruned.retentionDays).toBe(7);
    expect(pruned.entries.map((e) => e.id)).toEqual(["recent"]);

    const afterDelete = await historyApi.deleteEntry("recent");
    expect(afterDelete.entries).toHaveLength(0);

    resetPreviewHistory({ retentionDays: 7, lastSkippedSecret: true, entries: initial.entries });
    const cleared = await historyApi.clear();
    expect(cleared.entries).toHaveLength(0);
    expect(cleared.lastSkippedSecret).toBe(false);
  });

  test("all four history commands are registered and limited to the unlocked console window", () => {
    const libRs = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/lib.rs"), "utf8");
    const histRs = readFileSync(resolve(import.meta.dir, "../../src-tauri/src/multi_exec_history.rs"), "utf8");
    for (const cmd of [
      "multi_exec_history_list",
      "multi_exec_history_set_retention",
      "multi_exec_history_delete",
      "multi_exec_history_clear",
    ]) {
      expect(libRs).toContain(`multi_exec_history::${cmd}`);
      const fnIdx = histRs.indexOf(`pub fn ${cmd}`);
      expect(fnIdx).toBeGreaterThan(-1);
      expect(histRs.slice(fnIdx, fnIdx + 400)).toContain("require_full(&window)?");
    }
  });
});
