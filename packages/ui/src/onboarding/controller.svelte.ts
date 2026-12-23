// The first-run guide: where it is, and whether it was already taken.
import type { Lang } from "../i18n";
import type { Models } from "../models/controller.svelte";

export interface OnboardingIO {
  /** Whether the guide was finished or skipped before. */
  done(): Promise<boolean>;
  finish(): Promise<void>;
  setLanguage(lang: Lang): Promise<void>;
}

export const steps = ["welcome", "machine", "download", "tour"] as const;
export type Step = (typeof steps)[number];

export class Onboarding {
  open = $state(false);
  step = $state<Step>("welcome");
  /** The model picked, by id; empty for the machine's recommended one. */
  chosen = $state("");

  constructor(
    readonly io: OnboardingIO,
    readonly models: Models,
  ) {}

  /** Shows the guide on the first run. Nothing is downloaded or loaded. */
  async start(): Promise<void> {
    // Not knowing is no reason to get in the way: Settings opens it too.
    if (!(await this.io.done().catch(() => true))) this.reopen();
  }

  reopen = (): void => {
    this.step = "welcome";
    this.open = true;
  };

  next(): void {
    this.step = steps[Math.min(steps.indexOf(this.step) + 1, steps.length - 1)]!;
  }

  back(): void {
    this.step = steps[Math.max(steps.indexOf(this.step) - 1, 0)]!;
  }

  /** Finished or skipped: it does not open by itself again. */
  async finish(): Promise<void> {
    this.open = false;
    // If it cannot be written, the guide only shows again next time.
    await this.io.finish().catch(() => {});
  }
}
