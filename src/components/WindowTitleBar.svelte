<script lang="ts">
  // Drawn title bar of the console window (no native decorations): brand, identity of the
  // shown SSH session, window buttons, and invisible edge handles that restore resizing.
  import { onDestroy, onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { isTauriRuntime } from "../lib/backend";
  import { statusLabel, type TabState } from "../lib/ssh";
  import type { SshServerConfig } from "../lib/types";
  import { t } from "../lib/locale";

  interface Props {
    /** Server of the session shown in the workspace, or null to hide the identity. */
    server: SshServerConfig | null;
    connection: TabState;
  }

  let { server, connection }: Props = $props();

  const RESIZE_EDGES = [
    { direction: "North", position: "n" },
    { direction: "South", position: "s" },
    { direction: "East", position: "e" },
    { direction: "West", position: "w" },
    { direction: "NorthEast", position: "ne" },
    { direction: "NorthWest", position: "nw" },
    { direction: "SouthEast", position: "se" },
    { direction: "SouthWest", position: "sw" },
  ] as const;

  let appWindow: ReturnType<typeof getCurrentWindow> | null = null;
  let maximized = $state(false);
  let unlistenResize: (() => void) | null = null;

  onMount(async () => {
    if (!isTauriRuntime()) return;
    appWindow = getCurrentWindow();
    maximized = await appWindow.isMaximized().catch(() => false);
    unlistenResize = await appWindow.onResized(() => {
      void appWindow
        ?.isMaximized()
        .then((value) => (maximized = value))
        .catch(() => {});
    });
  });

  onDestroy(() => unlistenResize?.());

  function minimizeWindow() {
    void appWindow?.minimize().catch(() => {});
  }

  function toggleMaximize() {
    if (!appWindow) return;
    void appWindow
      .toggleMaximize()
      .then(() => appWindow?.isMaximized().then((value) => (maximized = value)))
      .catch(() => {});
  }

  function closeWindow() {
    // The Rust side intercepts this and shows the keep-companion / quit prompt.
    void appWindow?.close().catch(() => {});
  }

  function startResize(direction: (typeof RESIZE_EDGES)[number]["direction"]) {
    void appWindow?.startResizeDragging(direction).catch(() => {});
  }
</script>

{#if !maximized}
  {#each RESIZE_EDGES as edge (edge.direction)}
    <button
      type="button"
      class={`resize-handle ${edge.position}`}
      tabindex="-1"
      aria-hidden="true"
      onpointerdown={(event) => {
        event.preventDefault();
        startResize(edge.direction);
      }}
    ></button>
  {/each}
{/if}
<!-- "deep": the whole bar drags, buttons excluded. Tauri's drag script already maximizes on double-click. -->
<header class="titlebar" data-tauri-drag-region="deep">
  <span class="titlebar-brand">
    <span class="titlebar-logo" aria-hidden="true">◆</span>
    <span>Pharos</span>
    <span class="titlebar-sub">{t("full.subtitle")}</span>
  </span>
  {#if server}
    {@const target = `${server.username}@${server.host}:${server.port}`}
    {@const label = connection.status === "connected" ? t("full.connectedTo", { label: server.label }) : server.label}
    <div class="session-identity" role="status" title={`${label} — ${target}${connection.status === "connected" ? "" : ` — ${statusLabel(connection)}`}`}>
      <span class={`dot-ssh dot-${connection.status}`} aria-hidden="true"></span>
      <strong class="session-name">{label}</strong>
      {#if connection.status !== "connected"}
        <span class="session-state">{statusLabel(connection)}</span>
      {/if}
      <span class="session-target">{target}</span>
    </div>
  {/if}
  <div class="titlebar-controls">
    <button type="button" aria-label={t("full.minimize")} title={t("full.minimize")} onclick={minimizeWindow}>
      <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 6h7" /></svg>
    </button>
    <button
      type="button"
      aria-label={maximized ? t("full.restore") : t("full.maximize")}
      title={maximized ? t("full.restore") : t("full.maximize")}
      onclick={toggleMaximize}
    >
      {#if maximized}
        <svg viewBox="0 0 12 12" aria-hidden="true">
          <path d="M3.5 4.5h4v4h-4z" />
          <path d="M5 4.5V3.5h3.5V7" />
        </svg>
      {:else}
        <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M3 3h6v6H3z" /></svg>
      {/if}
    </button>
    <button type="button" class="close" aria-label={t("full.close")} title={t("full.close")} onclick={closeWindow}>
      <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M3 3l6 6M9 3l-6 6" /></svg>
    </button>
  </div>
</header>

<style>
  .resize-handle {
    position: fixed;
    z-index: 20;
    margin: 0;
    padding: 0;
    border: 0;
    background: transparent;
  }
  .resize-handle.n,
  .resize-handle.s {
    left: 8px;
    right: 8px;
    height: 4px;
    cursor: ns-resize;
  }
  .resize-handle.n {
    top: 0;
  }
  .resize-handle.s {
    bottom: 0;
  }
  .resize-handle.e,
  .resize-handle.w {
    top: 8px;
    bottom: 8px;
    width: 4px;
    cursor: ew-resize;
  }
  .resize-handle.e {
    right: 0;
  }
  .resize-handle.w {
    left: 0;
  }
  .resize-handle.ne,
  .resize-handle.nw,
  .resize-handle.se,
  .resize-handle.sw {
    width: 8px;
    height: 8px;
    z-index: 21;
  }
  .resize-handle.ne,
  .resize-handle.sw {
    cursor: nesw-resize;
  }
  .resize-handle.nw,
  .resize-handle.se {
    cursor: nwse-resize;
  }
  .resize-handle.ne {
    top: 0;
    right: 0;
  }
  .resize-handle.nw {
    top: 0;
    left: 0;
  }
  .resize-handle.se {
    right: 0;
    bottom: 0;
  }
  .resize-handle.sw {
    left: 0;
    bottom: 0;
  }
  .titlebar {
    display: grid;
    grid-template-columns: minmax(150px, 1fr) minmax(0, 3fr) minmax(150px, 1fr);
    flex: 0 0 auto;
    align-items: center;
    height: var(--title-bar-height);
    border-bottom: 1px solid var(--border);
    background: var(--surface-alt);
    user-select: none;
  }
  .titlebar-brand {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-weight: 700;
    letter-spacing: 0.01em;
    padding-inline-start: 14px;
  }
  .titlebar-logo {
    color: var(--accent);
    font-size: var(--font-size-sm);
    line-height: 1;
  }
  .titlebar-sub {
    color: var(--muted);
    font-size: var(--font-size-xs);
    font-weight: 500;
    white-space: nowrap;
  }
  .session-identity {
    display: flex;
    grid-column: 2;
    justify-self: center;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    white-space: nowrap;
  }
  .session-identity .dot-ssh {
    flex: none;
  }
  .session-name, .session-state, .session-target {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .session-state {
    flex-shrink: 0;
    max-width: 45%;
    color: var(--muted);
    font-size: var(--font-size-sm);
  }
  .session-target {
    color: var(--muted);
    font-family: var(--font-mono);
    font-size: var(--font-size-sm);
  }
  .titlebar-controls {
    display: flex;
    grid-column: 3;
    justify-self: end;
    height: 100%;
  }
  .titlebar-controls button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 46px;
    height: 100%;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    transition:
      background 0.12s ease,
      color 0.12s ease;
  }
  .titlebar-controls button:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .titlebar-controls button.close:hover {
    background: var(--crit);
    color: var(--bg);
  }
  .titlebar-controls svg {
    width: 12px;
    height: 12px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .dot-ssh {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--unknown);
    display: inline-block;
  }
  .dot-connected {
    background: var(--ok);
  }
  .dot-connecting {
    background: var(--warn);
  }
  .dot-error {
    background: var(--crit);
  }
  @media (max-width: 760px) {
    .titlebar-sub, .session-target {
      display: none;
    }
  }
  @media (max-width: 640px) {
    .titlebar {
      grid-template-columns: minmax(96px, 1fr) minmax(0, 3fr) minmax(96px, 1fr);
    }
    .titlebar-controls button {
      width: 32px;
    }
  }
</style>
