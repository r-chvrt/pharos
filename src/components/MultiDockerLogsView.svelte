<script lang="ts">
  import { notify } from "../lib/toasts";
  import { isPreview } from "../lib/docker";
  import { dockerErrorMessage, sshDockerApi } from "../lib/docker-ssh";
  import {
    eligibleDockerServers,
    formatMultiLogsForCopy,
    MAX_MULTI_LOG_CONTAINERS,
    mergeAndFilterMultiLogs,
    MULTI_LOG_TAIL_OPTIONS,
    parseDockerLogLines,
    type MultiLogEntry,
    type MultiLogTarget,
  } from "../lib/docker-multi-logs";
  import { t } from "../lib/locale";
  import type { TabState } from "../lib/ssh";
  import type { SshServerConfig } from "../lib/types";

  interface Props {
    servers: SshServerConfig[];
    tabStatus: Record<string, TabState["status"]>;
    dockerAllowRoot?: boolean;
    dockerRootConfirmed?: boolean;
    onclose: () => void;
  }

  let {
    servers,
    tabStatus,
    dockerAllowRoot = false,
    dockerRootConfirmed = false,
    onclose,
  }: Props = $props();

  const preview = isPreview();
  const eligible = $derived(
    eligibleDockerServers(servers, tabStatus, dockerAllowRoot, dockerRootConfirmed),
  );

  let targets = $state<MultiLogTarget[]>([]);
  let discoverErrors = $state<Array<{ serverId: string; serverLabel: string; message: string }>>([]);
  let discovering = $state(false);
  let selectedKeys = $state<string[]>([]);
  let tail = $state<number>(MULTI_LOG_TAIL_OPTIONS[0]);
  let requested = $state(0);
  let loadingLogs = $state(false);
  let rawEntries = $state<MultiLogEntry[]>([]);
  let logErrors = $state<Array<{ key: string; label: string; message: string }>>([]);
  let query = $state("");
  let serverFilter = $state("");
  let containerFilter = $state("");
  let copying = $state(false);

  const visibleEntries = $derived(
    mergeAndFilterMultiLogs(rawEntries, {
      query,
      serverId: serverFilter || null,
      targetKey: containerFilter || null,
    }),
  );

  const loadedServers = $derived.by(() => {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- local temporary
    const map = new Map<string, string>();
    for (const e of rawEntries) map.set(e.serverId, e.serverLabel);
    return [...map.entries()];
  });

  const loadedContainers = $derived.by(() => {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- local temporary
    const map = new Map<string, string>();
    for (const e of rawEntries) map.set(e.targetKey, `${e.serverLabel} / ${e.containerName}`);
    return [...map.entries()];
  });

  let discoverSeq = 0;

  async function discoverContainers() {
    const seq = ++discoverSeq;
    discovering = true;
    discoverErrors = [];
    const found: MultiLogTarget[] = [];
    const errs: Array<{ serverId: string; serverLabel: string; message: string }> = [];

    // One slow server must not delay the others; results keep the server order.
    const scanned = eligible;
    const lists = await Promise.allSettled(scanned.map((server) => sshDockerApi.ps(server.id)));
    // The servers changed meanwhile: a newer scan is running.
    if (seq !== discoverSeq) return;
    lists.forEach((list, index) => {
      const server = scanned[index]!;
      if (list.status === "rejected") {
        errs.push({ serverId: server.id, serverLabel: server.label, message: dockerErrorMessage(list.reason) });
        return;
      }
      for (const c of list.value) {
        found.push({
          key: `${server.id}:${c.id}`,
          serverId: server.id,
          serverLabel: server.label,
          containerId: c.id,
          containerName: c.name,
          state: c.state,
          health: c.health,
        });
      }
    });

    targets = found;
    discoverErrors = errs;
    const valid = new Set(found.map((item) => item.key));
    selectedKeys = selectedKeys.filter((k) => valid.has(k));
    discovering = false;
  }

  $effect(() => {
    if (eligible.length > 0) {
      void discoverContainers();
    } else {
      discoverSeq++;
      discovering = false;
      targets = [];
      selectedKeys = [];
    }
  });

  function toggleTarget(key: string) {
    if (selectedKeys.includes(key)) {
      selectedKeys = selectedKeys.filter((k) => k !== key);
    } else if (selectedKeys.length < MAX_MULTI_LOG_CONTAINERS) {
      selectedKeys = [...selectedKeys, key];
    }
  }

  function selectAllTargets() {
    selectedKeys = targets.slice(0, MAX_MULTI_LOG_CONTAINERS).map((item) => item.key);
  }

  function clearTargets() {
    selectedKeys = [];
  }

  async function fetchLogs() {
    const chosen = targets.filter((item) => selectedKeys.includes(item.key));
    if (chosen.length === 0) return;
    loadingLogs = true;
    requested = chosen.length;
    rawEntries = [];
    logErrors = [];
    const collected: MultiLogEntry[] = [];
    const errs: Array<{ key: string; label: string; message: string }> = [];

    // Servers in parallel, one command at a time on each connection.
    const serverIds = [...new Set(chosen.map((item) => item.serverId))];
    await Promise.all(serverIds.map(async (serverId) => {
      for (const target of chosen.filter((item) => item.serverId === serverId)) {
        try {
          const res = await sshDockerApi.logs(serverId, target.containerId, tail);
          collected.push(...parseDockerLogLines(target, res.text));
        } catch (err) {
          errs.push({
            key: target.key,
            label: `${target.serverLabel} / ${target.containerName}`,
            message: dockerErrorMessage(err),
          });
        }
      }
    }));

    rawEntries = collected;
    logErrors = errs;
    serverFilter = "";
    containerFilter = "";
    loadingLogs = false;
  }

  async function copyVisible() {
    if (copying || visibleEntries.length === 0) return;
    copying = true;
    try {
      await navigator.clipboard.writeText(formatMultiLogsForCopy(visibleEntries));
      notify("success", t("common.copied"));
    } catch {
      notify("error", t("common.copyFailed"));
    } finally {
      copying = false;
    }
  }
