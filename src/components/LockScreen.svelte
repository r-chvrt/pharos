<script lang="ts">
  import { appLockApi, type LockStatus } from "../lib/app-lock";
  import { errorText } from "../lib/errors";
  import { t } from "../lib/locale";

  interface Props {
    onunlocked: (status: LockStatus) => void;
  }

  let { onunlocked }: Props = $props();

  let password = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let screen: HTMLDialogElement;
  let input = $state<HTMLInputElement | null>(null);

  $effect(() => {
    // Native dialogs escape ancestor inertness. Cover an open modal in its own layer.
    if (!screen.open) {
      if (document.querySelector("dialog:modal")) screen.showModal();
      else screen.show();
    }
    if (!busy) input?.focus();
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!password || busy) return;
    const attempt = password;
    password = "";
    busy = true;
    error = null;
    try {
      onunlocked(await appLockApi.unlock(attempt));
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<dialog bind:this={screen} oncancel={(event) => event.preventDefault()} class="lock-screen" aria-modal="true" aria-labelledby="lock-title">
  <form class="lock-card" onsubmit={submit}>
    <span class="lock-mark" aria-hidden="true">◆</span>
    <h1 id="lock-title">{t("lock.title")}</h1>
    <p class="hint">{t("lock.hint")}</p>
    <label for="lock-password">{t("lock.passwordLabel")}</label>
    <input
      id="lock-password"
      type="password"
      bind:this={input}
      bind:value={password}
      autocomplete="current-password"
      disabled={busy}
    />
    {#if error}<p class="lock-error" role="alert">{error}</p>{/if}
    <button type="submit" class="btn-primary" disabled={busy || !password}>
      {busy ? t("lock.unlocking") : t("lock.unlock")}
    </button>
  </form>
</dialog>

<style>
  .lock-screen {
    position: fixed;
    width: 100%;
    max-width: none;
    height: calc(100% - var(--title-bar-height));
    max-height: none;
    padding: 0;
    border: 0;
    margin: 0;
    color: var(--text);
    inset: var(--title-bar-height) 0 0 0;
    z-index: 50;
    display: grid;
    place-items: center;
    background: var(--app-bg);
  }
  .lock-card {
    width: min(340px, calc(100% - 32px));
    display: grid;
    gap: 10px;
    padding: 24px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-lg);
    background: var(--surface);
  }
  .lock-mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--accent) 12%, var(--surface));
    color: var(--accent);
    font-size: var(--font-size-2xl);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xl);
  }
  .hint {
    margin: 0;
  }
  label {
    font-size: var(--font-size-sm);
    color: var(--muted);
  }
  .lock-error {
    margin: 0;
    color: var(--crit);
    font-size: var(--font-size-sm);
  }
</style>
