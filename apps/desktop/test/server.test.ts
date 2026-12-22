import { describe, expect, it } from "vitest";
import { indicator } from "../src/server";

describe("indicator", () => {
  it("says each state in both languages", () => {
    expect(indicator({ state: "ready", lang: "pt-BR" })).toMatchObject({
      label: "Servidor pronto",
      tone: "success",
    });
    expect(indicator({ state: "starting", lang: "en" })).toMatchObject({
      label: "Starting server",
      tone: "neutral",
    });
  });

  it("marks what went wrong, with the reason", () => {
    for (const state of ["failed", "lost"] as const) {
      expect(indicator({ state, lang: "en", detail: "why" })).toMatchObject({
        tone: "danger",
        detail: "why",
      });
    }
    expect(indicator({ state: "model_unavailable", lang: "pt-BR" }).tone).toBe("neutral");
    expect(indicator({ state: "loading", lang: "pt-BR" }).label).toBe("Carregando modelo");
  });
});
