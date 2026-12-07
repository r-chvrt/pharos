// Appearance preferences (theme, motion, accent color, background) shared by every Pharos window.
// Same-origin windows share localStorage; changes are pushed live through `storage` and Tauri events.
import { emit, listen } from "@tauri-apps/api/event";
import { isTauriRuntime } from "./backend";

export const THEME_CHOICES = ["system", "light", "dark", "midnight"] as const;
export type ThemeChoice = (typeof THEME_CHOICES)[number];
export type Theme = Exclude<ThemeChoice, "system">;

export const MOTION_CHOICES = ["system", "on", "off"] as const;
export type MotionChoice = (typeof MOTION_CHOICES)[number];
export type MotionState = Exclude<MotionChoice, "system">;

export const ACCENT_CHOICES = ["blue", "emerald", "violet", "amber", "rose", "slate"] as const;
export type AccentChoice = (typeof ACCENT_CHOICES)[number];

export const BACKGROUND_CHOICES = ["solid", "gradient", "pattern"] as const;
export type BackgroundChoice = (typeof BACKGROUND_CHOICES)[number];

export const STORAGE_KEY = "pharos.theme";
export const MOTION_STORAGE_KEY = "pharos.motion";
export const ACCENT_STORAGE_KEY = "pharos.accent";
export const BACKGROUND_STORAGE_KEY = "pharos.background";

const THEME_EVENT = "pharos://theme";
const MOTION_EVENT = "pharos://motion";
const ACCENT_EVENT = "pharos://accent";
const BACKGROUND_EVENT = "pharos://background";

export function parseThemeChoice(value: unknown): ThemeChoice {
  return THEME_CHOICES.find((choice) => choice === value) ?? "system";
}

export function resolveTheme(choice: ThemeChoice, prefersDark: boolean): Theme {
  if (choice !== "system") return choice;
  return prefersDark ? "dark" : "light";
}

export function parseMotionChoice(value: unknown): MotionChoice {
  return MOTION_CHOICES.find((choice) => choice === value) ?? "system";
}

export function resolveMotion(choice: MotionChoice, prefersReduced: boolean): MotionState {
  if (choice !== "system") return choice;
  return prefersReduced ? "off" : "on";
}

export function parseAccentChoice(value: unknown): AccentChoice {
  return ACCENT_CHOICES.find((choice) => choice === value) ?? "blue";
}

export function parseBackgroundChoice(value: unknown): BackgroundChoice {
  return BACKGROUND_CHOICES.find((choice) => choice === value) ?? "solid";
}

export interface AppearancePrefs {
  theme: ThemeChoice;
  motion: MotionChoice;
  accent: AccentChoice;
  background: BackgroundChoice;
}

export interface MediaQueryLike {
  readonly matches: boolean;
  addEventListener(type: "change", listener: () => void): void;
}

export interface AppearanceEnv {
  storage: Pick<Storage, "getItem" | "setItem">;
  media: MediaQueryLike;
  motionMedia?: MediaQueryLike;
  root: { dataset: Record<string, string | undefined> };
  target: { addEventListener(type: "storage", listener: (event: StorageEvent) => void): void };
  /** Tells the other windows; `storage` events alone are only relied on in a plain browser. */
  broadcast?: (choice: ThemeChoice) => void;
  broadcastMotion?: (choice: MotionChoice) => void;
  broadcastAccent?: (choice: AccentChoice) => void;
  broadcastBackground?: (choice: BackgroundChoice) => void;
}

export interface Appearance {
  readonly choice: ThemeChoice;
  readonly motion: MotionChoice;
  readonly accent: AccentChoice;
  readonly background: BackgroundChoice;
  /** A theme choice made in this window: persisted, applied and broadcast. */
  set(choice: ThemeChoice): void;
  /** A theme choice made in another window: applied only. */
  receive(choice: ThemeChoice): void;
  setMotion(choice: MotionChoice): void;
  receiveMotion(choice: MotionChoice): void;
  setAccent(choice: AccentChoice): void;
  receiveAccent(choice: AccentChoice): void;
  setBackground(choice: BackgroundChoice): void;
  receiveBackground(choice: BackgroundChoice): void;
  subscribe(listener: (choice: ThemeChoice) => void): () => void;
  subscribePrefs(listener: (prefs: AppearancePrefs) => void): () => void;
}

const NO_REDUCED_MOTION: MediaQueryLike = {
  matches: false,
  addEventListener: () => {},
};

