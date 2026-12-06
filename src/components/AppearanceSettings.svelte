<script lang="ts">
  import { onMount } from "svelte";
  import { appearance, type ThemeChoice } from "../lib/appearance";
  import {
    typography,
    type FontChoice,
    type SizeChoice,
  } from "../lib/typography";

  const OPTIONS: { id: ThemeChoice; label: string; swatches: string[] }[] = [
    { id: "system", label: "Système", swatches: ["light", "dark"] },
    { id: "light", label: "Clair", swatches: ["light"] },
    { id: "dark", label: "Sombre", swatches: ["dark"] },
    { id: "midnight", label: "Midnight", swatches: ["midnight"] },
  ];

  const FONTS: { id: FontChoice; label: string; note: string }[] = [
    { id: "manrope", label: "Manrope", note: "Par défaut" },
    { id: "inter", label: "Inter", note: "Neutre" },
    { id: "system", label: "Système", note: "Police du système" },
  ];

  const SIZES: { id: SizeChoice; label: string }[] = [
    { id: "compact", label: "Petit" },
    { id: "normal", label: "Normal" },
    { id: "large", label: "Grand" },
    { id: "xlarge", label: "Très grand" },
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
    <h2>Apparence</h2>
  </div>

  <fieldset>
    <legend class="sub-title">Thème</legend>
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
            {option.label}
          </span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset>
    <legend class="sub-title">Police</legend>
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
            <strong>{option.label}</strong>
            <small>{option.note}</small>
          </span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset>
    <legend class="sub-title">Taille du texte</legend>
    <div class="sizes" role="radiogroup" aria-label="Taille du texte">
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
          {option.label}
        </button>
      {/each}
    </div>
  </fieldset>

  <div class="preview">
    <span class="sub-title">Aperçu</span>
    <div class="preview-row">
      <span class="badge badge-ok">OK</span>
      <span class="badge badge-warning">Alerte</span>
      <span class="badge badge-critical">Critique</span>
      <span class="hint">Texte secondaire</span>
    </div>
    <code>ssh admin@arcturus — 0O 1lI {"{}"} =&gt;</code>
  </div>

  <p class="hint">
    Thème, police et taille du texte : réglages partagés par le client complet, le compagnon et le widget. Les couleurs
    et la police du terminal se règlent séparément.
  </p>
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
