<script lang="ts">
  import { notify } from "../lib/toasts";
  import type { SshServerConfig } from "../lib/types";
  import { formatDuration, needsShellConfigHint, outcomeStatusLabel, summarize, type ServerOutcome } from "../lib/multi-exec";
  import {
    copyMultiExecExport,
    defaultMultiExecExportFilename,
    formatMultiExecExport,
    saveMultiExecExport,
  } from "../lib/multi-exec-export";
  import { errorText } from "../lib/errors";
  import { t } from "../lib/locale";

  interface Props {
    command: string;
    outcomes: ServerOutcome[];
    servers: SshServerConfig[];
    /** The run loaded the shell's startup files. */
    loadShellConfig?: boolean;
  }

  let { command, outcomes, servers, loadShellConfig = false }: Props = $props();

  let headingEl = $state<HTMLHeadingElement | null>(null);
  let saving = $state(false);
  const labelOf = (id: string) => servers.find((s) => s.id === id)?.label ?? id;
  // An unavailable server reports why as an error code, not as command output.
  const shownOutput = (outcome: ServerOutcome) =>
    outcome.status === "unavailable" ? errorText(outcome.output) : outcome.output;

  // Keyboard users land on the results once they arrive.
  $effect(() => {
    if (outcomes.length > 0) {
      headingEl?.focus();
    }
  });

  async function copy(outcome: ServerOutcome) {
    if (await copyMultiExecExport(shownOutput(outcome))) notify("success", t("common.copied"));
    else notify("error", t("common.copyFailed"));
  }

  async function copyAll() {
    const content = formatMultiExecExport({ command, outcomes, servers });
    const ok = await copyMultiExecExport(content);
    if (ok) notify("success", t("multiExec.exportCopied"));
    else notify("error", t("multiExec.exportCopyFailed"));
  }

  async function saveTxt() {
    saving = true;
    try {
      const content = formatMultiExecExport({ command, outcomes, servers });
      const saved = await saveMultiExecExport(content, defaultMultiExecExportFilename());
      if (saved) {
        notify("success", t("multiExec.exportSaved", { path: saved }));
      }
    } catch (err) {
      notify("error", t("multiExec.exportSaveFailed", { error: errorText(err) }));
    } finally {
      saving = false;
    }
  }
</script>

<section class="results" aria-label={t("multiExec.resultsAria")}>
  <div class="results-head">
    <h2 tabindex="-1" bind:this={headingEl} aria-live="polite"><code>{command}</code> · {summarize(outcomes)}</h2>
    {#if outcomes.length > 0}
      <div class="export-actions">
        <button type="button" class="btn-secondary" onclick={copyAll}>{t("multiExec.exportCopy")}</button>
        <button type="button" class="btn-secondary" disabled={saving} onclick={saveTxt}>{t("multiExec.exportSave")}</button>
      </div>
    {/if}
  </div>
  {#if outcomes.length > 0}
    <p class="meta" role="note">{t("multiExec.exportReviewNotice")}</p>
  {/if}
  {#if needsShellConfigHint(outcomes, loadShellConfig)}
    <p class="hint" role="note">{t("multiExec.commandNotFoundHint")}</p>
  {/if}
  {#each outcomes as outcome (outcome.serverId)}
    <details open={outcome.status !== "ok"}>
      <summary>
        <span class={`status ${outcome.status}`}>{outcomeStatusLabel(outcome.status)}</span>
        <span class="name">{labelOf(outcome.serverId)}</span>
        {#if outcome.exitStatus !== null}<span class="meta">{t("multiExec.exitCode", { code: outcome.exitStatus })}</span>{/if}
        <span class="meta">{formatDuration(outcome.durationMs)}</span>
      </summary>
      {#if outcome.output}
        {#if outcome.truncated}<p class="meta">{t("multiExec.outputTruncated")}</p>{/if}
        <pre class="mono">{shownOutput(outcome)}</pre>
        <button type="button" class="btn-ghost" onclick={() => copy(outcome)}>{t("multiExec.copyOutput")}</button>
      {:else}
        <p class="meta">{t("multiExec.noOutput")}</p>
      {/if}
    </details>
  {/each}
</section>

<style>
  .results { display: grid; grid-template-columns: minmax(0, 1fr); min-width: 0; overflow-wrap: anywhere; gap: 6px; }
  .results-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; padding: 8px 12px; border: 1px solid var(--border); border-radius: var(--radius-xl); background: var(--surface); box-shadow: var(--shadow-md); }
  .results h2, .name { min-width: 0; max-width: 100%; }
  .results h2 { margin: 0; font-size: var(--font-size-md); font-weight: 650; display: flex; flex-wrap: wrap; align-items: center; gap: 4px 10px; }
  .results h2 code { padding: 2px 8px; border-radius: var(--radius-sm); background: var(--surface-alt); border: 1px solid var(--border); font-size: var(--font-size-sm); font-weight: 500; }
  .export-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); font-variant-numeric: tabular-nums; }
  .hint { margin: 0; padding: 9px 12px; border: 1px solid color-mix(in srgb, var(--warn) 35%, transparent); border-radius: var(--radius-lg); background: color-mix(in srgb, var(--warn) 9%, var(--surface)); font-size: var(--font-size-sm); color: var(--text); }
  .mono { font-family: var(--font-mono); }
  details { border: 1px solid var(--border); border-radius: var(--radius-xl); background: var(--surface); box-shadow: var(--shadow-sm); overflow: hidden; }
  summary { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; padding: 7px 12px; cursor: pointer; list-style: none; transition: background-color var(--motion-fast) ease-out; }
  summary::-webkit-details-marker { display: none; }
  summary::before { content: ""; width: 7px; height: 7px; flex-shrink: 0; border-right: 1.75px solid var(--muted); border-bottom: 1.75px solid var(--muted); transform: rotate(-45deg); transition: transform var(--motion-base) var(--motion-ease); }
  details[open] > summary::before { transform: rotate(45deg); }
  summary:hover { background: var(--surface-alt); }
  details[open] > summary { border-bottom: 1px solid var(--border); }
  .name { font-weight: 650; font-size: var(--font-size-md); margin-right: auto; }
  .status { font-size: var(--font-size-xs); font-weight: 650; border-radius: var(--radius-full); padding: 2px 10px; border: 1px solid color-mix(in srgb, currentColor 35%, transparent); background: color-mix(in srgb, currentColor 12%, transparent); }
  .status.ok { color: var(--ok); }
  .status.error, .status.root_refused, .status.auth_failed { color: var(--crit); }
  .status.timeout, .status.unavailable { color: var(--warn); }
  details > :not(summary) { margin-left: 12px; margin-right: 12px; }
  details > .meta { margin-top: 10px; margin-bottom: 10px; }
  details > .btn-ghost { margin-bottom: 10px; margin-top: 0; justify-self: start; }
  pre { margin-top: 12px; margin-bottom: 6px; max-height: 340px; overflow: auto; padding: 12px 14px; border-radius: var(--radius-lg); border: 1px solid var(--border); background: var(--surface-alt); font-size: var(--font-size-sm); line-height: 1.5; white-space: pre-wrap; word-break: break-word; }
</style>
