<script lang="ts">
  import Sparkline from "./Sparkline.svelte";
  import { formatBytes, formatPercent, formatRate, formatUptime, statusLabel } from "../lib/format";
  import { t } from "../lib/locale";
  import type { NodeMetrics, Thresholds } from "../lib/types";

  interface Props {
    node: NodeMetrics;
    sourceName: string;
    showSourceBadge: boolean;
    thresholds: Thresholds;
  }

  let { node, sourceName, showSourceBadge, thresholds }: Props = $props();

  function meterTone(value: number | null, warn: number, crit: number): string {
    if (value === null) return "var(--muted)";
    if (value >= crit) return "var(--crit)";
    if (value >= warn) return "var(--warn)";
    return "var(--accent)";
  }

  const cpuTone = $derived(meterTone(node.cpuPercent, thresholds.cpuWarn, thresholds.cpuCrit));
  const memTone = $derived(meterTone(node.memoryPercent, thresholds.memoryWarn, thresholds.memoryCrit));
  const loadText = $derived(
    node.load1 !== null
      ? `${node.load1.toFixed(2)} · ${node.load5?.toFixed(2) ?? "—"} · ${node.load15?.toFixed(2) ?? "—"}`
      : "—",
  );
</script>

<article class={`node-card status-${node.status}`}>
  <header class="node-head">
    <div class="node-title-row">
      <span class={`dot dot-${node.status}`} aria-hidden="true"></span>
      <div class="node-names">
        <h3>{node.displayName}</h3>
        {#if node.displayName !== node.hostname}
          <span class="sub-meta">{node.hostname}</span>
        {/if}
      </div>
      {#if showSourceBadge}
        <span class="pill">{sourceName}</span>
      {/if}
    </div>
    <div class="node-head-right">
      <span class={`badge badge-${node.status}`}>{statusLabel(node.status)}</span>
      {#if node.up && node.uptimeSeconds !== null}
        <span class="sub-meta" title={t("flyout.uptimeTitle")}>↑ {formatUptime(node.uptimeSeconds)}</span>
      {/if}
    </div>
  </header>

  {#if !node.up}
    <p class="offline-note">
      {t("flyout.offlineBefore")}<code>{node.instance}</code>{t("flyout.offlineMiddle")}<code>node_exporter</code>{t("flyout.offlineAfter")}
    </p>
  {:else}
    <div class="metric-grid">
      <div class="metric-box">
        <div class="metric-top">
          <span class="metric-label">CPU</span>
          <span class="metric-val">{formatPercent(node.cpuPercent)}</span>
        </div>
        <div class="bar-track" aria-hidden="true">
          <div
            class="bar-fill"
            style={`width:${Math.min(100, node.cpuPercent ?? 0)}%;background:${cpuTone}`}
          ></div>
        </div>
        <Sparkline
          points={node.cpuHistory}
          label={t("flyout.cpuHistory", { name: node.displayName })}
          color={cpuTone}
        />
      </div>

      <div class="metric-box">
        <div class="metric-top">
          <span class="metric-label">RAM</span>
          <span class="metric-val">{formatPercent(node.memoryPercent)}</span>
        </div>
        <div class="bar-track" aria-hidden="true">
          <div
            class="bar-fill"
            style={`width:${Math.min(100, node.memoryPercent ?? 0)}%;background:${memTone}`}
          ></div>
        </div>
        <Sparkline
          points={node.memoryHistory}
          label={t("flyout.ramHistory", { name: node.displayName })}
          color={memTone}
        />
        {#if node.memoryUsedBytes !== null && node.memoryTotalBytes !== null}
          <div class="metric-foot">
            {formatBytes(node.memoryUsedBytes)} / {formatBytes(node.memoryTotalBytes)}
          </div>
        {/if}
      </div>
    </div>

    <div class="meta-strip">
      <span title={t("flyout.loadTitle")}>{t("flyout.loadLabel", { value: loadText })}</span>
      <span title={t("flyout.networkTitle")}>
        ↓ {formatRate(node.netRxBytesPerSec)} · ↑ {formatRate(node.netTxBytesPerSec)}
      </span>
    </div>

    {#if node.disks.length > 0}
      <div class="disks-list">
        {#each node.disks as disk (disk.mount)}
          {@const dTone = meterTone(disk.percent, thresholds.diskWarn, thresholds.diskCrit)}
          <div class="disk-row">
            <span class="disk-mount" title={disk.mount}>{disk.mount}</span>
            <div class="bar-track disk-bar" aria-hidden="true">
              <div
                class="bar-fill"
                style={`width:${Math.min(100, disk.percent)}%;background:${dTone}`}
              ></div>
            </div>
            <span class="disk-stat">
              {Math.round(disk.percent)}%
              <small>{formatBytes(disk.usedBytes)}/{formatBytes(disk.totalBytes)}</small>
            </span>
          </div>
        {/each}
      </div>
    {/if}
  {/if}
</article>
