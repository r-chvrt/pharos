<script lang="ts">
  import type { SshServerConfig } from "../lib/types";
  import type { MessageKey } from "../lib/i18n";
  import { formatPercent, formatRate } from "../lib/format";
  import { dateLocale, t } from "../lib/locale";
  import { isPreview } from "../lib/docker";
  import {
    METRICS_WINDOWS,
    metricsErrorKey,
    metricsPollMs,
    serverMetricsApi,
    summarize,
    type MetricsWindow,
    type ServerMetrics,
  } from "../lib/server-metrics";
  import Sparkline from "./Sparkline.svelte";

  interface Props {
    server: SshServerConfig;
    refreshIntervalSec: number;
  }

  let { server, refreshIntervalSec }: Props = $props();

  let range = $state<MetricsWindow>("1h");
  let data = $state<ServerMetrics | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let metricsSeq = 0;
  const preview = isPreview();
  const MAX_METRICS_AGE_MS = 60 * 60 * 1000;

  const RANGE_LABEL: Record<MetricsWindow, MessageKey> = {
    "1h": "serverMetrics.range1h",
    "6h": "serverMetrics.range6h",
    "24h": "serverMetrics.range24h",
  };

  const charts = $derived(
    data?.window === range
      ? [
          { key: "cpu", label: t("serverMetrics.cpu"), points: data.cpu, fmt: formatPercent, color: "var(--accent)" },
          { key: "memory", label: t("serverMetrics.memory"), points: data.memory, fmt: formatPercent, color: "var(--warn)" },
          { key: "netRx", label: t("serverMetrics.netRx"), points: data.netRx, fmt: formatRate, color: "var(--ok)" },
          { key: "netTx", label: t("serverMetrics.netTx"), points: data.netTx, fmt: formatRate, color: "var(--muted)" },
        ]
      : [],
  );

  async function load(window: MetricsWindow) {
    const seq = ++metricsSeq;
    loading = true;
    try {
      const next = await serverMetricsApi.fetch(server.id, window);
      if (seq !== metricsSeq || window !== range) return;
      data = next;
      error = null;
    } catch (err) {
      if (seq !== metricsSeq || window !== range) return;
      if (data && Date.now() - data.fetchedAtUnix * 1000 >= MAX_METRICS_AGE_MS) {
        data = null;
      }
      error = t(metricsErrorKey(err));
    } finally {
      if (seq === metricsSeq && window === range) loading = false;
    }
  }

  $effect(() => {
    const window = range;
    error = null;
    void load(window);
    const id = setInterval(() => {
      if (!loading) void load(window);
    }, metricsPollMs(refreshIntervalSec));
    return () => {
      metricsSeq += 1;
      clearInterval(id);
    };
  });
</script>

<section class="server-metrics" aria-label={t("serverMetrics.aria", { label: server.label })}>
  <header class="toolbar">
    <div class="title">
      <h1>{t("serverMetrics.title")}</h1>
      {#if preview}
        <span class="badge demo" title={t("common.demoTitle")}>{t("common.demo")}</span>
      {/if}
    </div>
    <div class="ranges" role="group" aria-label={t("serverMetrics.rangeAria")}>
      {#each METRICS_WINDOWS as w (w)}
        <button type="button" class="btn-ghost" class:active={range === w} aria-pressed={range === w} onclick={() => (range = w)}>
          {t(RANGE_LABEL[w])}
        </button>
      {/each}
    </div>
    <button type="button" class="btn-secondary" disabled={loading} onclick={() => load(range)}>{loading ? "…" : t("common.refresh")}</button>
  </header>

  {#if error}
    <p class="banner error" role="alert">{error}</p>
  {/if}

  {#if data?.window === range}
    <p class="meta" aria-live="polite">
      {t("serverMetrics.sourceLine", { instance: data.instance, source: data.sourceName })} ·
      {t("serverMetrics.refreshedAt", { time: new Date(data.fetchedAtUnix * 1000).toLocaleTimeString(dateLocale()) })}
    </p>
    <div class="grid">
      {#each charts as chart (chart.key)}
        {@const s = summarize(chart.points)}
        <figure class="chart">
          <figcaption>
            <strong>{chart.label}</strong>
            {#if s}
              <span class="values">
                {t("serverMetrics.summary", { last: chart.fmt(s.last), avg: chart.fmt(s.avg), max: chart.fmt(s.max) })}
              </span>
            {/if}
          </figcaption>
          {#if s}
            <Sparkline
              points={chart.points}
              label={t("serverMetrics.chartAria", { name: chart.label, range: t(RANGE_LABEL[range]), last: chart.fmt(s.last), max: chart.fmt(s.max) })}
              color={chart.color}
              width={480}
              height={72}
            />
          {:else}
            <p class="meta">{t("serverMetrics.noData")}</p>
          {/if}
        </figure>
      {/each}
    </div>
  {:else if !error}
    <p class="meta">{t("serverMetrics.loading")}</p>
  {/if}
</section>

<style>
  .server-metrics { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 10px; padding: 12px 16px; }
  .toolbar { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .title { display: flex; align-items: center; gap: 8px; margin-right: auto; }
  .title h1 { margin: 0; font-size: var(--font-size-2xl); }
  .badge { font-size: var(--font-size-xs); padding: 2px 8px; border-radius: 999px; border: 1px solid var(--border); color: var(--muted); }
  .badge.demo { border-color: var(--warn); color: var(--warn); }
  .ranges { display: inline-flex; gap: 4px; }
  .ranges .active { border-color: var(--accent); color: var(--accent); }
  .meta { margin: 0; font-size: var(--font-size-sm); color: var(--muted); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 12px; }
  .chart { margin: 0; padding: 10px 12px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); display: grid; gap: 6px; }
  .chart figcaption { display: flex; justify-content: space-between; gap: 8px; flex-wrap: wrap; font-size: var(--font-size-md); }
  .values { color: var(--muted); font-size: var(--font-size-sm); font-variant-numeric: tabular-nums; }
  .chart :global(svg) { width: 100%; height: auto; }
  .banner { margin: 0; padding: 6px 10px; border-radius: 6px; font-size: var(--font-size-md); }
  .banner.error { color: var(--crit); border: 1px solid var(--crit); }
</style>
