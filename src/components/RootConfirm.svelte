<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { countdownRemaining } from "../lib/ssh";
  import type { SshServerConfig } from "../lib/types";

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
    <h2 id="root-title"><span aria-hidden="true">⚠️</span> Connexion ROOT à {server.label}</h2>
    <div id="root-text">
      <p><strong>{server.username}@{server.host}:{server.port}</strong></p>
      <p>
        Root peut tout modifier ou détruire sur ce serveur, sans confirmation. Utilise un compte normal dès que
        possible.
      </p>
      <p class="muted">Cette connexion est inscrite dans le journal d'audit local.</p>
    </div>
    <div class="actions">
      <button type="button" class="btn-secondary" bind:this={cancelButton} onclick={oncancel}>Annuler</button>
      <button type="button" class="danger-button" disabled={remaining > 0} onclick={onconfirm}>
        {remaining > 0 ? `Patiente ${remaining} s…` : "Me connecter en root"}
      </button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.6);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 10;
  }
  .panel {
    background: var(--surface);
    border: 3px solid var(--crit);
    border-radius: 10px;
    padding: 18px 22px;
    max-width: 520px;
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.4);
  }
  h2 {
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
    border-radius: 6px;
    background: var(--crit);
    color: #fff;
    font: inherit;
    font-weight: 700;
    padding: 6px 12px;
    cursor: pointer;
  }
  .danger-button:disabled {
    opacity: 0.5;
    cursor: wait;
  }
</style>
