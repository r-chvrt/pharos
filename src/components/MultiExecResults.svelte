<script lang="ts">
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
  let exportFeedback = $state<{ kind: "ok" | "error"; text: string } | null>(null);
  let saving = $state(false);
  const labelOf = (id: string) => servers.find((s) => s.id === id)?.label ?? id;
  // An unavailable server reports why as an error code, not as command output.
  const shownOutput = (outcome: ServerOutcome) =>
    outcome.status === "unavailable" ? errorText(outcome.output) : outcome.output;

  // Keyboard users land on the results once they arrive.
  $effect(() => {
    if (outcomes.length > 0) {
      exportFeedback = null;
      headingEl?.focus();
    }
  });

  async function copy(outcome: ServerOutcome) {
    await navigator.clipboard?.writeText(shownOutput(outcome)).catch(() => {});
  }

  async function copyAll() {
    const content = formatMultiExecExport({ command, outcomes, servers });
    const ok = await copyMultiExecExport(content);
    exportFeedback = ok
      ? { kind: "ok", text: t("multiExec.exportCopied") }
      : { kind: "error", text: t("multiExec.exportCopyFailed") };
  }

  async function saveTxt() {
    saving = true;
    exportFeedback = null;
    try {
      const content = formatMultiExecExport({ command, outcomes, servers });
      const saved = await saveMultiExecExport(content, defaultMultiExecExportFilename());
      if (saved) {
        exportFeedback = { kind: "ok", text: t("multiExec.exportSaved", { path: saved }) };
      }
    } catch (err) {
      exportFeedback = { kind: "error", text: t("multiExec.exportSaveFailed", { error: errorText(err) }) };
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
  {#if exportFeedback}
    <p class={exportFeedback.kind === "error" ? "export-error" : "meta"} role={exportFeedback.kind === "error" ? "alert" : "status"}>
      {exportFeedback.text}
    </p>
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
  .results { display: grid; gap: 6px; }
  .results-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; }
  .results h2 { margin: 0; font-size: var(--font-size-lg); }
  .export-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .export-error { margin: 0; font-size: var(--font-size-sm); color: var(--crit); }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .hint { margin: 0; padding: 6px 10px; border-left: 3px solid var(--warn); background: var(--surface); font-size: var(--font-size-sm); }
  .mono { font-family: var(--font-mono); }
  details { border: 1px solid var(--border); border-radius: 8px; padding: 6px 10px; }
  summary { display: flex; align-items: center; gap: 10px; cursor: pointer; }
  .status { font-size: var(--font-size-xs); font-weight: 600; border-radius: 999px; padding: 1px 8px; border: 1px solid currentColor; }
  .status.ok { color: var(--ok); }
  .status.error, .status.root_refused, .status.auth_failed { color: var(--crit); }
  .status.timeout, .status.unavailable { color: var(--warn); }
  pre { margin: 8px 0; max-height: 320px; overflow: auto; padding: 8px; border-radius: 6px; background: var(--surface-alt); font-size: var(--font-size-sm); white-space: pre-wrap; word-break: break-word; }
</style>
