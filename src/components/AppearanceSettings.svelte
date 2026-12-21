<script lang="ts">
  import { onMount } from "svelte";
  import {
    appearance,
    type AccentChoice,
    type BackgroundChoice,
    type MotionChoice,
    type ThemeChoice,
  } from "../lib/appearance";
  import {
    typography,
    type FontChoice,
    type SizeChoice,
  } from "../lib/typography";
  import { t } from "../lib/locale";
  import type { MessageKey } from "../lib/i18n";

  const OPTIONS: { id: ThemeChoice; labelKey: MessageKey; swatches: string[] }[] = [
    { id: "system", labelKey: "settings.appearance.themeSystem", swatches: ["light", "dark"] },
    { id: "light", labelKey: "settings.appearance.themeLight", swatches: ["light"] },
    { id: "dark", labelKey: "settings.appearance.themeDark", swatches: ["dark"] },
    { id: "midnight", labelKey: "settings.appearance.themeMidnight", swatches: ["midnight"] },
  ];

  const ACCENTS: { id: AccentChoice; labelKey: MessageKey }[] = [
    { id: "blue", labelKey: "settings.appearance.accentBlue" },
    { id: "emerald", labelKey: "settings.appearance.accentEmerald" },
    { id: "violet", labelKey: "settings.appearance.accentViolet" },
    { id: "amber", labelKey: "settings.appearance.accentAmber" },
    { id: "rose", labelKey: "settings.appearance.accentRose" },
    { id: "slate", labelKey: "settings.appearance.accentSlate" },
  ];

  const BACKGROUNDS: { id: BackgroundChoice; labelKey: MessageKey }[] = [
    { id: "solid", labelKey: "settings.appearance.backgroundSolid" },
    { id: "gradient", labelKey: "settings.appearance.backgroundGradient" },
    { id: "pattern", labelKey: "settings.appearance.backgroundPattern" },
  ];

  const MOTIONS: { id: MotionChoice; labelKey: MessageKey }[] = [
    { id: "system", labelKey: "settings.appearance.motionSystem" },
    { id: "on", labelKey: "settings.appearance.motionOn" },
    { id: "off", labelKey: "settings.appearance.motionOff" },
  ];

  const FONTS: { id: FontChoice; label?: string; labelKey?: MessageKey; noteKey?: MessageKey }[] = [
    { id: "inter-tight", label: "Inter Tight", noteKey: "settings.appearance.fontDefaultNote" },
    { id: "manrope", label: "Manrope" },
    { id: "inter", label: "Inter", noteKey: "settings.appearance.fontNeutralNote" },
    { id: "system", labelKey: "settings.appearance.fontSystem", noteKey: "settings.appearance.fontSystemNote" },
  ];

  const SIZES: { id: SizeChoice; labelKey: MessageKey }[] = [
    { id: "compact", labelKey: "settings.appearance.sizeCompact" },
    { id: "normal", labelKey: "settings.appearance.sizeNormal" },
    { id: "large", labelKey: "settings.appearance.sizeLarge" },
    { id: "xlarge", labelKey: "settings.appearance.sizeXlarge" },
  ];

  const prefs = appearance();
  let choice = $state<ThemeChoice>(prefs.choice);
  let accent = $state<AccentChoice>(prefs.accent);
  let background = $state<BackgroundChoice>(prefs.background);
  let motion = $state<MotionChoice>(prefs.motion);
  const text = typography();
  let font = $state<FontChoice>(text.font);
  let size = $state<SizeChoice>(text.size);

  onMount(() => {
    const stopPrefs = prefs.subscribePrefs((next) => {
      choice = next.theme;
      accent = next.accent;
      background = next.background;
      motion = next.motion;
    });
    const stopText = text.subscribe((next) => {
      font = next.font;
      size = next.size;
    });
    return () => {
      stopPrefs();
      stopText();
    };
  });
</script>

