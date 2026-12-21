<script lang="ts">
  import { notify } from "../lib/toasts";
  import {
    exportSettings,
    importSettings,
    settingsIoErrorMessage,
    type ImportMode,
    type ImportReport,
    type SettingsFormat,
    type SettingsScope,
  } from "../lib/backend";
  import type { AppConfig } from "../lib/types";
  import { t, tn } from "../lib/locale";

  interface Props {
    onConfigSaved: (next: AppConfig) => void;
  }

  let { onConfigSaved }: Props = $props();

  let exportScope = $state<SettingsScope>("all");
  let exportFormat = $state<SettingsFormat>("json");
  let exporting = $state(false);

  let importScope = $state<SettingsScope>("all");
  let importMode = $state<ImportMode>("merge");
  let importing = $state(false);
  let importReport = $state<ImportReport | null>(null);

  async function handleExport() {
    exporting = true;
    try {
      const savedPath = await exportSettings(exportScope, exportFormat);
      if (savedPath !== null) {
        notify("success", t("settings.importExport.exportSaved", { path: savedPath }));
      }
    } catch (err) {
      notify("error", settingsIoErrorMessage(err));
    } finally {
      exporting = false;
    }
  }

  async function handleImport() {
    importing = true;
    importReport = null;
    try {
      const res = await importSettings(importScope, importMode);
      if (res !== null) {
        onConfigSaved(res.config);
        importReport = res.report;
        notify("success", t("settings.importExport.importSummary", {
          servers: tn("settings.importExport.serversCount", res.report.servers),
          sources: tn("settings.importExport.sourcesCount", res.report.sources),
          aliases: tn("settings.importExport.aliasesCount", res.report.aliases),
        }));
      }
    } catch (err) {
      notify("error", settingsIoErrorMessage(err));
    } finally {
      importing = false;
    }
  }
</script>

<div class="section-block">
  <div class="section-head">
    <h2>{t("settings.importExport.title")}</h2>
  </div>

  <p class="hint">{t("settings.importExport.hint")}</p>

  <div class="io-grid">
    <fieldset class="io-card" disabled={exporting || importing}>
      <legend>{t("settings.importExport.exportLegend")}</legend>
      <label>
        <span>{t("settings.importExport.scopeLabel")}</span>
        <select bind:value={exportScope}>
          <option value="servers">{t("settings.importExport.scopeServers")}</option>
          <option value="app">{t("settings.importExport.scopeApp")}</option>
          <option value="all">{t("settings.importExport.scopeAll")}</option>
        </select>
      </label>
      <label>
        <span>{t("settings.importExport.formatLabel")}</span>
        <select bind:value={exportFormat}>
          <option value="json">{t("settings.importExport.formatJson")}</option>
          <option value="yaml">{t("settings.importExport.formatYaml")}</option>
          <option value="text">{t("settings.importExport.formatText")}</option>
        </select>
      </label>
      <div class="form-actions">
        <button type="button" class="btn-secondary" onclick={handleExport}>
          {exporting ? t("settings.importExport.exporting") : t("settings.importExport.exportButton")}
        </button>
      </div>
    </fieldset>

    <fieldset class="io-card" disabled={exporting || importing}>
      <legend>{t("settings.importExport.importLegend")}</legend>
      <label>
        <span>{t("settings.importExport.scopeLabel")}</span>
        <select bind:value={importScope}>
          <option value="servers">{t("settings.importExport.scopeServers")}</option>
          <option value="app">{t("settings.importExport.scopeApp")}</option>
          <option value="all">{t("settings.importExport.scopeAll")}</option>
        </select>
      </label>
      <label>
        <span>{t("settings.importExport.modeLabel")}</span>
        <select bind:value={importMode}>
          <option value="merge">{t("settings.importExport.modeMerge")}</option>
          <option value="replace">{t("settings.importExport.modeReplace")}</option>
        </select>
      </label>
      {#if importMode === "replace"}
        <p class="replace-warning" role="note">{t("settings.importExport.replaceWarning")}</p>
      {/if}
      <div class="form-actions">
        <button type="button" class="btn-secondary" onclick={handleImport}>
          {importing ? t("settings.importExport.importing") : t("settings.importExport.importButton")}
        </button>
      </div>
      {#if importReport && importReport.skippedRootServers.length > 0}
        <p class="skipped-title">{t("settings.importExport.skippedRootTitle")}</p>
        <ul class="skipped-list">
          {#each importReport.skippedRootServers as name (name)}
            <li>{name}</li>
          {/each}
        </ul>
      {/if}
    </fieldset>
  </div>
</div>

<style>
  .replace-warning { color: var(--warn); font-weight: 600; }
  .io-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
  }
  @container settings (max-width: 640px) {
    .io-grid {
      grid-template-columns: 1fr;
    }
  }
  .io-card {
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface-alt);
    padding: var(--space-4);
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .io-card legend {
    padding: 0 var(--space-2);
    font-size: var(--font-size-sm);
    font-weight: 650;
    color: var(--text);
  }
  .skipped-title {
    margin: 6px 0 4px;
    font-weight: 600;
  }
  .skipped-list {
    margin: 0;
    padding-left: 18px;
  }
</style>
