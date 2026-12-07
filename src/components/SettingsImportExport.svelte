<script lang="ts">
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

  interface Props {
    onConfigSaved: (next: AppConfig) => void;
  }

  let { onConfigSaved }: Props = $props();

  let exportScope = $state<SettingsScope>("all");
  let exportFormat = $state<SettingsFormat>("json");
  let exporting = $state(false);
  let exportNotice = $state<string | null>(null);
  let exportError = $state<string | null>(null);

  let importScope = $state<SettingsScope>("all");
  let importMode = $state<ImportMode>("merge");
  let importing = $state(false);
  let importReport = $state<ImportReport | null>(null);
  let importError = $state<string | null>(null);

  async function handleExport() {
    exporting = true;
    exportNotice = null;
    exportError = null;
    try {
      const savedPath = await exportSettings(exportScope, exportFormat);
      if (savedPath !== null) {
        exportNotice = `Export enregistré : ${savedPath}`;
      }
    } catch (err) {
      exportError = settingsIoErrorMessage(err);
    } finally {
      exporting = false;
    }
  }

  async function handleImport() {
    importing = true;
    importReport = null;
    importError = null;
    try {
      const res = await importSettings(importScope, importMode);
      if (res !== null) {
        onConfigSaved(res.config);
        importReport = res.report;
      }
    } catch (err) {
      importError = settingsIoErrorMessage(err);
    } finally {
      importing = false;
    }
  }
</script>

<div class="section-block">
  <div class="section-head">
    <h2>Import / Export</h2>
  </div>

  <p class="hint">
    Aucun secret ni clé SSH n'est exporté (mots de passe, passphrases et jetons restent dans le coffre système). Un import n'accorde jamais l'accès root ni l'envoi de fichiers SFTP.
  </p>

  <div class="io-grid">
    <fieldset class="io-card" disabled={exporting || importing}>
      <legend>Exporter</legend>
      <label>
        <span>Périmètre</span>
        <select bind:value={exportScope}>
          <option value="servers">Serveurs SSH uniquement</option>
          <option value="app">Réglages de l'application</option>
          <option value="all">Serveurs et réglages</option>
        </select>
      </label>
      <label>
        <span>Format</span>
        <select bind:value={exportFormat}>
          <option value="json">JSON (.json)</option>
          <option value="yaml">YAML (.yaml)</option>
          <option value="text">Texte brut (.txt)</option>
        </select>
      </label>
      <div class="form-actions">
        <button type="button" class="btn-secondary" onclick={handleExport}>
          {exporting ? "Export…" : "Exporter…"}
        </button>
      </div>
      {#if exportNotice}
        <p class="banner banner-ok" role="status">{exportNotice}</p>
      {/if}
      {#if exportError}
        <p class="banner banner-error" role="alert">{exportError}</p>
      {/if}
    </fieldset>

    <fieldset class="io-card" disabled={exporting || importing}>
      <legend>Importer</legend>
      <label>
        <span>Périmètre</span>
        <select bind:value={importScope}>
          <option value="servers">Serveurs SSH uniquement</option>
          <option value="app">Réglages de l'application</option>
          <option value="all">Serveurs et réglages</option>
        </select>
      </label>
      <label>
        <span>Mode</span>
        <select bind:value={importMode}>
          <option value="merge">Fusionner avec l'existant</option>
          <option value="replace">Remplacer</option>
        </select>
      </label>
      {#if importMode === "replace"}
        <p class="banner" role="note">
          Remplacer supprime aussi les serveurs, sources et alias absents du fichier. Exportez d'abord pour garder une copie.
        </p>
      {/if}
      <div class="form-actions">
        <button type="button" class="btn-secondary" onclick={handleImport}>
          {importing ? "Import…" : "Importer…"}
        </button>
      </div>
      {#if importReport}
        <div class="banner banner-ok" role="status">
          <p class="report-summary">
            Import terminé : {importReport.servers} serveur(s), {importReport.sources} source(s), {importReport.aliases} alias.
          </p>
          {#if importReport.skippedRootServers.length > 0}
            <p class="skipped-title">
              Serveurs root ignorés (à ajouter manuellement sur ce poste) :
            </p>
            <ul class="skipped-list">
              {#each importReport.skippedRootServers as name (name)}
                <li>{name}</li>
              {/each}
            </ul>
          {/if}
        </div>
      {/if}
      {#if importError}
        <p class="banner banner-error" role="alert">{importError}</p>
      {/if}
    </fieldset>
  </div>
</div>

<style>
  .io-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }
  @media (max-width: 700px) {
    .io-grid {
      grid-template-columns: 1fr;
    }
  }
  .io-card {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .io-card legend {
    padding: 0 6px;
    font-size: var(--font-size-sm);
    font-weight: 600;
    color: var(--text);
  }
  .report-summary {
    margin: 0;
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