<div class="section-block">
  <div class="section-head">
    <h2>{t("settings.appearance.title")}</h2>
  </div>

  <fieldset>
    <legend class="sub-title">{t("settings.appearance.themeLegend")}</legend>
    <div class="options">
      {#each OPTIONS as option (option.id)}
        <label class="option" class:selected={choice === option.id}>
          <span class="swatches" aria-hidden="true">
            {#each option.swatches as swatch (swatch)}
              <span class="swatch" data-theme={swatch}><i></i><b></b></span>
            {/each}
          </span>
          <span class="option-name">
            <input
              type="radio"
              name="pharos-theme"
              value={option.id}
              checked={choice === option.id}
              onchange={() => prefs.set(option.id)}
            />
            {t(option.labelKey)}
          </span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset>
    <legend class="sub-title">{t("settings.appearance.accentLegend")}</legend>
    <div class="accents">
      {#each ACCENTS as option (option.id)}
        <label class:selected={accent === option.id} data-accent={option.id}>
          <input type="radio" name="pharos-accent" value={option.id} checked={accent === option.id} onchange={() => prefs.setAccent(option.id)} />
          <span class="accent-swatch" aria-hidden="true"></span>
          <span>{t(option.labelKey)}</span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset>
    <legend class="sub-title">{t("settings.appearance.backgroundLegend")}</legend>
    <div class="backgrounds">
      {#each BACKGROUNDS as option (option.id)}
        <label class:selected={background === option.id}>
          <input type="radio" name="pharos-background" value={option.id} checked={background === option.id} onchange={() => prefs.setBackground(option.id)} />
          <span class="bg-swatch" data-bg={option.id} aria-hidden="true"></span>
          <span>{t(option.labelKey)}</span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset>
    <legend class="sub-title">{t("settings.appearance.motionLegend")}</legend>
    <div class="sizes">
      {#each MOTIONS as option (option.id)}
        <label class:selected={motion === option.id}>
          <input type="radio" name="pharos-motion" value={option.id} checked={motion === option.id} onchange={() => prefs.setMotion(option.id)} />
          {t(option.labelKey)}
        </label>
      {/each}
    </div>
    <p class="hint motion-hint">{t("settings.appearance.motionHint")}</p>
  </fieldset>

  <fieldset>
    <legend class="sub-title">{t("settings.appearance.fontLegend")}</legend>
    <div class="fonts">
      {#each FONTS as option (option.id)}
        <label class="font-option" class:selected={font === option.id}>
          <span
            class="font-sample"
            style:font-family={option.id === "inter-tight"
              ? "var(--font-inter-tight)"
              : option.id === "manrope"
                ? "var(--font-manrope)"
                : option.id === "inter"
                  ? "var(--font-inter)"
                  : "var(--font-system)"}
            aria-hidden="true">Aa</span
          >
          <span class="font-text">
            <input
              type="radio"
              name="pharos-font"
              value={option.id}
              checked={font === option.id}
              onchange={() => text.setFont(option.id)}
            />
            <strong>{option.labelKey ? t(option.labelKey) : option.label}</strong>
            {#if option.noteKey}<small>{t(option.noteKey)}</small>{/if}
          </span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset>
    <legend class="sub-title">{t("settings.appearance.sizeLegend")}</legend>
    <div class="sizes">
      {#each SIZES as option (option.id)}
        <label class:selected={size === option.id}>
          <input type="radio" name="pharos-size" value={option.id} checked={size === option.id} onchange={() => text.setSize(option.id)} />
          <span
            class="size-sample"
            style:font-size={option.id === "compact"
              ? "11px"
              : option.id === "normal"
                ? "13px"
                : option.id === "large"
                  ? "16px"
                  : "19px"}
            aria-hidden="true">Aa</span
          >
          {t(option.labelKey)}
        </label>
      {/each}
    </div>
  </fieldset>

  <div class="preview" data-bg={background}>
    <span class="sub-title">{t("settings.appearance.preview")}</span>
    <div class="preview-row">
      <span class="preview-accent">{t("common.apply")}</span>
      <span class="badge badge-ok">{t("common.status.ok")}</span>
      <span class="badge badge-warning">{t("settings.appearance.previewWarning")}</span>
      <span class="badge badge-critical">{t("settings.appearance.previewCritical")}</span>
      <span class="hint">{t("settings.appearance.previewSecondary")}</span>
    </div>
    <code>ssh admin@arcturus — 0O 1lI {"{}"} =&gt;</code>
  </div>

  <p class="hint">{t("settings.appearance.hint")}</p>
</div>

<style>
  fieldset, label { min-width: 0; }
  label:has(input:focus-visible) { outline: 2px solid var(--focus); outline-offset: 3px; }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  fieldset + fieldset {
    margin-top: var(--space-4);
    padding-top: var(--space-4);
    border-top: 1px solid var(--border);
  }
  legend {
    float: left;
    width: 100%;
    margin: 0 0 var(--space-2);
    padding: 0;
  }
  legend + :global(*) { clear: both; }
  .option, .accents label, .backgrounds label, .font-option, .sizes label {
    transition: border-color 0.12s ease, background-color 0.12s ease, box-shadow 0.12s ease;
  }
  .option:hover, .accents label:hover, .backgrounds label:hover, .font-option:hover, .sizes label:hover {
    border-color: var(--border-strong);
    box-shadow: var(--shadow-sm);
  }
  .options {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-2);
  }
  .option {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    color: var(--text);
    cursor: pointer;
  }
  .option.selected,
  .accents label.selected,
  .backgrounds label.selected,
  .font-option.selected {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 7%, var(--surface));
    box-shadow: 0 0 0 1px var(--accent), var(--shadow-sm);
  }
  .swatches {
    display: flex;
    height: 40px;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .swatch {
    flex: 1;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: var(--space-1);
    padding: 0 var(--space-1);
    background: var(--bg);
  }
  .swatch i,
  .swatch b {
    height: 4px;
    border-radius: var(--radius-full);
    background: var(--text);
  }
  .swatch b {
    width: 55%;
    background: var(--accent);
  }
  .option-name {
    display: flex;
    align-items: center;
    gap: 3px;
    min-width: 0;
  }
  .option-name input {
    margin: 0;
  }
  .accents {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2);
  }
  .accents label,
  .backgrounds label {
    display: inline-flex;
    flex-direction: row;
    align-items: center;
    gap: var(--space-2);
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--surface);
    color: var(--text);
    font: inherit;
    cursor: pointer;
  }
  .accent-swatch {
    width: 16px;
    height: 16px;
    border-radius: var(--radius-full);
    background: var(--accent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 70%, black), 0 1px 2px color-mix(in srgb, var(--accent) 35%, transparent);
    flex-shrink: 0;
  }
  .backgrounds {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2);
  }
  .bg-swatch {
    width: 28px;
    height: 20px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: var(--app-bg);
    background-size: 8px 8px;
    flex-shrink: 0;
  }
  .motion-hint {
    margin-top: var(--space-1);
  }
  .fonts {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }
  .font-option {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    cursor: pointer;
  }
  .font-sample {
    display: inline-flex;
    flex-direction: row;
    align-items: center;
    justify-content: center;
    width: 38px;
    height: 38px;
    flex-shrink: 0;
    border-radius: var(--radius-md);
    background: var(--surface-alt);
    font-size: var(--font-size-2xl);
    font-weight: 700;
  }
  .font-text {
    display: grid;
    grid-template-columns: auto 1fr;
    align-items: center;
    column-gap: 4px;
    min-width: 0;
    line-height: 1.2;
  }
  .font-text input {
    margin: 0;
  }
  .font-text small {
    grid-column: 2;
  }
  .font-text strong {
    font-weight: 600;
  }
  .font-text small {
    color: var(--muted);
    font-size: var(--font-size-xs);
  }
  .sizes {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .sizes label {
    display: inline-flex;
    flex-direction: row;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--surface-alt);
    color: var(--text);
    font: inherit;
    cursor: pointer;
  }
  .sizes label.selected {
    border-color: var(--accent);
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 9%, var(--surface));
    box-shadow: 0 0 0 1px var(--accent);
  }
  .size-sample {
    font-weight: 700;
    line-height: 1;
  }
  .preview {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--app-bg);
    box-shadow: inset 0 1px 2px color-mix(in srgb, var(--text) 6%, transparent);
  }
  .preview[data-bg="pattern"] {
    background-size: 18px 18px;
  }
  .preview-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .preview-accent {
    display: inline-flex;
    flex-direction: row;
    align-items: center;
    padding: 2px 8px;
    border-radius: var(--radius-md);
    background: var(--accent);
    color: var(--on-accent);
    font-size: var(--font-size-xs);
    font-weight: 600;
  }
  @container settings (max-width: 640px) {
    .options, .accents { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .fonts, .backgrounds { grid-template-columns: minmax(0, 1fr); }
  }
</style>
