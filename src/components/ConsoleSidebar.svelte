<script lang="ts">
  // Left rail of the console: SSH servers with their connection bar, entry points
  // (add server, group command, multi-container logs) and the footer (update, events, settings).
  import { isTauriRuntime } from "../lib/backend";
  import { INITIAL_TAB, linkState, sshChangeAlert, sshChangeSummary, statusLabel, type TabState, type TabStatus } from "../lib/ssh";
  import type { SshServerConfig } from "../lib/types";
  import type { UpdateStatus } from "../lib/update-check";
  import { serverInitials, type ServerIcons } from "../lib/server-icons";
  import { t } from "../lib/locale";

  interface Props {
    servers: SshServerConfig[];
    /** Server whose session is shown in the workspace, or null. */
    currentServerId: string | null;
    openServerIds: string[];
    terminalStates: Record<string, TabState>;
    tabStatus: Record<string, TabStatus>;
    icons: ServerIcons;
    availableUpdate: UpdateStatus | null;
    showMultiExec: boolean;
    showMultiLogs: boolean;
    showSettings: boolean;
    showEventLog: boolean;
    eventUnread: number;
    onOpenServer: (server: SshServerConfig) => void;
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
    icons,
    availableUpdate,
    showMultiExec,
    showMultiLogs,
    showSettings,
    showEventLog,
    eventUnread,
    onOpenServer,
    onEditServer,
    onOpenMultiExec,
    onOpenMultiLogs,
    onOpenRelease,
    onToggleEventLog,
    onOpenSettings,
  }: Props = $props();

  const SIDEBAR_COLLAPSED_KEY = "pharos.sidebar.collapsed";
  let collapsed = $state(localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === "1");

  function toggleSidebar() {
    collapsed = !collapsed;
    localStorage.setItem(SIDEBAR_COLLAPSED_KEY, collapsed ? "1" : "0");
  }
</script>

