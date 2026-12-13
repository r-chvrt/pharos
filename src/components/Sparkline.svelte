<script lang="ts">
  import { buildSparklineGeometry } from "../lib/format";
  import type { SparkPoint } from "../lib/types";

  interface Props {
    points: SparkPoint[];
    label: string;
    color?: string;
    width?: number;
    height?: number;
  }

  let { points, label, color = "var(--accent)", width = 120, height = 26 }: Props = $props();

  const uid = $props.id();
  const geom = $derived(buildSparklineGeometry(points, width, height, 2));
</script>

<svg
  class="sparkline"
  viewBox={`0 0 ${width} ${height}`}
  width={width}
  height={height}
  role="img"
  aria-label={label}
>
  <defs>
    <linearGradient id={`grad-${uid}`} x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color={color} stop-opacity="0.28" />
      <stop offset="100%" stop-color={color} stop-opacity="0.02" />
    </linearGradient>
  </defs>
  {#if geom.polyline}
    <path d={geom.areaPath} fill={`url(#grad-${uid})`} />
    <polyline
      points={geom.polyline}
      fill="none"
      stroke={color}
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  {:else}
    <line
      x1="2"
      y1={height / 2}
      x2={width - 2}
      y2={height / 2}
      stroke="var(--border-strong)"
      stroke-width="1"
      stroke-dasharray="3 3"
    />
  {/if}
</svg>
