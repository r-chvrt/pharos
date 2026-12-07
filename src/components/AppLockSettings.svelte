<script lang="ts">
  import { onMount } from "svelte";
  import {
    AUTO_LOCK_CHOICES,
    appLockApi,
    newPasswordProblem,
    readAutoLockMinutes,
    writeAutoLockMinutes,
    type LockStatus,
  } from "../lib/app-lock";
  import { errorText } from "../lib/errors";
  import { t, tn } from "../lib/locale";

  let status = $state<LockStatus | null>(null);
  let current = $state("");
  let next = $state("");
  let confirm = $state("");
  let busy = $state(false);
  let notice = $state<{ ok: boolean; text: string } | null>(null);
  let minutes = $state(readAutoLockMinutes());

  onMount(() => {
    let stop: (() => void) | undefined;
    void appLockApi.status().then((value) => (status = value)).catch((err) => (notice = { ok: false, text: errorText(err) }));
    void appLockApi.onChange((value) => (status = value)).then((unlisten) => (stop = unlisten));
    return () => stop?.();
  });

  async function apply(change: () => Promise<LockStatus>, done: string) {
    busy = true;
    notice = null;
    try {
      status = await change();
      notice = { ok: true, text: done };
      current = next = confirm = "";
    } catch (err) {
      notice = { ok: false, text: errorText(err) };
    } finally {
      busy = false;
    }
  }

  function save(event: SubmitEvent) {
    event.preventDefault();
    const problem = newPasswordProblem(next, confirm);
    if (problem) {
      notice = { ok: false, text: t(problem) };
      return;
    }
    const wasEnabled = !!status?.enabled;
    void apply(
      () => appLockApi.set(wasEnabled ? current : null, next),
      wasEnabled ? t("settings.security.changed") : t("settings.security.enabled"),
    );
  }

  function remove() {
    void apply(() => appLockApi.set(current, null), t("settings.security.removed"));
  }

  function setMinutes(value: number) {
    minutes = value;
    writeAutoLockMinutes(value);
  }
</script>

<div class="lock-settings">
  <div class="lock-head">
    <span class="sub-title">{t("settings.security.lockTitle")}</span>
    <span class={status?.enabled ? "badge badge-ok" : "badge"}>
      {status?.enabled ? t("settings.security.lockOn") : t("settings.security.lockOff")}
    </span>
  </div>
  <p class="hint">{t("settings.security.lockHint", { min: 8 })}</p>

  <form onsubmit={save}>
    {#if status?.enabled}
      <label>
        <span>{t("settings.security.currentPassword")}</span>
        <input type="password" bind:value={current} autocomplete="current-password" disabled={busy} />
      </label>
    {/if}
    <div class="field-row">
      <label>
        <span>{t("settings.security.newPassword")}</span>
        <input type="password" bind:value={next} autocomplete="new-password" disabled={busy} />
      </label>
      <label>
        <span>{t("settings.security.confirmPassword")}</span>
        <input type="password" bind:value={confirm} autocomplete="new-password" disabled={busy} />
      </label>
    </div>
    <div class="form-actions">
      {#if status?.enabled}
        <button type="button" class="btn-ghost" onclick={() => void appLockApi.lockNow()} disabled={busy}>
          {t("settings.security.lockNow")}
        </button>
        <button type="button" class="btn-secondary" onclick={remove} disabled={busy || !current}>
          {t("settings.security.removePassword")}
        </button>
      {/if}
      <button type="submit" class="btn-primary" disabled={busy || !next}>
        {status?.enabled ? t("settings.security.changePassword") : t("settings.security.setPassword")}
      </button>
    </div>
  </form>

  <label class="auto-lock">
    <span>{t("settings.security.autoLock")}</span>
    <select value={minutes} disabled={!status?.enabled} onchange={(e) => setMinutes(Number(e.currentTarget.value))}>
      {#each AUTO_LOCK_CHOICES as choice (choice)}
        <option value={choice}>{choice === 0 ? t("settings.security.autoLockNever") : tn("settings.security.autoLockAfter", choice)}</option>
      {/each}
    </select>
  </label>

  {#if notice}
    <p class={notice.ok ? "banner banner-ok" : "banner banner-error"} role={notice.ok ? "status" : "alert"}>{notice.text}</p>
  {/if}
</div>

<style>
  .lock-settings {
    display: grid;
    gap: 10px;
    padding-bottom: 14px;
    border-bottom: 1px solid var(--border);
  }
  .lock-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  form {
    display: grid;
    gap: 10px;
  }
  label {
    display: grid;
    gap: 4px;
  }
  label span {
    font-size: var(--font-size-sm);
    color: var(--muted);
  }
  .auto-lock {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .hint,
  .banner {
    margin: 0;
  }
</style>
