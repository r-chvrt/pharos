<script lang="ts">
  import { errorText } from "../lib/errors";
  import type { MessageKey } from "../lib/i18n";
  import { hasMessage, t, tn } from "../lib/locale";
  import { onMount } from "svelte";
  import type { SshServerConfig } from "../lib/types";
  import { formatBytes, formatUptime } from "../lib/format";
  import {
    containerMemoryPercent,
    dockerApi,
    dockerSourceFor,
    filterContainers,
    firstDirection,
    formatAge,
    formatCpu,
    hostDetail,
    hostLabel,
    isPreview,
    memoryLimitLabel,
    plural,
    sourceEmptyMessage,
    sortContainers,
    stateLabel,
    summarize,
    visibleRows,
    RENDER_LIMIT,
    type DockerContainer,
    type DockerSnapshot,
    type DockerSortKey,
    type DockerSourceSnapshot,
  } from "../lib/docker";

  let {
    server = null,
    onSnapshot,
  }: {
    server?: Pick<SshServerConfig, "prometheusLabel"> | null;
    onSnapshot?: (snapshot: DockerSnapshot) => void;
  } = $props();
  let snapshot = $state<DockerSnapshot | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let query = $state("");
  let sortKey = $state<DockerSortKey>("name");
  let ascending = $state(true);
  let refreshedAt = $state<number | null>(null);
  const preview = isPreview();

  const sources = $derived.by(() => {
    if (!snapshot) return [];
    if (!server) return snapshot.sources;
    const source = dockerSourceFor(server, snapshot);
    return source ? [source] : [];
  });
  const totals = $derived(summarize(sources.flatMap((source) => source.containers)));

  async function refresh() {
    loading = true;
    error = null;
    try {
      const next = await dockerApi.snapshot();
      snapshot = next;
      onSnapshot?.(next);
      refreshedAt = Math.floor(Date.now() / 1000);
    } catch (err) {
      error = errorText(err);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void refresh();
  });

  function sortBy(key: DockerSortKey) {
    if (sortKey === key) {
      ascending = !ascending;
    } else {
      sortKey = key;
      ascending = firstDirection(key);
    }
  }

  function ariaSort(key: DockerSortKey): "ascending" | "descending" | "none" {
    if (sortKey !== key) return "none";
    return ascending ? "ascending" : "descending";
  }

  function sortMark(key: DockerSortKey): string {
    return sortKey === key ? (ascending ? " ▲" : " ▼") : "";
  }

  function rows(source: DockerSourceSnapshot): DockerContainer[] {
    return sortContainers(filterContainers(source.containers, query), sortKey, ascending);
  }

  function clock(unix: number | null): string {
    if (unix === null) return "—";
    return new Date(unix * 1000).toLocaleTimeString("fr-FR", {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
  }

  function missingLabel(source: DockerSourceSnapshot): string {
    const metrics = source.missing
      .map((code) => (hasMessage(`dockerMetrics.${code}`) ? t(`dockerMetrics.${code}` as MessageKey) : code))
      .join(", ");
    return tn("dockerMetrics.unavailable", source.missing.length, { metrics });
  }

  function stateClass(state: DockerContainer["state"]): string {
    return state === "running" ? "ok" : state === "stopped" ? "warn" : "unknown";
  }
</script>

<section class="docker-view" aria-label="Conteneurs Docker (lecture seule)">
  <header class="toolbar">
    <div class="title">
      <h1>Conteneurs</h1>
      <span class="badge ro" title="Aucune action possible : ni démarrage, ni arrêt, ni redémarrage">
        Lecture seule
      </span>
      {#if preview}
        <span class="badge demo" title="Valeurs inventées, affichées uniquement dans le navigateur">
          Démonstration
        </span>
      {/if}
    </div>

    <label class="filter">
      <span class="visually-hidden">Filtrer les conteneurs</span>
      <input type="search" placeholder="Filtrer par nom ou image…" bind:value={query} spellcheck="false" />
    </label>

    <button type="button" class="btn-secondary" disabled={loading} onclick={refresh}>
      {loading ? "…" : "Rafraîchir"}
    </button>
  </header>

  <p class="summary" aria-live="polite">
    {#if totals}
      {plural(totals.total, "conteneur", "conteneurs")} · {totals.known === 0
        ? "état inconnu"
        : plural(totals.running, "actif", "actifs")} · CPU connu {formatCpu(totals.cpuPercent)}
    {:else}
      Chargement des sources…
    {/if}
    {#if refreshedAt}
      <span class="muted"> · actualisé à {clock(refreshedAt)}</span>
    {/if}
  </p>

  {#if error}
    <p class="banner error" role="alert">{error}</p>
  {/if}

  {#if snapshot}
    {#if sources.length === 0}
      <p class="empty">
        {server ? "Aucun cAdvisor associé à cet hôte." : "Aucune source Prometheus activée. Ajoute une source dans les réglages."}
      </p>
    {:else}
      {#each sources as source (source.sourceId)}
        {@const list = rows(source)}
        {@const empty = sourceEmptyMessage(source, list.length)}
        <section class="source" aria-label={source.sourceName}>
          <header class="source-head">
            <div>
              <strong>{source.sourceName}</strong>
              <span class="url">{source.url}</span>
            </div>
            {#if source.status === "ok"}
              <span class="chip ok">{plural(source.containers.length, "conteneur", "conteneurs")}</span>
            {:else if source.status === "partial"}
              <span class="chip warn">Partiel</span>
            {:else if source.status === "noCadvisor"}
              <span class="chip warn">cAdvisor non disponible</span>
            {:else}
              <span class="chip crit">Erreur</span>
            {/if}
          </header>

          {#if source.status === "error"}
            <p class="banner error" role="alert">
              {source.error ? errorText(source.error) : "Lecture impossible sur cette source."}
            </p>
          {:else if source.status === "noCadvisor"}
            <p class="banner warn">
              Cette source ne publie aucune métrique <code>container_*</code> : cAdvisor n'y est pas
              installé ou n'est pas récolté. Aucun chiffre n'est affiché à la place.
            </p>
          {:else}
            {#if source.status === "partial"}
              <p class="banner warn" role="status">
                Lecture partielle : {missingLabel(source)}. Les colonnes concernées affichent « — ».
                {#if source.error}
                  <span class="detail">Dernière erreur : {errorText(source.error)}</span>
                {/if}
              </p>
            {/if}
            {#if empty}
              <p class="empty">{empty}</p>
            {:else}
              {#if list.length > RENDER_LIMIT}
                <p class="banner warn" role="status">
                  {RENDER_LIMIT} conteneurs sur {list.length} affichés (tri courant) : affine le filtre pour
                  voir les autres.
                </p>
              {/if}
              <div class="table-wrap">
                <table>
                  <caption class="visually-hidden">
                    Conteneurs de {source.sourceName}, lecture seule
                  </caption>
                  <thead>
                    <tr>
                      <th scope="col" aria-sort={ariaSort("name")}>
                        <button type="button" onclick={() => sortBy("name")}>Conteneur{sortMark("name")}</button>
                      </th>
                      <th scope="col">Hôte</th>
                      <th scope="col">Image</th>
                      <th scope="col">État</th>
                      <th scope="col" class="num" aria-sort={ariaSort("cpu")}>
                        <button type="button" onclick={() => sortBy("cpu")}>CPU{sortMark("cpu")}</button>
                      </th>
                      <th scope="col" class="num" aria-sort={ariaSort("memory")}>
                        <button type="button" onclick={() => sortBy("memory")}>Mémoire{sortMark("memory")}</button>
                      </th>
                      <th scope="col" class="num" aria-sort={ariaSort("restarts")}>
                        <button type="button" onclick={() => sortBy("restarts")}>Redémarrages{sortMark("restarts")}</button>
                      </th>
                      <th scope="col" class="num">Uptime</th>
                      <th scope="col" class="num">Dernier vu</th>
                    </tr>
                  </thead>
                  <tbody>
                    {#each visibleRows(list) as row (`${row.server ?? ""}/${row.job ?? ""}/${row.instance ?? ""}/${row.name}`)}
                      {@const percent = containerMemoryPercent(row)}
                      {@const limitMissing = source.missing.includes("limite mémoire")}
                      <tr>
                        <td class="mono name">{row.name}</td>
                        <td class="mono host" title={hostDetail(row)}>{hostLabel(row)}</td>
                        <td class="mono image" title={row.image ?? ""}>{row.image ?? "—"}</td>
                        <td>
                          <span class="chip {stateClass(row.state)}">{stateLabel(row.state)}</span>
                        </td>
                        <td class="num">{formatCpu(row.cpuPercent)}</td>
                        <td class="num">
                          {#if row.memoryUsedBytes !== null}
                            {formatBytes(row.memoryUsedBytes)}
                            <span class="muted">/ {memoryLimitLabel(row, limitMissing)}</span>
                            {#if percent !== null}
                              <span class="muted">({percent.toFixed(0)} %)</span>
                            {/if}
                          {:else}
                            —
                          {/if}
                        </td>
                        <td class="num">{row.restarts ?? "—"}</td>
                        <td class="num">{formatUptime(row.uptimeSeconds)}</td>
                        <td class="num">{formatAge(row.lastSeenSeconds)}</td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              </div>
            {/if}
          {/if}
        </section>
      {/each}
    {/if}
  {:else if loading}
    <p class="empty">Chargement…</p>
  {/if}

  <footer class="foot">
    Métriques cAdvisor lues via Prometheus. Aucune action n'est possible ici (démarrer, arrêter,
    redémarrer, journaux) et Pharos n'accède ni au socket Docker ni à une commande <code>docker</code>.
    Les redémarrages ne sont affichés qu'à partir d'un exporteur qui les publie ; cAdvisor seul ne les
    fournit pas.
  </footer>
</section>

<style>
  .docker-view {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px;
    min-height: 100%;
    background: var(--bg);
    color: var(--text);
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-2xl);
    font-weight: 700;
  }
  .badge {
    border-radius: 999px;
    padding: 2px 9px;
    font-size: var(--font-size-xs);
    font-weight: 700;
    text-transform: uppercase;
    border: 1px solid var(--border-strong);
    color: var(--muted);
  }
  .badge.ro {
    border-color: var(--accent);
    color: var(--accent);
  }
  .badge.demo {
    border-color: var(--warn);
    color: var(--warn);
  }
  .filter {
    margin-left: auto;
    min-width: 220px;
  }
  .filter input {
    width: 100%;
    padding: 5px 8px;
    border: 1px solid var(--border-control, var(--border-strong));
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
    font: inherit;
  }
  .btn-secondary {
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
    font: inherit;
    padding: 5px 10px;
    cursor: pointer;
  }
  .btn-secondary:disabled {
    opacity: 0.6;
    cursor: wait;
  }
  .summary {
    margin: 0;
    font-size: var(--font-size-md);
    color: var(--muted);
  }
  .source {
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
    overflow: hidden;
  }
  .source-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
  }
  .url {
    margin-left: 8px;
    font-family: var(--font-mono, ui-monospace, monospace);
    font-size: var(--font-size-sm);
    color: var(--muted);
  }
  .chip {
    border-radius: 999px;
    padding: 1px 8px;
    font-size: var(--font-size-sm);
    border: 1px solid var(--border-strong);
    color: var(--muted);
    white-space: nowrap;
  }
  .chip.ok {
    border-color: var(--ok);
    color: var(--ok);
  }
  .chip.warn {
    border-color: var(--warn);
    color: var(--warn);
  }
  .chip.crit {
    border-color: var(--crit);
    color: var(--crit);
  }
  .chip.unknown {
    border-color: var(--unknown);
    color: var(--unknown);
  }
  .banner {
    margin: 0;
    padding: 8px 12px;
    font-size: var(--font-size-md);
  }
  .banner.error {
    color: var(--crit);
  }
  .banner.warn {
    color: var(--warn);
  }
  .banner .detail {
    display: block;
    color: var(--muted);
    font-size: var(--font-size-sm);
    margin-top: 2px;
  }
  .empty {
    margin: 0;
    padding: 14px 12px;
    color: var(--muted);
  }
  .table-wrap {
    overflow: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--font-size-md);
  }
  th,
  td {
    text-align: left;
    padding: 5px 10px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }
  th {
    font-size: var(--font-size-sm);
    color: var(--muted);
    font-weight: 600;
  }
  th button {
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    font-weight: 600;
    cursor: pointer;
    padding: 0;
  }
  .num {
    text-align: right;
  }
  .mono {
    font-family: var(--font-mono, ui-monospace, monospace);
  }
  .name {
    font-weight: 600;
  }
  .host {
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
  }
  .image {
    max-width: 320px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .muted {
    color: var(--muted);
  }
  .foot {
    margin-top: auto;
    font-size: var(--font-size-sm);
    color: var(--muted);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
