<script lang="ts">
  import { notify } from "../lib/toasts";
  import { errorText } from "../lib/errors";
  import { dateLocale, t } from "../lib/locale";
  import {
    UPDATE_CHECK_EVENT,
    checkNow,
    readLastCheck,
    readUpdateCheckEnabled,
    updateApi,
    writeUpdateCheckEnabled,
    type LastCheck,
  } from "../lib/update-check";

  let enabled = $state(readUpdateCheckEnabled());
  let last = $state<LastCheck | null>(readLastCheck());
  let busy = $state(false);

  $effect(() => {
    const refresh = () => {
      enabled = readUpdateCheckEnabled();
      last = readLastCheck();
    };
    window.addEventListener(UPDATE_CHECK_EVENT, refresh);
    return () => window.removeEventListener(UPDATE_CHECK_EVENT, refresh);
  });

  function toggle(next: boolean) {
    writeUpdateCheckEnabled(next);
    if (next) void runCheck();
  }

  async function runCheck() {
    busy = true;
    try {
      await checkNow();
      last = readLastCheck();
    } catch (err) {
      notify("error", errorText(err));
    } finally {
      busy = false;
    }
  }

  async function openPage() {
    try {
      await updateApi.openReleasePage();
    } catch (err) {
      notify("error", errorText(err));
    }
  }

  const checkedAt = $derived(
    last ? new Date(last.checkedAt).toLocaleString(dateLocale(), { dateStyle: "short", timeStyle: "short" }) : "",
  );
</script>

<label class="checkbox-inline">
  <input type="checkbox" checked={enabled} onchange={(e) => toggle(e.currentTarget.checked)} />
  <span>{t("update.enable")}</span>
</label>
<p class="hint">{t("update.hint")}</p>

{#if enabled}
  <div class="update-status" role="status">
    {#if last}
      <span>
        {last.status.updateAvailable
          ? t("update.available", { latest: last.status.latest, current: last.status.current })
          : t("update.upToDate", { current: last.status.current })}
        <small class="hint">{t("update.checkedAt", { date: checkedAt })}</small>
      </span>
    {/if}
    <button type="button" class="btn-ghost" disabled={busy} onclick={runCheck}>
      {busy ? t("update.checking") : t("update.checkNow")}
    </button>
    {#if last?.status.updateAvailable}
      <button type="button" class="btn-secondary" onclick={openPage}>{t("update.openPage")}</button>
    {/if}
  </div>
{/if}


<style>
  .update-status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-3);
    margin-top: var(--space-2);
  }
  .update-status span {
    display: grid;
    gap: 2px;
  }
</style>
