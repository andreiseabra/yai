import { type Lang, messages } from "./i18n";
import type { PermissionMode } from "./protocol";

export function modes(lang: Lang): { value: PermissionMode; label: string; hint: string }[] {
  const t = messages[lang];
  return [
    { value: "plan", label: t.modePlan, hint: t.modePlanHint },
    { value: "manual", label: t.modeManual, hint: t.modeManualHint },
    { value: "accept_edits", label: t.modeAcceptEdits, hint: t.modeAcceptEditsHint },
    { value: "auto", label: t.modeAuto, hint: t.modeAutoHint },
    { value: "dont_ask", label: t.modeDontAsk, hint: t.modeDontAskHint },
    { value: "full_access", label: t.modeFullAccess, hint: t.modeFullAccessHint },
  ];
}
