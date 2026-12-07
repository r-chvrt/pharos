// Reactive interface language: templates calling t() re-render when it changes.
import {
  intlLocale,
  resolveLocale,
  translate,
  translatePlural,
  type Locale,
  type MessageKey,
  type Params,
  type PluralKey,
} from "./i18n";
import type { Language } from "./types";

const systemLanguages = (): readonly string[] =>
  typeof navigator === "undefined" ? [] : navigator.languages;

const current = $state<{ locale: Locale }>({ locale: resolveLocale("system", systemLanguages()) });

export function applyLanguage(language: Language): void {
  current.locale = resolveLocale(language, systemLanguages());
  if (typeof document !== "undefined") document.documentElement.lang = current.locale;
}

export function locale(): Locale {
  return current.locale;
}

/** BCP 47 tag of the current locale, for toLocale*String and Intl formatters. */
export function dateLocale(): string {
  return intlLocale(current.locale);
}

export function t(key: MessageKey, params?: Params): string {
  return translate(current.locale, key, params);
}

export function tn(key: PluralKey, count: number, params?: Params): string {
  return translatePlural(current.locale, key, count, params);
}
