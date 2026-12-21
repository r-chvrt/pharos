<script lang="ts">
  import { onMount } from "svelte";
  import { errorText } from "../lib/errors";
  import { t } from "../lib/locale";
  import { clearEventLog, EVENT_LOG_CLEAR_EVENT } from "../lib/event-log";
  import { formatDuration, outcomeStatusLabel, summarize } from "../lib/multi-exec";
  import {
    HISTORY_RETENTION_CHOICES,
    formatHistoryDate,
    historyApi,
    retentionLabel,
    type HistoryEntry,
    type HistoryOutcome,
  } from "../lib/multi-exec-history";

  interface Props {
    onReuse: (command: string) => void;
  }

  let { onReuse }: Props = $props();

  let entries = $state<HistoryEntry[]>([]);
  let retentionDays = $state<number>(30);
  let lastSkippedSecret = $state(false);
  let loading = $state(true);
  let busy = $state(false);
  let confirmClear = $state(false);
  let error = $state<string | null>(null);

  const shownOutput = (outcome: HistoryOutcome) =>
    outcome.status === "unavailable" ? errorText(outcome.output) : outcome.output;

  export async function refresh() {
    error = null;
    try {
      const snap = await historyApi.list();
      entries = snap.entries;
      retentionDays = snap.retentionDays;
      lastSkippedSecret = snap.lastSkippedSecret;
    } catch (err) {
      error = errorText(err);
    } finally {
      loading = false;
    }
  }

  async function onRetentionChange(event: Event) {
    const days = Number((event.currentTarget as HTMLSelectElement).value);
    busy = true;
    confirmClear = false;
    error = null;
    try {
      const snap = await historyApi.setRetention(days);
      entries = snap.entries;
      retentionDays = snap.retentionDays;
      lastSkippedSecret = snap.lastSkippedSecret;
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function remove(id: string) {
    busy = true;
    error = null;
    try {
      const snap = await historyApi.deleteEntry(id);
      entries = snap.entries;
      retentionDays = snap.retentionDays;
      lastSkippedSecret = snap.lastSkippedSecret;
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function clearAll() {
    busy = true;
    confirmClear = false;
    error = null;
    try {
      const snap = await historyApi.clear();
      entries = snap.entries;
      retentionDays = snap.retentionDays;
      lastSkippedSecret = snap.lastSkippedSecret;
      clearEventLog();
      window.dispatchEvent(new Event(EVENT_LOG_CLEAR_EVENT));
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void refresh();
  });
</script>

<section class="history" aria-labelledby="multi-exec-history-title">
  <header class="history-head">
    <h2 id="multi-exec-history-title">{t("multiExecHistory.title")}</h2>
    <div class="history-controls">
      <label class="retention">
        <span>{t("multiExecHistory.retentionLabel")}</span>
        <select value={retentionDays} disabled={busy} onchange={onRetentionChange}>
          {#each HISTORY_RETENTION_CHOICES as days (days)}
            <option value={days}>{retentionLabel(days)}</option>
          {/each}
        </select>
      </label>
      {#if entries.length > 0}
        {#if confirmClear}
          <button type="button" class="btn-secondary danger" disabled={busy} onclick={clearAll}>
            {t("multiExecHistory.confirmClear")}
          </button>
          <button type="button" class="btn-ghost" disabled={busy} onclick={() => (confirmClear = false)}>
            {t("common.cancel")}
          </button>
        {:else}
          <button type="button" class="btn-ghost" disabled={busy} onclick={() => (confirmClear = true)}>
            {t("multiExecHistory.clear")}
          </button>
        {/if}
      {/if}
    </div>
  </header>

  <p class="meta">{t("multiExecHistory.secretHint")}</p>

  {#if lastSkippedSecret}
    <p class="notice" role="status">{t("multiExecHistory.skippedSecretNotice")}</p>
  {/if}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  {#if loading}
    <p class="meta">{t("multiExecHistory.loading")}</p>
  {:else if retentionDays === 0}
    <p class="meta">{t("multiExecHistory.disabled")}</p>
  {:else if entries.length === 0}
    <p class="meta">{t("multiExecHistory.empty")}</p>
  {:else}
    <div class="history-list">
      {#each entries as entry (entry.id)}
        <details class="history-entry">
          <summary>
            <span class="entry-date">{formatHistoryDate(entry.timestampUnix)}</span>
            <code class="mono entry-cmd">{entry.command}</code>
            <span class="meta">{summarize(entry.outcomes)}</span>
          </summary>
          <div class="entry-actions">
            <button type="button" class="btn-ghost" onclick={() => onReuse(entry.command)}>
              {t("multiExecHistory.reuse")}
            </button>
            <button type="button" class="btn-ghost danger" disabled={busy} onclick={() => remove(entry.id)}>
              {t("common.delete")}
            </button>
          </div>
          <div class="entry-outcomes">
            {#each entry.outcomes as outcome (outcome.serverId)}
              <div class="outcome-card">
                <div class="outcome-head">
                  <span class={`status ${outcome.status}`}>{outcomeStatusLabel(outcome.status)}</span>
                  <strong>{outcome.serverLabel}</strong>
                  {#if outcome.exitStatus !== null}
                    <span class="meta">{t("multiExec.exitCode", { code: outcome.exitStatus })}</span>
                  {/if}
                  <span class="meta">{formatDuration(outcome.durationMs)}</span>
                </div>
                {#if outcome.output}
                  {#if outcome.truncated}<p class="meta">{t("multiExec.outputTruncated")}</p>{/if}
                  <pre class="mono">{shownOutput(outcome)}</pre>
                {:else}
                  <p class="meta">{t("multiExec.noOutput")}</p>
                {/if}
              </div>
            {/each}
          </div>
        </details>
      {/each}
    </div>
  {/if}
</section>

<style>
  .history { border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); padding: 16px; display: grid; gap: 12px; background: var(--surface); }
  .history-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .history-head h2 { margin: 0; font-size: var(--font-size-lg); font-weight: 650; letter-spacing: -0.01em; }
  .history-controls { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .retention { display: inline-flex; flex-direction: row; align-items: center; gap: 8px; font-size: var(--font-size-sm); color: var(--muted); }
  .retention select { width: auto; min-width: 140px; }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); line-height: 1.45; }
  .notice { margin: 0; padding: 9px 12px; border: 1px solid color-mix(in srgb, var(--warn) 35%, transparent); border-radius: var(--radius-lg); background: color-mix(in srgb, var(--warn) 9%, var(--surface)); font-size: var(--font-size-sm); }
  .error { margin: 0; color: var(--crit); font-size: var(--font-size-sm); }
  .history-list { display: grid; gap: 6px; }
  .history-entry { border: 1px solid var(--border); border-radius: var(--radius-lg); background: var(--surface-alt); overflow: hidden; transition: border-color var(--motion-fast) ease-out; }
  .history-entry:hover { border-color: var(--border-strong); }
  .history-entry summary { display: flex; align-items: center; gap: 6px 12px; flex-wrap: wrap; cursor: pointer; padding: 9px 12px; list-style: none; }
  .history-entry summary::-webkit-details-marker { display: none; }
  .history-entry summary::before { content: ""; width: 6px; height: 6px; flex-shrink: 0; border-right: 1.75px solid var(--muted); border-bottom: 1.75px solid var(--muted); transform: rotate(-45deg); transition: transform var(--motion-base) var(--motion-ease); }
  .history-entry[open] > summary::before { transform: rotate(45deg); }
  .history-entry[open] > summary { border-bottom: 1px solid var(--border); }
  .entry-date { font-size: var(--font-size-xs); color: var(--muted); white-space: nowrap; font-variant-numeric: tabular-nums; }
  .entry-cmd { font-size: var(--font-size-sm); word-break: break-word; margin-right: auto; }
  .entry-actions { display: flex; gap: 4px; padding: 8px 12px 0; }
  .entry-outcomes { display: grid; gap: 8px; padding: 8px 12px 12px; }
  .outcome-card { border: 1px solid var(--border); border-radius: var(--radius-lg); padding: 10px 12px; background: var(--surface); display: grid; gap: 6px; }
  .outcome-head { display: flex; align-items: center; gap: 8px 12px; flex-wrap: wrap; }
  .status { font-size: var(--font-size-xs); font-weight: 650; border-radius: var(--radius-full); padding: 2px 10px; border: 1px solid color-mix(in srgb, currentColor 35%, transparent); background: color-mix(in srgb, currentColor 12%, transparent); }
  .status.ok { color: var(--ok); }
  .status.error, .status.root_refused, .status.auth_failed { color: var(--crit); }
  .status.timeout, .status.unavailable { color: var(--warn); }
  .mono { font-family: var(--font-mono); }
  pre { margin: 0; max-height: 240px; overflow: auto; padding: 10px 12px; border-radius: var(--radius-md); border: 1px solid var(--border); background: var(--surface-alt); font-size: var(--font-size-sm); line-height: 1.5; white-space: pre-wrap; word-break: break-word; }
  .danger { color: var(--crit); }
</style>
