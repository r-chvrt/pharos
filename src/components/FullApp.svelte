<script lang="ts">
  import { errorText } from "../lib/errors";
  import { onDestroy, onMount, untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { getVersion } from "@tauri-apps/api/app";
  import { getConfig, getSnapshot, isTauriRuntime, onConfigEvent, onSnapshotEvent, quitPharos, returnToCompanion, saveGeneralSettings } from "../lib/backend";
  import { INITIAL_TAB, linkState, mayUpload, sshApi, sshChangeAlert, sshChangeSummary, statusLabel, type SshErrorView, type TabState } from "../lib/ssh";
  import type { AppConfig, FleetSnapshot, SshServerConfig } from "../lib/types";
  import { applyLanguage, t } from "../lib/locale";
  import SettingsPanel from "./SettingsPanel.svelte";
  import SshServerForm from "./SshServerForm.svelte";
  import LockScreen from "./LockScreen.svelte";
  import { appLockApi, readAutoLockMinutes, shouldAutoLock, type LockStatus } from "../lib/app-lock";
  import TerminalView from "./TerminalView.svelte";
  import FilesView from "./FilesView.svelte";
  import ServerDockerView from "./ServerDockerView.svelte";
  import ServerMetricsView from "./ServerMetricsView.svelte";
  import DockerAlertBanner from "./DockerAlertBanner.svelte";
  import EventLogDrawer from "./EventLogDrawer.svelte";
  import RootConfirm from "./RootConfirm.svelte";
  import MultiExecView from "./MultiExecView.svelte";
  import MultiDockerLogsView from "./MultiDockerLogsView.svelte";
  import CommandView from "./CommandView.svelte";
  import { dockerApi, dockerSourceFor, type DockerSnapshot } from "../lib/docker";
  import { isDockerAllowedForServer, pollIntervalMs, sshDockerApi, type SshDockerContainer } from "../lib/docker-ssh";
  import {
    DockerAlertTracker,
    ensureNotificationPermission,
    readDockerAlertsEnabled,
    sendLocalContainerNotification,
    writeDockerAlertsEnabled,
    type ContainerAlert,
  } from "../lib/docker-alerts";
  import {
    appendEvent,
    clearEventLog,
    collectPrometheusThresholdEvents,
    collectSshChangeEvents,
    dockerAlertToEvent,
    EVENT_LOG_CLEAR_EVENT,
    markAllEventsRead,
    markEventRead,
    readEventLog,
    unreadCount,
    writeEventLog,
    type EventEntry,
  } from "../lib/event-log";
  import { readServerIcons, serverInitials, SERVER_ICONS_EVENT } from "../lib/server-icons";
  import { afterClose, cycle, orderedSessions, shortcutFor, type ToolView } from "../lib/session-shortcuts";
  import {
    UPDATE_CHECK_EVENT,
    checkNow,
    isCheckDue,
    pendingUpdate,
    readLastCheck,
    readUpdateCheckEnabled,
    updateApi,
    type UpdateStatus,
  } from "../lib/update-check";

  const SIDEBAR_COLLAPSED_KEY = "pharos.sidebar.collapsed";

  // Without native decorations the OS edges are gone: these invisible handles restore resizing.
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

  let config = $state<AppConfig | null>(null);

  $effect(() => {
    if (config) applyLanguage(config.language);
  });
  let snapshot = $state<FleetSnapshot | null>(null);
  let showSettings = $state(false);
  let showMultiExec = $state(false);
  let showMultiLogs = $state(false);
  let openServerIds = $state<string[]>([]);
  let activeServerId = $state<string | null>(null);
  let sessionStrip = $state<HTMLElement | null>(null);
  let stripOverflows = $state(false);
  let sessionMenuOpen = $state(false);
  let terminalStates = $state<Record<string, TabState>>({});
  const tabStatus = $derived(Object.fromEntries(
    Object.entries(terminalStates).map(([id, tab]) => [id, tab.status]),
  ));
  let editing = $state<SshServerConfig | null | "new">(null);
  let hostKeyPrompt = $state<{ serverId: string; fingerprint: string } | null>(null);
  let promptError = $state<string | null>(null);
  let terminals: Record<string, TerminalView> = $state({});
  let sessions = $state<Record<string, number | null>>({});
  let views = $state<Record<string, ToolView>>({});
  let dockerSnapshot = $state<DockerSnapshot | null>(null);
  let dockerRootConfirmed = $state(false);
  const dockerAlertTracker = new DockerAlertTracker();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- bookkeeping, never rendered
  const dockerUnavailableServers = new Set<string>();
  let dockerAlertsEnabled = $state(readDockerAlertsEnabled());
  let dockerAlerts = $state<ContainerAlert[]>([]);
  let eventLog = $state<EventEntry[]>(readEventLog());
  let showEventLog = $state(false);
  const seenSshEventKeys = new Set<string>();
  const eventUnread = $derived(unreadCount(eventLog));

  function recordEvent(incoming: Omit<EventEntry, "id" | "read">) {
    eventLog = appendEvent(eventLog, incoming);
    writeEventLog(eventLog);
  }

  function handleMarkEventRead(id: string) {
    eventLog = markEventRead(eventLog, id);
    writeEventLog(eventLog);
  }

  function handleMarkAllEventsRead() {
    eventLog = markAllEventsRead(eventLog);
    writeEventLog(eventLog);
  }

  function handleClearEventLog() {
    eventLog = clearEventLog();
  }

  function openEventEntry(entry: EventEntry) {
    handleMarkEventRead(entry.id);
    if (!entry.serverId) return;
    const server = servers.find((s) => s.id === entry.serverId);
    if (!server) return;
    showEventLog = false;
    showSettings = false;
    showMultiExec = false;
    editing = null;
    if (!openServerIds.includes(server.id)) openServerIds = [...openServerIds, server.id];
    activeServerId = server.id;
    if (entry.source === "docker" && dockerAllowed(server)) {
      views[server.id] = "docker";
    }
  }
  let closePrompt = $state(false);
  let unlistenConfig: (() => void) | null = null;
  let unlistenSnapshot: (() => void) | null = null;
  let unlistenClose: (() => void) | null = null;
  let unlistenSettings: (() => void) | null = null;
  let unlistenLock: (() => void) | null = null;
  let lock = $state<LockStatus>({ enabled: false, locked: false });
  let unlistenResize: (() => void) | null = null;
  let appWindow: ReturnType<typeof getCurrentWindow> | null = null;
  let maximized = $state(false);
  let collapsed = $state(localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === "1");
  let icons = $state(readServerIcons());
  const refreshIcons = () => (icons = readServerIcons());
  let runningVersion = $state<string | null>(null);
  let updateCheckEnabled = $state(readUpdateCheckEnabled());
  let availableUpdate = $state<UpdateStatus | null>(null);
  const refreshUpdate = () => {
    updateCheckEnabled = readUpdateCheckEnabled();
    availableUpdate = updateCheckEnabled ? pendingUpdate(readLastCheck(), runningVersion) : null;
  };

  const servers = $derived(config?.sshServers ?? []);
  const promptServer = $derived(servers.find((s) => s.id === hostKeyPrompt?.serverId) ?? null);
  const activeServer = $derived(servers.find((server) => server.id === activeServerId));
  // Session tabs follow the sidebar order, like Ctrl+Tab.
  const sessionTabs = $derived(orderedSessions(servers.map((s) => s.id), openServerIds));
  const activeTerminal = $derived(activeServer ? terminals[activeServer.id] : undefined);
  const connection = $derived((activeServer && terminalStates[activeServer.id]) || INITIAL_TAB);
  const selectedTool = $derived.by(() => {
    const view = activeServer ? views[activeServer.id] : undefined;
    if (view === "docker" && !dockerAllowed(activeServer)) return "terminal";
    if (view === "metrics" && !hasProbe(activeServer)) return "terminal";
    return view ?? "terminal";
  });
  const showSession = $derived(!!activeServer && editing === null && !showSettings && !showMultiExec && !showMultiLogs);
  const dockerSource = $derived(activeServer && dockerSnapshot ? dockerSourceFor(activeServer, dockerSnapshot) : null);

  onMount(async () => {
    window.addEventListener(SERVER_ICONS_EVENT, refreshIcons);
    window.addEventListener(UPDATE_CHECK_EVENT, refreshUpdate);
    if (isTauriRuntime()) runningVersion = await getVersion().catch(() => null);
    refreshUpdate();
    if (isTauriRuntime()) {
      appWindow = getCurrentWindow();
      maximized = await appWindow.isMaximized().catch(() => false);
      unlistenResize = await appWindow.onResized(() => {
        void appWindow
          ?.isMaximized()
          .then((value) => (maximized = value))
          .catch(() => {});
      });
      unlistenClose = await listen<void>("pharos://full-close-request", () => (closePrompt = true));
      unlistenSettings = await listen<void>("pharos://open-settings", () => {
        editing = null;
        showMultiExec = false;
        showMultiLogs = false;
        showSettings = true;
      });
    }
    lock = await appLockApi.status().catch(() => lock);
    unlistenLock = await appLockApi.onChange((next) => (lock = next));
    config = await getConfig();
    snapshot = await getSnapshot();
    showSettings ||= config.sources.length === 0;
    unlistenSnapshot = await onSnapshotEvent((next) => {
      const promEvents = collectPrometheusThresholdEvents(snapshot, next);
      for (const ev of promEvents) recordEvent(ev);
      snapshot = next;
    });
    window.addEventListener(EVENT_LOG_CLEAR_EVENT, handleClearEventLog);
    unlistenConfig = await onConfigEvent(applyConfig);
    if (servers.length === 0 && !showSettings) editing = "new";
  });

  onDestroy(() => {
    window.removeEventListener(SERVER_ICONS_EVENT, refreshIcons);
    window.removeEventListener(EVENT_LOG_CLEAR_EVENT, handleClearEventLog);
    window.removeEventListener(UPDATE_CHECK_EVENT, refreshUpdate);
    unlistenConfig?.();
    unlistenSnapshot?.();
    unlistenClose?.();
    unlistenSettings?.();
    unlistenResize?.();
    unlistenLock?.();
  });

  // Auto-lock after the chosen inactivity (Settings › General › Security), checked every 15 s.
  $effect(() => {
    if (!lock.enabled || lock.locked) return;
    let lastActivity = Date.now();
    const touch = () => (lastActivity = Date.now());
    const events = ["pointerdown", "pointermove", "keydown", "wheel"] as const;
    for (const name of events) window.addEventListener(name, touch, { passive: true });
    const timer = window.setInterval(() => {
      if (shouldAutoLock(lastActivity, Date.now(), readAutoLockMinutes())) void appLockApi.lockNow().catch(() => {});
    }, 15_000);
    return () => {
      for (const name of events) window.removeEventListener(name, touch);
      window.clearInterval(timer);
    };
  });

  // Opt-in update indicator: at most one check a day while the console is open and unlocked.
  $effect(() => {
    // `config` loads after the lock state: no check before the real lock status is known.
    if (!updateCheckEnabled || lock.locked || !config) return;
    const tick = () => {
      if (isCheckDue(readLastCheck(), Date.now())) void checkNow().catch(() => {});
    };
    tick();
    const timer = window.setInterval(tick, 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  });

  function openReleasePage() {
    void updateApi.openReleasePage().catch(() => {});
  }

  // Docker over SSH is refused for root unless explicitly enabled in settings and on the server.
  const dockerAllowed = (server: SshServerConfig | undefined) =>
    isDockerAllowedForServer(server, config?.dockerAllowRoot);

  async function confirmDockerRoot() {
    if (!config) return;
    const saved = await saveGeneralSettings({
      refreshIntervalSec: config.refreshIntervalSec,
      timeRange: config.timeRange,
      thresholds: config.thresholds,
      dockerAllowRoot: true,
    });
    config = saved;
    dockerRootConfirmed = saved.dockerAllowRoot;
  }

  function toggleSidebar() {
    collapsed = !collapsed;
    localStorage.setItem(SIDEBAR_COLLAPSED_KEY, collapsed ? "1" : "0");
  }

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

  function openSettings() {
    editing = null;
    showMultiExec = false;
    showMultiLogs = false;
    showSettings = true;
  }

  function openMultiExec() {
    editing = null;
    showSettings = false;
    showMultiLogs = false;
    showMultiExec = true;
  }

  function openMultiLogs() {
    editing = null;
    showSettings = false;
    showMultiExec = false;
    showMultiLogs = true;
  }

  function editServer(server: SshServerConfig | null) {
    showSettings = false;
    showMultiExec = false;
    showMultiLogs = false;
    editing = server ?? "new";
  }

  async function refreshDockerStatus(serverId: string) {
    // The previous snapshot covers every server: keep it until the new one arrives,
    // so the Docker tab does not blink when switching servers.
    try {
      if (activeServerId === serverId) dockerSnapshot = await dockerApi.snapshot();
    } catch {
      // cAdvisor only adds CPU/memory columns; the container list comes from SSH.
    }
  }

  function openSession(server: SshServerConfig) {
    showSettings = false;
    showMultiExec = false;
    showMultiLogs = false;
    editing = null;
    if (!openServerIds.includes(server.id)) openServerIds = [...openServerIds, server.id];
    activeServerId = server.id;
    void refreshDockerStatus(server.id);
  }

  /** Closes one SSH session tab: its terminal unmounts, which disconnects it. */
  function closeSession(serverId: string) {
    const next = afterClose(sessionTabs, activeServerId, serverId);
    openServerIds = openServerIds.filter((id) => id !== serverId);
    activeServerId = next.active;
    delete terminalStates[serverId];
    delete sessions[serverId];
    delete views[serverId];
    delete terminals[serverId];
    dockerAlertTracker.resetServer(serverId);
    dockerUnavailableServers.delete(serverId);
    if (openServerIds.length === 0) sessionMenuOpen = false;
    if (next.active) void refreshDockerStatus(next.active);
  }

  // Overflow of the session tab strip: a menu lists every open session.
  $effect(() => {
    const strip = sessionStrip;
    if (!strip) return;
    const measure = () => (stripOverflows = strip.scrollWidth > strip.clientWidth + 1);
    const observer = new ResizeObserver(measure);
    observer.observe(strip);
    const children = new MutationObserver(measure);
    children.observe(strip, { childList: true, subtree: true, characterData: true });
    measure();
    return () => {
      observer.disconnect();
      children.disconnect();
    };
  });

  $effect(() => {
    const id = activeServerId;
    const strip = sessionStrip;
    if (!id || !strip) return;
    strip.querySelector<HTMLElement>(`[data-session="${CSS.escape(id)}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  $effect(() => {
    if (!sessionMenuOpen) return;
    const close = (event: Event) => {
      if (event instanceof KeyboardEvent && event.key !== "Escape") return;
      if (event instanceof MouseEvent && (event.target as Element | null)?.closest(".session-overflow")) return;
      sessionMenuOpen = false;
    };
    window.addEventListener("pointerdown", close, true);
    window.addEventListener("keydown", close, true);
    return () => {
      window.removeEventListener("pointerdown", close, true);
      window.removeEventListener("keydown", close, true);
    };
  });

  function sessionLabel(id: string): string {
    return servers.find((s) => s.id === id)?.label ?? id;
  }

  function applyConfig(next: AppConfig) {
    config = next;
    if (!next.dockerAllowRoot) dockerRootConfirmed = false;
    const remaining = new Set(next.sshServers.map((server) => server.id));
    for (const id of openServerIds) {
      if (remaining.has(id)) continue;
      delete terminalStates[id];
      delete sessions[id];
      delete views[id];
    }
    openServerIds = openServerIds.filter((id) => remaining.has(id));
    if (activeServerId && !remaining.has(activeServerId)) {
      activeServerId = openServerIds.at(-1) ?? null;
    }
    if (activeServerId) void refreshDockerStatus(activeServerId);
    else dockerSnapshot = null;
  }

  function hasProbe(server: SshServerConfig | undefined): boolean {
    return !!server?.prometheusLabel?.trim();
  }

  function selectTool(view: ToolView) {
    if (activeServerId) views[activeServerId] = view;
  }

  function moveToolFocus(event: KeyboardEvent) {
    const current = event.currentTarget as HTMLButtonElement;
    const tabs = Array.from(current.parentElement!.querySelectorAll<HTMLButtonElement>("[role=tab]"));
    const index = tabs.indexOf(current);
    const last = tabs.length - 1;
    let target: number;
    switch (event.key) {
      case "ArrowLeft": target = index === 0 ? last : index - 1; break;
      case "ArrowRight": target = index === last ? 0 : index + 1; break;
      case "Home": target = 0; break;
      case "End": target = last; break;
      default: return;
    }
    event.preventDefault();
    tabs[target]?.focus();
  }

  // Keyboard shortcuts (capture phase, so xterm never sends them to the remote shell).
  function availableTools(): ToolView[] {
    const tools: ToolView[] = ["terminal", "files", "commands"];
    if (dockerAllowed(activeServer)) tools.push("docker");
    if (hasProbe(activeServer)) tools.push("metrics");
    return tools;
  }

  function handleShortcut(event: KeyboardEvent) {
    if (lock.locked || editing !== null || hostKeyPrompt || closePrompt) return;
    const action = shortcutFor(event);
    if (!action) return;
    if (action.kind === "sessionIndex") {
      const server = servers[action.index];
      if (!server) return;
      event.preventDefault();
      event.stopPropagation();
      openSession(server);
      return;
    }
    if (action.kind === "closeSession") {
      if (!showSession || !activeServerId) return;
      event.preventDefault();
      event.stopPropagation();
      closeSession(activeServerId);
      return;
    }
    if (action.kind === "tool") {
      if (!showSession) return;
      event.preventDefault();
      event.stopPropagation();
      const next = cycle(availableTools(), selectedTool, action.step);
      if (next) selectTool(next);
      return;
    }
    const open = orderedSessions(servers.map((s) => s.id), openServerIds);
    if (open.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    // From Settings or the group command view, the first press returns to the current session.
    const nextId = !showSession && activeServerId && open.includes(activeServerId)
      ? activeServerId
      : cycle(open, activeServerId, action.step);
    const server = servers.find((s) => s.id === nextId);
    if (server) openSession(server);
  }

  $effect(() => {
    window.addEventListener("keydown", handleShortcut, { capture: true });
    return () => window.removeEventListener("keydown", handleShortcut, { capture: true });
  });

  function onStatus(serverId: string, tab: TabState) {
    terminalStates[serverId] = tab;
    if (tab.status !== "connected") {
      dockerAlertTracker.resetServer(serverId);
      dockerUnavailableServers.delete(serverId);
    }
  }

  function handleObservedContainers(server: SshServerConfig, list: SshDockerContainer[]) {
    if (!dockerAlertsEnabled) return;
    const triggered = dockerAlertTracker.observe(server.id, server.label, list);
    if (triggered.length === 0) return;
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- local temporary
    const byKey = new Map(dockerAlerts.map((a) => [a.key, a]));
    for (const alert of triggered) {
      byKey.set(alert.key, alert);
      sendLocalContainerNotification(alert);
      recordEvent(dockerAlertToEvent(alert));
    }
    dockerAlerts = [...byKey.values()];
  }

  function toggleDockerAlerts(enabled: boolean) {
    dockerAlertsEnabled = enabled;
    writeDockerAlertsEnabled(enabled);
    if (enabled) {
      void ensureNotificationPermission();
    } else {
      dockerAlertTracker.clear();
      dockerAlerts = [];
    }
  }

  function openDockerFromAlert(serverId: string) {
    const server = servers.find((s) => s.id === serverId);
    if (!server) return;
    showSettings = false;
    showMultiExec = false;
    showMultiLogs = false;
    editing = null;
    if (!openServerIds.includes(serverId)) openServerIds = [...openServerIds, serverId];
    activeServerId = serverId;
    views[serverId] = "docker";
    dockerAlerts = dockerAlerts.filter((a) => a.serverId !== serverId);
  }

  // Record SSH port / host-key changes in the unified event log once per signature.
  $effect(() => {
    const errors = Object.fromEntries(
      Object.entries(terminalStates).map(([id, tab]) => [id, tab.error]),
    );
    const sshEvents = collectSshChangeEvents(servers, errors, seenSshEventKeys);
    if (sshEvents.length > 0) {
      untrack(() => {
        for (const ev of sshEvents) recordEvent(ev);
      });
    }
  });

  // Background polling for container stop / unhealthy transitions across connected servers,
  // even when the Docker tab is closed.
  $effect(() => {
    if (!dockerAlertsEnabled || lock.locked || !config) return;
    const interval = pollIntervalMs(config.refreshIntervalSec);
    const eligible = servers.filter((server) => {
      if (terminalStates[server.id]?.status !== "connected") return false;
      if (!dockerAllowed(server)) return false;
      if (server.username === "root" && !dockerRootConfirmed) return false;
      return !dockerUnavailableServers.has(server.id);
    });
    if (eligible.length === 0) return;

    let cancelled = false;
    const poll = async () => {
      for (const server of eligible) {
        if (cancelled) return;
        try {
          const list = await sshDockerApi.ps(server.id);
          if (!cancelled) handleObservedContainers(server, list);
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          if (msg.includes("docker_unavailable") || msg.includes("root_refused")) {
            dockerUnavailableServers.add(server.id);
          }
        }
      }
    };

    void poll();
    const timer = setInterval(() => void poll(), interval);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  });

  let rootPrompt = $state<{
    server: SshServerConfig;
    delaySec: number;
    resolve: (token: string | null) => void;
    token: string;
  } | null>(null);
  let rootBusy = false;

  async function confirmRoot(server: SshServerConfig): Promise<string | null> {
    // One panel at a time: a second request is refused rather than stacked.
    if (rootBusy) return null;
    rootBusy = true;
    try {
      const { token, delaySec } = await sshApi.rootChallenge(server.id);
      return await new Promise((resolve) => {
        rootPrompt = { server, delaySec, token, resolve };
      });
    } finally {
      rootBusy = false;
    }
  }

  function answerRoot(confirmed: boolean) {
    const prompt = rootPrompt;
    rootPrompt = null;
    prompt?.resolve(confirmed ? prompt.token : null);
  }

  function onSession(serverId: string, sessionId: number | null) {
    sessions = { ...sessions, [serverId]: sessionId };
  }

  function onHostKey(serverId: string, error: SshErrorView) {
    if (error.fingerprint) {
      promptError = null;
      hostKeyPrompt = { serverId, fingerprint: error.fingerprint };
    }
  }

  async function trustAndReconnect() {
    if (!hostKeyPrompt) return;
    const { serverId, fingerprint } = hostKeyPrompt;
    try {
      config = await sshApi.trust(serverId, fingerprint);
      hostKeyPrompt = null;
      await terminals[serverId]?.connect();
    } catch (err) {
      promptError = errorText(err);
    }
  }

  async function reduceToCompanion() {
    await returnToCompanion();
    closePrompt = false;
  }

  async function quitApplication() {
    await quitPharos();
  }

  function onSaved(next: AppConfig, serverId: string | null) {
    applyConfig(next);
    showSettings = false;
    editing = serverId ? (next.sshServers.find((s) => s.id === serverId) ?? null) : null;
  }
</script>

<div class="window-shell">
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
    {#if showSession && activeServer && !lock.locked}
      {@const target = `${activeServer.username}@${activeServer.host}:${activeServer.port}`}
      {@const label = connection.status === "connected" ? t("full.connectedTo", { label: activeServer.label }) : activeServer.label}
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

  <div class="full-shell" inert={lock.locked} class:locked={lock.locked}>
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
        {@const current = showSession && activeServerId === server.id}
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
              onclick={() => openSession(server)}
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
                onclick={() => openSession(server)}
              >{action}</button>
              <button type="button" class="btn-ghost" onclick={() => editServer(server)} title={t("full.sshSettingsTitle")} aria-label={t("full.sshSettingsAria", { label: server.label })}>⚙</button>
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
      onclick={() => editServer(null)}
    >
      {collapsed ? "+" : t("full.addServer")}
    </button>

    <button
      type="button"
      class="btn-ghost add-server"
      aria-current={showMultiExec ? "page" : undefined}
      aria-label={t("full.multiExecAria")}
      title={t("full.multiExecAria")}
      onclick={openMultiExec}
    >
      {collapsed ? "⇶" : t("full.multiExec")}
    </button>

    <button
      type="button"
      class="btn-ghost add-server"
      aria-current={showMultiLogs ? "page" : undefined}
      aria-label={t("docker.multiLogsTitle")}
      title={t("docker.multiLogsTitle")}
      onclick={openMultiLogs}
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
          onclick={openReleasePage}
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
        onclick={() => (showEventLog = !showEventLog)}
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
        onclick={openSettings}
      >
        <span aria-hidden="true">⚙</span>
        {#if !collapsed}<span>{t("full.settings")}</span>{/if}
      </button>
    </footer>
  </aside>

  <main class="workspace">
    {#if showSettings}
      {#if config}
        <div class="settings-page">
          <header class="settings-heading">
            <div>
              <h1>{t("full.settings")}</h1>
              <p class="muted">{t("full.settingsSubtitle")}</p>
            </div>
            <button type="button" class="btn-secondary" onclick={() => (showSettings = false)}>{t("common.backToClient")}</button>
          </header>
          <SettingsPanel
            {config}
            {snapshot}
            onConfigSaved={applyConfig}
            onDockerRootConfirmed={(allowed) => (dockerRootConfirmed = allowed)}
            onEditServer={editServer}
          />
        </div>
      {:else}
        <p class="muted">{t("full.loadingSettings")}</p>
      {/if}
    {/if}
    {#if showMultiExec}
      <MultiExecView {servers} {tabStatus} allowRoot={config?.multiExecAllowRoot ?? false} onclose={() => (showMultiExec = false)} />
    {/if}
    {#if showMultiLogs}
      <MultiDockerLogsView
        {servers}
        {tabStatus}
        dockerAllowRoot={config?.dockerAllowRoot ?? false}
        {dockerRootConfirmed}
        onclose={() => (showMultiLogs = false)}
      />
    {/if}
    <DockerAlertBanner
      alerts={dockerAlerts}
      onOpenDocker={openDockerFromAlert}
      onDismiss={(key) => (dockerAlerts = dockerAlerts.filter((a) => a.key !== key))}
      onDismissAll={() => (dockerAlerts = [])}
    />
    <div class="session-workspace" class:hidden={showSettings || showMultiExec || showMultiLogs}>
    {#if showSession}
      {@const live = connection.status === "connected" || connection.status === "connecting"}
      <nav class="session-tabs" aria-label={t("full.sessionTabsAria")}>
        <ul class="session-strip" bind:this={sessionStrip}>
          {#each sessionTabs as id (id)}
            {@const label = sessionLabel(id)}
            <li
              class="session-tab"
              class:active={id === activeServerId}
              data-session={id}
              data-link={linkState(tabStatus[id])}
            >
              <button
                type="button"
                class="session-tab-open"
                aria-current={id === activeServerId ? "page" : undefined}
                title={`${label} — ${statusLabel(terminalStates[id] ?? INITIAL_TAB)}`}
                onclick={() => { const server = servers.find((s) => s.id === id); if (server) openSession(server); }}
                onmousedown={(event) => { if (event.button === 1) event.preventDefault(); }}
                onauxclick={(event) => { if (event.button === 1) { event.preventDefault(); closeSession(id); } }}
              >{label}</button>
              <button
                type="button"
                class="session-tab-close"
                aria-label={t("full.closeSessionAria", { label })}
                title={t("full.closeSessionTitle")}
                onclick={() => closeSession(id)}
              >×</button>
            </li>
          {/each}
        </ul>
        {#if stripOverflows}
          <div class="session-overflow">
            <button
              type="button"
              class="btn-ghost"
              aria-haspopup="menu"
              aria-expanded={sessionMenuOpen}
              aria-label={t("full.sessionMenuAria", { count: sessionTabs.length })}
              title={t("full.sessionMenuAria", { count: sessionTabs.length })}
              onclick={() => (sessionMenuOpen = !sessionMenuOpen)}
            >⌄ {sessionTabs.length}</button>
            {#if sessionMenuOpen}
              <ul class="session-menu" role="menu">
                {#each sessionTabs as id (id)}
                  <li role="none" data-link={linkState(tabStatus[id])}>
                    <button
                      type="button"
                      role="menuitem"
                      aria-current={id === activeServerId ? "page" : undefined}
                      onclick={() => { sessionMenuOpen = false; const server = servers.find((s) => s.id === id); if (server) openSession(server); }}
                    >{sessionLabel(id)}</button>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {/if}
      </nav>
      <div class="session-tools">
        <div class="tool-tabs" role="tablist" aria-label={t("full.serverTools")} aria-keyshortcuts="Control+Shift+PageDown Control+Shift+PageUp" title={t("shortcuts.toolTabsTitle")}>
          {@render toolTab("terminal", t("full.tabTerminal"))}
          {@render toolTab("files", t("full.tabFiles"))}
          {@render toolTab("commands", t("full.tabCommands"))}
          {#if dockerAllowed(servers.find((s) => s.id === activeServerId))}
            {@render toolTab("docker", t("full.tabDocker"))}
          {/if}
          {#if hasProbe(activeServer)}
            {@render toolTab("metrics", t("full.tabMetrics"))}
          {/if}
        </div>
        <div class="terminal-actions" role="group" aria-label={t("full.terminalActions")}>
          <button type="button" class="btn-ghost" onclick={() => activeTerminal?.changeFont(-1)} aria-label={t("full.decreaseFont")} title={t("full.decreaseFontTitle")}>A−</button>
          <button type="button" class="btn-ghost" onclick={() => activeTerminal?.changeFont(1)} aria-label={t("full.increaseFont")} title={t("full.increaseFontTitle")}>A+</button>
          <button type="button" class="btn-ghost" onclick={() => activeTerminal?.clear()} aria-label={t("full.clearTerminalTitle")} title={t("full.clearTerminalTitle")}>{t("full.clearTerminal")}</button>
          <button
            type="button"
            class={live ? "btn-ghost" : "btn-primary"}
            onclick={() => live ? activeTerminal?.disconnect() : activeTerminal?.connect()}
          >{live ? t("full.disconnect") : t("full.reconnect")}</button>
        </div>
      </div>
    {/if}

    {#if editing !== null}
      <SshServerForm
        server={editing === "new" ? null : editing}
        onsaved={onSaved}
        oncancel={() => (editing = null)}
        probeNodes={snapshot?.sources.flatMap((s) => s.nodes.map((n) => ({ instance: n.instance, hostname: n.hostname, label: n.displayName }))) ?? []}
      />
    {/if}

    <div class={["tool-panel", { hidden: !showSession }]} role="tabpanel" id="server-tool-panel" aria-labelledby={showSession ? `tool-${selectedTool}` : undefined}>
      {#each openServerIds as id (id)}
        {@const server = servers.find((s) => s.id === id)}
        {#if server}
          <TerminalView
            bind:this={terminals[id]}
            {server}
            active={showSession && activeServerId === id && selectedTool === "terminal"}
            onhostkey={onHostKey}
            onstatus={onStatus}
            onsession={onSession}
            {confirmRoot}
            onedit={editServer}
          />
          <FilesView
            sessionId={sessions[id] ?? null}
            canUpload={mayUpload(server)}
            active={showSession && activeServerId === id && selectedTool === "files"}
          />
          {#if id === activeServerId && views[id] === "commands" && config}
            <CommandView
              {server}
              {servers}
              {tabStatus}
              aliases={config.commandAliases}
              allowRoot={config.multiExecAllowRoot}
              onConfigSaved={applyConfig}
            />
          {/if}
          {#if id === activeServerId && views[id] === "docker" && dockerAllowed(server) && config}
            <ServerDockerView
              {server}
              refreshIntervalSec={config.refreshIntervalSec}
              metrics={dockerSource?.containers ?? null}
              onRefreshMetrics={() => void refreshDockerStatus(id)}
              rootNeedsConfirm={server.username === "root" && !dockerRootConfirmed}
              onConfirmRoot={confirmDockerRoot}
              onRefuseRoot={() => (views[id] = "terminal")}
              alertsEnabled={dockerAlertsEnabled}
              onToggleAlerts={toggleDockerAlerts}
              onContainers={(list) => handleObservedContainers(server, list)}
            />
          {/if}
          {#if id === activeServerId && views[id] === "metrics" && hasProbe(server) && config}
            <ServerMetricsView {server} refreshIntervalSec={config.refreshIntervalSec} />
          {/if}
        {/if}
      {/each}

    </div>

    {#if !activeServer && editing === null}
      <div class="empty">
        <p>{t("full.emptyTitle")}</p>
        <p class="muted">{t("full.emptyHint")}</p>
      </div>
    {/if}
    </div>
  </main>
  </div>
  <EventLogDrawer
    open={showEventLog}
    entries={eventLog}
    onClose={() => (showEventLog = false)}
    onMarkRead={handleMarkEventRead}
    onMarkAllRead={handleMarkAllEventsRead}
    onClear={handleClearEventLog}
    onOpenEntry={openEventEntry}
  />
  {#if lock.locked}<LockScreen onunlocked={(next) => (lock = next)} />{/if}
</div>

{#snippet toolTab(view: ToolView, label: string)}
  <button
    type="button"
    id={`tool-${view}`}
    role="tab"
    aria-selected={selectedTool === view}
    aria-controls="server-tool-panel"
    tabindex={selectedTool === view ? 0 : -1}
    class={{ active: selectedTool === view }}
    onclick={() => selectTool(view)}
    onkeydown={moveToolFocus}
  >{label}</button>
{/snippet}

{#if rootPrompt}
  <RootConfirm
    server={rootPrompt.server}
    delaySec={rootPrompt.delaySec}
    onconfirm={() => answerRoot(true)}
    oncancel={() => answerRoot(false)}
  />
{/if}

{#if hostKeyPrompt && promptServer}
  {@const promptChange = sshChangeAlert({
    port: promptServer.port,
    hostKeyFingerprint: hostKeyPrompt.fingerprint,
    lastKnownPort: promptServer.lastKnownPort,
    lastKnownFingerprint: promptServer.lastKnownFingerprint,
  })}
  <div class="modal-backdrop">
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="hostkey-title">
      <h2 id="hostkey-title">{t("full.hostKeyTitle", { label: promptServer.label })}</h2>
      <p>{t("full.hostKeyPresented", { host: promptServer.host, port: promptServer.port })}</p>
      <p><code class="fingerprint">{hostKeyPrompt.fingerprint}</code></p>
      {#if promptChange}
        <div class="modal-change-warn" role="alert">
          <p>{t("sshChange.modalChangeWarn", { summary: sshChangeSummary(promptChange) })}</p>
          {#if promptChange.keyChange}
            <p>{t("sshChange.previousFingerprint")} <code class="fingerprint">{promptChange.keyChange.previous}</code></p>
          {/if}
        </div>
      {/if}
      <p class="muted">{t("full.hostKeyHint")}</p>
      {#if promptError}
        <p class="error" role="alert">{promptError}</p>
      {/if}
      <div class="modal-actions">
        <button type="button" class="btn-secondary" onclick={() => (hostKeyPrompt = null)}>
          {t("full.hostKeyCancel")}
        </button>
        <button type="button" class="btn-primary" onclick={trustAndReconnect}>{t("full.hostKeyTrust")}</button>
      </div>
    </div>
  </div>
{/if}

{#if closePrompt}
  <div class="modal-backdrop">
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="close-title">
      <h2 id="close-title">{t("full.closeTitle")}</h2>
      <p>{t("full.closeBody")}</p>
      <div class="modal-actions">
        <button type="button" class="btn-secondary" onclick={() => (closePrompt = false)}>{t("full.closeContinue")}</button>
        <button type="button" class="btn-secondary" onclick={reduceToCompanion}>{t("full.closeToCompanion")}</button>
        <button type="button" class="btn-primary" onclick={quitApplication}>{t("full.closeQuit")}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .session-workspace { display: contents; }
  .session-workspace.hidden { display: none; }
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
  .modal-change-warn {
    border: 1px solid var(--warn);
    border-radius: 8px;
    padding: 8px 10px;
    margin: 8px 0;
    background: var(--surface-alt);
  }
  .modal-change-warn p {
    margin: 0 0 4px;
  }
  .modal-change-warn p:last-child {
    margin-bottom: 0;
  }
  .window-shell {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100vh;
    min-width: 0;
  }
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
    height: 38px;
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
  .full-shell.locked {
    visibility: hidden;
  }
  .full-shell {
    display: flex;
    flex: 1 1 auto;
    min-height: 0;
    min-width: 0;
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
  .settings-page {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 20px 24px;
  }
  .settings-heading {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 12px;
  }
  .settings-heading h1 {
    margin: 0 0 4px;
    font-size: var(--font-size-3xl);
  }
  .settings-heading p {
    padding: 0;
    margin: 0;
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
  .workspace {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .session-tools {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 4px 12px;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }
  /* Open SSH sessions: one tab each, scrolled horizontally, with a menu when they overflow. */
  .session-tabs {
    display: flex;
    flex: none;
    align-items: stretch;
    gap: 4px;
    padding: 4px 8px 0;
    border-bottom: 1px solid var(--border);
    background: var(--surface-alt);
  }
  .session-strip {
    flex: 1 1 auto;
    min-width: 0;
    flex-direction: row;
    gap: 2px;
    padding: 0;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
  }
  .session-strip::-webkit-scrollbar {
    display: none;
  }
  .session-tab {
    display: flex;
    flex: none;
    align-items: center;
    max-width: 220px;
    padding: 0;
    border-radius: 6px 6px 0 0;
    background: transparent;
  }
  .session-tab.active {
    background: var(--surface);
  }
  .session-tab[data-link]::before {
    top: auto;
    bottom: 0;
    left: 8px;
    right: 8px;
    width: auto;
    height: 2px;
  }
  .session-tab-open {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 6px 4px 6px 12px;
    border: 0;
    background: transparent;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .session-tab.active .session-tab-open {
    color: var(--text);
    font-weight: 600;
  }
  .session-tab-close {
    flex: none;
    width: 22px;
    height: 22px;
    margin-inline-end: 4px;
    border: 0;
    border-radius: var(--radius-full);
    background: transparent;
    color: var(--muted);
    font: inherit;
    line-height: 1;
    cursor: pointer;
    opacity: 0.6;
  }
  .session-tab:hover .session-tab-close,
  .session-tab.active .session-tab-close,
  .session-tab-close:focus-visible {
    opacity: 1;
  }
  .session-tab-close:hover {
    background: var(--surface-hover);
    color: var(--text);
  }
  .session-overflow {
    position: relative;
    flex: none;
    align-self: center;
  }
  .session-menu {
    position: absolute;
    z-index: 20;
    top: calc(100% + 4px);
    right: 0;
    min-width: 200px;
    max-height: 60vh;
    overflow-y: auto;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
    box-shadow: 0 8px 24px color-mix(in srgb, #000 25%, transparent);
  }
  .session-menu li {
    padding: 0;
  }
  .session-menu button {
    width: 100%;
    padding: 6px 10px 6px 14px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }
  .session-menu button:hover,
  .session-menu button[aria-current="page"] {
    background: var(--surface-hover);
  }
  .tool-tabs, .terminal-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .terminal-actions {
    justify-content: flex-end;
    margin-inline-start: auto;
  }
  .tool-tabs button {
    border: 1px solid var(--border);
    background: var(--surface-alt);
    color: var(--text);
    padding: 4px 12px;
    border-radius: 6px;
    font: inherit;
    cursor: pointer;
  }
  .tool-tabs button:hover {
    background: var(--surface-hover);
  }
  .tool-tabs button.active {
    border-color: var(--accent);
    color: var(--accent);
    background: var(--surface-hover);
  }
  .tool-panel {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .tool-panel.hidden {
    display: none;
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
    .sidebar:not(.collapsed) {
      width: clamp(150px, 34vw, 220px);
    }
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
  .empty {
    margin: auto;
    text-align: center;
  }
  .muted {
    color: var(--muted);
    padding: 0 12px;
  }
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.45);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .modal {
    background: var(--surface);
    border-radius: 10px;
    padding: 18px 22px;
    max-width: 560px;
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.3);
  }
  .modal h2 {
    margin: 0 0 8px;
    font-size: var(--font-size-xl);
  }
  .modal .muted {
    padding: 0;
  }
  .fingerprint {
    font-size: var(--font-size-md);
    word-break: break-all;
    user-select: all;
  }
  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 12px;
  }
  .error {
    color: var(--crit);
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
</style>
