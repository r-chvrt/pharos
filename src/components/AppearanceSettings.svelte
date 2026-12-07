<script lang="ts">
  import { onMount } from "svelte";
  import { appearance, type ThemeChoice } from "../lib/appearance";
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

  const FONTS: { id: FontChoice; label?: string; labelKey?: MessageKey; noteKey: MessageKey }[] = [
    { id: "manrope", label: "Manrope", noteKey: "settings.appearance.fontDefaultNote" },
    { id: "inter", label: "Inter", noteKey: "settings.appearance.fontNeutralNote" },
    { id: "system", labelKey: "settings.appearance.fontSystem", noteKey: "settings.appearance.fontSystemNote" },
  ];

  const SIZES: { id: SizeChoice; labelKey: MessageKey }[] = [
    { id: "compact", labelKey: "settings.appearance.sizeCompact" },
    { id: "normal", labelKey: "settings.appearance.sizeNormal" },
    { id: "large", labelKey: "settings.appearance.sizeLarge" },
    { id: "xlarge", labelKey: "settings.appearance.sizeXlarge" },
  ];

  const theme = appearance();
  let choice = $state<ThemeChoice>(theme.choice);
  const text = typography();
  let font = $state<FontChoice>(text.font);
  let size = $state<SizeChoice>(text.size);

  onMount(() => {
    const stopTheme = theme.subscribe((next) => (choice = next));
    const stopText = text.subscribe((next) => {
      font = next.font;
      size = next.size;
    });
    return () => {
      stopTheme();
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
              onchange={() => theme.set(option.id)}
            />
            {t(option.labelKey)}
          </span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset>
    <legend class="sub-title">{t("settings.appearance.fontLegend")}</legend>
    <div class="fonts">
      {#each FONTS as option (option.id)}
        <label class="font-option" class:selected={font === option.id}>
          <span
            class="font-sample"
            style:font-family={option.id === "manrope"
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
            <small>{t(option.noteKey)}</small>
          </span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset>
    <legend class="sub-title">{t("settings.appearance.sizeLegend")}</legend>
    <div class="sizes" role="radiogroup" aria-label={t("settings.appearance.sizeLegend")}>
      {#each SIZES as option (option.id)}
        <button
          type="button"
          role="radio"
          aria-checked={size === option.id}
          class:selected={size === option.id}
          onclick={() => text.setSize(option.id)}
        >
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
        </button>
      {/each}
    </div>
  </fieldset>

  <div class="preview">
    <span class="sub-title">{t("settings.appearance.preview")}</span>
    <div class="preview-row">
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
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    margin-bottom: var(--space-1);
  }
  .options {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-2);
  }
  .option {
    padding: var(--space-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    color: var(--text);
    cursor: pointer;
  }
  .option.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .swatches {
    display: flex;
    height: 34px;
    overflow: hidden;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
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
  .fonts {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2);
  }
  .font-option {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    padding: var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    cursor: pointer;
  }
  .font-option.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .font-sample {
    display: inline-flex;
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
  .sizes button {
    display: inline-flex;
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
  .sizes button.selected {
    border-color: var(--accent);
    color: var(--accent);
    background: var(--surface-hover);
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
    background: var(--surface-alt);
  }
  .preview-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
</style>
