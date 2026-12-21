<script lang="ts">
  import { errorText } from "../lib/errors";
  import { onDestroy, onMount } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import "@xterm/xterm/css/xterm.css";
  import {
    INITIAL_TAB,
    base64ToBytes,
    chunkText,
    encodeInput,
    needsChangeReview,
    needsRootConfirmation,
    reduceTab,
    sshApi,
    sshChangeAlert,
    toErrorView,
    type SessionEvent,
    type SshErrorView,
    type TabState,
  } from "../lib/ssh";
  import type { SshServerConfig } from "../lib/types";
  import { TERMINAL_SCHEMES, TERMINAL_SETTINGS_EVENT, readTerminalSettings, saveTerminalSettings, terminalFontStack, terminalTheme, type TerminalSettings } from "../lib/terminal-settings";
  import { t } from "../lib/locale";

  interface Props {
    server: SshServerConfig;
    active: boolean;
    onhostkey: (serverId: string, error: SshErrorView) => void;
    onstatus: (serverId: string, tab: TabState) => void;
    /** Connected session id (shared with the Files tab), or null. */
    onsession?: (serverId: string, sessionId: number | null) => void;
    /** Shows the root danger panel; resolves to a one-shot token, or null if cancelled. */
    confirmRoot?: (server: SshServerConfig) => Promise<string | null>;
    /** Opens the server sheet for editing (e.g. after a key or port change alert). */
    onedit?: (server: SshServerConfig) => void;
  }

  let { server, active, onhostkey, onstatus, onsession, confirmRoot, onedit }: Props = $props();
  let confirming = false;

  let container: HTMLDivElement;
  let term: Terminal | null = null;
  let fit: FitAddon | null = null;
  let sessionId: number | null = null;
  // Events can arrive before ssh_open resolves with the session id.
  let opening = false;
  let closeAfterOpen = false;
  let destroyed = false;
  let early: SessionEvent[] = [];
  let tab = $state<TabState>(INITIAL_TAB);
  let reviewConfirmedFor = $state<string | null>(null);
  const reviewKey = $derived(`${server.port}|${server.hostKeyFingerprint ?? ""}`);
  const changeAlert = $derived(sshChangeAlert(server, tab.error));
  const pendingReview = $derived(
    needsChangeReview(server) && reviewConfirmedFor !== reviewKey && tab.status !== "connected" && tab.status !== "connecting",
  );
  let terminalBackground = $state<string>(TERMINAL_SCHEMES[readTerminalSettings().scheme].background);
  let unlisten: (() => void) | null = null;
  let observer: ResizeObserver | null = null;
  // xterm measures the cell size when the font is set; an unloaded web font would be measured with its fallback.
  function loadTerminalFont(settings: TerminalSettings): Promise<unknown> {
    return document.fonts?.load(`${settings.fontSize}px "${settings.fontFamily}"`).catch(() => undefined) ?? Promise.resolve();
  }

  async function applyTerminalSettings() {
    const settings = readTerminalSettings();
    await loadTerminalFont(settings);
    if (!term) return;
    terminalBackground = TERMINAL_SCHEMES[settings.scheme].background;
    term.options.theme = terminalTheme(settings.scheme);
    term.options.fontFamily = terminalFontStack(settings.fontFamily);
    term.options.fontSize = settings.fontSize;
    term.options.cursorStyle = settings.cursorStyle;
    term.options.cursorBlink = settings.cursorBlink;
    term.options.scrollback = settings.scrollback;
    if (active) fit?.fit();
  }

  const onTerminalSettings = () => void applyTerminalSettings();

  function setTab(next: TabState) {
    tab = next;
    onstatus(server.id, next);
  }

  function handleEvent(event: SessionEvent) {
    if (opening && event.serverId === server.id) {
      early.push(event);
      return;
    }
    if (event.sessionId !== sessionId) return;
    if (event.type === "output") {
      term?.write(base64ToBytes(event.data));
      return;
    }
    setTab(reduceTab(tab, event));
    if (event.type === "error" && event.error.code === "host_key_unknown") {
      onhostkey(server.id, event.error);
    }
    if (event.type === "state" && event.state === "connected") {
      onsession?.(server.id, sessionId);
    }
    if (event.type === "state" && event.state === "closed") {
      sessionId = null;
      onsession?.(server.id, null);
      term?.write(`\r\n\x1b[2m${t("terminal.sessionClosed")}\x1b[0m\r\n`);
    }
  }

  export async function connect(allowChanged = false) {
    if (destroyed || !term || opening || confirming) return;
    if (!allowChanged && needsChangeReview(server) && reviewConfirmedFor !== reviewKey) return;
    if (allowChanged) reviewConfirmedFor = reviewKey;
    if (sessionId !== null) await disconnect();
    // Root: confirmation (with countdown) before every connection, unless the server opted out.
    let rootToken: string | null = null;
    if (needsRootConfirmation(server)) {
      confirming = true;
      try {
        rootToken = (await confirmRoot?.(server)) ?? null;
      } catch (err) {
        if (!destroyed) setTab({ status: "error", error: toErrorView(err), exitStatus: null });
        return;
      } finally {
        confirming = false;
      }
      if (destroyed) return;
      if (rootToken === null) {
        setTab({
          status: "error",
          error: { code: "root_cancelled", fingerprint: null, expected: null },
          exitStatus: null,
        });
        return;
      }
    }
    if (destroyed) return;
    term.reset();
    fit?.fit();
    setTab({ status: "connecting", error: null, exitStatus: null });
    opening = true;
    closeAfterOpen = false;
    early = [];
    try {
      const id = await sshApi.open(server.id, term.cols, term.rows, rootToken);
      opening = false;
      if (destroyed) {
        await sshApi.close(id).catch(() => {});
        return;
      }
      sessionId = id;
      const events = early;
      early = [];
      for (const event of events) handleEvent(event);
      if (closeAfterOpen && sessionId === id) await disconnect();
    } catch (err) {
      opening = false;
      early = [];
      if (destroyed) return;
      const error = toErrorView(err);
      setTab({ status: "error", error, exitStatus: null });
      if (error.code === "host_key_unknown") onhostkey(server.id, error);
    }
  }

  export async function disconnect() {
    if (opening) {
      closeAfterOpen = true;
      return;
    }
    if (sessionId === null) return;
    const id = sessionId;
    await sshApi.close(id).catch(() => {});
  }

  export function clear() {
    term?.clear();
  }

  export function changeFont(delta: number) {
    const settings = readTerminalSettings();
    saveTerminalSettings({ ...settings, fontSize: Math.min(32, Math.max(10, settings.fontSize + delta)) });
  }

  async function copySelection() {
    const text = term?.getSelection();
    if (text) await navigator.clipboard.writeText(text).catch(() => {});
  }

  async function paste() {
    const text = await navigator.clipboard.readText().catch(() => "");
    if (text) term?.paste(text);
  }

  onMount(() => {
    const settings = readTerminalSettings();
    term = new Terminal({
      cursorBlink: settings.cursorBlink,
      cursorStyle: settings.cursorStyle,
      fontFamily: terminalFontStack(settings.fontFamily),
      fontSize: settings.fontSize,
      scrollback: settings.scrollback,
      theme: terminalTheme(settings.scheme),
    });
    fit = new FitAddon();
    term.loadAddon(fit);
    // The PTY size comes from term.cols/rows, so connect only once the terminal is open and fitted.
    const opened = loadTerminalFont(settings).then(() => {
      if (destroyed || !term) return;
      term.open(container);
      fit?.fit();
    });

    // Ctrl+Shift+C / Ctrl+Shift+V copy and paste; plain Ctrl+C goes to the remote shell.
    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown" || !e.ctrlKey || !e.shiftKey) return true;
      if (e.code === "KeyC") {
        void copySelection();
        return false;
      }
      if (e.code === "KeyV") {
        void paste();
        return false;
      }
      return true;
    });
    term.onData((data) => {
      if (sessionId !== null && tab.status === "connected") {
        const id = sessionId;
        // Large pastes are split so none exceeds the backend's 64 KiB limit.
        void (async () => {
          for (const chunk of chunkText(data)) {
            await sshApi.write(id, encodeInput(chunk)).catch(() => {});
          }
        })();
      }
    });
    term.onResize(({ cols, rows }) => {
      if (sessionId !== null && tab.status === "connected") {
        void sshApi.resize(sessionId, cols, rows).catch(() => {});
      }
    });
    observer = new ResizeObserver(() => {
      if (active) fit?.fit();
    });
    observer.observe(container);
    window.addEventListener(TERMINAL_SETTINGS_EVENT, onTerminalSettings);

    void sshApi
      .onEvent(handleEvent)
      .then((fn) => {
        if (destroyed) fn();
        else unlisten = fn;
      })
      .catch(() => {})
      .finally(() =>
        void opened.then(() => {
          if (!needsChangeReview(server)) void connect();
        }),
      );
  });

  $effect(() => {
    if (active) {
      queueMicrotask(() => {
        fit?.fit();
        if (!document.activeElement?.matches('[role="tab"]:focus-visible, [data-server-open]:focus-visible')) term?.focus();
      });
    }
  });

  onDestroy(() => {
    destroyed = true;
    observer?.disconnect();
    window.removeEventListener(TERMINAL_SETTINGS_EVENT, onTerminalSettings);
    unlisten?.();
    void disconnect();
    term?.dispose();
  });
