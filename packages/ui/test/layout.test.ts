import { describe, expect, it } from "vitest";
import tokens from "../../../design-system/tokens/primitivos/dimensao.tokens.json";
import { SIZES, tooNarrow } from "../src/layout";

describe("narrow windows", () => {
  it("lets the chat take the screen when it would not be usable beside the rest", () => {
    expect(tooNarrow(647, false)).toBe(true);
    expect(tooNarrow(648, false)).toBe(false);
    expect(tooNarrow(935, true)).toBe(true);
    expect(tooNarrow(936, true)).toBe(false);
    // Not measured yet, as on the server.
    expect(tooNarrow(0, true)).toBe(false);
  });

  it("uses the same sizes as the stylesheet", () => {
    for (const [name, value] of Object.entries(SIZES)) {
      const token = tokens.size[name as keyof typeof SIZES];
      expect(token.$value, name).toEqual({ value, unit: "px" });
    }
  });
});
