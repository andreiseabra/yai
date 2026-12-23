import { invoke } from "@tauri-apps/api/core";
import type { OnboardingIO } from "../../../packages/ui/src/onboarding/controller.svelte";

/** The first-run guide, kept in the user's settings by the Rust side. */
export const onboarding: OnboardingIO = {
  done: () => invoke("onboarding_done"),
  finish: () => invoke("onboarding_finish"),
  setLanguage: (language) => invoke("set_language", { language }),
};
