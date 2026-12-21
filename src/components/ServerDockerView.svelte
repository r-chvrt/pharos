<script lang="ts">
  import { notify } from "../lib/toasts";
  import { onDestroy, tick } from "svelte";
  import type { SshServerConfig } from "../lib/types";
  import type { DockerContainer } from "../lib/docker";
  import { formatCpu, isPreview } from "../lib/docker";
  import { formatBytes } from "../lib/format";
  import { dateLocale, t, tn } from "../lib/locale";
  import Icon from "./Icon.svelte";
  import type { MessageKey } from "../lib/i18n";
  import {
    actionCommand,
    actionsFor,
    countContainers,
    dockerErrorMessage,
    filterLogLines,
    LOG_TAIL_OPTIONS,
    mergeMetrics,
    pollIntervalMs,
    sshDockerApi,
    type ContainerAction,
    type DockerLogs,
    type SshDockerContainer,
  } from "../lib/docker-ssh";

  interface Props {
    server: SshServerConfig;
    refreshIntervalSec: number;
    /** cAdvisor rows matched to this server, or null without a Prometheus label. */
    metrics: DockerContainer[] | null;
    /** Asks the parent to refresh the cAdvisor snapshot along with the list. */
    onRefreshMetrics?: () => void;
    /** True when dockerAllowRoot was loaded from disk and not yet confirmed in this session. */
    rootNeedsConfirm?: boolean;
    /** Explicitly confirms root Docker access for the current session. */
    onConfirmRoot?: () => Promise<void>;
    /** Refuses inherited root Docker access and leaves the tab without running any command. */
    onRefuseRoot?: () => void;
    /** Whether local container stop/unhealthy alerts are active. */
    alertsEnabled?: boolean;
    /** Toggles local container alerts. */
    onToggleAlerts?: (enabled: boolean) => void;
    /** Feeds freshly fetched containers into the shared alert tracker. */
    onContainers?: (rows: SshDockerContainer[]) => void;
  }

  let {
    server,
    refreshIntervalSec,
    metrics,
    onRefreshMetrics,
    rootNeedsConfirm = false,
    onConfirmRoot,
    onRefuseRoot,
    alertsEnabled = true,
    onToggleAlerts,
    onContainers,
  }: Props = $props();

  let containers = $state<SshDockerContainer[] | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let refreshedAt = $state<Date | null>(null);
  let query = $state("");
  let healthFilter = $state<"all" | "unhealthy" | "stopped">("all");

  let selected = $state<SshDockerContainer | null>(null);
  let logs = $state<DockerLogs | null>(null);
  let logsError = $state<string | null>(null);
  let logsLoading = $state(false);
  let tail = $state<number>(LOG_TAIL_OPTIONS[0]);
  let logQuery = $state("");
  let confirmingRoot = $state(false);

  let pending = $state<{ row: SshDockerContainer; action: ContainerAction } | null>(null);
  let acting = $state(false);
  let actionError = $state<string | null>(null);
  let actionDialog = $state<HTMLDialogElement | null>(null);
  let cancelActionBtn = $state<HTMLButtonElement | null>(null);
  let actionTrigger: HTMLElement | null = null;
  const preview = isPreview();

  const counts = $derived(containers ? countContainers(containers) : null);
  const rows = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    return mergeMetrics(containers ?? [], metrics)
      .filter((row) => !needle || row.name.toLowerCase().includes(needle) || row.image.toLowerCase().includes(needle))
      .filter((row) =>
        healthFilter === "unhealthy" ? row.health === "unhealthy" : healthFilter === "stopped" ? row.state !== "running" : true,
      )
      .sort((a, b) => a.name.localeCompare(b.name, dateLocale()));
  });
  const logLines = $derived(logs ? filterLogLines(logs.text, logQuery) : []);

  let listRequest = 0;
  let logRequest = 0;
  let disposed = false;

  onDestroy(() => {
    disposed = true;
    listRequest++;
    logRequest++;
  });

  async function refresh() {
    if (disposed || rootNeedsConfirm) return;
    const request = ++listRequest;
    loading = true;
    try {
      const next = await sshDockerApi.ps(server.id);
      if (request !== listRequest) return;
      containers = next;
      error = null;
      refreshedAt = new Date();
      onContainers?.(containers);
      if (selected) selected = containers.find((c) => c.id === selected!.id) ?? selected;
    } catch (err) {
      if (request !== listRequest) return;
      error = dockerErrorMessage(err);
    } finally {
      if (request === listRequest) loading = false;
    }
    onRefreshMetrics?.();
  }

  async function loadLogs() {
    if (!selected) return;
    const request = ++logRequest;
    logsLoading = true;
    logsError = null;
    try {
      const next = await sshDockerApi.logs(server.id, selected.id, tail);
      if (request !== logRequest) return;
      logs = next;
    } catch (err) {
      if (request !== logRequest) return;
      logs = null;
      logsError = dockerErrorMessage(err);
    } finally {
      if (request === logRequest) logsLoading = false;
    }
  }

  let logsPanel = $state<HTMLElement>();
  let logsTrigger: HTMLButtonElement | null = null;

  async function openLogs(container: SshDockerContainer, trigger: HTMLButtonElement) {
    logsTrigger = trigger;
    selected = container;
    logs = null;
    logQuery = "";
    void loadLogs();
    await tick();
    logsPanel?.focus({ preventScroll: true });
    logsPanel?.scrollIntoView({ block: "nearest" });
  }

  function closeLogs() {
    logRequest++;
    selected = null;
    logsTrigger?.focus();
    logsTrigger = null;
  }

  async function copyLogs() {
    try {
      await navigator.clipboard.writeText(logLines.join("\n"));
      notify("success", t("common.copied"));
    } catch {
      notify("error", t("common.copyFailed"));
    }
  }

  async function handleConfirmRoot() {
    if (!onConfirmRoot || confirmingRoot) return;
    confirmingRoot = true;
    error = null;
    try {
      await onConfirmRoot();
    } catch (err) {
      error = dockerErrorMessage(err);
    } finally {
      confirmingRoot = false;
    }
  }

  $effect(() => {
    if (rootNeedsConfirm) return;
    void refresh();
    const id = setInterval(() => { if (!loading) void refresh(); }, pollIntervalMs(refreshIntervalSec));
    return () => clearInterval(id);
  });

  $effect(() => {
    if (pending && actionDialog && !actionDialog.open) {
      actionDialog.showModal();
      cancelActionBtn?.focus();
    }
  });

  const ACTION_LABEL: Record<ContainerAction, MessageKey> = {
    start: "docker.actionStart",
    stop: "docker.actionStop",
    restart: "docker.actionRestart",
  };
  const CONFIRM_TITLE: Record<ContainerAction, MessageKey> = {
    start: "docker.confirmStartTitle",
    stop: "docker.confirmStopTitle",
    restart: "docker.confirmRestartTitle",
  };
  const DONE_TEXT: Record<ContainerAction, MessageKey> = {
    start: "docker.actionDoneStart",
    stop: "docker.actionDoneStop",
    restart: "docker.actionDoneRestart",
  };

  function askAction(row: SshDockerContainer, action: ContainerAction, event: MouseEvent) {
    actionTrigger = event.currentTarget as HTMLElement;
    actionError = null;
    pending = { row, action };
  }

  function closeAction() {
    if (actionDialog?.open) actionDialog.close();
    pending = null;
    actionError = null;
    actionTrigger?.focus();
    actionTrigger = null;
  }

  async function runAction() {
    if (!pending || acting) return;
    const { row, action } = pending;
    acting = true;
    actionError = null;
    try {
      await sshDockerApi.action(server.id, row.id, action);
      if (disposed) return;
      notify("success", t(DONE_TEXT[action], { name: row.name }));
      closeAction();
      await refresh();
      await tick();
      // The clicked button is replaced when the state changes: keep focus on the row.
      if (!disposed && (!document.activeElement || document.activeElement === document.body)) {
        document.querySelector<HTMLButtonElement>(`[data-actions-for="${row.id}"] button`)?.focus();
      }
    } catch (err) {
      const text = err instanceof Error ? err.message : String(err);
      actionError = text.includes("timeout") ? t("docker.actionTimeout") : dockerErrorMessage(err);
    } finally {
      acting = false;
    }
  }

  function healthLabel(health: SshDockerContainer["health"]): string {
    switch (health) {
      case "healthy":
        return t("docker.healthHealthy");
      case "unhealthy":
        return t("docker.healthUnhealthy");
      case "starting":
        return t("docker.healthStarting");
      default:
        return t("docker.healthNone");
    }
  }

  function stateTone(state: SshDockerContainer["state"]): string {
    return state === "running" ? "ok" : state === "restarting" || state === "paused" ? "warn" : "muted";
  }
