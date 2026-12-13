import { describe, expect, test } from "bun:test";
import {
  DICTIONARIES,
  dictionaryKeys,
  fr,
  intlLocale,
  LOCALES,
  resolveLocale,
  translate,
  translatePlural,
  type MessageKey,
} from "./i18n";

const PLACEHOLDER = /\{(\w+)\}/g;
const placeholders = (text: string) => [...text.matchAll(PLACEHOLDER)].map((m) => m[1]).sort();

describe("dictionaries", () => {
  const frKeys = dictionaryKeys(fr).sort();
  const keys = frKeys as MessageKey[];

  for (const locale of LOCALES) {
    test(`${locale}: complete, nonempty translations with matching placeholders`, () => {
      expect(dictionaryKeys(DICTIONARIES[locale]).sort()).toEqual(frKeys);
      for (const key of keys) {
        const message = translate(locale, key);
        expect({ key, parameters: placeholders(message) }).toEqual({
          key,
          parameters: placeholders(translate("fr", key)),
        });
        expect(message.trim()).not.toBe("");
      }
    });
  }
});

describe("translate", () => {
  test("interpolates known parameters and leaves unknown ones", () => {
    expect(translate("en", "language.saveFailed", { error: "disk full" })).toBe(
      "Could not save the language: disk full",
    );
    expect(translate("en", "language.saveFailed")).toBe("Could not save the language: {error}");
  });

  test("falls back to the key", () => {
    expect(translate("es", "language.label")).toBe("Idioma");
    expect(translate("fr", "missing.key" as never)).toBe("missing.key");
  });
});

describe("resolveLocale", () => {
  test("keeps an explicit choice", () => {
    expect(resolveLocale("es", ["fr-FR"])).toBe("es");
  });

  test("recognizes regional tags for the new languages", () => {
    expect(resolveLocale("system", ["de-AT"])).toBe("de");
    expect(resolveLocale("system", ["pt-BR"])).toBe("pt-BR");
    expect(resolveLocale("system", ["pt-PT"])).toBe("pt-BR");
    expect(resolveLocale("system", ["it-CH"])).toBe("it");
    expect(resolveLocale("system", ["nl-BE"])).toBe("nl");
    expect(resolveLocale("it", ["en-US"])).toBe("it");
    expect(resolveLocale("pt-BR", ["en-US"])).toBe("pt-BR");
    expect(resolveLocale("nl", ["en-US"])).toBe("nl");
    expect(intlLocale("de")).toBe("de-DE");
    expect(intlLocale("pt-BR")).toBe("pt-BR");
    expect(intlLocale("it")).toBe("it-IT");
    expect(intlLocale("nl")).toBe("nl-NL");
  });

  test("uses plural for zero in pt-BR and singular for 1", () => {
    expect(translatePlural("pt-BR", "flyout.mockWarning", 0)).toBe("Pharos — 0 alertas");
    expect(translatePlural("pt-BR", "flyout.mockWarning", 1)).toBe("Pharos — 1 alerta");
    expect(translatePlural("pt-BR", "flyout.mockWarning", 2)).toBe("Pharos — 2 alertas");
    expect(translatePlural("nl", "flyout.mockWarning", 0)).toBe("Pharos — 0 waarschuwingen");
    expect(translatePlural("nl", "flyout.mockWarning", 1)).toBe("Pharos — 1 waarschuwing");
  });

  test("follows the first supported system language, else English", () => {
    expect(resolveLocale("system", ["ja-JP", "fr-CA", "en-US"])).toBe("fr");
    expect(resolveLocale("system", ["ES"])).toBe("es");
    expect(resolveLocale("system", ["ja-JP"])).toBe("en");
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