<aside class="sidebar" class:collapsed aria-label={t("full.navigation")}>
  <header class="sidebar-head">
    {#if !collapsed}<strong>{t("full.servers")}</strong>{/if}
    <button
      type="button"
      class="btn-ghost icon-button"
      aria-expanded={!collapsed}
      aria-label={collapsed ? t("full.expandSidebar") : t("full.collapseSidebar")}
      title={collapsed ? t("full.expand") : t("full.collapse")}
      onclick={toggleSidebar}
    >
      {collapsed ? "»" : "«"}
    </button>
  </header>
  {#if !isTauriRuntime() && !collapsed}
    <p class="muted">{t("full.browserOnlyNote")}</p>
  {/if}
  <ul class="server-list">
    {#each servers as server (server.id)}
      {@const current = currentServerId === server.id}
      {@const action = openServerIds.includes(server.id) ? t("full.showServer") : t("full.connectServer")}
      {@const status = statusLabel(terminalStates[server.id] ?? INITIAL_TAB)}
      {@const change = sshChangeAlert(server, terminalStates[server.id]?.error)}
      {@const changeText = change ? sshChangeSummary(change) : ""}
      <li class:active={current} class:root={server.username === "root"} data-link={linkState(tabStatus[server.id])}>
        {#if collapsed}
          <button
            type="button"
            class="server-chip"
            aria-label={change ? `${action} ${server.label} — ${changeText}` : `${action} ${server.label}`}
            aria-current={current ? "page" : undefined}
            title={change ? `${status} — ${server.username}@${server.host}:${server.port} — ${changeText}` : `${status} — ${server.username}@${server.host}:${server.port}`}
            onclick={() => onOpenServer(server)}
          >
            <span class="server-icon">{icons[server.id] ?? serverInitials(server.label)}</span>
            {#if change}<span class="change-badge compact" aria-hidden="true">!</span>{/if}
          </button>
        {:else}
          <div class="server-meta">
            <span class="server-icon" aria-hidden="true">{icons[server.id] ?? serverInitials(server.label)}</span>
            <span class="server-text">
              <span class="server-name">
                {server.label}
                {#if change}
                  <span
                    class="change-badge"
                    class:danger={change.keyMismatch !== null}
                    title={changeText}
                    aria-label={t("sshChange.badgeAria", { label: server.label, summary: changeText })}
                  >!</span>
                {/if}
              </span>
              <span class="server-target">{server.username}@{server.host}:{server.port}</span>
            </span>
          </div>
          <div class="server-actions">
            <button
              type="button"
              class="btn-primary"
              aria-label={`${action} ${server.label}`}
              title={status}
              aria-current={current ? "page" : undefined}
              onclick={() => onOpenServer(server)}
            >{action}</button>
            <button type="button" class="btn-ghost" onclick={() => onEditServer(server)} title={t("full.sshSettingsTitle")} aria-label={t("full.sshSettingsAria", { label: server.label })}>⚙</button>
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
    {collapsed ? "+" : t("full.addServer")}
  </button>

  <button
    type="button"
    class="btn-ghost add-server"
    aria-current={showMultiExec ? "page" : undefined}
    aria-label={t("full.multiExecAria")}
    title={t("full.multiExecAria")}
    onclick={onOpenMultiExec}
  >
    {collapsed ? "⇶" : t("full.multiExec")}
  </button>

  <button
    type="button"
    class="btn-ghost add-server"
    aria-current={showMultiLogs ? "page" : undefined}
    aria-label={t("docker.multiLogsTitle")}
    title={t("docker.multiLogsTitle")}
    onclick={onOpenMultiLogs}
  >
    {collapsed ? "▤" : t("docker.multiLogsNav")}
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
        <span class="update-dot" aria-hidden="true">↑</span>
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
      <span aria-hidden="true">🔔</span>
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
      <span aria-hidden="true">⚙</span>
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
    border-radius: 999px;
    background: var(--warn);
    color: var(--bg);
    font-size: var(--font-size-xs);
    font-weight: 700;
    flex-shrink: 0;
  }
  .change-badge.danger {
    background: var(--crit);
    color: #fff;
  }
  .change-badge.compact {
    position: absolute;
    top: 2px;
    right: 2px;
    width: 14px;
    height: 14px;
  }
  .sidebar {
    width: 260px;
    flex-shrink: 0;
    border-right: 1px solid var(--border);
    background: var(--surface-alt);
    display: flex;
    flex-direction: column;
    min-height: 0;
    transition: width 0.15s ease;
  }
  .sidebar.collapsed {
    width: 60px;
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
    border-radius: 8px;
    padding: 8px 10px 8px 12px;
    background: transparent;
    transition: background 0.12s ease;
  }
  li:hover {
    background: var(--surface);
  }
  li.active {
    background: var(--surface-hover);
  }
  /* Connection bar: green when connected, amber while connecting, red otherwise. */
  li[data-link]::before,
  li[data-link] .server-chip::before {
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
  li[data-link="up"] .server-chip::before {
    background: var(--ok);
  }
  li[data-link="pending"]::before,
  li[data-link="pending"] .server-chip::before {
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
  .server-chip {
    position: relative;
    display: block;
    padding: 0;
    border: 0;
    border-radius: 8px;
    background: transparent;
    cursor: pointer;
    transition: background 0.12s ease;
  }
  .server-chip:hover {
    background: var(--surface);
  }
  li.active .server-chip {
    background: var(--surface-hover);
  }
  li[data-link] .server-chip::before {
    left: -6px;
  }
  li.root .server-chip {
    background: color-mix(in srgb, var(--crit) 10%, transparent);
  }
  li.root .server-chip:hover {
    background: color-mix(in srgb, var(--crit) 15%, var(--surface));
  }
  li.root.active .server-chip {
    background: color-mix(in srgb, var(--crit) 24%, var(--surface));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--crit) 60%, transparent);
  }
  .server-icon {
    width: 36px;
    height: 36px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 8px;
    background: var(--surface);
    color: var(--text);
    font-size: var(--font-size-xl);
    font-weight: 600;
    flex-shrink: 0;
  }
  .server-chip .server-icon {
    background: transparent;
  }
  .add-server {
    margin: 0 8px 8px;
  }
  .settings-link {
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
  .update-dot {
    font-weight: 700;
  }
  .settings-link[aria-current="page"] {
    color: var(--accent);
  }
  .sidebar-footer {
    margin-top: auto;
    padding: 8px;
    border-top: 1px solid var(--border);
    background: var(--surface-alt);
  }
  .server-meta {
    display: flex;
    gap: 10px;
    align-items: center;
    min-width: 0;
  }
  .server-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .server-name {
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .server-target {
    color: var(--muted);
    font-size: var(--font-size-sm);
    word-break: break-all;
  }
  .server-actions {
    display: flex;
    gap: 6px;
    margin-top: 6px;
  }
  .muted {
    color: var(--muted);
    padding: 0 12px;
  }
  .event-badge {
    margin-left: auto;
    min-width: 18px;
    padding: 0 5px;
    border-radius: 999px;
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
