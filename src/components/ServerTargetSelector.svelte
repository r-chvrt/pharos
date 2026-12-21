<script lang="ts">
  import type { ServerGroup, SshServerConfig } from "../lib/types";
  import type { TabState } from "../lib/ssh";
  import { getConfig, onConfigEvent, saveServerGroups } from "../lib/backend";
  import { errorText } from "../lib/errors";
  import { connectBlocker, selectableServers } from "../lib/multi-exec";
  import {
    createServerGroup,
    deleteServerGroup,
    eligibleGroupIds,
    isGroupFullySelected,
    MAX_SERVER_GROUP_NAME_LEN,
    renameServerGroup,
    toggleGroupSelection,
  } from "../lib/server-groups";
  import { t } from "../lib/locale";
  import Icon from "./Icon.svelte";

  interface Props {
    servers: SshServerConfig[];
    /** Terminal status per server id: an open terminal lends its connection. */
    tabStatus: Record<string, TabState["status"]>;
    selected: string[];
    /** Root servers are offered only when the root setting is on (see rootAllowed). */
    allowRoot?: boolean;
    disabled?: boolean;
    legend?: string;
    onChange: (next: string[]) => void;
  }

  let { servers, tabStatus, selected, allowRoot = false, disabled = false, legend, onChange }: Props = $props();

  let groups = $state<ServerGroup[]>([]);
  let creating = $state(false);
  let newGroupName = $state("");
  let renamingId = $state<string | null>(null);
  let renameValue = $state("");
  let groupError = $state<string | null>(null);
  let savingGroup = $state(false);

  $effect(() => {
    let stop: (() => void) | undefined;
    void (async () => {
      try {
        groups = (await getConfig()).serverGroups ?? [];
      } catch {
        // Keep empty list when config cannot be read.
      }
      stop = await onConfigEvent((next) => {
        groups = next.serverGroups ?? [];
      });
    })();
    return () => stop?.();
  });

  const candidates = $derived(selectableServers(servers, allowRoot));
  const connected = (id: string) => tabStatus[id] === "connected";
  const blocker = (server: SshServerConfig): string | null =>
    connected(server.id) ? null : connectBlocker(server);
  const eligibleIds = $derived(new Set(candidates.filter((s) => !blocker(s)).map((s) => s.id)));

  function toggle(id: string, checked: boolean) {
    onChange(checked ? (selected.includes(id) ? selected : [...selected, id]) : selected.filter((other) => other !== id));
  }

  function selectAll() {
    onChange(candidates.filter((s) => !blocker(s)).map((s) => s.id));
  }

  async function persistGroups(next: ServerGroup[]): Promise<boolean> {
    savingGroup = true;
    groupError = null;
    try {
      const saved = await saveServerGroups(next);
      groups = saved.serverGroups ?? next;
      return true;
    } catch (err) {
      groupError = errorText(err);
      return false;
    } finally {
      savingGroup = false;
    }
  }

  async function handleCreateGroup() {
    const res = createServerGroup(groups, newGroupName, selected);
    if (!res.groups) {
      groupError = res.error;
      return;
    }
    if (await persistGroups(res.groups)) {
      creating = false;
      newGroupName = "";
    }
  }

  function startRename(group: ServerGroup) {
    renamingId = group.id;
    renameValue = group.name;
    creating = false;
    groupError = null;
  }

  async function handleRenameGroup() {
    if (!renamingId) return;
    const res = renameServerGroup(groups, renamingId, renameValue);
    if (!res.groups) {
      groupError = res.error;
      return;
    }
    if (await persistGroups(res.groups)) {
      renamingId = null;
      renameValue = "";
    }
  }

  async function handleDeleteGroup(id: string) {
    if (renamingId === id) renamingId = null;
    await persistGroups(deleteServerGroup(groups, id));
  }
</script>

