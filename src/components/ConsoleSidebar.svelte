<script lang="ts">
  // Left rail of the console: SSH servers with their connection bar, entry points
  // (add server, group command, multi-container logs) and the footer (update, events, settings).
  import { tick } from "svelte";
  import { isTauriRuntime } from "../lib/backend";
  import { INITIAL_TAB, linkState, sshChangeAlert, sshChangeSummary, statusLabel, type TabState, type TabStatus } from "../lib/ssh";
  import type { SshServerConfig } from "../lib/types";
  import type { UpdateStatus } from "../lib/update-check";
  import { serverInitials, type ServerIcons } from "../lib/server-icons";
  import { t } from "../lib/locale";
  import Icon from "./Icon.svelte";

  interface Props {
    servers: SshServerConfig[];
    /** Server whose session is shown in the workspace, or null. */
    currentServerId: string | null;
    openServerIds: string[];
    terminalStates: Record<string, TabState>;
    tabStatus: Record<string, TabStatus>;
    /** Servers whose session is being recorded to a file. */
    recordingIds: string[];
    icons: ServerIcons;
    availableUpdate: UpdateStatus | null;
    showMultiExec: boolean;
    showMultiLogs: boolean;
    showSettings: boolean;
    showEventLog: boolean;
    eventUnread: number;
    onOpenServer: (server: SshServerConfig) => void;
    onCloseSession: (id: string) => void;
    onReconnect: (id: string) => void;
    onDisconnect: (id: string) => void;
    onEditServer: (server: SshServerConfig | null) => void;
    onOpenMultiExec: () => void;
    onOpenMultiLogs: () => void;
    onOpenRelease: () => void;
    onToggleEventLog: () => void;
    onOpenSettings: () => void;
  }

  let {
    servers,
    currentServerId,
    openServerIds,
    terminalStates,
    tabStatus,
    recordingIds,
    icons,
    availableUpdate,
    showMultiExec,
    showMultiLogs,
    showSettings,
    showEventLog,
    eventUnread,
    onOpenServer,
    onCloseSession,
    onReconnect,
    onDisconnect,
    onEditServer,
    onOpenMultiExec,
    onOpenMultiLogs,
    onOpenRelease,
    onToggleEventLog,
    onOpenSettings,
  }: Props = $props();

  const SIDEBAR_COLLAPSED_KEY = "pharos.sidebar.collapsed";
  let collapsed = $state(localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === "1");

  let serverList = $state<HTMLUListElement | null>(null);

  $effect(() => {
    if (!currentServerId) return;
    serverList?.querySelector('[aria-current="page"]')?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  async function closeSession(id: string, event: MouseEvent) {
    const row = (event.currentTarget as HTMLButtonElement).closest("li");
    onCloseSession(id);
    await tick();
    row?.querySelector<HTMLButtonElement>("[data-server-open]")?.focus({ preventScroll: true });
  }

  function toggleSidebar() {
    collapsed = !collapsed;
    localStorage.setItem(SIDEBAR_COLLAPSED_KEY, collapsed ? "1" : "0");
  }
</script>

<aside class="sidebar" class:collapsed aria-label={t("full.navigation")}>
  <header class="sidebar-head">
    {#if !collapsed}<strong>{t("full.connections")}</strong>{/if}
    <button
      type="button"
      class="btn-ghost icon-button"
      aria-expanded={!collapsed}
      aria-label={collapsed ? t("full.expandSidebar") : t("full.collapseSidebar")}
      title={collapsed ? t("full.expand") : t("full.collapse")}
      onclick={toggleSidebar}
    >
      <Icon name={collapsed ? "chevrons-right" : "chevrons-left"} size={14} />
    </button>
  </header>
  {#if !isTauriRuntime() && !collapsed}
    <p class="muted">{t("full.browserOnlyNote")}</p>
  {/if}
  <ul class="server-list" bind:this={serverList}>
    {#each servers as server (server.id)}
      {@const current = currentServerId === server.id}
      {@const open = openServerIds.includes(server.id)}
      {@const action = t(open ? "full.showServer" : "full.connectServer")}
      {@const state = terminalStates[server.id] ?? INITIAL_TAB}
      {@const live = state.status === "connected" || state.status === "connecting"}
      {@const recorded = recordingIds.includes(server.id)}
      {@const status = recorded ? `${statusLabel(state)} · ${t("recording.active")}` : statusLabel(state)}
      {@const change = sshChangeAlert(server, state.error)}
      {@const changeText = change ? sshChangeSummary(change) : ""}
      <li class:active={current} class:root={server.username === "root"} data-link={linkState(tabStatus[server.id])}>
        <button
          type="button"
          class="server-open"
          data-server-open
          aria-label={change ? `${action} ${server.label} · ${status} · ${changeText}` : `${action} ${server.label} · ${status}`}
          aria-current={current ? "page" : undefined}
          title={`${action} ${server.label} · ${status} · ${server.username}@${server.host}:${server.port}`}
          onclick={() => onOpenServer(server)}
          onmousedown={(event) => { if (open && event.button === 1) event.preventDefault(); }}
          onauxclick={(event) => {
            if (!open || event.button !== 1) return;
            event.preventDefault();
            void closeSession(server.id, event);
          }}
        >
          <span class="server-icon" class:recorded aria-hidden="true">{icons[server.id] ?? serverInitials(server.label)}</span>
          {#if !collapsed}
            <span class="server-text">
              <span class="server-name">
                {server.label}
                {#if change}<span class="change-badge" class:danger={change.keyMismatch !== null} title={changeText} aria-hidden="true">!</span>{/if}
              </span>
              <span class="server-target">{server.username}@{server.host}:{server.port}</span>
            </span>
          {:else if change}
            <span class="change-badge compact" class:danger={change.keyMismatch !== null} aria-hidden="true">!</span>
          {/if}
        </button>
        {#if !collapsed}
          <button
            type="button"
            class="btn-ghost server-edit"
            onclick={() => onEditServer(server)}
            title={t("full.sshSettingsTitle")}
            aria-label={t("full.sshSettingsAria", { label: server.label })}
          ><Icon name="settings" size={14} /></button>
        {/if}
        {#if open}
          <div class="server-actions">
            <button
              type="button"
              class="btn-ghost"
              aria-label={`${t(live ? "full.disconnect" : "full.reconnect")} · ${server.label}`}
              title={t(live ? "full.disconnect" : "full.reconnect")}
              onclick={() => live ? onDisconnect(server.id) : onReconnect(server.id)}
            >{#if collapsed}<Icon name={live ? "power" : "refresh"} size={13} />{:else}{t(live ? "full.disconnect" : "full.reconnect")}{/if}</button>
            <button type="button" class="btn-ghost" aria-label={t("full.closeSessionAria", { label: server.label })} title={t("full.closeSessionTitle")} onclick={(event) => closeSession(server.id, event)}><Icon name="close" size={13} /></button>
          </div>
        {/if}
      </li>
    {:else}
      {#if !collapsed}<li class="muted">{t("full.noSshServer")}</li>{/if}
    {/each}
  </ul>
  <button
    type="button"
    class="btn-ghost add-server"
    aria-label={t("full.addServerAria")}
    title={t("full.addServerAria")}
    onclick={() => onEditServer(null)}
  >
    {#if collapsed}<Icon name="plus" size={14} />{:else}{t("full.addServer")}{/if}
  </button>

  <button
    type="button"
    class="btn-ghost add-server"
    aria-current={showMultiExec ? "page" : undefined}
    aria-label={t("full.multiExecAria")}
    title={t("full.multiExecAria")}
    onclick={onOpenMultiExec}
  >
    {#if collapsed}<Icon name="send" size={14} />{:else}{t("full.multiExec")}{/if}
  </button>

  <button
    type="button"
    class="btn-ghost add-server"
    aria-current={showMultiLogs ? "page" : undefined}
    aria-label={t("docker.multiLogsTitle")}
    title={t("docker.multiLogsTitle")}
    onclick={onOpenMultiLogs}
  >
    {#if collapsed}<Icon name="logs" size={14} />{:else}{t("docker.multiLogsNav")}{/if}
  </button>

  <footer class="sidebar-footer">
    {#if availableUpdate}
      <button
        type="button"
        class="btn-ghost update-link"
        aria-label={t("update.badgeAria", { latest: availableUpdate.latest })}
        title={t("update.badgeTitle", { latest: availableUpdate.latest, current: availableUpdate.current })}
        onclick={onOpenRelease}
      >
        <span class="update-dot" aria-hidden="true"><Icon name="arrow-up" size={14} /></span>
        {#if !collapsed}<span>{t("update.badge", { latest: availableUpdate.latest })}</span>{/if}
      </button>
    {/if}
    <button
      type="button"
      class="btn-ghost settings-link"
      aria-expanded={showEventLog}
      aria-label={t("eventLog.buttonAria", { count: eventUnread })}
      title={t("eventLog.title")}
      onclick={onToggleEventLog}
    >
      <Icon name="bell" size={15} />
      {#if !collapsed}<span>{t("eventLog.button")}</span>{/if}
      {#if eventUnread > 0}
        <span class="event-badge">{eventUnread}</span>
      {/if}
    </button>
    <button
      type="button"
      class="btn-ghost settings-link"
      aria-current={showSettings ? "page" : undefined}
      aria-label={t("full.settings")}
      title={t("full.settings")}
      onclick={onOpenSettings}
    >
      <Icon name="settings" size={15} />
      {#if !collapsed}<span>{t("full.settings")}</span>{/if}
    </button>
  </footer>
</aside>

<style>
  .change-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border-radius: var(--radius-full);
    background: var(--warn);
    color: var(--bg);
    font-size: var(--font-size-xs);
    font-weight: 700;
    flex-shrink: 0;
  }
  .change-badge.danger {
    background: var(--crit);
    color: var(--bg);
  }
  .change-badge.compact {
    position: absolute;
    top: 2px;
    right: 2px;
    width: 14px;
    height: 14px;
  }
  .sidebar {
    width: clamp(224px, 22vw, 260px);
    flex-shrink: 0;
    border-right: 1px solid var(--border);
    background: var(--surface-alt);
    display: flex;
    flex-direction: column;
    min-height: 0;
    transition: width 0.15s ease;
  }
  .sidebar.collapsed {
    width: 64px;
  }
  .sidebar-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px;
  }
  .sidebar.collapsed .sidebar-head {
    justify-content: center;
    padding: 12px 0;
  }
  .icon-button {
    min-width: 32px;
    min-height: 30px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .server-list {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 8px 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  li {
    position: relative;
    border: 0;
    border-radius: var(--radius-lg);
    padding: 8px 10px 8px 12px;
    background: transparent;
    transition: background var(--motion-fast) ease-out, box-shadow var(--motion-fast) ease-out;
  }
  .sidebar:not(.collapsed) li[data-link] {
    --server-edit-size: 24px;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }
  .server-open, .server-edit {
    grid-area: 1 / 1;
  }
  .server-edit {
    position: relative;
    place-self: start end;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--server-edit-size);
    height: var(--server-edit-size);
    padding: 0;
  }
  li:hover {
    background: var(--surface);
  }
  li.active {
    background: var(--surface);
    box-shadow: var(--shadow-sm), inset 0 0 0 1px var(--border);
  }
  /* Connection bar: green when connected, amber while connecting, red otherwise. */
  li[data-link]::before,
  .settings-link[aria-current="page"]::before,
  .settings-link[aria-expanded="true"]::before,
  .sidebar.collapsed li[data-link] .server-open::before {
    content: "";
    position: absolute;
    left: 0;
    top: 8px;
    bottom: 8px;
    width: 3px;
    border-radius: var(--radius-full);
    background: var(--crit);
  }
  li[data-link="up"]::before,
  .sidebar.collapsed li[data-link="up"] .server-open::before {
    background: var(--ok);
  }
  li[data-link="pending"]::before,
  .sidebar.collapsed li[data-link="pending"] .server-open::before {
    background: var(--warn);
  }
  li.root {
    background: color-mix(in srgb, var(--crit) 7%, transparent);
  }
  li.root:hover {
    background: color-mix(in srgb, var(--crit) 11%, var(--surface));
  }
  li.root.active {
    background: color-mix(in srgb, var(--crit) 22%, var(--surface));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--crit) 55%, transparent);
  }
  .sidebar.collapsed ul {
    padding: 0 6px 8px;
    align-items: center;
  }
  .sidebar.collapsed li {
    padding: 0;
    background: transparent;
  }
  .sidebar.collapsed li::before {
    display: none;
  }
  .server-open {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-width: 0;
    padding: 2px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }
  .sidebar.collapsed .server-open {
    width: auto;
    margin-inline: auto;
  }
  .server-open:hover {
    background: var(--surface);
  }
  li.active .server-open {
    background: transparent;
  }
  .sidebar.collapsed li.active {
    box-shadow: none;
  }
  .sidebar.collapsed li.active:not(.root) .server-open {
    background: var(--surface);
    box-shadow: var(--shadow-sm), inset 0 0 0 1px var(--border);
  }
  .sidebar.collapsed li[data-link] .server-open::before {
    left: -5px;
  }
  li.root .server-open {
    background: color-mix(in srgb, var(--crit) 10%, transparent);
  }
  li.root .server-open:hover {
    background: color-mix(in srgb, var(--crit) 15%, var(--surface));
  }
  li.root.active .server-open {
    background: color-mix(in srgb, var(--crit) 24%, var(--surface));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--crit) 60%, transparent);
  }
  .server-icon {
    width: 36px;
    height: 36px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: inset 0 0 0 1px var(--border);
    color: var(--text);
    font-size: var(--font-size-xl);
    font-weight: 600;
    flex-shrink: 0;
  }
  .sidebar.collapsed .server-open .server-icon {
    background: transparent;
  }
  .add-server {
    margin: 0 8px 8px;
  }
  .sidebar.collapsed .add-server {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .settings-link {
    position: relative;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
  }
  .sidebar.collapsed .settings-link {
    justify-content: center;
  }
  .update-link {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    margin-bottom: 4px;
    color: var(--accent);
  }
  .sidebar.collapsed .update-link {
    justify-content: center;
  }
  .server-icon.recorded {
    position: relative;
  }
  .server-icon.recorded::after {
    content: "";
    position: absolute;
    top: -3px;
    right: -3px;
    width: 9px;
    height: 9px;
    border: 2px solid var(--surface);
    border-radius: var(--radius-full);
    background: var(--crit);
  }
  .update-dot {
    display: inline-flex;
    align-items: center;
    font-weight: 700;
  }
  .settings-link[aria-current="page"],
  .settings-link[aria-expanded="true"] {
    background: var(--surface-hover);
  }
  .settings-link[aria-current="page"]::before,
  .settings-link[aria-expanded="true"]::before {
    background: var(--accent);
  }
  .sidebar-footer {
    margin-top: auto;
    padding: 8px;
    border-top: 1px solid var(--border);
    background: var(--surface-alt);
  }
  .server-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .server-name {
    margin-inline-end: var(--server-edit-size);
    overflow-wrap: anywhere;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .server-target {
    color: var(--muted);
    font-size: var(--font-size-xs);
    overflow-wrap: anywhere;
  }
  .server-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 6px;
  }
  .sidebar.collapsed .server-actions {
    justify-content: center;
    flex-wrap: nowrap;
    gap: 0;
    margin-top: 2px;
  }
  .server-actions button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .sidebar.collapsed .server-actions button {
    min-width: 24px;
    min-height: 24px;
    padding: 0;
  }
  .muted {
    color: var(--muted);
    padding: 0 12px;
  }
  .event-badge {
    margin-left: auto;
    min-width: 18px;
    padding: 0 5px;
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--bg);
    font-size: var(--font-size-xs);
    font-weight: 700;
    text-align: center;
  }
  @media (max-width: 640px) {
    .sidebar:not(.collapsed) {
      width: clamp(150px, 34vw, 220px);
    }
  }
</style>
