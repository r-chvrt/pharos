// Dependency-free i18n: typed dictionaries, `{name}` interpolation, plurals.
import { fr } from "./i18n/fr";
import { en } from "./i18n/en";
import { es } from "./i18n/es";
import { de } from "./i18n/de";
import { ptBR } from "./i18n/pt-BR";
import { it } from "./i18n/it";
import { nl } from "./i18n/nl";
import type { Language } from "./types";

export type Locale = Exclude<Language, "system">;
export const LOCALES: readonly Locale[] = ["fr", "en", "es", "de", "pt-BR", "it", "nl"];

type Messages<T> = { [K in keyof T]: T[K] extends string ? string : Messages<T[K]> };
type Leaves<T, P extends string = ""> = {
  [K in keyof T & string]: T[K] extends string ? `${P}${K}` : Leaves<T[K], `${P}${K}.`>;
}[keyof T & string];
type PluralKeys<T, P extends string = ""> = {
  [K in keyof T & string]: T[K] extends string
    ? never
    : T[K] extends { one: string; other: string }
      ? `${P}${K}`
      : PluralKeys<T[K], `${P}${K}.`>;
}[keyof T & string];

export type Dictionary = Messages<typeof fr>;
export type MessageKey = Leaves<Dictionary>;
export type PluralKey = PluralKeys<Dictionary>;
export type Params = Record<string, string | number>;

export const DICTIONARIES: Record<Locale, Dictionary> = { fr, en, es, de, "pt-BR": ptBR, it, nl };
const INTL_LOCALES: Record<Locale, string> = {
  fr: "fr-FR",
  en: "en-US",
  es: "es-ES",
  de: "de-DE",
  "pt-BR": "pt-BR",
  it: "it-IT",
  nl: "nl-NL",
};

/** Picks the interface locale: the saved choice, else the first supported OS language, else English. */
export function resolveLocale(language: Language, systemLanguages: readonly string[]): Locale {
  if (language !== "system") return language;
  for (const tag of systemLanguages) {
    const base = tag.split(/[-_]/, 1)[0].toLowerCase();
    if (base === "pt") return "pt-BR";
    if ((LOCALES as readonly string[]).includes(base)) return base as Locale;
  }
  return "en";
}

/** BCP 47 tag for Intl (dates, numbers). */
export function intlLocale(locale: Locale): string {
  return INTL_LOCALES[locale];
}

function lookup(dict: unknown, key: string): string | undefined {
  let node: unknown = dict;
  for (const part of key.split(".")) {
    if (typeof node !== "object" || node === null) return undefined;
    node = (node as Record<string, unknown>)[part];
  }
  return typeof node === "string" ? node : undefined;
}

function interpolate(text: string, params?: Params): string {
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) =>
    Object.hasOwn(params, name) ? String(params[name]) : whole,
  );
}

/** Text for `key` in `locale`, falling back to English, then French, then the key itself. */
export function translate(locale: Locale, key: MessageKey, params?: Params): string {
  const text =
    lookup(DICTIONARIES[locale], key) ?? lookup(en, key) ?? lookup(fr, key) ?? key;
  return interpolate(text, params);
}

/** Plural text: `{count}` is available in the message. */
export function translatePlural(
  locale: Locale,
  key: PluralKey,
  count: number,
  params?: Params,
): string {
  // Brazilian Portuguese uses the plural for an explicit zero count in the UI.
  const category = new Intl.PluralRules(intlLocale(locale)).select(count);
  const singular = category === "one" && !(locale === "pt-BR" && count === 0);
  const form = singular ? "one" : "other";
  return translate(locale, `${key}.${form}` as MessageKey, { count, ...params });
}

/** Dotted keys of a dictionary, for coverage tests. */
export function dictionaryKeys(dict: unknown, prefix = ""): string[] {
  if (typeof dict !== "object" || dict === null) return [];
  return Object.entries(dict).flatMap(([name, value]) =>
    typeof value === "string" ? [`${prefix}${name}`] : dictionaryKeys(value, `${prefix}${name}.`),
  );
}

export { fr, en, es };
