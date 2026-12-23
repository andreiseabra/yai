import { type Lang, messages } from "../i18n";
import { bytes } from "../models/format";
import type { ToolCall } from "../protocol";
import type { Summary } from "../summary";

/** The approval card's title for the calls a person can be told in words. */
export function headline(lang: Lang, { name }: ToolCall, call: Summary): string | undefined {
  const t = messages[lang];
  if (name === "run_command" && call.command !== undefined) return t.runCommand;
  if (call.target === undefined) return;
  if (name === "write_file" && call.lines !== undefined)
    return `${t.writeFile} ${call.target} · ${t.fileSize.replace("{lines}", String(call.lines)).replace("{size}", bytes(call.bytes ?? 0, lang))}`;
  if (name === "edit_file")
    return `${t.editFile} ${call.target} · ${t.editSize.replace("{removed}", String(call.removed)).replace("{added}", String(call.added))}`;
}
