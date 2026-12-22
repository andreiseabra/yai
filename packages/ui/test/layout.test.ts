import { describe, expect, it } from "vitest";
import tokens from "../../../design-system/tokens/primitivos/dimensao.tokens.json";
import { panelCovers, pastLimit, SIZES, sidebarFits } from "../src/layout";

describe("when the chat would be too small", () => {
  it("lets the panel cover it, in a window that cannot hold both", () => {
    expect(panelCovers(935)).toBe(true);
    expect(panelCovers(936)).toBe(false);
    // Not measured yet, as on the server.
    expect(panelCovers(0)).toBe(false);
  });

  it("lets the panel be dragged over it, past a little resistance", () => {
    // At 1400 the panel may take 752 and leave the chat its minimum.
    expect(pastLimit(752, 1400)).toBe(false);
    expect(pastLimit(800, 1400)).toBe(false);
    expect(pastLimit(801, 1400)).toBe(true);
  });

  it("drops the sidebar only when the chat alone would not fit beside it", () => {
    expect(sidebarFits(647)).toBe(false);
    expect(sidebarFits(648)).toBe(true);
    expect(sidebarFits(0)).toBe(true);
  });

  it("uses the same sizes as the stylesheet", () => {
    for (const [name, value] of Object.entries(SIZES)) {
      const token = tokens.size[name as keyof typeof SIZES];
      expect(token.$value, name).toEqual({ value, unit: "px" });
    }
  });
});
