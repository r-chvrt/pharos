// Interface language. t() is reactive in components (createSubscriber) and
// stays a plain function elsewhere, so library code and tests can use it.
import { createSubscriber } from "svelte/reactivity";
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
  typeof navigator === "undefined" ? [] : (navigator.languages ?? []);

let current: Locale = resolveLocale("system", systemLanguages());
const listeners = new Set<() => void>();
const track = createSubscriber((update) => {
  listeners.add(update);
  return () => listeners.delete(update);
});

export function applyLanguage(language: Language): void {
  const next = resolveLocale(language, systemLanguages());
  if (typeof document !== "undefined") document.documentElement.lang = next;
  if (next === current) return;
  current = next;
  for (const update of listeners) update();
}

export function locale(): Locale {
  track();
  return current;
}

/** BCP 47 tag of the current locale, for toLocale*String and Intl formatters. */
export function dateLocale(): string {
  return intlLocale(locale());
}

export function t(key: MessageKey, params?: Params): string {
  return translate(locale(), key, params);
}

export function tn(key: PluralKey, count: number, params?: Params): string {
  return translatePlural(locale(), key, count, params);
}

/** True when `key` is a known message: lets callers translate codes coming from the backend. */
export function hasMessage(key: string): boolean {
  return t(key as MessageKey) !== key;
}
