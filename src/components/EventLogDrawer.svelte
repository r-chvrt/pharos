<script lang="ts">
  import { dateLocale, t } from "../lib/locale";
  import type { EventEntry, EventSource } from "../lib/event-log";
  import Icon from "./Icon.svelte";

  interface Props {
    open: boolean;
    entries: EventEntry[];
    onClose: () => void;
    onMarkRead: (id: string) => void;
    onMarkAllRead: () => void;
    onClear: () => void;
    onOpenEntry?: (entry: EventEntry) => void;
  }

  let { open, entries, onClose, onMarkRead, onMarkAllRead, onClear, onOpenEntry }: Props = $props();
  let filter = $state<"all" | EventSource>("all");

  let clearDialog = $state<HTMLDialogElement>();
  let cancelButton = $state<HTMLButtonElement>();

  function confirmClear() {
    clearDialog?.showModal();
    cancelButton?.focus();
  }

  const visible = $derived(filter === "all" ? entries : entries.filter((e) => e.source === filter));
  const hasUnread = $derived(entries.some((e) => !e.read));

  function sourceLabel(source: EventSource): string {
    if (source === "docker") return t("eventLog.sourceDocker");
    if (source === "prometheus") return t("eventLog.sourcePrometheus");
    return t("eventLog.sourceSsh");
  }

  function formatTime(ms: number): string {
    return new Date(ms).toLocaleString(dateLocale(), {
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
    });
  }
</script>

{#if open}
  <aside class="event-drawer" role="region" aria-label={t("eventLog.title")}>
    <header class="drawer-head">
      <h2>{t("eventLog.title")}</h2>
      <div class="drawer-actions">
        {#if hasUnread}
          <button type="button" class="btn-ghost" onclick={onMarkAllRead}>{t("eventLog.markAllRead")}</button>
        {/if}
        {#if entries.length > 0}
          <button type="button" class="btn-ghost" onclick={confirmClear}>{t("eventLog.clearAll")}</button>
        {/if}
        <button type="button" class="btn-ghost drawer-close" aria-label={t("common.close")} onclick={onClose}><Icon name="close" size={14} /></button>
      </div>
    </header>

    <dialog bind:this={clearDialog} aria-labelledby="clear-title">
      <p id="clear-title">{t("eventLog.confirmClear")}</p>
      <div class="drawer-actions">
        <button type="button" class="btn-secondary" bind:this={cancelButton} onclick={() => clearDialog?.close()}>{t("common.cancel")}</button>
        <button type="button" class="btn-ghost danger" onclick={() => { clearDialog?.close(); onClear(); }}>{t("eventLog.clearAll")}</button>
      </div>
    </dialog>

    <div class="drawer-filters" role="group" aria-label={t("eventLog.filterAria")}>
      <button type="button" class="filter-chip" class:active={filter === "all"} onclick={() => (filter = "all")}>
        {t("eventLog.filterAll")}
      </button>
      <button type="button" class="filter-chip" class:active={filter === "docker"} onclick={() => (filter = "docker")}>
        {t("eventLog.sourceDocker")}
      </button>
      <button type="button" class="filter-chip" class:active={filter === "prometheus"} onclick={() => (filter = "prometheus")}>
        {t("eventLog.sourcePrometheus")}
      </button>
      <button type="button" class="filter-chip" class:active={filter === "ssh"} onclick={() => (filter = "ssh")}>
        {t("eventLog.sourceSsh")}
      </button>
    </div>

    {#if visible.length === 0}
      <p class="drawer-empty">{t("eventLog.empty")}</p>
    {:else}
      <ul class="drawer-list">
        {#each visible as entry (entry.id)}
          <li class={`drawer-item ${entry.severity}`} class:unread={!entry.read}>
            <div class="item-meta">
              <span class="item-source">{sourceLabel(entry.source)}</span>
              <span class="item-time">{formatTime(entry.detectedAt)}</span>
            </div>
            <strong class="item-title">{entry.title}</strong>
            <p class="item-detail">{entry.detail}</p>
            <div class="item-actions">
              {#if entry.serverId && onOpenEntry}
                <button type="button" class="btn-ghost" onclick={() => onOpenEntry(entry)}>
                  {t("eventLog.openServer")}
                </button>
              {/if}
              {#if !entry.read}
                <button type="button" class="btn-ghost" onclick={() => onMarkRead(entry.id)}>
                  {t("eventLog.markRead")}
                </button>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </aside>
{/if}

<style>
  .event-drawer {
    position: fixed;
    top: var(--title-bar-height);
    right: 0;
    bottom: 0;
    width: min(380px, 92vw);
    z-index: 40;
    display: flex;
    flex-direction: column;
    background: var(--surface-alt);
    border-left: 1px solid var(--border);
    box-shadow: var(--shadow-lg);
  }
  dialog {
    max-width: min(420px, 90vw);
    padding: 18px 20px;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-lg);
  }
  dialog::backdrop {
    background: color-mix(in srgb, black 45%, transparent);
  }
  .drawer-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 5px;
  }
  .drawer-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--border);
  }
  .drawer-head h2 {
    margin: 0;
    font-size: var(--font-size-lg);
  }
  .drawer-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .drawer-filters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
  }
  .filter-chip {
    border: 1px solid var(--border);
    background: var(--surface-alt);
    color: var(--text);
    border-radius: var(--radius-full);
    padding: 2px 10px;
    font-size: var(--font-size-xs);
    cursor: pointer;
    transition: border-color var(--motion-fast) ease-out, background-color var(--motion-fast) ease-out, color var(--motion-fast) ease-out;
  }
  .filter-chip:hover {
    border-color: var(--border-strong);
    background: var(--surface-hover);
  }
  .filter-chip.active {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, var(--surface));
    color: var(--accent);
    font-weight: 600;
  }
  .drawer-empty {
    margin: 24px 12px;
    color: var(--muted);
    font-size: var(--font-size-sm);
    text-align: center;
  }
  .drawer-list {
    list-style: none;
    margin: 0;
    padding: 8px;
    overflow: auto;
    display: grid;
    align-content: start;
    gap: 4px;
  }
  .drawer-item {
    position: relative;
    min-width: 0;
    border-radius: var(--radius-md);
    padding: 8px 10px 8px 12px;
    display: grid;
    gap: 4px;
    font-size: var(--font-size-sm);
    overflow-wrap: anywhere;
  }
  .drawer-item.unread {
    background: var(--surface);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-sm);
  }
  .drawer-item:hover,
  .drawer-item:focus-within {
    background: var(--surface-hover);
  }
  .drawer-item::before {
    content: "";
    position: absolute;
    inset: 8px auto 8px 0;
    width: 3px;
    border-radius: var(--radius-full);
    background: var(--warn);
  }
  .drawer-item.critical::before {
    background: var(--crit);
  }
  .item-meta {
    display: flex;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 2px 8px;
    color: var(--muted);
    font-size: var(--font-size-xs);
  }
  .item-title {
    font-size: var(--font-size-sm);
  }
  .item-detail {
    margin: 0;
    color: var(--muted);
  }
  .item-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }
</style>
