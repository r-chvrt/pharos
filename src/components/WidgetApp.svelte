<script lang="ts">
  import {
    getConfig,
    getSnapshot,
    onConfigEvent,
    onSnapshotEvent,
    openFullWindow,
    resizeWidget,
    saveWidgetSettings,
  } from "../lib/backend";
  import {
    filterWidgetNodes,
    lightStatusLabel,
    pickPrimaryDisk,
    type WidgetNodeEntry,
  } from "../lib/widget";
  import type { AppConfig, FleetSnapshot, HealthStatus, Thresholds } from "../lib/types";
  import { applyLanguage, t } from "../lib/locale";
  import Icon from "./Icon.svelte";

  let config = $state<AppConfig | null>(null);
  let snapshot = $state<FleetSnapshot | null>(null);

  $effect(() => {
    if (config) applyLanguage(config.language);
  });
  let shellEl = $state<HTMLElement | null>(null);

  $effect(() => {
    let stopSnap: (() => void) | undefined;
    let stopCfg: (() => void) | undefined;

    void (async () => {
      try {
        const [cfg, snap] = await Promise.all([getConfig(), getSnapshot()]);
        config = cfg;
        snapshot = snap;
      } catch {
        // Retry via events on next refresh tick.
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

  const nodes = $derived.by(() => {
    if (!config) return [];
    return filterWidgetNodes(snapshot, config.widget);
  });

  const isMetricsMode = $derived(config?.widget.mode === "metrics");
  const isLocked = $derived(Boolean(config?.widget.locked));

  function metricClass(value: number | null, warn: number, crit: number): string {
    if (value === null) return "";
    if (value >= crit) return "is-crit";
    if (value >= warn) return "is-warn";
    return "";
  }

  function compactDiskSummary(entry: WidgetNodeEntry, thresholds: Thresholds): {
    text: string;
    tone: string;
    title: string;
  } {
    const primary = pickPrimaryDisk(entry.node.disks);
    if (!primary) {
      return { text: "DSK —", tone: "", title: t("widget.noDiskReported") };
    }
    const title = entry.node.disks
      .map((d) => `${d.mount}: ${Math.round(d.percent)}%`)
      .join(" · ");
    return {
      text: `DSK ${Math.round(primary.percent)}%`,
      tone: metricClass(primary.percent, thresholds.diskWarn, thresholds.diskCrit),
      title,
    };
  }

  function badgeClass(status: HealthStatus): string {
    return `w-pill w-pill-${status}`;
  }

  async function toggleLock() {
    if (!config) return;
    config = await saveWidgetSettings({
      ...config.widget,
      locked: !config.widget.locked,
    });
  }

  $effect(() => {
    const el = shellEl;
    const cfg = config;
    const count = nodes.length;
    if (!el || !cfg) return;

    const targetWidth =
      cfg.widget.mode === "metrics" &&
      (cfg.widget.showCpu || cfg.widget.showMemory || cfg.widget.showDisk)
        ? 316
        : 228;

    const syncSize = () => {
      const measured = Math.ceil(el.getBoundingClientRect().height);
      if (measured > 0) {
        void resizeWidget(targetWidth, measured);
      }
    };

    const rafId = requestAnimationFrame(syncSize);
    const observer = new ResizeObserver(syncSize);
    observer.observe(el);
    void count;

    return () => {
      cancelAnimationFrame(rafId);
      observer.disconnect();
    };
  });
</script>

<main
  bind:this={shellEl}
  class="widget-shell"
  class:is-draggable={!isLocked}
  data-tauri-drag-region={!isLocked ? "" : undefined}
>
  <header class="widget-head" data-tauri-drag-region={!isLocked ? "" : undefined}>
    <span class="widget-brand" data-tauri-drag-region={!isLocked ? "" : undefined}>
      <span class={`dot dot-${snapshot?.status ?? "unknown"}`} aria-hidden="true"></span>
      <span>Pharos</span>
    </span>
    <div class="widget-actions">
      <button
        type="button"
        class="widget-icon-btn"
        aria-pressed={isLocked}
        title={isLocked ? t("widget.unlockPosition") : t("widget.lockPosition")}
        aria-label={isLocked ? t("widget.unlockPosition") : t("widget.lockPosition")}
        onclick={toggleLock}
      >
        <Icon name={isLocked ? "lock" : "unlock"} size={12} />
      </button>
      <button
        type="button"
        class="widget-icon-btn"
        title={t("widget.openPharos")}
        aria-label={t("widget.openPharos")}
        onclick={() => openFullWindow()}
      >
        <Icon name="arrow-up-right" size={12} />
      </button>
      <button
        type="button"
        class="widget-icon-btn"
        title={t("widget.openSettings")}
        aria-label={t("widget.openSettings")}
        onclick={() => openFullWindow()}
      >
        <Icon name="settings" size={12} />
      </button>
    </div>
  </header>

  {#if !config}
    <p class="widget-empty">{t("common.loading")}</p>
  {:else if nodes.length === 0}
    <div class="widget-empty">
      <span>{t("widget.noServerSelected")}</span>
      <button type="button" class="btn-ghost" onclick={() => openFullWindow()}>{t("widget.configure")}</button>
    </div>
  {:else}
    <ul class="widget-list" data-tauri-drag-region={!isLocked ? "" : undefined}>
      {#each nodes as entry (entry.key)}
        {@const node = entry.node}
        {@const thresholds = config.thresholds}
        {@const showAnyMetric =
          isMetricsMode &&
          (config.widget.showCpu || config.widget.showMemory || config.widget.showDisk)}
        <li class="widget-row" data-tauri-drag-region={!isLocked ? "" : undefined}>
          <span class="widget-host" title={`${entry.sourceName} · ${node.instance}`}>
            <span class={`dot dot-${node.status}`} aria-hidden="true"></span>
            <span class="widget-name">{node.displayName}</span>
          </span>

          {#if !showAnyMetric || !node.up}
            <span class={badgeClass(node.status)}>{lightStatusLabel(node.status)}</span>
          {:else}
            <span class="widget-metrics">
              {#if config.widget.showCpu}
                <span
                  class={`w-chip ${metricClass(node.cpuPercent, thresholds.cpuWarn, thresholds.cpuCrit)}`}
                >
                  CPU {node.cpuPercent !== null ? `${Math.round(node.cpuPercent)}%` : "—"}
                </span>
              {/if}
              {#if config.widget.showMemory}
                <span
                  class={`w-chip ${metricClass(node.memoryPercent, thresholds.memoryWarn, thresholds.memoryCrit)}`}
                >
                  RAM {node.memoryPercent !== null ? `${Math.round(node.memoryPercent)}%` : "—"}
                </span>
              {/if}
              {#if config.widget.showDisk}
                {@const d = compactDiskSummary(entry, thresholds)}
                <span class={`w-chip ${d.tone}`} title={d.title}>{d.text}</span>
              {/if}
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</main>
