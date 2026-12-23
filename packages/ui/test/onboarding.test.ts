import { describe, expect, it } from "vitest";
import { Models, type ModelsIO } from "../src/models/controller.svelte";
import { Onboarding, type OnboardingIO, steps } from "../src/onboarding/controller.svelte";
import type { Lang } from "../src/i18n";

function fake(done: boolean) {
  const calls: string[] = [];
  const io: OnboardingIO = {
    done: () => Promise.resolve(done),
    finish: () => {
      calls.push("finish");
      return Promise.resolve();
    },
    setLanguage: (lang: Lang) => {
      calls.push(lang);
      return Promise.resolve();
    },
  };
  return { calls, onboarding: new Onboarding(io, new Models({} as ModelsIO)) };
}

describe("onboarding", () => {
  it("opens on the first run only, and again when asked", async () => {
    const first = fake(false).onboarding;
    await first.start();
    expect(first.open).toBe(true);

    const later = fake(true).onboarding;
    await later.start();
    expect(later.open).toBe(false);
    later.reopen();
    expect([later.open, later.step]).toEqual([true, "welcome"]);
  });

  it("remembers that it was skipped, and downloads nothing by itself", async () => {
    // A `Models` with no IO would throw if anything were asked of it.
    const { onboarding, calls } = fake(false);
    await onboarding.start();
    for (const _ of steps) onboarding.next();
    expect(onboarding.step).toBe("tour");
    onboarding.back();
    expect(onboarding.step).toBe("download");
    await onboarding.finish();
    expect(onboarding.open).toBe(false);
    expect(calls).toEqual(["finish"]);
  });

  it("closes even when it could not be remembered", async () => {
    const onboarding = new Onboarding(
      {
        done: () => Promise.reject(new Error("no")),
        finish: () => Promise.reject(new Error("read-only")),
        setLanguage: () => Promise.resolve(),
      },
      new Models({} as ModelsIO),
    );
    await onboarding.start();
    expect(onboarding.open).toBe(false);
    onboarding.reopen();
    await onboarding.finish();
    expect(onboarding.open).toBe(false);
  });
});
