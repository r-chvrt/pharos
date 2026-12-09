import { describe, expect, test } from "bun:test";
import { applyLanguage } from "./locale";
import {
  createServerGroup,
  deleteServerGroup,
  isGroupFullySelected,
  MAX_SERVER_GROUPS,
  renameServerGroup,
  toggleGroupSelection,
} from "./server-groups";
import type { ServerGroup } from "./types";

describe("server groups", () => {
  test("creates, renames, deduplicates IDs, enforces limits and deletes", () => {
    applyLanguage("fr");
    const empty = createServerGroup([], "   ", ["s1"]);
    expect(empty.groups).toBeNull();
    expect(empty.error).toBeTruthy();

    const noServers = createServerGroup([], "Prod", []);
    expect(noServers.groups).toBeNull();

    const created = createServerGroup([], "  Prod  ", ["s1", "s2", "s1"]);
    expect(created.error).toBeNull();
    expect(created.groups).toEqual([{ id: "prod", name: "Prod", serverIds: ["s1", "s2"] }]);

    const second = createServerGroup(created.groups!, "Prod", ["s3"]);
    expect(second.error).toBeNull();
    expect(second.groups![1]!.id).toBe("prod-2");

    const renamed = renameServerGroup(second.groups!, "prod", "Production");
    expect(renamed.error).toBeNull();
    expect(renamed.groups![0]!.name).toBe("Production");

    const deleted = deleteServerGroup(renamed.groups!, "prod");
    expect(deleted.map((g) => g.id)).toEqual(["prod-2"]);

    const full: ServerGroup[] = Array.from({ length: MAX_SERVER_GROUPS }, (_, i) => ({
      id: `g-${i}`,
      name: `Group ${i}`,
      serverIds: ["s1"],
    }));
    expect(createServerGroup(full, "Overflow", ["s1"]).groups).toBeNull();
  });

  test("toggles only eligible servers in one click without touching unrelated selections", () => {
    const group: ServerGroup = { id: "web", name: "Web", serverIds: ["s1", "s2", "blocked"] };
    const eligible = new Set(["s1", "s2", "s3"]);

    expect(isGroupFullySelected(["s3"], group, eligible)).toBe(false);
    const added = toggleGroupSelection(["s3"], group, eligible);
    expect(added).toEqual(["s3", "s1", "s2"]);
    expect(isGroupFullySelected(added, group, eligible)).toBe(true);

    const removed = toggleGroupSelection(added, group, eligible);
    expect(removed).toEqual(["s3"]);
  });
});
