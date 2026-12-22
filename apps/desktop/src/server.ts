import { type Lang, messages } from "../../../packages/ui/src/i18n";

/** What the Rust side says about the server. It never includes its address or token. */
export type ServerStatus = {
  state: "starting" | "loading" | "ready" | "model_unavailable" | "failed" | "lost";
  lang: Lang;
  detail?: string;
  /** The model's display name and window in tokens. */
  model?: string;
  context?: number;
};

type Indicator = { label: string; tone: "neutral" | "success" | "danger"; detail?: string };

export function indicator({ state, lang, detail }: ServerStatus): Indicator {
  const t = messages[lang];
  const [label, tone] = (
    {
      starting: [t.serverStarting, "neutral"],
      loading: [t.serverLoading, "neutral"],
      ready: [t.serverReady, "success"],
      model_unavailable: [t.serverNoModel, "neutral"],
      failed: [t.serverFailed, "danger"],
      lost: [t.serverLost, "danger"],
    } as const
  )[state];
  return { label, tone, detail };
}
