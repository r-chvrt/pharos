import { describe, expect, test } from "bun:test";
import {
  STORAGE_KEY,
  createAppearance,
  parseThemeChoice,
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
});
