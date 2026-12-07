<script lang="ts">
  import type { SshServerConfig } from "../lib/types";
  import type { TabState } from "../lib/ssh";
  import { connectBlocker, selectableServers } from "../lib/multi-exec";
  import { t } from "../lib/locale";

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

  const candidates = $derived(selectableServers(servers, allowRoot));
  const connected = (id: string) => tabStatus[id] === "connected";
  const blocker = (server: SshServerConfig): string | null =>
    connected(server.id) ? null : connectBlocker(server);

  function toggle(id: string, checked: boolean) {
    onChange(checked ? (selected.includes(id) ? selected : [...selected, id]) : selected.filter((other) => other !== id));
  }

  function selectAll() {
    onChange(candidates.filter((s) => !blocker(s)).map((s) => s.id));
  }
</script>

<fieldset {disabled}>
  <legend>{legend ?? t("multiExec.selectorLegend")}</legend>
  {#if candidates.length === 0}
    <p class="meta">{allowRoot ? t("multiExec.noEligibleServers") : t("multiExec.noEligibleServersNoRoot")}</p>
  {:else}
    <ul class="targets">
      {#each candidates as server (server.id)}
        {@const blocked = blocker(server)}
        <li>
          <label class:off={!!blocked}>
            <input
              type="checkbox"
              checked={selected.includes(server.id)}
              disabled={!!blocked}
              onchange={(event) => toggle(server.id, event.currentTarget.checked)}
            />
            <span class="name">{server.label}</span>
            <span class="target">{server.username}@{server.host}</span>
            {#if server.username === "root"}<span class="hint root">root</span>{/if}
            {#if blocked}<span class="hint">{blocked}</span>{:else if connected(server.id)}<span class="hint">{t("multiExec.terminalOpen")}</span>{/if}
          </label>
        </li>
      {/each}
    </ul>
    <div class="selector-actions">
      <button type="button" class="btn-ghost" onclick={selectAll}>{t("multiExec.selectAll")}</button>
      {#if selected.length > 0}
        <button type="button" class="btn-ghost" onclick={() => onChange([])}>{t("multiExec.deselectAll")}</button>
      {/if}
    </div>
  {/if}
</fieldset>

<style>
  fieldset { border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; margin: 0; display: grid; gap: 8px; }
  legend { padding: 0 4px; font-weight: 600; }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .targets { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; }
  .targets label { display: flex; flex-direction: row; align-items: center; gap: 8px; color: var(--text); font-size: var(--font-size-md); }
  .targets label.off { color: var(--muted); }
  .target { color: var(--muted); font-size: var(--font-size-sm); }
  .hint.root { color: var(--crit); border-color: currentColor; }
  .hint { font-size: var(--font-size-xs); border: 1px solid var(--border); border-radius: 999px; padding: 0 6px; }
  .selector-actions { display: flex; gap: 8px; flex-wrap: wrap; }
</style>