export function createAppearance(env: AppearanceEnv): Appearance {
  const themeListeners = new Set<(choice: ThemeChoice) => void>();
  const prefListeners = new Set<(prefs: AppearancePrefs) => void>();
  const motionMedia = env.motionMedia ?? NO_REDUCED_MOTION;

  let choice = parseThemeChoice(env.storage.getItem(STORAGE_KEY));
  let motion = parseMotionChoice(env.storage.getItem(MOTION_STORAGE_KEY));
  let accent = parseAccentChoice(env.storage.getItem(ACCENT_STORAGE_KEY));
  let background = parseBackgroundChoice(env.storage.getItem(BACKGROUND_STORAGE_KEY));

  const snapshot = (): AppearancePrefs => ({ theme: choice, motion, accent, background });
  const notifyPrefs = () => {
    const current = snapshot();
    for (const listener of prefListeners) listener(current);
  };

  const paintTheme = () => {
    env.root.dataset.theme = resolveTheme(choice, env.media.matches);
  };
  const paintMotion = () => {
    env.root.dataset.motion = resolveMotion(motion, motionMedia.matches);
  };
  const paintAccent = () => {
    env.root.dataset.accent = accent;
  };
  const paintBackground = () => {
    env.root.dataset.bg = background;
  };

  const receive = (next: ThemeChoice) => {
    choice = parseThemeChoice(next);
    paintTheme();
    for (const listener of themeListeners) listener(choice);
    notifyPrefs();
  };
  const receiveMotion = (next: MotionChoice) => {
    motion = parseMotionChoice(next);
    paintMotion();
    notifyPrefs();
  };
  const receiveAccent = (next: AccentChoice) => {
    accent = parseAccentChoice(next);
    paintAccent();
    notifyPrefs();
  };
  const receiveBackground = (next: BackgroundChoice) => {
    background = parseBackgroundChoice(next);
    paintBackground();
    notifyPrefs();
  };

  env.media.addEventListener("change", paintTheme);
  motionMedia.addEventListener("change", paintMotion);
  env.target.addEventListener("storage", (event) => {
    if (event.key === STORAGE_KEY) receive(parseThemeChoice(event.newValue));
    else if (event.key === MOTION_STORAGE_KEY) receiveMotion(parseMotionChoice(event.newValue));
    else if (event.key === ACCENT_STORAGE_KEY) receiveAccent(parseAccentChoice(event.newValue));
    else if (event.key === BACKGROUND_STORAGE_KEY) receiveBackground(parseBackgroundChoice(event.newValue));
  });

  paintTheme();
  paintMotion();
  paintAccent();
  paintBackground();

  return {
    get choice() {
      return choice;
    },
    get motion() {
      return motion;
    },
    get accent() {
      return accent;
    },
    get background() {
      return background;
    },
    set(next) {
      env.storage.setItem(STORAGE_KEY, next);
      receive(next);
      env.broadcast?.(next);
    },
    receive,
    setMotion(next) {
      env.storage.setItem(MOTION_STORAGE_KEY, next);
      receiveMotion(next);
      env.broadcastMotion?.(next);
    },
    receiveMotion,
    setAccent(next) {
      env.storage.setItem(ACCENT_STORAGE_KEY, next);
      receiveAccent(next);
      env.broadcastAccent?.(next);
    },
    receiveAccent,
    setBackground(next) {
      env.storage.setItem(BACKGROUND_STORAGE_KEY, next);
      receiveBackground(next);
      env.broadcastBackground?.(next);
    },
    receiveBackground,
    subscribe(listener) {
      themeListeners.add(listener);
      return () => themeListeners.delete(listener);
    },
    subscribePrefs(listener) {
      prefListeners.add(listener);
      return () => prefListeners.delete(listener);
    },
  };
}

let instance: Appearance | null = null;

/** The appearance of this window; the first call applies the stored preferences. */
export function appearance(): Appearance {
  if (instance) return instance;
  const tauri = isTauriRuntime();
  const created = createAppearance({
    storage: window.localStorage,
    media: window.matchMedia("(prefers-color-scheme: dark)"),
    motionMedia: window.matchMedia("(prefers-reduced-motion: reduce)"),
    root: document.documentElement,
    target: window,
    broadcast: tauri ? (choice) => void emit(THEME_EVENT, choice) : undefined,
    broadcastMotion: tauri ? (choice) => void emit(MOTION_EVENT, choice) : undefined,
    broadcastAccent: tauri ? (choice) => void emit(ACCENT_EVENT, choice) : undefined,
    broadcastBackground: tauri ? (choice) => void emit(BACKGROUND_EVENT, choice) : undefined,
  });
  if (tauri) {
    void listen(THEME_EVENT, (event) => created.receive(parseThemeChoice(event.payload)));
    void listen(MOTION_EVENT, (event) => created.receiveMotion(parseMotionChoice(event.payload)));
    void listen(ACCENT_EVENT, (event) => created.receiveAccent(parseAccentChoice(event.payload)));
    void listen(BACKGROUND_EVENT, (event) => created.receiveBackground(parseBackgroundChoice(event.payload)));
  }
  instance = created;
  return created;
}
