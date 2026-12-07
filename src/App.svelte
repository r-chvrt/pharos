<script lang="ts">
  import { errorText } from "./lib/errors";
  import NodeCard from "./components/NodeCard.svelte";
  import {
    getConfig,
    getSnapshot,
    getStartupWarning,
    onConfigEvent,
    onSnapshotEvent,
    setAutoHide,
    openFullWindow,
  } from "./lib/backend";
  import { statusLabel } from "./lib/format";
  import type { AppConfig, FleetSnapshot } from "./lib/types";
  import { applyLanguage } from "./lib/locale";

  let config = $state<AppConfig | null>(null);
  let snapshot = $state<FleetSnapshot | null>(null);
  let loadError = $state<string | null>(null);

  $effect(() => {
    if (config) applyLanguage(config.language);
  });

  $effect(() => {
    void setAutoHide(true);
  });

  $effect(() => {
    let stopSnap: (() => void) | undefined;
    let stopCfg: (() => void) | undefined;

    void (async () => {
      try {
        const [cfg, snap, warning] = await Promise.all([
          getConfig(),
          getSnapshot(),
          getStartupWarning(),
        ]);
        config = cfg;
        snapshot = snap;
        if (warning) {
          loadError = errorText(warning);
        }
      } catch (err) {
        loadError = errorText(err);
      }

      stopSnap = await onSnapshotEvent((next) => {
        snapshot = next;
      });
      stopCfg = await onConfigEvent((next) => {
        config = next;
      });
    })();

    return () => {
      stopSnap?.();
      stopCfg?.();
    };
  });

  const lastUpdatedText = $derived.by(() => {
    if (!snapshot?.fetchedAtUnix) return "—";
    return new Date(snapshot.fetchedAtUnix * 1000).toLocaleTimeString("fr-FR", {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
  });

  const multipleSources = $derived((snapshot?.sources.length ?? 0) > 1);
</script>

<main class="flyout-shell">
  <header class="topbar">
    <div class="brand">
      <span class={`dot dot-${snapshot?.status ?? "unknown"}`} aria-hidden="true"></span>
      <strong>Pharos</strong>
      {#if snapshot}
        <span class={`badge badge-${snapshot.status}`}>{statusLabel(snapshot.status)}</span>
      {/if}
    </div>

    <div class="topbar-actions">
      <button type="button" class="btn-primary full-button" title="Ouvrir le client Pharos" onclick={() => void openFullWindow()}>
        Ouvrir Pharos
      </button>
    </div>
  </header>

  <div class="content-scroll">
    {#if loadError}
      <p class="banner banner-error" role="alert">{loadError}</p>
    {/if}

    {#if snapshot && config}
      {#if snapshot.sources.length === 0}
        <div class="empty-state">
          <p>Aucune source Prometheus active.</p>
          <button type="button" class="btn-primary" onclick={() => void openFullWindow()}>
            Ouvrir les paramètres de Pharos
          </button>
        </div>
      {:else}
        {#each snapshot.sources as source (source.sourceId)}
          {#if source.error}
            <p class="banner banner-error" role="alert">
              <strong>{source.sourceName}</strong> : {errorText(source.error)}
            </p>
          {/if}
          {#each source.nodes as node (`${source.sourceId}:${node.instance}`)}
            <NodeCard
              {node}
              sourceName={source.sourceName}
              showSourceBadge={multipleSources}
              thresholds={config.thresholds}
            />
          {/each}
        {/each}
      {/if}
    {:else}
      <p class="hint">Chargement des métriques…</p>
    {/if}
  </div>

  <footer class="statusbar">
    <span>{snapshot?.summary ?? "Pharos"}</span>
    <span>Màj {lastUpdatedText}</span>
  </footer>
</main>