</script>

<section class="server-docker" aria-label={t("docker.serverViewAria", { label: server.label })}>
  <header class="toolbar">
    <div class="title">
      <h1>{t("docker.title")}</h1>
      {#if server.username === "root"}
        <span class="badge" title={t("docker.readOnlyTitle")}>{t("common.readOnly")}</span>
      {/if}
      {#if preview}
        <span class="badge demo" title={t("common.demoTitle")}>{t("common.demo")}</span>
      {/if}
    </div>
    {#if !rootNeedsConfirm}
      <input type="search" placeholder={t("docker.filterPlaceholder")} bind:value={query} spellcheck="false" aria-label={t("docker.filterAria")} />
      {#if onToggleAlerts}
        <label class="alerts-toggle" title={t("docker.alertsToggleTitle")}>
          <input
            type="checkbox"
            checked={alertsEnabled}
            onchange={(e) => onToggleAlerts((e.currentTarget as HTMLInputElement).checked)}
          />
          <span>{t("docker.alertsToggle")}</span>
        </label>
      {/if}
      <button type="button" class="btn-secondary" disabled={loading} onclick={refresh}>{loading ? "…" : t("common.refresh")}</button>
    {/if}
  </header>

  {#if rootNeedsConfirm}
    <div class="root-gate" role="region" aria-label={t("docker.rootGateAria")}>
      <p class="root-warn" role="alert">{t("docker.rootGateWarning")}</p>
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
      <div class="root-gate-actions">
        <button type="button" class="btn-primary" disabled={confirmingRoot} onclick={handleConfirmRoot}>
          {confirmingRoot ? t("docker.rootGateConfirming") : t("docker.rootGateConfirm")}
        </button>
        <button type="button" class="btn-secondary" disabled={confirmingRoot} onclick={() => onRefuseRoot?.()}>
          {t("docker.rootGateRefuse")}
        </button>
      </div>
    </div>
  {:else}
    {#if server.username === "root"}
      <p class="root-warn" role="status">{t("docker.rootSessionBanner")}</p>
      <p class="meta">{t("docker.rootActionsDisabled")}</p>
    {/if}


    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}

  {#if counts}
    <div class="counters" role="group" aria-label={t("docker.summaryAria")}>
      <button type="button" class="counter" class:active={healthFilter === "all"} onclick={() => (healthFilter = "all")}>
        <strong>{counts.total}</strong><span>{tn("docker.counterContainer", counts.total)}</span>
      </button>
      <div class="counter ok"><strong>{counts.running}</strong><span>{tn("docker.counterRunning", counts.running)}</span></div>
      <button type="button" class="counter muted-tone" class:active={healthFilter === "stopped"} onclick={() => (healthFilter = healthFilter === "stopped" ? "all" : "stopped")}>
        <strong>{counts.stopped}</strong><span>{tn("docker.counterStopped", counts.stopped)}</span>
      </button>
      <div class="counter ok"><strong>{counts.healthy}</strong><span>{tn("docker.counterHealthy", counts.healthy)}</span></div>
      <button type="button" class="counter crit" class:active={healthFilter === "unhealthy"} onclick={() => (healthFilter = healthFilter === "unhealthy" ? "all" : "unhealthy")}>
        <strong>{counts.unhealthy}</strong><span>{t("docker.counterUnhealthy")}</span>
      </button>
      {#if counts.starting > 0}
        <div class="counter warn"><strong>{counts.starting}</strong><span>{t("docker.counterStarting")}</span></div>
      {/if}
      <div class="counter muted-tone"><strong>{counts.noHealthcheck}</strong><span>{t("docker.counterNoHealthcheck")}</span></div>
    </div>
    <p class="meta" aria-live="polite">
      {#if refreshedAt}{t("docker.serverRefreshed", { time: refreshedAt.toLocaleTimeString(dateLocale()), seconds: pollIntervalMs(refreshIntervalSec) / 1000 })}{/if}
      {#if metrics === null}{t("docker.serverMetricsHint")}{/if}
    </p>
  {:else if !error}
    <p class="meta">{t("docker.readingContainers")}</p>
  {/if}

  <div class="body" class:with-logs={selected !== null}>
    {#if containers}
      <div class="table-wrap">
        <table>
          <caption class="visually-hidden">{t("docker.serverTableCaption", { label: server.label })}</caption>
          <thead>
            <tr>
              <th scope="col">{t("docker.colName")}</th>
              <th scope="col">{t("docker.colHealth")}</th>
              <th scope="col">{t("docker.colState")}</th>
              <th scope="col">{t("docker.colImage")}</th>
              <th scope="col" class="num">{t("docker.colCpu")}</th>
              <th scope="col" class="num">{t("docker.colMemory")}</th>
              <th scope="col"><span class="visually-hidden">{t("docker.colActions")}</span></th>
              <th scope="col"><span class="visually-hidden">{t("docker.colLogs")}</span></th>
            </tr>
          </thead>
          <tbody>
            {#each rows as row (row.id)}
              <tr class:selected={selected?.id === row.id}>
                <th scope="row" class="name">{row.name}</th>
                <td><span class={`pill health-${row.health}`}>{healthLabel(row.health)}</span></td>
                <td><span class={`state ${stateTone(row.state)}`} title={row.status}>{row.status}</span></td>
                <td class="image" title={row.image}>{row.image}</td>
                <td class="num" data-label={t("docker.colCpu")}>{row.metrics ? formatCpu(row.metrics.cpuPercent) : "—"}</td>
                <td class="num" data-label={t("docker.colMemory")}>{row.metrics?.memoryUsedBytes != null ? formatBytes(row.metrics.memoryUsedBytes) : "—"}</td>
                <td class="row-actions" data-actions-for={row.id}>
                  {#each actionsFor(row.state, server.username) as action (action)}
                    <button
                      type="button"
                      class="btn-ghost"
                      onclick={(e) => askAction(row, action, e)}
                      aria-label={t("docker.actionAria", { action: t(ACTION_LABEL[action]), name: row.name })}
                    >{t(ACTION_LABEL[action])}</button>
                  {/each}
                </td>
                <td><button type="button" class="btn-ghost" onclick={(event) => openLogs(row, event.currentTarget)} aria-label={t("docker.logsAria", { name: row.name })}>{t("docker.colLogs")}</button></td>
              </tr>
            {:else}
              <tr><td colspan="8" class="empty">{t("docker.emptyServerFiltered")}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}

    {#if selected}
      <aside class="logs" bind:this={logsPanel} tabindex="-1" aria-label={t("docker.logsAria", { name: selected.name })}>
        <header class="logs-head">
          <strong>{t("docker.logsHeading", { name: selected.name })}</strong>
          <button type="button" class="btn-ghost logs-close" aria-label={t("docker.closeLogsAria")} onclick={closeLogs}><Icon name="close" size={14} /></button>
        </header>
        <div class="logs-tools">
          <label>
            {t("docker.lastLines")}
            <select bind:value={tail} onchange={loadLogs}>
              {#each LOG_TAIL_OPTIONS as n (n)}<option value={n}>{n}</option>{/each}
            </select>
          </label>
          <input type="search" placeholder={t("docker.searchLogsPlaceholder")} bind:value={logQuery} aria-label={t("docker.searchLogsAria")} />
          <button type="button" class="btn-secondary" disabled={logsLoading} onclick={loadLogs}>{logsLoading ? "…" : t("common.reload")}</button>
          <button type="button" class="btn-ghost" disabled={logLines.length === 0} onclick={copyLogs}>{t("common.copy")}</button>
        </div>
        {#if logsError}
          <p class="error" role="alert">{logsError}</p>
        {:else if logs}
          {#if logs.truncated}
            <p class="warn" role="status">{t("docker.logsTruncated")}</p>
          {/if}
          <pre class="log-text">{logLines.length ? logLines.join("\n") : logQuery ? t("files.noMatchingLine") : t("docker.noLog")}</pre>
          <p class="meta">{tn("docker.logsShown", logLines.length)}</p>
        {:else}
          <p class="meta">{t("docker.loadingLogs")}</p>
        {/if}
      </aside>
    {/if}
  </div>
  {/if}
</section>

{#if pending}
  <dialog
    class="modal"
    bind:this={actionDialog}
    role="alertdialog"
    aria-labelledby="docker-action-title"
    oncancel={(e) => {
      e.preventDefault();
      if (!acting) closeAction();
    }}
  >
    <h2 id="docker-action-title">{t(CONFIRM_TITLE[pending.action], { name: pending.row.name })}</h2>
    <p class="meta">{t("docker.confirmActionBody", { server: server.label })}</p>
    <code class="command">{actionCommand(pending.action, pending.row.id)}</code>
    {#if pending.action !== "start"}
      <p class="warn">{t("docker.confirmActionWarning")}</p>
    {/if}
    {#if actionError}<p class="error" role="alert">{actionError}</p>{/if}
    <div class="dialog-actions">
      <button type="button" class="btn-secondary" bind:this={cancelActionBtn} disabled={acting} onclick={closeAction}>
        {t("common.cancel")}
      </button>
      <button type="button" class="btn-primary" disabled={acting} onclick={runAction}>
        {acting ? t("docker.actionRunning") : t(ACTION_LABEL[pending.action])}
      </button>
    </div>
  </dialog>
{/if}

<style>
  .server-docker { container: docker / inline-size; flex: 1; min-height: 0; display: flex; flex-direction: column; padding: 14px 20px 20px; gap: 12px; overflow: auto; }
  .toolbar { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .alerts-toggle { display: inline-flex; flex-direction: row; align-items: center; gap: 6px; font-size: var(--font-size-sm); color: var(--muted); cursor: pointer; }
  .title { display: flex; align-items: center; gap: 8px; margin-right: auto; }
  .title h1 { margin: 0; font-size: var(--font-size-2xl); font-weight: 700; letter-spacing: -0.02em; }
  .badge { font-size: var(--font-size-xs); padding: 2px 8px; border-radius: var(--radius-full); border: 1px solid var(--border); color: var(--muted); }
  .badge.demo { border-color: var(--warn); color: var(--warn); }
  .toolbar input[type="search"] { width: auto; flex: 0 1 260px; min-width: min(180px, 100%); }
  .counters { display: flex; flex-wrap: wrap; gap: 8px; }
  .counter { display: flex; flex-direction: column; align-items: flex-start; min-width: 92px; padding: 8px 14px; border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-sm); background: var(--surface); color: var(--text); font: inherit; text-align: left; transition: border-color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out; }
  button.counter { cursor: pointer; }
  button.counter:hover { border-color: var(--accent); background: var(--surface-hover); }
  .counter strong { font-size: var(--font-size-2xl); line-height: 1.1; }
  .counter span { font-size: var(--font-size-sm); color: var(--muted); }
  .counter.ok strong { color: var(--ok); }
  .counter.warn strong { color: var(--warn); }
  .counter.crit strong { color: var(--crit); }
  .counter.active { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 8%, var(--surface)); box-shadow: 0 0 0 1px var(--accent); }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .body { flex: 1; min-height: 140px; display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; }
  .body.with-logs { grid-template-columns: minmax(0, 1fr) minmax(320px, 45%); }
  @container docker (max-width: 1120px) {
    .body.with-logs {
      min-height: 380px;
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: minmax(140px, 2fr) minmax(220px, 3fr);
    }
  }
  @container docker (max-width: 850px) {
    .server-docker .counters { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 5px; }
    .counters .counter { flex-direction: row; align-items: baseline; gap: 6px; padding: 4px 8px; overflow-wrap: anywhere; }
    .counters .counter strong { font-size: var(--font-size-lg); }
  }
  @container table-area (max-width: 64rem) {
    .table-wrap table, .table-wrap tbody { display: block; }
    .table-wrap thead { position: absolute; clip-path: inset(50%); width: 1px; height: 1px; overflow: hidden; }
    .table-wrap tbody tr {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto auto;
      gap: 6px 12px;
      padding: 9px;
      border-bottom: 1px solid var(--border);
      align-items: center;
    }
    .table-wrap tbody :is(th, td) {
      white-space: normal;
      overflow-wrap: anywhere;
      border: 0;
      padding: 0;
    }
    .table-wrap .image { max-width: none; }
    .table-wrap .row-actions { grid-column: span 2; flex-wrap: wrap; }
    .table-wrap .empty { grid-column: 1 / -1; }
    .table-wrap .num::before { content: attr(data-label) " "; color: var(--muted); }
  }
  .table-wrap { container: table-area / inline-size; overflow: auto; min-height: 0; border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); background: var(--surface); }
  table { width: 100%; border-collapse: collapse; font-size: var(--font-size-md); }
  th, td { padding: 6px 10px; border-bottom: 1px solid var(--border); text-align: left; white-space: nowrap; }
  thead th { position: sticky; top: 0; background: var(--surface-alt); font-weight: 600; color: var(--muted); font-size: var(--font-size-sm); }
  tbody tr:last-child :is(th, td) { border-bottom: 0; }
  tbody tr:hover { background: var(--surface-hover); }
  tr.selected { background: var(--surface-hover); }
  .name { font-weight: 600; }
  .image { max-width: 220px; overflow: hidden; text-overflow: ellipsis; color: var(--muted); }
  .num { text-align: right; font-variant-numeric: tabular-nums; }
  .empty { text-align: center; color: var(--muted); }
  .pill { font-size: var(--font-size-sm); padding: 1px 8px; border-radius: var(--radius-full); border: 1px solid var(--border); }
  .health-healthy { color: var(--ok); border-color: var(--ok); }
  .health-unhealthy { color: var(--crit); border-color: var(--crit); font-weight: 600; }
  .health-starting { color: var(--warn); border-color: var(--warn); }
  .health-none { color: var(--muted); }
  .state { font-size: var(--font-size-sm); }
  .state.ok { color: var(--ok); }
  .state.warn { color: var(--warn); }
  .state.muted { color: var(--muted); }
  .logs { min-width: 0; overflow-wrap: anywhere; display: flex; flex-direction: column; min-height: 0; border: 1px solid var(--border); border-radius: var(--radius-xl); box-shadow: var(--shadow-md); background: var(--surface); padding: 12px 14px; gap: 10px; }
  .logs-head { display: flex; align-items: center; justify-content: space-between; }
  .logs-close { display: inline-flex; align-items: center; justify-content: center; padding: 5px; }
  .logs:focus-visible { outline-offset: -2px; }
  .logs-tools { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: var(--font-size-sm); }
  .logs-tools input { flex: 1; min-width: 140px; }
  .log-text { flex: 1; min-height: 0; margin: 0; overflow: auto; padding: 10px; border-radius: var(--radius-lg); background: var(--surface-alt); font-family: var(--font-mono, monospace); font-size: var(--font-size-sm); line-height: 1.45; white-space: pre-wrap; word-break: break-all; user-select: text; }
  .root-warn, .warn { margin: 0; font-size: var(--font-size-md); }
  .root-warn { padding: 8px 12px; border-radius: var(--radius-lg); color: var(--crit); background: color-mix(in srgb, var(--crit) 10%, transparent); border: 1px solid color-mix(in srgb, var(--crit) 45%, transparent); }
  .root-gate { display: flex; flex-direction: column; gap: 10px; max-width: 640px; }
  .root-gate-actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .error { margin: 0; color: var(--crit); overflow-wrap: anywhere; }
  .warn { color: var(--warn); }
  .row-actions { display: flex; gap: 4px; }
  dialog.modal { width: min(480px, calc(100% - 32px)); margin: auto; color: var(--text); background: var(--surface); border: 1px solid var(--border-strong); border-radius: var(--radius-xl); padding: 18px 20px; gap: 12px; box-shadow: var(--shadow-lg); }
  dialog.modal[open] { display: grid; }
  dialog.modal::backdrop { background: color-mix(in srgb, black 45%, transparent); }
  dialog.modal h2 { margin: 0; font-size: var(--font-size-lg); }
  .command { display: block; padding: 8px 10px; border-radius: var(--radius-lg); background: var(--surface-alt); font-family: var(--font-mono, monospace); font-size: var(--font-size-sm); user-select: text; }
  .dialog-actions { display: flex; justify-content: flex-end; gap: 8px; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
</style>
