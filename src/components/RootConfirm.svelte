<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { countdownRemaining } from "../lib/ssh";
  import { t } from "../lib/locale";
  import type { SshServerConfig } from "../lib/types";
  import Icon from "./Icon.svelte";

  interface Props {
    server: SshServerConfig;
    delaySec: number;
    onconfirm: () => void;
    oncancel: () => void;
  }

  let { server, delaySec, onconfirm, oncancel }: Props = $props();

  const startedAt = Date.now();
  let now = $state(startedAt);
  let timer: ReturnType<typeof setInterval> | null = null;
  let cancelButton: HTMLButtonElement;
  const remaining = $derived(countdownRemaining(startedAt, delaySec, now));

  onMount(() => {
    cancelButton.focus();
    timer = setInterval(() => (now = Date.now()), 200);
  });
  onDestroy(() => timer && clearInterval(timer));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && oncancel()} />

<div class="backdrop">
  <div class="panel" role="alertdialog" aria-modal="true" aria-labelledby="root-title" aria-describedby="root-text">
    <h2 id="root-title"><Icon name="alert" size={18} /> {t("rootConfirm.title", { label: server.label })}</h2>
    <div id="root-text">
      <p><strong>{server.username}@{server.host}:{server.port}</strong></p>
      <p>{t("rootConfirm.warning")}</p>
      <p class="muted">{t("rootConfirm.auditNote")}</p>
    </div>
    <div class="actions">
      <button type="button" class="btn-secondary" bind:this={cancelButton} onclick={oncancel}>{t("common.cancel")}</button>
      <button type="button" class="danger-button" disabled={remaining > 0} onclick={onconfirm}>
        {remaining > 0 ? t("rootConfirm.wait", { seconds: remaining }) : t("rootConfirm.confirm")}
      </button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: color-mix(in srgb, black 60%, transparent);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 10;
  }
  .panel {
    background: var(--surface);
    border: 3px solid var(--crit);
    border-radius: var(--radius-xl);
    padding: 18px 22px;
    max-width: 520px;
    box-shadow: var(--shadow-lg);
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 8px;
    font-size: var(--font-size-xl);
    color: var(--crit);
  }
  .muted {
    color: var(--muted);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 12px;
  }
  .danger-button {
    border: 0;
    border-radius: var(--radius-md);
    background: var(--crit);
    color: var(--bg);
    box-shadow: var(--shadow-sm);
    font: inherit;
    font-weight: 700;
    padding: 6px 12px;
    cursor: pointer;
    transition: filter var(--motion-fast) ease-out;
  }
  .danger-button:hover:not(:disabled) {
    filter: brightness(1.08);
  }
  .danger-button:disabled {
    opacity: 0.5;
    cursor: wait;
  }
</style>
