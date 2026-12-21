import { describe, expect, test } from "bun:test";
import {
  STORAGE_KEY,
  createTypography,
  parseFontChoice,
  parseSizeChoice,
  type TypographyChoice,
  type TypographyEnv,
} from "./typography";

/** One storage shared by several fake windows, like same-origin webviews. */
function desktop() {
  const values = new Map<string, string>();
  const windows: ((event: StorageEvent) => void)[] = [];
  return {
    values,
    open(broadcast?: TypographyEnv["broadcast"]) {
      let onStorage: (event: StorageEvent) => void = () => {};
      const root = { dataset: {} as Record<string, string | undefined> };
      const typography = createTypography({
        storage: {
          getItem: (key) => values.get(key) ?? null,
          setItem: (key, value) => {
            values.set(key, value);
            for (const other of windows) {
              if (other !== onStorage) other({ key, newValue: value } as StorageEvent);
            }
          },
        },
        root,
        target: {
          addEventListener: (_: "storage", listener) => {
            onStorage = listener;
            windows.push(listener);
          },
        },
        broadcast,
      });
      return { typography, root };
    },
  };
}

describe("typography choices", () => {
  test("unknown or missing values mean Inter Tight and the normal size", () => {
    expect(parseFontChoice(null)).toBe("inter-tight");
    expect(parseFontChoice("comic")).toBe("inter-tight")
    expect(parseFontChoice("manrope")).toBe("manrope");
    expect(parseFontChoice("inter")).toBe("inter");
    expect(parseSizeChoice(null)).toBe("normal");
    expect(parseSizeChoice("huge")).toBe("normal");
    expect(parseSizeChoice("xlarge")).toBe("xlarge");
  });
});

describe("typography", () => {
  test("is persisted and restored by the next start", () => {
    const pc = desktop();
    const first = pc.open();
    first.typography.setFont("inter");
    first.typography.setSize("large");
    expect(JSON.parse(pc.values.get(STORAGE_KEY)!)).toEqual({ font: "inter", size: "large" });
    const restarted = pc.open();
    expect(restarted.typography.font).toBe("inter");
    expect(restarted.typography.size).toBe("large");
    expect(restarted.root.dataset.font).toBe("inter");
    expect(restarted.root.dataset.fontSize).toBe("large");
  });

  test("switches every open window live", () => {
    const pc = desktop();
    const flyout = pc.open();
    const full = pc.open();
    const seen: TypographyChoice[] = [];
    full.typography.subscribe((choice) => seen.push(choice));

    flyout.typography.setSize("compact");

    expect(flyout.root.dataset.fontSize).toBe("compact");
    expect(full.root.dataset.fontSize).toBe("compact");
    expect(seen).toEqual([{ font: "inter-tight", size: "compact" }]);
  });

  test("a local choice is broadcast, a received one is applied without echo", () => {
    const sent: TypographyChoice[] = [];
    const window = desktop().open((choice) => sent.push(choice));
    window.typography.setFont("system");
    window.typography.receive({ font: "inter", size: "xlarge" });
    expect(sent).toEqual([{ font: "system", size: "normal" }]);
    expect(window.root.dataset.font).toBe("inter");
    expect(window.root.dataset.fontSize).toBe("xlarge");
  });
});
