<script lang="ts">
  import {
    DEFAULT_TERMINAL_SETTINGS, TERMINAL_BACKSPACES, TERMINAL_BELLS, TERMINAL_CLOSE_ON_EXIT, TERMINAL_FONTS, TERMINAL_MOUSE_MODES,
    TERMINAL_SCHEMES, parseTerminalSettings, readTerminalSettings, saveTerminalSettings, type TerminalSettings,
  } from "../lib/terminal-settings";
  import { t } from "../lib/locale";
  import { SHORTCUT_LIST } from "../lib/session-shortcuts";

  let settings = $state<TerminalSettings>(readTerminalSettings());
  function update(patch: Partial<TerminalSettings>) {
    settings = parseTerminalSettings({ ...settings, ...patch });
    saveTerminalSettings(settings);
  }
  type Flag = { [K in keyof TerminalSettings]: TerminalSettings[K] extends boolean ? K : never }[keyof TerminalSettings];
</script>

{#snippet check(key: Flag)}
  <label class="checkbox-inline terminal-check"><input type="checkbox" checked={settings[key]} onchange={(e) => update({ [key]: e.currentTarget.checked })} /> {t(`terminal.${key}`)}</label>
{/snippet}

<div class="section-block">
  <div class="section-head"><h2>{t("terminal.settingsTitle")}</h2></div>
  <p class="hint">{t("terminal.settingsHint")}</p>

  <div class="terminal-settings-grid">
    <h3 class="terminal-wide">{t("terminal.groups.appearance")}</h3>
    <label>{t("terminal.colorScheme")}
      <select value={settings.scheme} onchange={(e) => update({ scheme: e.currentTarget.value as TerminalSettings["scheme"] })}>
        {#each Object.entries(TERMINAL_SCHEMES) as [id, scheme] (id)}
          <option value={id}>{scheme.label}</option>
        {/each}
      </select>
    </label>
    <label>{t("terminal.font")}
      <select value={settings.fontFamily} onchange={(e) => update({ fontFamily: e.currentTarget.value as TerminalSettings["fontFamily"] })}>
        {#each TERMINAL_FONTS as font (font)}
          <option value={font}>{font}</option>
        {/each}
      </select>
    </label>
    <label>{t("terminal.fontSize")}
      <input type="number" min="10" max="32" value={settings.fontSize} onchange={(e) => update({ fontSize: Number(e.currentTarget.value) })} />
    </label>
    <label>{t("terminal.cursorStyle")}
      <select value={settings.cursorStyle} onchange={(e) => update({ cursorStyle: e.currentTarget.value as TerminalSettings["cursorStyle"] })}>
        <option value="block">{t("terminal.cursorBlock")}</option><option value="bar">{t("terminal.cursorBar")}</option><option value="underline">{t("terminal.cursorUnderline")}</option>
      </select>
    </label>
    {@render check("cursorBlink")}
    {@render check("boldBright")}
    <h3 class="terminal-wide">{t("terminal.groups.mouse")}</h3>
    <label class="terminal-wide">{t("terminal.mouseMode")}
      <select value={settings.mouseMode} aria-describedby="terminal-mouse-hint" onchange={(e) => update({ mouseMode: e.currentTarget.value as TerminalSettings["mouseMode"] })}>
        {#each TERMINAL_MOUSE_MODES as mode (mode)}
          <option value={mode}>{t(`terminal.mouse.${mode}`)}</option>
        {/each}
      </select>
    </label>
    {@render check("copyOnSelect")}
    {@render check("remoteMouse")}
    <label class="terminal-wide">{t("terminal.wordSeparators")}
      <input type="text" class="terminal-mono" maxlength="64" spellcheck="false" autocomplete="off" value={settings.wordSeparators} onchange={(e) => { update({ wordSeparators: e.currentTarget.value }); e.currentTarget.value = settings.wordSeparators; }} />
    </label>
    <p class="hint terminal-wide" id="terminal-mouse-hint">{t("terminal.mouseHint")}</p>
    <h3 class="terminal-wide">{t("terminal.groups.keyboard")}</h3>
    <label>{t("terminal.backspaceKey")}
      <select value={settings.backspaceKey} onchange={(e) => update({ backspaceKey: e.currentTarget.value as TerminalSettings["backspaceKey"] })}>
        {#each TERMINAL_BACKSPACES as option (option)}
          <option value={option}>{t(`terminal.backspace.${option}`)}</option>
        {/each}
      </select>
    </label>
    <label>{t("terminal.scrollback")}
      <input type="number" min="100" max="50000" step="100" value={settings.scrollback} onchange={(e) => update({ scrollback: Number(e.currentTarget.value) })} />
    </label>
    {@render check("scrollOnKey")}
    {@render check("scrollOnOutput")}
    <h3 class="terminal-wide">{t("terminal.groups.session")}</h3>
    <label>{t("terminal.bell")}
      <select value={settings.bell} onchange={(e) => update({ bell: e.currentTarget.value as TerminalSettings["bell"] })}>
        {#each TERMINAL_BELLS as option (option)}
          <option value={option}>{t(`terminal.bells.${option}`)}</option>
        {/each}
      </select>
    </label>
    <label>{t("terminal.closeOnExit")}
      <select value={settings.closeOnExit} onchange={(e) => update({ closeOnExit: e.currentTarget.value as TerminalSettings["closeOnExit"] })}>
        {#each TERMINAL_CLOSE_ON_EXIT as option (option)}
          <option value={option}>{t(`terminal.closeOnExitModes.${option}`)}</option>
        {/each}
      </select>
    </label>
    {@render check("warnOnClose")}
  </div>
  <button type="button" class="btn-ghost" onclick={() => update(DEFAULT_TERMINAL_SETTINGS)}>{t("terminal.reset")}</button>
</div>

<div class="section-block">
  <div class="section-head"><h2>{t("shortcuts.title")}</h2></div>
  <p class="hint">{t("shortcuts.hint")}</p>
  <dl class="shortcut-list">
    {#each SHORTCUT_LIST as [keys, label] (keys)}
      <dt><kbd>{keys}</kbd></dt>
      <dd>{t(label)}</dd>
    {/each}
  </dl>
</div>

<style>
  .section-block > button { align-self: flex-start; }
  .terminal-settings-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-3); margin-bottom: var(--space-3); }
  .terminal-settings-grid label { display: grid; gap: var(--space-1); }
  .terminal-settings-grid select, .terminal-settings-grid input[type="number"] { width: 100%; }
  .terminal-settings-grid .terminal-check { display: flex; flex-direction: row; align-items: center; align-self: end; min-height: 32px; }
  .terminal-settings-grid input[type="text"] { width: 100%; }
  .terminal-mono { font-family: var(--font-mono); }
  .terminal-wide { grid-column: 1 / -1; margin: 0; }
  h3.terminal-wide { font-size: var(--font-size-md); }
  h3.terminal-wide:not(:first-child) { margin-top: var(--space-2); padding-top: var(--space-3); border-top: 1px solid var(--border); }
  .shortcut-list { display: grid; grid-template-columns: max-content 1fr; gap: var(--space-2) var(--space-3); margin: 0; }
  .shortcut-list dt, .shortcut-list dd { margin: 0; }
  .shortcut-list { align-items: center; }
  .shortcut-list kbd {
    display: inline-block;
    padding: 2px 8px;
    border: 1px solid var(--border-strong);
    border-bottom-width: 2px;
    border-radius: var(--radius-sm);
    background: var(--surface-alt);
    font-family: var(--font-mono);
    font-size: var(--font-size-xs);
    font-variant-ligatures: none;
  }
  @container settings (max-width: 640px) {
    .terminal-settings-grid, .shortcut-list { grid-template-columns: minmax(0, 1fr); }
  }
</style>
