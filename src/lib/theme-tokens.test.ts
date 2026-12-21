import { describe, expect, test } from "bun:test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(import.meta.dir, "../..");
const css = readFileSync(resolve(root, "src/app.css"), "utf8");

type Rgba = [number, number, number, number];

function palette(theme: string): Map<string, string> {
  const block = css.match(new RegExp(`\\[data-theme="${theme}"\\] \\{([^}]*)\\}`));
  if (!block) throw new Error(`missing palette ${theme}`);
  return new Map([...block[1]!.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!]));
}

function color(tokens: Map<string, string>, name: string): Rgba {
  const value = tokens.get(name) ?? "";
  const alias = value.match(/^var\(--([\w-]+)\)$/);
  if (alias) return color(tokens, alias[1]!);
  const hex = value.match(/^#([0-9a-f]{6})$/i);
  if (hex) {
    const n = parseInt(hex[1]!, 16);
    return [n >> 16, (n >> 8) & 255, n & 255, 1];
  }
  throw new Error(`--${name} is not a solid colour: ${value}`);
}

/** `color-mix(in srgb, top pct%, transparent)` painted over `under`. */
function tinted(top: Rgba, under: Rgba, alpha: number): Rgba {
  return [0, 1, 2].map((i) => top[i]! * alpha + under[i]! * (1 - alpha)).concat(1) as Rgba;
}

function contrast(a: Rgba, b: Rgba): number {
  const luminance = ([r, g, bl]: Rgba) => {
    const linear = (v: number) => {
      const s = v / 255;
      return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(bl);
  };
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi! + 0.05) / (lo! + 0.05);
}

const THEMES = ["light", "dark", "midnight"];
const BACKGROUNDS = ["bg", "surface", "surface-alt"];

describe("design tokens", () => {
  test("the three palettes define the same tokens", () => {
    const keys = (theme: string) => [...palette(theme).keys()].sort();
    expect(keys("dark")).toEqual(keys("light"));
    expect(keys("midnight")).toEqual(keys("light"));
  });

  test("dark surfaces use distinct charcoal levels", () => {
    const tokens = palette("dark");
    const levels = ["bg", "surface-alt", "surface", "surface-hover"].map((name) => {
      const [r, g, b] = color(tokens, name);
      expect(Math.max(r, g, b) - Math.min(r, g, b)).toBeLessThanOrEqual(4);
      return r;
    });
    expect(levels[0]).toBeGreaterThan(0);
    expect(new Set(levels).size).toBe(levels.length);
    expect(levels).toEqual([...levels].sort((a, b) => a - b));
  });

  test("native controls follow each palette's color scheme", () => {
    expect(css).toMatch(/\[data-theme="light"\] \{\s*color-scheme: light;/);
    for (const theme of ["dark", "midnight"]) {
      expect(css).toContain(`[data-theme="${theme}"] {\n  color-scheme: dark;`);
    }
  });

  test("every token used by a style is defined", () => {
    const files = [...new Bun.Glob("src/**/*.{css,svelte}").scanSync(root)];
    const sources = files.map((file) => readFileSync(resolve(root, file), "utf8")).join("\n");
    const defined = new Set([...sources.matchAll(/--([\w-]+):/g)].map((m) => m[1]));
    const used = [...sources.matchAll(/var\(--([\w-]+)/g)].map((m) => m[1]);
    expect(used.filter((name) => !defined.has(name))).toEqual([]);
  });

  test("colour literals only appear in the palettes", () => {
    const rules = css.slice(css.indexOf("* {\n  box-sizing"));
    expect(rules.match(/#[0-9a-f]{3,8}\b|rgba?\(/gi)).toBeNull();
  });

  for (const theme of THEMES) {
    test(`${theme}: text meets WCAG AA`, () => {
      const tokens = palette(theme);
      const failures: string[] = [];
      const check = (label: string, fg: Rgba, bg: Rgba, min: number) => {
        const ratio = contrast(fg, bg);
        if (ratio < min) failures.push(`${label}: ${ratio.toFixed(2)} < ${min}`);
      };
      for (const bg of BACKGROUNDS) {
        for (const fg of ["text", "muted", "accent", "ok", "warn", "crit", "unknown"]) {
          check(`${fg} on ${bg}`, color(tokens, fg), color(tokens, bg), 4.5);
        }
        // Focus ring and input borders are not text: 3:1.
        check(`focus on ${bg}`, color(tokens, "focus"), color(tokens, bg), 3);
        check(`border-control on ${bg}`, color(tokens, "border-control"), color(tokens, bg), 3);
      }
      const sidebar = readFileSync(resolve(root, "src/components/ConsoleSidebar.svelte"), "utf8");
      const badge = sidebar.match(/\.change-badge\.danger\s*\{[^}]*color: var\(--([\w-]+)\)/);
      check("critical SSH badge", color(tokens, badge![1]!), color(tokens, "crit"), 4.5);
      check("on-accent on accent", color(tokens, "on-accent"), color(tokens, "accent"), 4.5);
      check("text on surface-hover", color(tokens, "text"), color(tokens, "surface-hover"), 4.5);
      // Status pills and banners: coloured text over a 12 % tint of the same colour.
      for (const status of ["ok", "warn", "crit"]) {
        const fg = color(tokens, status);
        check(`${status} pill`, fg, tinted(fg, color(tokens, "surface"), 0.12), 4.5);
      }
      expect(failures).toEqual([]);
    });
  }

  test("all 6 accent presets meet WCAG AA across all 3 themes", () => {
    const accents = ["blue", "emerald", "violet", "amber", "rose", "slate"];
    const failures: string[] = [];
    for (const theme of THEMES) {
      const base = palette(theme);
      for (const accent of accents) {
        const re = new RegExp(
          `\\[data-theme="${theme}"\\]\\[data-accent="${accent}"\\][^{]*\\{([^}]*)\\}`,
        );
        const block = css.match(re);
        if (!block) {
          failures.push(`missing block ${theme}/${accent}`);
          continue;
        }
        const overrides = new Map(
          [...block[1]!.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!]),
        );
        const merged = new Map([...base, ...overrides]);
        const accentColor = color(merged, "accent");
        const onAccentColor = color(merged, "on-accent");
        const onRatio = contrast(onAccentColor, accentColor);
        if (onRatio < 4.5) {
          failures.push(`${theme}/${accent} on-accent on accent: ${onRatio.toFixed(2)} < 4.5`);
        }
        for (const bg of BACKGROUNDS) {
          const ratio = contrast(accentColor, color(merged, bg));
          if (ratio < 4.5) {
            failures.push(`${theme}/${accent} accent on ${bg}: ${ratio.toFixed(2)} < 4.5`);
          }
        }
      }
    }
    expect(failures).toEqual([]);
  });
});

describe("bundled fonts", () => {
  test("woff2 files and their OFL licences are shipped, nothing is fetched", () => {
    const urls = [...css.matchAll(/url\("([^"]+)"\)/g)].map((m) => m[1]!);
    expect(urls).toHaveLength(9);
    for (const url of urls) {
      expect(url.startsWith("/fonts/")).toBe(true);
      const bytes = readFileSync(resolve(root, `public${url}`));
      expect(bytes.subarray(0, 4).toString("latin1")).toBe("wOF2");
    }
    for (const licence of [
      "OFL-InterTight.txt",
      "OFL-Manrope.txt",
      "OFL-Inter.txt",
      "OFL-JetBrainsMono.txt",
      "OFL-CascadiaCode.txt",
      "LICENSE-MesloLGSNF.txt",
    ]) {
      expect(existsSync(resolve(root, "public/fonts", licence))).toBe(true);
    }
    expect(css).not.toMatch(/https?:\/\/|@import/);
  });

  test("system fonts remain as fallbacks", () => {
    expect(css).toMatch(/--font-inter-tight: "Inter Tight", "Segoe UI Variable", "Segoe UI"/);
    expect(css).toMatch(/--font-manrope: "Manrope", "Segoe UI Variable", "Segoe UI"/);
    expect(css).toMatch(/--font-inter: "Inter", "Segoe UI Variable", "Segoe UI"/);
    expect(css).toMatch(/--font-mono: "JetBrains Mono", Consolas/);
  });

  test("Inter Tight is the default and the text size setting scales rem tokens", () => {
    expect(css).toMatch(/--font-ui: var\(--font-inter-tight\)/);
    expect(css).toMatch(/:root\[data-font="manrope"\]/);
    expect(css).toMatch(/:root\[data-font="inter"\]/);
    expect(css).toMatch(/:root\[data-font-size="compact"\]/);
    expect(css).toMatch(/:root\[data-font-size="xlarge"\]/);
    expect(css).toMatch(/--font-size-md: 0\.8125rem/);
  });
});

describe("rounded corners", () => {
  test("every button and button class gets a radius token", () => {
    expect(css).toMatch(/\nbutton \{\s*border-radius: var\(--radius-md\);/);
    expect(css).toMatch(/\.btn-primary,\s*\.btn-secondary,\s*\.btn-ghost \{[^}]*border-radius: var\(--radius-md\)/);
  });

  test("no stylesheet hard-codes a pixel radius", () => {
    const dir = resolve(root, "src/components");
    const sources = [css, ...readdirSync(dir).filter((f) => f.endsWith(".svelte")).map((f) => readFileSync(resolve(dir, f), "utf8"))];
    for (const source of sources) {
      expect(source.match(/border-radius:\s*\d+px/g) ?? []).toEqual([]);
      expect(source).not.toMatch(/border-radius:\s*999px/);
    }
  });
});

describe("visual harmonisation", () => {
  test("component styles avoid hard-coded hex colours", () => {
    const dir = resolve(root, "src/components");
    for (const file of readdirSync(dir).filter((f) => f.endsWith(".svelte"))) {
      const style = readFileSync(resolve(dir, file), "utf8").match(/<style[^>]*>([\s\S]*?)<\/style>/)?.[1] ?? "";
      expect(style.match(/#[0-9a-f]{3,8}\b/gi) ?? []).toEqual([]);
    }
  });

  test("harmonised views share the Icon component", () => {
    const dir = resolve(root, "src/components");
    for (const name of [
      "FilesView",
      "ConsoleSidebar",
      "EventLogDrawer",
      "ServerDockerView",
      "RootConfirm",
      "ToastStack",
      "WidgetApp",
      "CommandView",
    ]) {
      const source = readFileSync(resolve(dir, `${name}.svelte`), "utf8");
      expect(source).toContain('import Icon from "./Icon.svelte"');
    }
  });
});

test("switches are scoped to Settings", () => {
  expect(css).toContain('.settings-page :is(label.checkbox-inline, .source-toggle) > input[type="checkbox"]');
  expect(css).not.toMatch(/^label\.checkbox-inline > input\[type="checkbox"\]/m);
});

test("keyboard focus reveals the open terminal label", () => {
  const selector = readFileSync(resolve(root, "src/components/ServerTargetSelector.svelte"), "utf8");
  expect(selector).toMatch(/input:focus-visible ~ \.tag\.live\s*\{[^}]*font-size: var\(--font-size-xs\)/);
});

test("action buttons restore label size, weight and pointer cursor", () => {
  const rule = css.match(/\.btn-primary,\s*\.btn-secondary,\s*\.btn-ghost\s*\{([^}]*)\}/)?.[1] ?? "";
  expect(rule).toContain("font-size: var(--font-size-sm);");
  expect(rule).toContain("font-weight: 600;");
  expect(rule).toContain("cursor: pointer;");
});

test("title-bar window controls stay square on hover", () => {
  const titlebar = readFileSync(resolve(root, "src/components/WindowTitleBar.svelte"), "utf8");
  expect(titlebar).toMatch(/\.titlebar-controls button\s*\{[^}]*border-radius:\s*0;/);
});

test("appearance fonts use a 2x2 grid", () => {
  const appearance = readFileSync(resolve(root, "src/components/AppearanceSettings.svelte"), "utf8");
  expect(appearance).toMatch(/\.fonts\s*\{[^}]*grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\);/);
});

test("settings panel drops the unused docker-root-setting class", () => {
  const panel = readFileSync(resolve(root, "src/components/SettingsPanel.svelte"), "utf8");
  expect(panel).not.toContain("docker-root-setting");
});
