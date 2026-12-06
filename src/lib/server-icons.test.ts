import { describe, expect, test } from "bun:test";
import { parseServerIcons, serverInitials, withServerIcon } from "./server-icons";

describe("server icons", () => {
  test("only known icons survive parsing", () => {
    expect(parseServerIcons({ a: "🏠", b: "<img>", c: 3, "": "🐳" })).toEqual({ a: "🏠" });
    expect(parseServerIcons(null)).toEqual({});
    expect(parseServerIcons(["🏠"])).toEqual({});
  });

  test("setting then clearing an icon keeps the other servers", () => {
    const icons = withServerIcon({ a: "🏠" }, "b", "🐳");
    expect(icons).toEqual({ a: "🏠", b: "🐳" });
    expect(withServerIcon(icons, "a", null)).toEqual({ b: "🐳" });
  });

  test("initials come from the label, two letters at most", () => {
    expect(serverInitials("arcturus")).toBe("AR");
    expect(serverInitials("Zephyr Online")).toBe("ZO");
    expect(serverInitials("  hélios ")).toBe("HÉ");
    expect(serverInitials("")).toBe("?");
  });
});