<fieldset {disabled}>
  <legend>{legend ?? t("multiExec.selectorLegend")}</legend>
  {#if candidates.length === 0}
    <p class="meta">{allowRoot ? t("multiExec.noEligibleServers") : t("multiExec.noEligibleServersNoRoot")}</p>
  {:else}
    {#if groups.length > 0}
      <div class="group-bar" role="group" aria-label={t("serverGroups.barAria")}>
        {#each groups as group (group.id)}
          {@const memberCount = eligibleGroupIds(group, eligibleIds).length}
          {@const active = isGroupFullySelected(selected, group, eligibleIds)}
          <span class="group-chip" class:active>
            <button
              type="button"
              class="group-toggle"
              aria-pressed={active}
              disabled={memberCount === 0}
              title={t("serverGroups.toggleTitle", { name: group.name, count: memberCount })}
              onclick={() => onChange(toggleGroupSelection(selected, group, eligibleIds))}
            >
              {group.name} ({memberCount})
            </button>
            <button
              type="button"
              class="group-icon"
              aria-label={t("serverGroups.renameAria", { name: group.name })}
              title={t("serverGroups.rename")}
              disabled={savingGroup}
              onclick={() => startRename(group)}
            >
              <Icon name="edit" size={12} />
            </button>
            <button
              type="button"
              class="group-icon"
              aria-label={t("serverGroups.deleteAria", { name: group.name })}
              title={t("common.delete")}
              disabled={savingGroup}
              onclick={() => void handleDeleteGroup(group.id)}
            >
              <Icon name="close" size={12} />
            </button>
          </span>
        {/each}
      </div>
    {/if}

    {#if renamingId}
      <div class="group-editor">
        <input
          type="text"
          bind:value={renameValue}
          maxlength={MAX_SERVER_GROUP_NAME_LEN}
          placeholder={t("serverGroups.namePlaceholder")}
          aria-label={t("serverGroups.rename")}
          onkeydown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              void handleRenameGroup();
            } else if (e.key === "Escape") {
              renamingId = null;
            }
          }}
        />
        <button type="button" class="btn-secondary" disabled={savingGroup} onclick={() => void handleRenameGroup()}>
          {t("common.save")}
        </button>
        <button type="button" class="btn-ghost" onclick={() => (renamingId = null)}>{t("common.cancel")}</button>
      </div>
    {/if}

    <ul class="targets">
      {#each candidates as server (server.id)}
        {@const blocked = blocker(server)}
        <li>
          <label class="row" class:off={!!blocked}>
            <input
              type="checkbox"
              checked={selected.includes(server.id)}
              disabled={!!blocked}
              onchange={(event) => toggle(server.id, event.currentTarget.checked)}
            />
            <span class="name">{server.label}</span>
            <span class="target">{server.username}@{server.host}</span>
            {#if server.username === "root"}<span class="tag root">root</span>{/if}
            {#if blocked}<span class="tag">{blocked}</span>{:else if connected(server.id)}<span class="tag live" title={t("multiExec.terminalOpen")}>{t("multiExec.terminalOpen")}</span>{/if}
          </label>
        </li>
      {/each}
    </ul>
    <div class="selector-actions">
      <button type="button" class="btn-ghost" onclick={selectAll}>{t("multiExec.selectAll")}</button>
      {#if selected.length > 0}
        <button type="button" class="btn-ghost" onclick={() => onChange([])}>{t("multiExec.deselectAll")}</button>
        {#if !creating}
          <button
            type="button"
            class="btn-ghost"
            onclick={() => {
              creating = true;
              renamingId = null;
              groupError = null;
            }}
          >
            {t("serverGroups.saveSelection")}
          </button>
        {/if}
      {/if}
    </div>

    {#if creating}
      <div class="group-editor">
        <input
          type="text"
          bind:value={newGroupName}
          maxlength={MAX_SERVER_GROUP_NAME_LEN}
          placeholder={t("serverGroups.namePlaceholder")}
          aria-label={t("serverGroups.namePlaceholder")}
          onkeydown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              void handleCreateGroup();
            } else if (e.key === "Escape") {
              creating = false;
            }
          }}
        />
        <button type="button" class="btn-secondary" disabled={savingGroup} onclick={() => void handleCreateGroup()}>
          {t("common.save")}
        </button>
        <button type="button" class="btn-ghost" onclick={() => (creating = false)}>{t("common.cancel")}</button>
      </div>
    {/if}

    {#if groupError}
      <p class="group-error" role="alert">{groupError}</p>
    {/if}
  {/if}
</fieldset>

<style>
  fieldset { border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); padding: 10px 12px 12px; margin: 0; display: grid; gap: 8px; background: var(--surface); min-width: 0; align-content: start; }
  legend { float: left; width: 100%; padding: 0; margin: 0 0 8px; font-size: var(--font-size-md); font-weight: 650; letter-spacing: -0.01em; }
  legend + :global(*) { clear: both; }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .group-bar { display: flex; flex-wrap: wrap; gap: 6px; }
  .group-chip { display: inline-flex; align-items: stretch; border: 1px solid var(--border-strong); border-radius: var(--radius-full); background: var(--surface-alt); overflow: hidden; transition: border-color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out; }
  .group-chip:hover { border-color: var(--border-control); }
  .group-chip.active { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, var(--surface)); }
  .group-toggle { border: 0; background: none; color: var(--text); padding: 4px 6px 4px 12px; font-size: var(--font-size-sm); font-weight: 600; cursor: pointer; }
  .group-chip.active .group-toggle { color: var(--accent); }
  .group-toggle:disabled { opacity: 0.5; cursor: not-allowed; }
  .group-icon { display: inline-flex; align-items: center; border: 0; background: none; color: var(--muted); padding: 0 6px; cursor: pointer; }
  .group-icon:last-child { padding-right: 9px; }
  .group-icon:hover:not(:disabled) { color: var(--text); background: var(--surface-hover); }
  .group-editor { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; padding: 8px; border: 1px dashed var(--border-strong); border-radius: var(--radius-lg); }
  .group-editor input { flex: 1 1 180px; width: auto; }
  .group-error { margin: 0; font-size: var(--font-size-sm); color: var(--crit); }
  .targets { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; }
  .targets label.row { display: flex; flex-direction: row; align-items: center; flex-wrap: wrap; gap: 2px 8px; padding: 6px 10px; border: 1px solid var(--border); border-radius: var(--radius-lg); background: var(--surface-alt); color: var(--text); font-size: var(--font-size-md); font-weight: 500; cursor: pointer; transition: border-color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out; }
  .targets label.row:hover { border-color: var(--border-strong); background: var(--surface-hover); }
  .targets label.row:has(input:checked) { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 10%, var(--surface)); }
  .targets label.row:has(input:focus-visible) { outline: 2px solid var(--focus); outline-offset: 2px; }
  .targets label.row input { width: 16px; height: 16px; margin: 0; flex-shrink: 0; }
  .targets label.off { color: var(--muted); cursor: default; }
  .targets label.off:hover { background: var(--surface-alt); border-color: var(--border); }
  .name { font-weight: 600; }
  .target { color: var(--muted); font-size: var(--font-size-sm); font-variant-numeric: tabular-nums; margin-right: auto; overflow-wrap: anywhere; }
  .tag { font-size: var(--font-size-xs); font-weight: 600; border: 1px solid var(--border-strong); border-radius: var(--radius-full); padding: 1px 8px; color: var(--muted); }
  .tag.root { color: var(--crit); border-color: color-mix(in srgb, var(--crit) 45%, transparent); background: color-mix(in srgb, var(--crit) 10%, transparent); }
  /* Compact: a green dot, the text stays for screen readers and the tooltip. */
  .tag.live { width: 8px; height: 8px; padding: 0; font-size: 0; border: 0; background: var(--ok); }
  input:focus-visible ~ .tag.live { width: auto; height: auto; padding: 1px 8px; font-size: var(--font-size-xs); color: var(--text); background: transparent; border: 1px solid var(--ok); }
  .selector-actions { display: flex; gap: 4px; flex-wrap: wrap; padding-top: 6px; border-top: 1px solid var(--border); }
</style>
