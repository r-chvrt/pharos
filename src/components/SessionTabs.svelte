<script lang="ts">
  // One tab per open SSH session, in sidebar order. Close with ×, a middle click or
  // Ctrl+Shift+W (handled by the console). When the tabs overflow, a menu lists them all.
  import { INITIAL_TAB, linkState, statusLabel, type TabState, type TabStatus } from "../lib/ssh";
  import { t } from "../lib/locale";

  interface Props {
    tabs: string[];
    activeId: string | null;
    labelOf: (id: string) => string;
    terminalStates: Record<string, TabState>;
    tabStatus: Record<string, TabStatus>;
    onSelect: (id: string) => void;
    onClose: (id: string) => void;
  }

  let { tabs, activeId, labelOf, terminalStates, tabStatus, onSelect, onClose }: Props = $props();

  let sessionStrip = $state<HTMLElement | null>(null);
  let stripOverflows = $state(false);
  let sessionMenuOpen = $state(false);

  // Overflow of the tab strip: measured on resize and whenever tabs change.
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

  // The active tab is always scrolled into view.
  $effect(() => {
    const id = activeId;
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
</script>

<nav class="session-tabs" aria-label={t("full.sessionTabsAria")}>
  <ul class="session-strip" bind:this={sessionStrip}>
    {#each tabs as id (id)}
      {@const label = labelOf(id)}
      <li
        class="session-tab"
        class:active={id === activeId}
        data-session={id}
        data-link={linkState(tabStatus[id])}
      >
        <button
          type="button"
          class="session-tab-open"
          aria-current={id === activeId ? "page" : undefined}
          title={`${label} — ${statusLabel(terminalStates[id] ?? INITIAL_TAB)}`}
          onclick={() => onSelect(id)}
          onmousedown={(event) => { if (event.button === 1) event.preventDefault(); }}
          onauxclick={(event) => { if (event.button === 1) { event.preventDefault(); onClose(id); } }}
        >{label}</button>
        <button
          type="button"
          class="session-tab-close"
          aria-label={t("full.closeSessionAria", { label })}
          title={t("full.closeSessionTitle")}
          onclick={() => onClose(id)}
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
        aria-label={t("full.sessionMenuAria", { count: tabs.length })}
        title={t("full.sessionMenuAria", { count: tabs.length })}
        onclick={() => (sessionMenuOpen = !sessionMenuOpen)}
      >⌄ {tabs.length}</button>
      {#if sessionMenuOpen}
        <ul class="session-menu" role="menu">
          {#each tabs as id (id)}
            <li role="none" data-link={linkState(tabStatus[id])}>
              <button
                type="button"
                role="menuitem"
                aria-current={id === activeId ? "page" : undefined}
                onclick={() => { sessionMenuOpen = false; onSelect(id); }}
              >{labelOf(id)}</button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</nav>

<style>
  /* Same list base as the sidebar: connection bar green when connected, amber while connecting, red otherwise. */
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
  li[data-link]::before {
    content: "";
    position: absolute;
    left: 0;
    top: 8px;
    bottom: 8px;
    width: 3px;
    border-radius: var(--radius-full);
    background: var(--crit);
  }
  li[data-link="up"]::before {
    background: var(--ok);
  }
  li[data-link="pending"]::before {
    background: var(--warn);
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
</style>
