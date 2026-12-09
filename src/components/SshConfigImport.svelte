<script lang="ts">
  import { errorText } from "../lib/errors";
  import { t, tn } from "../lib/locale";
  import { sshApi } from "../lib/ssh";
  import {
    candidateToServerInput,
    isDuplicateCandidate,
    readSshConfigCandidates,
    type SshConfigCandidate,
    type SshConfigScan,
  } from "../lib/ssh-config-import";
  import type { AppConfig, SshServerConfig } from "../lib/types";

  interface Props {
    existingServers: SshServerConfig[];
    onImported: (next: AppConfig) => void;
  }

  let { existingServers, onImported }: Props = $props();

  let open = $state(false);
  let loading = $state(false);
  let importing = $state(false);
  let scan = $state<SshConfigScan | null>(null);
  let selected = $state<Record<string, boolean>>({});
  let usernames = $state<Record<string, string>>({});
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);

  const selectedCandidates = $derived(
    (scan?.candidates ?? []).filter((c) => selected[c.alias]),
  );

  const hasMissingUsername = $derived(
    selectedCandidates.some((c) => !(usernames[c.alias] ?? "").trim()),
  );

  async function openWizard() {
    open = true;
    loading = true;
    error = null;
    notice = null;
    try {
      const result = await readSshConfigCandidates();
      scan = result;
      const nextSelected: Record<string, boolean> = {};
      const nextUsers: Record<string, string> = {};
      for (const c of result.candidates) {
        const user = c.username ?? "";
        nextUsers[c.alias] = user;
        const dup = isDuplicateCandidate(c, user, existingServers);
        // Never preselect root entries, duplicates, or entries missing a username.
        nextSelected[c.alias] = !dup && !c.isRoot && user.trim().length > 0;
      }
      selected = nextSelected;
      usernames = nextUsers;
    } catch (err) {
      error = errorText(err);
      scan = null;
    } finally {
      loading = false;
    }
  }

  function closeWizard() {
    open = false;
    error = null;
  }

  function isDup(c: SshConfigCandidate): boolean {
    return isDuplicateCandidate(c, usernames[c.alias] ?? "", existingServers);
  }

  async function confirmImport() {
    if (selectedCandidates.length === 0 || hasMissingUsername || importing) return;
    importing = true;
    error = null;
    notice = null;
    let importedCount = 0;
    let latestConfig: AppConfig | null = null;
    try {
      for (const c of selectedCandidates) {
        const input = candidateToServerInput(c, usernames[c.alias]);
        latestConfig = await sshApi.upsert(input);
        importedCount += 1;
      }
      if (latestConfig) onImported(latestConfig);
      notice = tn("settings.sshConfig.imported", importedCount, { count: importedCount });
      open = false;
    } catch (err) {
      if (latestConfig) onImported(latestConfig);
      error = errorText(err);
    } finally {
      importing = false;
    }
  }
</script>

<div class="ssh-config-import">
  <div class="ssh-config-bar">
    <button type="button" class="btn-ghost" disabled={loading} onclick={openWizard}>
      {t("settings.sshConfig.openButton")}
    </button>
    {#if notice}
      <span class="ssh-config-notice" role="status">{notice}</span>
    {/if}
  </div>

  {#if open}
    <div class="ssh-config-panel" role="region" aria-label={t("settings.sshConfig.panelAria")}>
      <div class="ssh-config-head">
        <strong>{t("settings.sshConfig.title")}</strong>
        <button type="button" class="btn-ghost" onclick={closeWizard}>{t("common.cancel")}</button>
      </div>

      <p class="hint">{t("settings.sshConfig.notice")}</p>

      {#if loading}
        <p class="hint">{t("common.loading")}</p>
      {:else if error}
        <p class="ssh-config-error" role="alert">{error}</p>
      {:else if scan && !scan.found}
        <p class="hint">{t("settings.sshConfig.notFound")}</p>
      {:else if scan && scan.candidates.length === 0}
        <p class="hint">{t("settings.sshConfig.empty")}</p>
      {:else if scan}
        {#if scan.skippedWildcards > 0}
          <p class="hint">
            {tn("settings.sshConfig.skippedWildcards", scan.skippedWildcards, { count: scan.skippedWildcards })}
          </p>
        {/if}

        <ul class="ssh-config-list">
          {#each scan.candidates as candidate (candidate.alias)}
            {@const dup = isDup(candidate)}
            <li class="ssh-config-item">
              <label class="ssh-config-check">
                <input type="checkbox" bind:checked={selected[candidate.alias]} />
                <span class="ssh-config-info">
                  <span class="ssh-config-title-row">
                    <strong>{candidate.alias}</strong>
                    {#if dup}
                      <span class="ssh-config-badge">{t("settings.sshConfig.alreadyConfigured")}</span>
                    {/if}
                    {#if candidate.isRoot}
                      <span class="ssh-config-badge warn">{t("settings.sshConfig.rootBadge")}</span>
                    {/if}
                  </span>
                  <small class="mono">
                    {candidate.host}:{candidate.port}
                    {#if candidate.keyPath}
                      · {candidate.keyPath}
                    {/if}
                  </small>
                </span>
              </label>
              <label class="ssh-config-user">
                <span>{t("settings.sshConfig.userLabel")}</span>
                <input
                  type="text"
                  bind:value={usernames[candidate.alias]}
                  placeholder={t("settings.sshConfig.userPlaceholder")}
                />
              </label>
            </li>
          {/each}
        </ul>

        <div class="ssh-config-actions">
          <button
            type="button"
            class="btn-primary"
            disabled={selectedCandidates.length === 0 || hasMissingUsername || importing}
            onclick={confirmImport}
          >
            {tn("settings.sshConfig.importButton", selectedCandidates.length, { count: selectedCandidates.length })}
          </button>
          {#if hasMissingUsername}
            <span class="ssh-config-error">{t("settings.sshConfig.missingUser")}</span>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .ssh-config-import {
    margin-top: 10px;
  }
  .ssh-config-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .ssh-config-notice {
    font-size: var(--font-size-sm);
    color: var(--ok);
  }
  .ssh-config-panel {
    margin-top: 10px;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface-alt);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .ssh-config-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .ssh-config-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 280px;
    overflow: auto;
  }
  .ssh-config-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface);
  }
  .ssh-config-check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    flex: 1;
    min-width: 200px;
    cursor: pointer;
  }
  .ssh-config-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .ssh-config-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .ssh-config-badge {
    font-size: var(--font-size-xs);
    padding: 1px 6px;
    border-radius: 999px;
    border: 1px solid var(--border);
    color: var(--muted);
  }
  .ssh-config-badge.warn {
    border-color: var(--warn);
    color: var(--warn);
  }
  .ssh-config-user {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--font-size-sm);
    color: var(--muted);
  }
  .ssh-config-user input {
    width: 120px;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface-alt);
    color: var(--text);
    font: inherit;
  }
  .ssh-config-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .ssh-config-error {
    color: var(--crit);
    font-size: var(--font-size-sm);
    margin: 0;
  }
  .mono {
    font-family: var(--font-mono);
    color: var(--muted);
  }
</style>
