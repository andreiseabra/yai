import { describe, expect, it } from "vitest";
import { Models, type ModelsIO } from "../src/models/controller.svelte";
import type { ModelsOverview } from "../src/protocol";

describe("models", () => {
  it("cancels while another request is still on its way", async () => {
    let cancelled = 0;
    const never = () => new Promise<ModelsOverview>(() => {});
    const models = new Models({
      pull: never,
      cancel: () => {
        cancelled += 1;
        return never();
      },
    } as unknown as ModelsIO);
    void models.pull("a");
    void models.cancel();
    expect(cancelled).toBe(1);
  });
});
