<script lang="ts">
  import { notify } from "../lib/toasts";
  import { errorText } from "../lib/errors";
  import { onDestroy, onMount, untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getVersion } from "@tauri-apps/api/app";
  import { getConfig, getSnapshot, isTauriRuntime, onConfigEvent, onSnapshotEvent, quitPharos, returnToCompanion, saveGeneralSettings } from "../lib/backend";
  import { INITIAL_TAB, mayUpload, sshApi, sshChangeAlert, sshChangeSummary, type SshErrorView, type TabState } from "../lib/ssh";
  import type { AppConfig, FleetSnapshot, HealthStatus, SshServerConfig } from "../lib/types";
  import { applyLanguage, t } from "../lib/locale";
  import SettingsPanel from "./SettingsPanel.svelte";
  import WindowTitleBar from "./WindowTitleBar.svelte";
  import ConsoleSidebar from "./ConsoleSidebar.svelte";
  import SshServerForm from "./SshServerForm.svelte";
  import LockScreen from "./LockScreen.svelte";
  import { appLockApi, readAutoLockMinutes, shouldAutoLock, type LockStatus } from "../lib/app-lock";
  import TerminalView from "./TerminalView.svelte";
  import { closesOnExit, readTerminalSettings } from "../lib/terminal-settings";
  import FilesView from "./FilesView.svelte";
  import ServerDockerView from "./ServerDockerView.svelte";
  import ServerMetricsView from "./ServerMetricsView.svelte";
  import ToastStack from "./ToastStack.svelte";
  import EventLogDrawer from "./EventLogDrawer.svelte";
  import RootConfirm from "./RootConfirm.svelte";
  import RecordingConfirm from "./RecordingConfirm.svelte";
  import { fileStamp } from "../lib/multi-exec-export";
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
  import { readServerIcons, SERVER_ICONS_EVENT } from "../lib/server-icons";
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

  let config = $state<AppConfig | null>(null);

  $effect(() => {
    if (config) applyLanguage(config.language);
  });
  let startupError = $state<string | null>(null);
  let snapshot = $state<FleetSnapshot | null>(null);
  let showSettings = $state(false);
  let showMultiExec = $state(false);
  let showMultiLogs = $state(false);
  let openServerIds = $state<string[]>([]);
  let activeServerId = $state<string | null>(null);
  let terminalStates = $state<Record<string, TabState>>({});
  const tabStatus = $derived(Object.fromEntries(
    Object.entries(terminalStates).map(([id, tab]) => [id, tab.status]),
  ));
  let editing = $state<SshServerConfig | null | "new">(null);
  // Host keys waiting for a decision, shown one at a time: a second server must
  // not replace the fingerprint being read.
  let hostKeyPrompts = $state<Array<{ serverId: string; fingerprint: string }>>([]);
  let promptError = $state<string | null>(null);
  let terminals: Record<string, TerminalView> = $state({});
  let sessions = $state<Record<string, number | null>>({});
  /** Session being recorded to a file, by server id. */
  let recordings = $state<Record<string, number>>({});
  const recordingIds = $derived(Object.keys(recordings));
  let recordPrompt = $state<SshServerConfig | null>(null);
  let recordBusy = $state(false);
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
  const promStatuses = new Map<string, HealthStatus>();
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
    openSession(server);
    views[server.id] = entry.source === "docker" && dockerAllowed(server) ? "docker" : "terminal";
  }
  let closePrompt = $state(false);
  let unlistenConfig: (() => void) | null = null;
  let unlistenSnapshot: (() => void) | null = null;
  let unlistenClose: (() => void) | null = null;
  let unlistenSettings: (() => void) | null = null;
  let unlistenLock: (() => void) | null = null;
  let unlistenRecording: (() => void) | null = null;
  let lock = $state<LockStatus>({ enabled: false, locked: false });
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
  const hostKeyPrompt = $derived(hostKeyPrompts.find((p) => servers.some((s) => s.id === p.serverId)) ?? null);
  const promptServer = $derived(servers.find((s) => s.id === hostKeyPrompt?.serverId) ?? null);
  const activeServer = $derived(servers.find((server) => server.id === activeServerId));
  const sidebarSessions = $derived(orderedSessions(servers.map((s) => s.id), openServerIds));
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
      unlistenClose = await listen<void>("pharos://full-close-request", () => (closePrompt = true));
      unlistenSettings = await listen<void>("pharos://open-settings", () => navigate(openSettings));
      unlistenRecording = await sshApi.onRecordingFailed(onRecordingFailed);
    }
    lock = await appLockApi.status().catch(() => lock);
    unlistenLock = await appLockApi.onChange((next) => (lock = next));
    await loadConsole();
    unlistenSnapshot = await onSnapshotEvent((next) => {
      const promEvents = collectPrometheusThresholdEvents(promStatuses, next);
      for (const ev of promEvents) recordEvent(ev);
      snapshot = next;
    });
    window.addEventListener(EVENT_LOG_CLEAR_EVENT, handleClearEventLog);
    unlistenConfig = await onConfigEvent(applyConfig);
  });

  async function loadConsole() {
    startupError = null;
    try {
      const next = await getConfig();
      applyConfig(next);
      showSettings ||= next.sources.length === 0;
      if (next.sshServers.length === 0 && !showSettings) editing = "new";
    } catch (err) {
      startupError = errorText(err) || t("errors.config_io");
      return;
    }
    // A missing first sample must not block SSH. The next snapshot event replaces it.
    snapshot = await getSnapshot().catch(() => null);
    if (snapshot) collectPrometheusThresholdEvents(promStatuses, snapshot);
  }

  onDestroy(() => {
    window.removeEventListener(SERVER_ICONS_EVENT, refreshIcons);
    window.removeEventListener(EVENT_LOG_CLEAR_EVENT, handleClearEventLog);
    window.removeEventListener(UPDATE_CHECK_EVENT, refreshUpdate);
    unlistenConfig?.();
    unlistenSnapshot?.();
    unlistenClose?.();
    unlistenSettings?.();
    unlistenLock?.();
    unlistenRecording?.();
  });

  // Auto-lock after the chosen inactivity (Settings › Security), checked every 15 s.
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
    void updateApi.openReleasePage().catch((err) => notify("error", errorText(err)));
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

  let settingsPanel = $state<SettingsPanel>();
  let sshForm = $state<SshServerForm>();
  let discardDialog: HTMLDialogElement;
  let stayButton: HTMLButtonElement;
  let afterDiscard: (() => void) | null = null;

  function navigate(action: () => void) {
    if (lock.locked || discardDialog.open) return;
    if (!settingsPanel?.hasChanges() && !sshForm?.hasChanges()) {
      action();
      return;
    }
    confirmDiscard(action);
  }

  function confirmDiscard(action: () => void) {
    afterDiscard = action;
    discardDialog.showModal();
    stayButton.focus();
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
      const next = await dockerApi.snapshot();
      if (activeServerId === serverId) dockerSnapshot = next;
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

  /** Drops everything the window keeps about a session. */
  function forgetSession(serverId: string) {
    delete terminalStates[serverId];
    delete sessions[serverId];
    delete recordings[serverId];
    delete views[serverId];
    delete terminals[serverId];
    dockerAlertTracker.resetServer(serverId);
    dockerUnavailableServers.delete(serverId);
  }

  /** Closes one SSH session: its terminal unmounts, which disconnects it. */
  function closeSession(serverId: string) {
    const next = afterClose(sidebarSessions, activeServerId, serverId);
    openServerIds = openServerIds.filter((id) => id !== serverId);
    activeServerId = next.active;
    forgetSession(serverId);
    if (next.active) void refreshDockerStatus(next.active);
  }

  let closeSessionDialog: HTMLDialogElement;
  let closing = $state<SshServerConfig | null>(null);

  /** Closes a session on the user's request, after a confirmation if the terminal settings ask for one. */
  function requestCloseSession(serverId: string) {
    const server = servers.find((s) => s.id === serverId);
    if (!server || terminalStates[serverId]?.status !== "connected" || !readTerminalSettings().warnOnClose) {
      closeSession(serverId);
      return;
    }
    closing = server;
    closeSessionDialog.showModal();
  }

  function confirmCloseSession() {
    const id = closing?.id;
    closeSessionDialog.close();
    if (id && openServerIds.includes(id)) closeSession(id);
  }

  function applyConfig(next: AppConfig) {
    config = next;
    if (!next.dockerAllowRoot) dockerRootConfirmed = false;
    const remaining = new Set(next.sshServers.map((server) => server.id));
    for (const id of openServerIds) {
      if (!remaining.has(id)) forgetSession(id);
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
    if (lock.locked || editing !== null || hostKeyPrompt || closePrompt || rootPrompt || document.querySelector("dialog:modal")) return;
    const action = shortcutFor(event);
    if (!action) return;
    if (action.kind === "sessionIndex") {
      const server = servers[action.index];
      if (!server) return;
      event.preventDefault();
      event.stopPropagation();
      navigate(() => openSession(server));
      return;
    }
    if (action.kind === "closeSession") {
      if (!showSession || !activeServerId) return;
      event.preventDefault();
      event.stopPropagation();
      requestCloseSession(activeServerId);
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
    const open = sidebarSessions;
    if (open.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    // From Settings or the group command view, the first press returns to the current session.
    const nextId = !showSession && activeServerId && open.includes(activeServerId)
      ? activeServerId
      : cycle(open, activeServerId, action.step);
    const server = servers.find((s) => s.id === nextId);
    if (server) navigate(() => openSession(server));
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
    // Deferred: the terminal is still handling its closing event.
    if (closesOnExit(readTerminalSettings().closeOnExit, tab)) {
      queueMicrotask(() => {
        if (terminalStates[serverId]?.status === "closed") closeSession(serverId);
      });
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
    openSession(server);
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
    let polling = false;
    const pollServer = async (server: SshServerConfig) => {
      try {
        const list = await sshDockerApi.ps(server.id);
        if (!cancelled) handleObservedContainers(server, list);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        if (msg.includes("docker_unavailable") || msg.includes("root_refused")) {
          dockerUnavailableServers.add(server.id);
        }
      }
    };
    const poll = async () => {
      // A slow server must not pile up commands, nor delay the others.
      if (polling) return;
      polling = true;
      await Promise.all(eligible.map(pollServer));
      polling = false;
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
    // A recording never outlives its connection: say so rather than let the user count on it.
    if (sessionId === null && serverId in recordings) {
      delete recordings[serverId];
      notify("success", t("recording.stopped"));
    }
  }

  function onRecordingFailed(sessionId: number) {
    const entry = Object.entries(recordings).find(([, id]) => id === sessionId);
    if (entry) delete recordings[entry[0]];
    notify("error", t("errors.recording_failed"));
  }

  async function toggleRecording(server: SshServerConfig) {
    const sessionId = recordings[server.id];
    if (sessionId === undefined) {
      recordPrompt = server;
      return;
    }
    delete recordings[server.id];
    try {
      await sshApi.recordStop(sessionId);
      notify("success", t("recording.stopped"));
    } catch (err) {
      notify("error", errorText(err));
    }
  }

  async function startRecording(server: SshServerConfig) {
    recordPrompt = null;
    recordBusy = true;
    try {
      const started = await terminals[server.id]?.record(`pharos-${server.label}-${fileStamp(new Date())}`);
      if (!started) return;
      // The session can end between the start and this answer.
      if (sessions[server.id] === started.sessionId) recordings[server.id] = started.sessionId;
      notify("success", t("recording.started", { path: started.path }));
    } catch (err) {
      notify("error", errorText(err));
    } finally {
      recordBusy = false;
    }
  }

  function onHostKey(serverId: string, error: SshErrorView) {
    const { fingerprint } = error;
    if (!fingerprint || hostKeyPrompts.some((p) => p.serverId === serverId && p.fingerprint === fingerprint)) return;
    closeHostKeyPrompt(serverId);
    hostKeyPrompts = [...hostKeyPrompts, { serverId, fingerprint }];
  }

  function closeHostKeyPrompt(serverId: string) {
    promptError = null;
    hostKeyPrompts = hostKeyPrompts.filter((p) => p.serverId !== serverId);
  }

  async function trustAndReconnect() {
    if (!hostKeyPrompt) return;
    const { serverId, fingerprint } = hostKeyPrompt;
    try {
      config = await sshApi.trust(serverId, fingerprint);
      closeHostKeyPrompt(serverId);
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
  <WindowTitleBar server={showSession && activeServer && !lock.locked ? activeServer : null} {connection} />

  <div class="full-shell" inert={lock.locked} class:locked={lock.locked}>
  {#if !config}
    <div class="empty">
      {#if startupError}
        <p role="alert">{startupError}</p>
        <button type="button" class="btn-primary" onclick={loadConsole}>{t("common.reload")}</button>
      {:else}
        <p class="muted">{t("full.loadingSettings")}</p>
      {/if}
    </div>
  {:else}
  <ConsoleSidebar
    {servers}
    currentServerId={showSession ? activeServerId : null}
    {openServerIds}
    {terminalStates}
    {tabStatus}
    {recordingIds}
    {icons}
    {availableUpdate}
    {showMultiExec}
    {showMultiLogs}
    {showSettings}
    {showEventLog}
    {eventUnread}
    onOpenServer={(server) => navigate(() => openSession(server))}
    onCloseSession={requestCloseSession}
    onReconnect={(id) => void terminals[id]?.connect()}
    onDisconnect={(id) => void terminals[id]?.disconnect()}
    onEditServer={(server) => navigate(() => editServer(server))}
    onOpenMultiExec={() => navigate(openMultiExec)}
    onOpenMultiLogs={() => navigate(openMultiLogs)}
    onOpenRelease={openReleasePage}
    onToggleEventLog={() => (showEventLog = !showEventLog)}
    onOpenSettings={() => { if (!showSettings) navigate(openSettings); }}
  />

  <main class="workspace">
    {#if showSettings}
        <div class="settings-page">
          <header class="settings-heading">
            <div>
              <h1>{t("full.settings")}</h1>
              <p class="muted">{t("full.settingsSubtitle")}</p>
            </div>
            <button type="button" class="btn-secondary" onclick={() => navigate(() => (showSettings = false))}>{t("common.backToClient")}</button>
          </header>
          <SettingsPanel
            bind:this={settingsPanel}
            {confirmDiscard}
            {config}
            {snapshot}
            onConfigSaved={applyConfig}
            onDockerRootConfirmed={(allowed) => (dockerRootConfirmed = allowed)}
            onEditServer={(server) => navigate(() => editServer(server))}
          />
        </div>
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
    {#if !lock.locked}
      <ToastStack
        alerts={dockerAlerts}
        onOpenDocker={(id) => navigate(() => openDockerFromAlert(id))}
        onDismiss={(key) => (dockerAlerts = dockerAlerts.filter((a) => a.key !== key))}
        onDismissAll={() => (dockerAlerts = [])}
      />
    {/if}
    <div class="session-workspace" class:hidden={showSettings || showMultiExec || showMultiLogs}>
    {#if showSession}
      <div class="session-tools">
        <div class="tool-tabs" role="tablist" aria-orientation="horizontal" aria-label={t("full.serverTools")} aria-keyshortcuts="Control+Shift+PageDown Control+Shift+PageUp" title={t("shortcuts.toolTabsTitle")}>
          {@render toolTab("terminal", t("full.tabTerminal"))}
          {@render toolTab("files", t("full.tabFiles"))}
          {@render toolTab("commands", t("full.tabCommands"))}
          {#if dockerAllowed(activeServer)}
            {@render toolTab("docker", t("full.tabDocker"))}
          {/if}
          {#if hasProbe(activeServer)}
            {@render toolTab("metrics", t("full.tabMetrics"))}
          {/if}
        </div>
        {#if selectedTool === "terminal"}
          <div class="terminal-actions" role="group" aria-label={t("full.terminalActions")}>
            <button type="button" class="btn-ghost" onclick={() => activeTerminal?.changeFont(-1)} aria-label={t("full.decreaseFont")} title={t("full.decreaseFontTitle")}>A−</button>
            <button type="button" class="btn-ghost" onclick={() => activeTerminal?.changeFont(1)} aria-label={t("full.increaseFont")} title={t("full.increaseFontTitle")}>A+</button>
            <button type="button" class="btn-ghost" onclick={() => activeTerminal?.clear()} aria-label={t("full.clearTerminalTitle")} title={t("full.clearTerminalTitle")}>{t("full.clearTerminal")}</button>
            {#if activeServer}
              {@const recorded = activeServer.id in recordings}
              <button
                type="button"
                class={["btn-ghost record-button", { recorded }]}
                disabled={!recorded && (recordBusy || connection.status !== "connected")}
                title={t(recorded ? "recording.stopTitle" : "recording.startTitle")}
                onclick={() => void toggleRecording(activeServer)}
              ><span class="record-dot" aria-hidden="true"></span>{t(recorded ? "recording.stop" : "recording.start")}</button>
            {/if}
          </div>
        {/if}
      </div>
    {/if}

    {#if editing !== null}
      <SshServerForm
        bind:this={sshForm}
        server={editing === "new" ? null : editing}
        {servers}
        onsaved={onSaved}
        oncancel={() => navigate(() => (editing = null))}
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
          {#if id === activeServerId && selectedTool === "commands" && config}
            <CommandView
              {server}
              {servers}
              {tabStatus}
              aliases={config.commandAliases}
              allowRoot={config.multiExecAllowRoot}
              onConfigSaved={applyConfig}
            />
          {/if}
          {#if id === activeServerId && selectedTool === "docker" && dockerAllowed(server) && config}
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
          {#if id === activeServerId && selectedTool === "metrics" && hasProbe(server) && config}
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
  {/if}
  </div>
  <dialog class="modal" bind:this={discardDialog} aria-labelledby="discard-title" onclose={() => (afterDiscard = null)}>
    <h2 id="discard-title">{t("settings.discardPrompt")}</h2>
    <div class="modal-actions">
      <button type="button" class="btn-secondary" bind:this={stayButton} onclick={() => discardDialog.close()}>{t("common.cancel")}</button>
      <button type="button" class="btn-ghost danger" onclick={() => { discardDialog.close(); afterDiscard?.(); }}>{t("settings.discard")}</button>
    </div>
  </dialog>
  <dialog class="modal" bind:this={closeSessionDialog} aria-labelledby="close-session-title" onclose={() => (closing = null)}>
    <h2 id="close-session-title">{t("terminal.closeConfirm", { label: closing?.label ?? "" })}</h2>
    <div class="modal-actions">
      <button type="button" class="btn-secondary" onclick={() => closeSessionDialog.close()}>{t("common.cancel")}</button>
      <button type="button" class="btn-ghost danger" onclick={confirmCloseSession}>{t("terminal.closeConfirmButton")}</button>
    </div>
  </dialog>
  <EventLogDrawer
    open={showEventLog && !lock.locked}
    entries={eventLog}
    onClose={() => (showEventLog = false)}
    onMarkRead={handleMarkEventRead}
    onMarkAllRead={handleMarkAllEventsRead}
    onClear={handleClearEventLog}
    onOpenEntry={(entry) => navigate(() => openEventEntry(entry))}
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

{#if rootPrompt && !lock.locked}
  <RootConfirm
    server={rootPrompt.server}
    delaySec={rootPrompt.delaySec}
    onconfirm={() => answerRoot(true)}
    oncancel={() => answerRoot(false)}
  />
{/if}

{#if recordPrompt && !lock.locked}
  {@const server = recordPrompt}
  <RecordingConfirm
    label={server.label}
    onconfirm={() => void startRecording(server)}
    oncancel={() => (recordPrompt = null)}
  />
{/if}

{#if hostKeyPrompt && promptServer && !lock.locked}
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
        <button type="button" class="btn-secondary" onclick={() => closeHostKeyPrompt(promptServer.id)}>
          {t("full.hostKeyCancel")}
        </button>
        <button type="button" class="btn-primary" onclick={trustAndReconnect}>{t("full.hostKeyTrust")}</button>
      </div>
    </div>
  </div>
{/if}

{#if closePrompt && !lock.locked}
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
  .modal-change-warn {
    border: 1px solid color-mix(in srgb, var(--warn) 45%, var(--border));
    border-radius: var(--radius-lg);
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
    --title-bar-height: 38px;
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100vh;
    min-width: 0;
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
  .settings-page {
    min-width: 0;
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: var(--space-4);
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
    padding: 3px 8px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }
  .tool-tabs, .terminal-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .tool-tabs {
    min-width: 0;
    flex-wrap: nowrap;
    overflow-x: auto;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-alt);
  }
  .terminal-actions {
    justify-content: flex-end;
    margin-inline-start: auto;
  }
  .record-button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .record-button.recorded {
    color: var(--crit);
  }
  .record-dot {
    width: 8px;
    height: 8px;
    border-radius: var(--radius-full);
    background: currentColor;
  }
  .tool-tabs button {
    border: 0;
    background: transparent;
    color: var(--muted);
    white-space: nowrap;
    padding: 3px clamp(10px, 1vw, 12px);
    border-radius: var(--radius-md);
    font: inherit;
    font-size: var(--font-size-md);
    font-weight: 600;
    cursor: pointer;
    transition: background-color var(--motion-fast) ease-out, color var(--motion-fast) ease-out, box-shadow var(--motion-fast) ease-out;
  }
  .tool-tabs button:hover {
    color: var(--text);
    background: var(--surface-hover);
  }
  .tool-tabs button.active {
    color: var(--accent);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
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
  .empty {
    margin: auto;
    text-align: center;
  }
  .muted {
    color: var(--muted);
    padding: 0 12px;
  }
  .modal-backdrop {
    z-index: 45;
    position: fixed;
    inset: 0;
    background: color-mix(in srgb, black 45%, transparent);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .modal {
    color: var(--text);
    border: 1px solid var(--border);
    background: var(--surface);
    border-radius: var(--radius-xl);
    padding: 18px 22px;
    max-width: 560px;
    box-shadow: var(--shadow-lg);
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
</style>
