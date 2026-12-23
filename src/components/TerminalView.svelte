<script lang="ts">
  import { errorText } from "../lib/errors";
  import { onDestroy, onMount } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import "@xterm/xterm/css/xterm.css";
  import {
    INITIAL_TAB,
    base64ToBytes,
    inputWriter,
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
  import { TERMINAL_SCHEMES, TERMINAL_SETTINGS_EVENT, enablesMouseReporting, readTerminalSettings, saveTerminalSettings, terminalFontStack, terminalMouseAction, terminalTheme, type TerminalSettings } from "../lib/terminal-settings";
  import { beep } from "../lib/bell";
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
  const writeInput = inputWriter(sshApi.write);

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
  // Read once and on change: output and key events are too frequent to parse storage each time.
  let current = readTerminalSettings();
  let terminalBackground = $state<string>(TERMINAL_SCHEMES[current.scheme].background);
  let flashing = $state(false);
  let lastBell = 0;
  let unlisten: (() => void) | null = null;
  let observer: ResizeObserver | null = null;
  // xterm measures the cell size when the font is set; an unloaded web font would be measured with its fallback.
  function loadTerminalFont(settings: TerminalSettings): Promise<unknown> {
    return document.fonts?.load(`${settings.fontSize}px "${settings.fontFamily}"`).catch(() => undefined) ?? Promise.resolve();
  }

  async function applyTerminalSettings() {
    const settings = readTerminalSettings();
    current = settings;
    await loadTerminalFont(settings);
    if (!term) return;
    terminalBackground = TERMINAL_SCHEMES[settings.scheme].background;
    term.options.theme = terminalTheme(settings.scheme);
    term.options.fontFamily = terminalFontStack(settings.fontFamily);
    term.options.fontSize = settings.fontSize;
    term.options.cursorStyle = settings.cursorStyle;
    term.options.cursorBlink = settings.cursorBlink;
    term.options.scrollback = settings.scrollback;
    term.options.scrollOnUserInput = settings.scrollOnKey;
    term.options.wordSeparator = ` ${settings.wordSeparators}`;
    term.options.drawBoldTextInBrightColors = settings.boldBright;
    // A program that already took the mouse gives it back at once.
    if (!settings.remoteMouse && term.modes.mouseTrackingMode !== "none") term.write("\x1b[?9l\x1b[?1000l\x1b[?1002l\x1b[?1003l");
    if (active) fit?.fit();
  }

  // At most two bells per second: a remote loop must not strobe the screen or drone.
  function ring() {
    const now = Date.now();
    if (current.bell === "none" || now - lastBell < 500) return;
    lastBell = now;
    if (current.bell === "sound") return beep();
    flashing = true;
    setTimeout(() => (flashing = false), 150);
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
      term?.write(base64ToBytes(event.data), () => {
        if (current.scrollOnOutput) term?.scrollToBottom();
      });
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

  /** Records the session into a file chosen by the user; null when cancelled. */
  export async function record(suggestedName: string): Promise<{ sessionId: number; path: string } | null> {
    if (!term || sessionId === null) return null;
    const id = sessionId;
    const path = await sshApi.recordStart(id, term.cols, suggestedName);
    return path === null ? null : { sessionId: id, path };
  }

  export function changeFont(delta: number) {
    const settings = readTerminalSettings();
    saveTerminalSettings({ ...settings, fontSize: Math.min(32, Math.max(10, settings.fontSize + delta)) });
  }

  async function copySelection() {
    const text = term?.getSelection();
    if (text) await navigator.clipboard.writeText(text).catch(() => {});
  }

  function pasteText(text: string) {
    // Escape characters could end the bracketed paste early and run the rest as typed commands.
    if (text) term?.paste(text.replaceAll("\x1b", ""));
  }

  async function paste() {
    pasteText(await navigator.clipboard.readText().catch(() => ""));
  }

  // On Linux the webview itself pastes the primary selection after any middle click, even a cancelled one.
  const nativeMiddlePaste = navigator.userAgent.includes("Linux");
  let blockNativePaste = false;

  function onPaste(event: ClipboardEvent) {
    event.preventDefault();
    event.stopPropagation();
    if (!blockNativePaste) pasteText(event.clipboardData?.getData("text/plain") ?? "");
  }

  // Capture phase: runs before xterm.js and the webview handle the click.
  function onMouse(event: MouseEvent) {
    if (!term) return;
    const { mouseMode } = current;
    const tracked = term.modes.mouseTrackingMode !== "none";
    const action = terminalMouseAction(mouseMode, event, tracked);
    const nativePaste = nativeMiddlePaste && event.button === 1 && action === "paste";
    if (event.type === "mousedown" && event.isTrusted) blockNativePaste = event.button === 1 && !nativePaste;
    if (event.type === "contextmenu") {
      if (mouseMode === "windows" || event.ctrlKey) return;
    } else if (!action) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.type !== "mousedown") return;
    if (action === "paste") {
      term.focus();
      if (!nativePaste) void paste();
    } else if (!tracked) {
      // xterm.js extends its selection on Shift + left click; the real mouseup ends the drag.
      event.target?.dispatchEvent(
        new MouseEvent("mousedown", { bubbles: true, cancelable: true, shiftKey: true, detail: 1, clientX: event.clientX, clientY: event.clientY }),
      );
    }
  }

  onMount(() => {
    const settings = current;
    term = new Terminal({
      cursorBlink: settings.cursorBlink,
      cursorStyle: settings.cursorStyle,
      fontFamily: terminalFontStack(settings.fontFamily),
      fontSize: settings.fontSize,
      scrollback: settings.scrollback,
      scrollOnUserInput: settings.scrollOnKey,
      wordSeparator: ` ${settings.wordSeparators}`,
      drawBoldTextInBrightColors: settings.boldBright,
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
      blockNativePaste = false;
      // As in PuTTY, Shift+Backspace still sends the other code.
      if (current.backspaceKey === "ctrlH" && e.key === "Backspace" && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && !e.isComposing) {
        e.preventDefault();
        if (e.type === "keydown") term?.input("\b");
        return false;
      }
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
    for (const type of ["mousedown", "auxclick", "contextmenu"] as const) container.addEventListener(type, onMouse, true);
    container.addEventListener("paste", onPaste, true);
    term.onSelectionChange(() => {
      if (current.copyOnSelect) void copySelection();
    });
    term.parser.registerCsiHandler({ prefix: "?", final: "h" }, (params) => !current.remoteMouse && enablesMouseReporting(params));
    term.onBell(ring);
    term.onData((data) => {
      if (sessionId !== null && tab.status === "connected") {
        void writeInput(sessionId, data);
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
  <div class="terminal-host" class:flashing style:background={terminalBackground} bind:this={container}></div>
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
  .terminal-host.flashing {
    filter: invert(0.3);
  }
</style>
