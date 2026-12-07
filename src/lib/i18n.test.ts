import { describe, expect, test } from "bun:test";
import { dictionaryKeys, en, es, fr, resolveLocale, translate } from "./i18n";

const PLACEHOLDER = /\{(\w+)\}/g;
const placeholders = (text: string) => [...text.matchAll(PLACEHOLDER)].map((m) => m[1]).sort();

describe("dictionaries", () => {
  const frKeys = dictionaryKeys(fr);

  test("English covers exactly the French keys", () => {
    expect(dictionaryKeys(en).sort()).toEqual([...frKeys].sort());
  });

  test("Spanish has no key unknown to French", () => {
    const extra = dictionaryKeys(es).filter((key) => !frKeys.includes(key));
    expect(extra).toEqual([]);
  });

  test("translations keep the same placeholders", () => {
    for (const key of frKeys) {
      const source = placeholders(translate("fr", key as never));
      expect({ key, en: placeholders(translate("en", key as never)) }).toEqual({ key, en: source });
      expect({ key, es: placeholders(translate("es", key as never)) }).toEqual({ key, es: source });
    }
  });

  test("no message is empty", () => {
    for (const locale of ["fr", "en", "es"] as const) {
      for (const key of frKeys) expect(translate(locale, key as never).trim()).not.toBe("");
    }
  });
});

describe("translate", () => {
  test("interpolates known parameters and leaves unknown ones", () => {
    expect(translate("en", "language.saveFailed", { error: "disk full" })).toBe(
      "Could not save the language: disk full",
    );
    expect(translate("en", "language.saveFailed")).toBe("Could not save the language: {error}");
  });

  test("falls back to English, then to the key", () => {
    expect(translate("es", "language.label")).toBe("Idioma");
    expect(translate("fr", "missing.key" as never)).toBe("missing.key");
  });
});

describe("resolveLocale", () => {
  test("keeps an explicit choice", () => {
    expect(resolveLocale("es", ["fr-FR"])).toBe("es");
  });

  test("follows the first supported system language, else English", () => {
    expect(resolveLocale("system", ["de-DE", "fr-CA", "en-US"])).toBe("fr");
    expect(resolveLocale("system", ["ES"])).toBe("es");
    expect(resolveLocale("system", ["de-DE"])).toBe("en");
    expect(resolveLocale("system", [])).toBe("en");
  });
});

describe("locale", () => {
  test("applyLanguage switches t() outside components", async () => {
    const { applyLanguage, t } = await import("./locale");
    applyLanguage("fr");
    expect(t("language.label")).toBe("Langue");
    applyLanguage("en");
    expect(t("language.label")).toBe("Language");
  });
});
