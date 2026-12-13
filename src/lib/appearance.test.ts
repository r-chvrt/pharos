import { describe, expect, test } from "bun:test";
import {
  ACCENT_STORAGE_KEY,
  BACKGROUND_STORAGE_KEY,
  MOTION_STORAGE_KEY,
  STORAGE_KEY,
  createAppearance,
  parseAccentChoice,
  parseBackgroundChoice,
  parseMotionChoice,
  parseThemeChoice,
  resolveMotion,
  resolveTheme,
  type AppearanceEnv,
  type ThemeChoice,
} from "./appearance";

/** One storage shared by several fake windows, like same-origin webviews. */
function desktop(initial?: string) {
  const values = new Map<string, string>(initial ? [[STORAGE_KEY, initial]] : []);
  const windows: ((event: StorageEvent) => void)[] = [];
  return {
    values,
    open(prefersDark = false, broadcast?: AppearanceEnv["broadcast"]) {
      let onScheme = () => {};
      let onStorage: (event: StorageEvent) => void = () => {};
      const media = {
        matches: prefersDark,
        addEventListener: (_: "change", listener: () => void) => (onScheme = listener),
      };
      const root = { dataset: {} as Record<string, string | undefined> };
      const appearance = createAppearance({
        storage: {
          getItem: (key) => values.get(key) ?? null,
          setItem: (key, value) => {
            values.set(key, value);
            // Browsers notify every other window, never the writer.
            for (const other of windows) {
              if (other !== onStorage) other({ key, newValue: value } as StorageEvent);
            }
          },
        },
        media,
        root,
        target: {
          addEventListener: (_: "storage", listener) => {
            onStorage = listener;
            windows.push(listener);
          },
        },
        broadcast,
      });
      return {
        appearance,
        theme: () => root.dataset.theme,
        system(dark: boolean) {
          media.matches = dark;
          onScheme();
        },
      };
    },
  };
}

describe("theme choice", () => {
  test("unknown or missing values mean system", () => {
    expect(parseThemeChoice(null)).toBe("system");
    expect(parseThemeChoice("neon")).toBe("system");
    expect(parseThemeChoice("midnight")).toBe("midnight");
  });

  test("only system follows the OS preference", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("midnight", false)).toBe("midnight");
  });
});

describe("appearance", () => {
  test("is persisted and restored by the next start", () => {
    const pc = desktop();
    pc.open().appearance.set("midnight");
    expect(pc.values.get(STORAGE_KEY)).toBe("midnight");
    const restarted = pc.open();
    expect(restarted.appearance.choice).toBe("midnight");
    expect(restarted.theme()).toBe("midnight");
  });

  test("switches every open window live", () => {
    const pc = desktop();
    const flyout = pc.open();
    const full = pc.open();
    const seen: ThemeChoice[] = [];
    full.appearance.subscribe((choice) => seen.push(choice));

    flyout.appearance.set("dark");

    expect(flyout.theme()).toBe("dark");
    expect(full.theme()).toBe("dark");
    expect(seen).toEqual(["dark"]);
  });

  test("a local choice is broadcast, a received one is applied without echo", () => {
    const sent: ThemeChoice[] = [];
    const window = desktop().open(false, (choice) => sent.push(choice));
    window.appearance.set("light");
    window.appearance.receive("midnight");
    expect(sent).toEqual(["light"]);
    expect(window.theme()).toBe("midnight");
  });

  test("system follows the OS while explicit themes ignore it", () => {
    const window = desktop().open(false);
    expect(window.theme()).toBe("light");
    window.system(true);
    expect(window.theme()).toBe("dark");
    window.appearance.set("light");
    window.system(true);
    expect(window.theme()).toBe("light");
  });

  test("motion, accent and background persist, sync across windows and follow prefers-reduced-motion", () => {
    expect(parseMotionChoice("bad")).toBe("system");
    expect(parseAccentChoice("neon")).toBe("blue");
    expect(parseBackgroundChoice("photo")).toBe("solid");
    expect(resolveMotion("system", true)).toBe("off");
    expect(resolveMotion("system", false)).toBe("on");
    expect(resolveMotion("on", true)).toBe("on");
    expect(resolveMotion("off", false)).toBe("off");

    const values = new Map<string, string>();
    let onMotion = () => {};
    const motionMedia = {
      matches: true,
      addEventListener: (_: "change", listener: () => void) => (onMotion = listener),
    };
    const root = { dataset: {} as Record<string, string | undefined> };
    const sent: string[] = [];
    const app = createAppearance({
      storage: {
        getItem: (k) => values.get(k) ?? null,
        setItem: (k, v) => values.set(k, v),
      },
      media: { matches: false, addEventListener: () => {} },
      motionMedia,
      root,
      target: { addEventListener: () => {} },
      broadcastMotion: (v) => sent.push(`motion:${v}`),
      broadcastAccent: (v) => sent.push(`accent:${v}`),
      broadcastBackground: (v) => sent.push(`bg:${v}`),
    });

    // System respects prefers-reduced-motion: true -> off
    expect(root.dataset.motion).toBe("off");
    expect(root.dataset.accent).toBe("blue");
    expect(root.dataset.bg).toBe("solid");

    motionMedia.matches = false;
    onMotion();
    expect(root.dataset.motion).toBe("on");

    app.setMotion("off");
    app.setAccent("emerald");
    app.setBackground("pattern");
    expect(values.get(MOTION_STORAGE_KEY)).toBe("off");
    expect(values.get(ACCENT_STORAGE_KEY)).toBe("emerald");
    expect(values.get(BACKGROUND_STORAGE_KEY)).toBe("pattern");
    expect(root.dataset.motion).toBe("off");
    expect(root.dataset.accent).toBe("emerald");
    expect(root.dataset.bg).toBe("pattern");
    expect(sent).toEqual(["motion:off", "accent:emerald", "bg:pattern"]);

    app.receiveMotion("on");
    app.receiveAccent("violet");
    app.receiveBackground("gradient");
    expect(root.dataset.motion).toBe("on");
    expect(root.dataset.accent).toBe("violet");
    expect(root.dataset.bg).toBe("gradient");
    expect(sent).toHaveLength(3);
  });
});
