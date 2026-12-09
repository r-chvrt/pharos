// Reusable named server groups for one-click selection in multi-server commands.
import { t } from "./locale";
import type { ServerGroup } from "./types";

export const MAX_SERVER_GROUPS = 50;
export const MAX_SERVER_GROUP_NAME_LEN = 60;

export function groupNameProblem(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return t("serverGroups.nameEmpty");
  if ([...trimmed].length > MAX_SERVER_GROUP_NAME_LEN) {
    return t("serverGroups.nameTooLong", { max: MAX_SERVER_GROUP_NAME_LEN });
  }
  return null;
}

function generateGroupId(name: string, existing: readonly ServerGroup[]): string {
  const slug =
    name
      .trim()
      .toLowerCase()
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "") || "group";
  const taken = new Set(existing.map((g) => g.id));
  if (!taken.has(slug)) return slug;
  for (let i = 2; ; i++) {
    const candidate = `${slug}-${i}`;
    if (!taken.has(candidate)) return candidate;
  }
}

export function createServerGroup(
  existing: readonly ServerGroup[],
  name: string,
  serverIds: readonly string[],
): { groups: ServerGroup[]; error: null } | { groups: null; error: string } {
  if (existing.length >= MAX_SERVER_GROUPS) {
    return { groups: null, error: t("serverGroups.tooMany", { max: MAX_SERVER_GROUPS }) };
  }
  const problem = groupNameProblem(name);
  if (problem) return { groups: null, error: problem };
  const uniqueIds = [...new Set(serverIds)];
  if (uniqueIds.length === 0) return { groups: null, error: t("serverGroups.selectAtLeastOne") };
  const group: ServerGroup = {
    id: generateGroupId(name, existing),
    name: name.trim(),
    serverIds: uniqueIds,
  };
  return { groups: [...existing, group], error: null };
}

export function renameServerGroup(
  existing: readonly ServerGroup[],
  id: string,
  nextName: string,
): { groups: ServerGroup[]; error: null } | { groups: null; error: string } {
  const problem = groupNameProblem(nextName);
  if (problem) return { groups: null, error: problem };
  return {
    groups: existing.map((g) => (g.id === id ? { ...g, name: nextName.trim() } : g)),
    error: null,
  };
}

export function deleteServerGroup(existing: readonly ServerGroup[], id: string): ServerGroup[] {
  return existing.filter((g) => g.id !== id);
}

/** Eligible server IDs belonging to `group` (never selects blocked or root-disallowed servers). */
export function eligibleGroupIds(group: ServerGroup, eligibleIds: ReadonlySet<string>): string[] {
  return group.serverIds.filter((id) => eligibleIds.has(id));
}

export function isGroupFullySelected(
  selected: readonly string[],
  group: ServerGroup,
  eligibleIds: ReadonlySet<string>,
): boolean {
  const target = eligibleGroupIds(group, eligibleIds);
  if (target.length === 0) return false;
  const chosen = new Set(selected);
  return target.every((id) => chosen.has(id));
}

/**
 * One-click toggle for a group: if every eligible member is already selected,
 * unchecks them; otherwise adds all eligible members to the current selection.
 */
export function toggleGroupSelection(
  selected: readonly string[],
  group: ServerGroup,
  eligibleIds: ReadonlySet<string>,
): string[] {
  const target = eligibleGroupIds(group, eligibleIds);
  if (target.length === 0) return [...selected];
  const targetSet = new Set(target);
  if (isGroupFullySelected(selected, group, eligibleIds)) {
    return selected.filter((id) => !targetSet.has(id));
  }
  const merged = new Set(selected);
  for (const id of target) merged.add(id);
  return [...merged];
}
