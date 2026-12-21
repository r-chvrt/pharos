// Font family and text size shared by every Pharos window. Same-origin windows share
// localStorage; changes are pushed live through `storage` and a Tauri event.
import { emit, listen } from "@tauri-apps/api/event";
import { isTauriRuntime } from "./backend";

export const FONT_CHOICES = ["inter-tight", "manrope", "inter", "system"] as const;
export type FontChoice = (typeof FONT_CHOICES)[number];

export const SIZE_CHOICES = ["compact", "normal", "large", "xlarge"] as const;
export type SizeChoice = (typeof SIZE_CHOICES)[number];

export const STORAGE_KEY = "pharos.typography";
const TYPOGRAPHY_EVENT = "pharos://typography";

export function parseFontChoice(value: unknown): FontChoice {
  return FONT_CHOICES.find((choice) => choice === value) ?? "inter-tight";
}

export function parseSizeChoice(value: unknown): SizeChoice {
  return SIZE_CHOICES.find((choice) => choice === value) ?? "normal";
}

export interface TypographyChoice {
  font: FontChoice;
  size: SizeChoice;
}

export interface TypographyEnv {
  storage: Pick<Storage, "getItem" | "setItem">;
  root: { dataset: Record<string, string | undefined> };
  target: { addEventListener(type: "storage", listener: (event: StorageEvent) => void): void };
  /** Tells the other windows; `storage` events alone are only relied on in a plain browser. */
  broadcast?: (choice: TypographyChoice) => void;
}

export interface Typography {
  readonly font: FontChoice;
  readonly size: SizeChoice;
  /** A choice made in this window: persisted, applied and broadcast. */
  setFont(font: FontChoice): void;
  setSize(size: SizeChoice): void;
  /** A choice made in another window: applied only. */
  receive(choice: TypographyChoice): void;
  subscribe(listener: (choice: TypographyChoice) => void): () => void;
}

function readChoice(raw: string | null): TypographyChoice {
  try {
    const parsed = JSON.parse(raw ?? "") as Partial<TypographyChoice>;
    return { font: parseFontChoice(parsed.font), size: parseSizeChoice(parsed.size) };
  } catch {
    return { font: "inter-tight", size: "normal" };
  }
}

export function createTypography(env: TypographyEnv): Typography {
  const listeners = new Set<(choice: TypographyChoice) => void>();
  const stored = readChoice(env.storage.getItem(STORAGE_KEY));
  let font = stored.font;
  let size = stored.size;

  const paint = () => {
    env.root.dataset.font = font;
    env.root.dataset.fontSize = size;
  };
  const current = (): TypographyChoice => ({ font, size });
  const receive = (next: TypographyChoice) => {
    font = parseFontChoice(next.font);
    size = parseSizeChoice(next.size);
    paint();
    for (const listener of listeners) listener(current());
  };
  const set = (next: TypographyChoice) => {
    // One key, so the other windows repaint once.
    env.storage.setItem(STORAGE_KEY, JSON.stringify(next));
    receive(next);
    env.broadcast?.(current());
  };

  env.target.addEventListener("storage", (event) => {
    if (event.key === STORAGE_KEY) receive(readChoice(event.newValue));
  });
  paint();

  return {
    get font() {
      return font;
    },
    get size() {
      return size;
    },
    setFont(next) {
      set({ font: next, size });
    },
    setSize(next) {
      set({ font, size: next });
    },
    receive,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

let instance: Typography | null = null;

/** The typography of this window; the first call applies the stored choices. */
export function typography(): Typography {
  if (instance) return instance;
  const tauri = isTauriRuntime();
  const created = createTypography({
    storage: window.localStorage,
    root: document.documentElement,
    target: window,
    broadcast: tauri ? (choice) => void emit(TYPOGRAPHY_EVENT, choice) : undefined,
  });
  if (tauri) {
    void listen(TYPOGRAPHY_EVENT, (event) => {
      const payload = event.payload as Partial<TypographyChoice> | null;
      created.receive({
        font: parseFontChoice(payload?.font),
        size: parseSizeChoice(payload?.size),
      });
    });
  }
  instance = created;
  return created;
}
