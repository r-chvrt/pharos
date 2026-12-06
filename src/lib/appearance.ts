// Theme choice shared by every Pharos window. The windows have the same origin, so localStorage
// persists it for all of them; changes are pushed live through `storage` and a Tauri event.
import { emit, listen } from "@tauri-apps/api/event";
import { isTauriRuntime } from "./backend";

export const THEME_CHOICES = ["system", "light", "dark", "midnight"] as const;
export type ThemeChoice = (typeof THEME_CHOICES)[number];
export type Theme = Exclude<ThemeChoice, "system">;

export const STORAGE_KEY = "pharos.theme";
const THEME_EVENT = "pharos://theme";

export function parseThemeChoice(value: unknown): ThemeChoice {
  return THEME_CHOICES.find((choice) => choice === value) ?? "system";
}

export function resolveTheme(choice: ThemeChoice, prefersDark: boolean): Theme {
  if (choice !== "system") return choice;
  return prefersDark ? "dark" : "light";
}

export interface AppearanceEnv {
  storage: Pick<Storage, "getItem" | "setItem">;
  media: { readonly matches: boolean; addEventListener(type: "change", listener: () => void): void };
  root: { dataset: Record<string, string | undefined> };
  target: { addEventListener(type: "storage", listener: (event: StorageEvent) => void): void };
  /** Tells the other windows; `storage` events alone are only relied on in a plain browser. */
  broadcast?: (choice: ThemeChoice) => void;
}

export interface Appearance {
  readonly choice: ThemeChoice;
  /** A choice made in this window: persisted, applied and broadcast. */
  set(choice: ThemeChoice): void;
  /** A choice made in another window: applied only. */
  receive(choice: ThemeChoice): void;
  subscribe(listener: (choice: ThemeChoice) => void): () => void;
}

export function createAppearance(env: AppearanceEnv): Appearance {
  const listeners = new Set<(choice: ThemeChoice) => void>();
  let choice = parseThemeChoice(env.storage.getItem(STORAGE_KEY));

  const paint = () => {
    env.root.dataset.theme = resolveTheme(choice, env.media.matches);
  };
  const receive = (next: ThemeChoice) => {
    choice = next;
    paint();
    for (const listener of listeners) listener(choice);
  };

  env.media.addEventListener("change", paint);
  env.target.addEventListener("storage", (event) => {
    if (event.key === STORAGE_KEY) receive(parseThemeChoice(event.newValue));
  });
  paint();

  return {
    get choice() {
      return choice;
    },
    set(next) {
      env.storage.setItem(STORAGE_KEY, next);
      receive(next);
      env.broadcast?.(next);
    },
    receive,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

let instance: Appearance | null = null;

/** The appearance of this window; the first call applies the stored theme. */
export function appearance(): Appearance {
  if (instance) return instance;
  const tauri = isTauriRuntime();
  const created = createAppearance({
    storage: window.localStorage,
    media: window.matchMedia("(prefers-color-scheme: dark)"),
    root: document.documentElement,
    target: window,
    broadcast: tauri ? (choice) => void emit(THEME_EVENT, choice) : undefined,
  });
  if (tauri) {
    void listen(THEME_EVENT, (event) => created.receive(parseThemeChoice(event.payload)));
  }
  instance = created;
  return created;
}
