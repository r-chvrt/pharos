<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../lib/locale";
  import Icon from "./Icon.svelte";

  interface Props {
    label: string;
    onconfirm: () => void;
    oncancel: () => void;
  }

  let { label, onconfirm, oncancel }: Props = $props();

  let dialog: HTMLDialogElement;
  let acknowledged = $state(false);

  onMount(() => dialog.showModal());
</script>

<dialog class="modal" bind:this={dialog} aria-labelledby="recording-title" aria-describedby="recording-text" onclose={oncancel}>
  <h2 id="recording-title"><Icon name="alert" size={18} /> {t("recording.title", { label })}</h2>
  <div id="recording-text">
    <p><strong>{t("recording.warning")}</strong></p>
    <p>{t("recording.scope")}</p>
  </div>
  <label class="checkbox-inline"><input type="checkbox" bind:checked={acknowledged} /> {t("recording.acknowledge")}</label>
  <div class="modal-actions">
    <button type="button" class="btn-secondary" onclick={() => dialog.close()}>{t("common.cancel")}</button>
    <button type="button" class="btn-primary" disabled={!acknowledged} onclick={onconfirm}>{t("recording.confirm")}</button>
  </div>
</dialog>

<style>
  .modal {
    max-width: 520px;
    padding: 18px 22px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow-lg);
  }
  .modal::backdrop {
    background: color-mix(in srgb, black 45%, transparent);
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 8px;
    font-size: var(--font-size-xl);
    color: var(--warn);
  }
  label {
    margin-top: 14px;
  }
  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