</script>

<section class="terminal-pane" class:hidden={!active} aria-label={t("terminal.paneAria", { label: server.label })}>
  {#if pendingReview && changeAlert}
    <div class="term-alert warn" role="alert">
      <strong>{t("sshChange.reviewTitle")}</strong>
      <ul class="change-list">
        {#if changeAlert.portChange}
          <li>{t("sshChange.portChanged", { previous: changeAlert.portChange.previous, current: changeAlert.portChange.current })}</li>
        {/if}
        {#if changeAlert.keyChange}
          <li>
            {changeAlert.keyChange.current ? t("sshChange.keyChanged") : t("sshChange.keyCleared")}
            <div class="fp-compare">
              <span>{t("sshChange.previousFingerprint")} <code>{changeAlert.keyChange.previous}</code></span>
              {#if changeAlert.keyChange.current}
                <span>{t("sshChange.configuredFingerprint")} <code>{changeAlert.keyChange.current}</code></span>
              {/if}
            </div>
          </li>
        {/if}
      </ul>
      <p>{t("sshChange.reviewHint")}</p>
      <div class="alert-actions">
        <button type="button" class="btn-primary" onclick={() => void connect(true)}>{t("sshChange.reviewConnect")}</button>
        {#if onedit}
          <button type="button" class="btn-secondary" onclick={() => onedit(server)}>{t("sshChange.editServer")}</button>
        {/if}
      </div>
    </div>
  {/if}
  {#if tab.error}
    <div class="term-alert" role="alert">
      {#if tab.error.code === "host_key_mismatch"}
        <strong>{t("sshChange.keyMismatchTitle")}</strong>
        <div class="fp-compare">
          {#if changeAlert?.keyMismatch?.expected}
            <span>{t("sshChange.expectedFingerprint")} <code>{changeAlert.keyMismatch.expected}</code></span>
          {/if}
          {#if changeAlert?.keyMismatch?.received}
            <span>{t("sshChange.receivedFingerprint")} <code>{changeAlert.keyMismatch.received}</code></span>
          {/if}
        </div>
        <p>{t("terminal.hostKeyMismatchHint")}</p>
        {#if onedit}
          <div class="alert-actions">
            <button type="button" class="btn-secondary" onclick={() => onedit(server)}>{t("sshChange.editServer")}</button>
          </div>
        {/if}
      {:else}
        <strong>{errorText(tab.error)}</strong>
      {/if}
    </div>
  {/if}
  <div class="terminal-host" style:background={terminalBackground} bind:this={container}></div>
</section>

<style>
  .terminal-pane {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .terminal-pane.hidden {
    display: none;
  }
  .term-alert strong {
    color: var(--crit);
  }
  .term-alert.warn strong {
    color: var(--warn);
  }
  .term-alert {
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--surface-alt);
  }
  .term-alert.warn {
    background: color-mix(in srgb, var(--warn) 8%, var(--surface-alt));
    border-bottom-color: color-mix(in srgb, var(--warn) 45%, var(--border));
  }
  .term-alert p {
    margin: 4px 0 0;
    color: var(--text);
  }
  .change-list {
    margin: 6px 0 0;
    padding-left: 18px;
  }
  .fp-compare {
    display: grid;
    gap: 2px;
    margin-top: 4px;
    font-size: var(--font-size-sm);
  }
  .fp-compare code {
    font-family: var(--font-mono);
    word-break: break-all;
  }
  .alert-actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }
  .terminal-host {
    flex: 1;
    min-height: 0;
    padding: 8px 10px;
  }
</style>
