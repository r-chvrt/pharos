<script lang="ts">
  import { notify } from "../lib/toasts";
  import { errorText } from "../lib/errors";
  import { dateLocale, t } from "../lib/locale";
  import {
    UPDATE_CHECK_EVENT,
    checkNow,
    readLastCheck,
    readUpdateCheckEnabled,
    aptCommand,
    progressPercent,
    updateApi,
    writeUpdateCheckEnabled,
    type LastCheck,
    type PackageKind,
    type PreparedUpdate,
    type UpdateProgress,
  } from "../lib/update-check";

  let enabled = $state(readUpdateCheckEnabled());
  let last = $state<LastCheck | null>(readLastCheck());
  let busy = $state(false);
  let kind = $state<PackageKind | null>(null);
  let prepared = $state<PreparedUpdate | null>(null);
  let progress = $state<UpdateProgress | null>(null);
  let phase = $state<"idle" | "downloading" | "installing">("idle");

  $effect(() => {
    void updateApi.packageKind().then((value) => (kind = value));
    let unlisten: (() => void) | null = null;
    let disposed = false;
    void updateApi.onProgress((value) => (progress = value)).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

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

  async function download() {
    phase = "downloading";
    progress = null;
    prepared = null;
    try {
      prepared = await updateApi.download();
    } catch (err) {
      notify("error", errorText(err));
    } finally {
      phase = "idle";
    }
  }

  // Second, explicit click: the file is checked again before it is used.
  async function install() {
    phase = "installing";
    try {
      await updateApi.install();
    } catch (err) {
      prepared = null;
      notify("error", errorText(err));
    } finally {
      phase = "idle";
    }
  }

  async function copyCommand(command: string) {
    try {
      await navigator.clipboard.writeText(command);
      notify("success", t("update.copied"));
    } catch {
      notify("error", t("update.copyFailed"));
    }
  }

  async function openFolder() {
    try {
      await updateApi.openFolder();
    } catch (err) {
      notify("error", errorText(err));
    }
  }

  const ready = $derived(prepared && last && prepared.version === last.status.latest ? prepared : null);

  const checkedAt = $derived(
    last ? new Date(last.checkedAt).toLocaleString(dateLocale(), { dateStyle: "short", timeStyle: "short" }) : "",
  );
</script>

<div class="setting">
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
      {#if kind && !ready}
        <button type="button" class="btn-primary" disabled={phase !== "idle"} onclick={download}>
          {phase === "downloading" ? t("update.downloading", { percent: String(progressPercent(progress)) }) : t("update.download")}
        </button>
      {/if}
    {/if}
  </div>

  {#if ready}
    <div class="update-ready" role="status">
      <p>{t("update.verified", { version: ready.version })}</p>
      <code class="update-hash">{ready.fileName} · SHA-256 {ready.sha256}</code>
      {#if ready.kind === "deb"}
        <p class="hint">{t("update.debHint")}</p>
        <div class="update-command">
          <code>{aptCommand(ready.path)}</code>
          <button type="button" class="btn-ghost" onclick={() => copyCommand(aptCommand(ready.path))}>{t("update.copy")}</button>
          <button type="button" class="btn-ghost" onclick={openFolder}>{t("update.openFolder")}</button>
        </div>
      {:else}
        <button type="button" class="btn-primary" disabled={phase !== "idle"} onclick={install}>
          {phase === "installing"
            ? t("update.installing")
            : ready.kind === "windowsInstaller"
              ? t("update.installWindows")
              : t("update.installAppImage")}
        </button>
      {/if}
    </div>
  {/if}
{/if}
</div>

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
  .update-ready {
    display: grid;
    gap: var(--space-2);
    justify-items: start;
    margin-top: var(--space-3);
  }
  .update-ready p {
    margin: 0;
  }
  .update-hash {
    font-size: 0.8em;
    overflow-wrap: anywhere;
  }
  .update-command {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .update-command code {
    overflow-wrap: anywhere;
    user-select: all;
  }
</style>
