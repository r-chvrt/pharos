<script lang="ts">
  import {
    DEFAULT_TERMINAL_SETTINGS, TERMINAL_FONTS, TERMINAL_SCHEMES, parseTerminalSettings, readTerminalSettings,
    saveTerminalSettings, type TerminalSettings,
  } from "../lib/terminal-settings";

  let settings = $state<TerminalSettings>(readTerminalSettings());
  function update(patch: Partial<TerminalSettings>) {
    settings = parseTerminalSettings({ ...settings, ...patch });
    saveTerminalSettings(settings);
  }
</script>

<div class="section-block">
  <div class="section-head"><h2>Terminal</h2></div>
  <p class="hint">Ces réglages sont indépendants du thème de Pharos et s’appliquent aux terminaux ouverts.</p>

  <div class="terminal-settings-grid">
    <label>Jeu de couleurs
      <select value={settings.scheme} onchange={(e) => update({ scheme: e.currentTarget.value as TerminalSettings["scheme"] })}>
        {#each Object.entries(TERMINAL_SCHEMES) as [id, scheme] (id)}
          <option value={id}>{scheme.label}</option>
        {/each}
      </select>
    </label>
    <label>Police
      <select value={settings.fontFamily} onchange={(e) => update({ fontFamily: e.currentTarget.value as TerminalSettings["fontFamily"] })}>
        {#each TERMINAL_FONTS as font (font)}
          <option value={font}>{font}</option>
        {/each}
      </select>
    </label>
    <label>Taille de police
      <input type="number" min="10" max="32" value={settings.fontSize} onchange={(e) => update({ fontSize: Number(e.currentTarget.value) })} />
    </label>
    <label>Forme du curseur
      <select value={settings.cursorStyle} onchange={(e) => update({ cursorStyle: e.currentTarget.value as TerminalSettings["cursorStyle"] })}>
        <option value="block">Bloc</option><option value="bar">Barre</option><option value="underline">Souligné</option>
      </select>
    </label>
    <label>Historique (lignes)
      <input type="number" min="100" max="50000" step="100" value={settings.scrollback} onchange={(e) => update({ scrollback: Number(e.currentTarget.value) })} />
    </label>
    <label class="terminal-check"><input type="checkbox" checked={settings.cursorBlink} onchange={(e) => update({ cursorBlink: e.currentTarget.checked })} /> Curseur clignotant</label>
  </div>
  <button type="button" class="btn-ghost" onclick={() => update(DEFAULT_TERMINAL_SETTINGS)}>Réinitialiser le terminal</button>
</div>

<style>
  .terminal-settings-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-3); margin-bottom: var(--space-3); }
  .terminal-settings-grid label { display: grid; gap: var(--space-1); }
  .terminal-settings-grid select, .terminal-settings-grid input[type="number"] { width: 100%; }
  .terminal-settings-grid .terminal-check { display: flex; align-items: center; }
</style>