</script>

<section class="multi-logs" aria-labelledby="multi-logs-title">
  <header class="toolbar">
    <div class="title-group">
      <h1 id="multi-logs-title">{t("docker.multiLogsTitle")}</h1>
      <span class="badge">{t("common.readOnly")}</span>
      {#if preview}<span class="badge">{t("common.demo")}</span>{/if}
    </div>
    <button type="button" class="btn-secondary" onclick={onclose}>{t("common.backToClient")}</button>
  </header>

  <p class="meta">{t("docker.multiLogsIntro", { max: MAX_MULTI_LOG_CONTAINERS })}</p>

  {#if eligible.length === 0}
    <p class="meta" role="status">{t("docker.multiLogsNoServer")}</p>
  {:else}
    <div class="picker">
      <div class="picker-head">
        <strong>{t("docker.multiLogsSelectHeading", { count: selectedKeys.length, max: MAX_MULTI_LOG_CONTAINERS })}</strong>
        <div class="picker-actions">
          <button type="button" class="btn-ghost" disabled={discovering} onclick={discoverContainers}>
            {discovering ? "…" : t("common.refresh")}
          </button>
          <button type="button" class="btn-ghost" disabled={targets.length === 0} onclick={selectAllTargets}>
            {t("multiExec.selectAll")}
          </button>
          <button type="button" class="btn-ghost" disabled={selectedKeys.length === 0} onclick={clearTargets}>
            {t("multiExec.deselectAll")}
          </button>
        </div>
      </div>

      {#each discoverErrors as err (err.serverId)}
        <p class="error" role="alert">{err.serverLabel}: {err.message}</p>
      {/each}

      {#if targets.length === 0 && !discovering}
        <p class="meta">{t("docker.emptyServerFiltered")}</p>
      {:else}
        <div class="target-grid">
          {#each targets as target (target.key)}
            {@const checked = selectedKeys.includes(target.key)}
            <label class="target-chip" class:selected={checked}>
              <input
                type="checkbox"
                {checked}
                disabled={!checked && selectedKeys.length >= MAX_MULTI_LOG_CONTAINERS}
                onchange={() => toggleTarget(target.key)}
              />
              <span class="target-server">{target.serverLabel}</span>
              <span class="target-name">{target.containerName}</span>
            </label>
          {/each}
        </div>
      {/if}

      <div class="fetch-bar">
        <label class="tail-select">
          <span>{t("docker.multiLogsLines")}</span>
          <select bind:value={tail}>
            {#each MULTI_LOG_TAIL_OPTIONS as opt (opt)}
              <option value={opt}>{opt}</option>
            {/each}
          </select>
        </label>
        <button
          type="button"
          class="btn-primary"
          disabled={loadingLogs || selectedKeys.length === 0}
          onclick={fetchLogs}
        >
          {loadingLogs ? t("common.loading") : t("docker.multiLogsFetch")}
        </button>
      </div>
    </div>

    {#each logErrors as err (err.key)}
      <p class="error" role="alert">{err.label}: {err.message}</p>
    {/each}

    {#if !loadingLogs && requested > 0 && logErrors.length === requested}
      <p class="error" role="alert">{t("docker.multiLogsFailed")}</p>
    {:else if !loadingLogs && requested > 0 && rawEntries.length === 0}
      <p class="meta" role="status">{t("docker.noLog")}</p>
    {:else if rawEntries.length > 0}
      <div class="filter-bar">
        <input
          type="search"
          bind:value={query}
          placeholder={t("docker.multiLogsSearchPlaceholder")}
          aria-label={t("docker.multiLogsSearchAria")}
          spellcheck="false"
        />
        {#if loadedServers.length > 1}
          <select bind:value={serverFilter} aria-label={t("docker.multiLogsFilterServer")}>
            <option value="">{t("docker.multiLogsAllServers")}</option>
            {#each loadedServers as [id, label] (id)}
              <option value={id}>{label}</option>
            {/each}
          </select>
        {/if}
        {#if loadedContainers.length > 1}
          <select bind:value={containerFilter} aria-label={t("docker.multiLogsFilterContainer")}>
            <option value="">{t("docker.multiLogsAllContainers")}</option>
            {#each loadedContainers as [key, label] (key)}
              <option value={key}>{label}</option>
            {/each}
          </select>
        {/if}
        <span class="meta">{t("docker.multiLogsMatches", { shown: visibleEntries.length, total: rawEntries.length })}</span>
        <button type="button" class="btn-secondary" disabled={copying || visibleEntries.length === 0} onclick={copyVisible}>
          {t("common.copy")}
        </button>
      </div>

      {#if visibleEntries.length === 0}
        <p class="meta" role="status">{t("files.noMatchingLine")}</p>
      {:else}
        <div class="log-stream" role="log" aria-label={t("docker.multiLogsTitle")}>
          {#each visibleEntries as entry (entry.id)}
            <div class="log-row">
              <span class="log-origin">[{entry.serverLabel} / {entry.containerName}]</span>
              {#if entry.timestamp}<span class="log-ts">{entry.timestamp}</span>{/if}
              <span class="log-msg">{entry.message}</span>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  {/if}
</section>

<style>
  .multi-logs {
    overflow-wrap: anywhere;
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px 20px 20px;
  }
  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .title-group {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .title-group h1 {
    margin: 0;
    font-size: var(--font-size-2xl);
    font-weight: 700;
    letter-spacing: -0.02em;
  }
  .badge {
    font-size: var(--font-size-xs);
    padding: 2px 8px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border);
    color: var(--muted);
  }
  .meta {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--muted);
  }
  .error {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--crit);
  }
  .picker {
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-md);
    padding: 12px 14px;
    display: grid;
    gap: 10px;
    background: var(--surface);
  }
  .picker-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }
  .picker-actions,
  .fetch-bar,
  .filter-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .target-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .target-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-full);
    background: var(--surface-alt);
    font-size: var(--font-size-sm);
    cursor: pointer;
    transition: border-color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out;
  }
  .target-chip:hover {
    border-color: var(--border-strong);
    background: var(--surface-hover);
  }
  .target-chip.selected {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, var(--surface));
  }
  .target-server {
    color: var(--muted);
    font-size: var(--font-size-xs);
  }
  .tail-select {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--font-size-sm);
  }
  .filter-bar input[type="search"] {
    min-width: 220px;
    flex: 1;
  }
  .filter-bar select {
    width: auto;
  }
  .log-stream {
    flex: 1;
    min-height: 220px;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-sm);
    padding: 10px 12px;
    background: var(--surface);
    font-family: var(--font-mono);
    font-size: var(--font-size-sm);
    line-height: 1.45;
  }
  .log-row {
    display: flex;
    gap: 8px;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .log-origin {
    color: var(--accent);
    font-weight: 600;
    flex-shrink: 0;
  }
  .log-ts {
    color: var(--muted);
    flex-shrink: 0;
  }
  .log-msg {
    flex: 1;
  }
</style>
