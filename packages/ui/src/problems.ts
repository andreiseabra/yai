/** An error said so that it helps: from its code, else from what the message is known to say. */
import { visible } from "./approval";
import { type Lang, messages } from "./i18n";

export type Problem = { code?: string; message?: string };

type Key = keyof (typeof messages)["en"];

const CODES: Record<string, Key> = {
  busy: "errorBusy",
  in_use: "errorInUse",
  unknown_session: "errorSessionGone",
  unavailable: "errorUnavailable",
  unknown_workspace: "errorWorkspace",
  workspace: "errorWorkspace",
  unknown_attachment: "errorAttachmentUnknown",
  attachments_too_large: "errorAttachmentsTooLarge",
  model_loading: "errorModelLoading",
  attach_binary: "errorAttachBinary",
  attach_too_large: "errorAttachTooLarge",
  attach_unreadable: "errorAttachUnreadable",
  attach_too_many: "errorAttachTooMany",
  binary: "errorBinary",
  not_utf8: "errorNotUtf8",
  too_large: "errorTooLarge",
  not_found: "errorNotFound",
  outside: "errorOutside",
  private: "errorPrivate",
  protected: "errorProtected",
  read_only: "errorReadOnly",
  no_such_approval: "errorApprovalGone",
  no_such_question: "errorQuestionGone",
  policy: "errorPolicy",
  queued_files_lost: "errorQueuedFiles",
  repeating_call: "errorRepeating",
  model_unreachable: "errorModelServer",
  model_error: "errorModelServer",
  invalid_tool_call: "errorBadCall",
  output_too_long: "answerTruncated",
  unanswered: "errorUnanswered",
  interrupted: "interrupted",
  too_many_terminals: "terminalTooMany",
  installed: "errorInstalled",
  changed: "errorChanged",
  expired: "errorExpired",
  unseen: "errorUnseen",
  step_limit: "errorSteps",
  context_full: "errorContextFull",
  server_failed: "serverFailed",
  server_lost: "serverLost",
  download_failed: "errorDownload",
  calibration_failed: "errorCalibration",
  unknown_action: "errorUnknownAction",
  nothing_to_undo: "errorNothingToUndo",
};

const SAID: [RegExp, Key][] = [
  [/stopped after \d+ steps/, "errorSteps"],
  [/kept repeating the same call/, "errorRepeating"],
  [/context.*(exceed|full|too (long|large))|exceed.*context/i, "errorContextFull"],
  [/could not reach the model server|model server is not available/, "errorModelServer"],
  [/answer was cut off/, "answerTruncated"],
  [/arguments that are not a JSON object/, "errorBadCall"],
  [/full access is turned off/, "errorPolicy"],
  [/no model installed/, "errorNoModel"],
  [/llama-server was not found/, "runtimeMissing"],
  [/the model (failed|server)/, "errorModelServer"],
];

export function problem(lang: Lang, { code, message = "" }: Problem): { text: string; detail?: string } {
  const t = messages[lang];
  const steps = /stopped after (\d+) steps/.exec(message)?.[1];
  const key = CODES[code ?? ""] ?? SAID.find(([pattern]) => pattern.test(message))?.[1];
  if (key) {
    // What failed outside the app says why.
    const why = code === "download_failed" || code === "calibration_failed" ? visible(message) : "";
    return { text: String(t[key]).replace("{count}", steps ?? ""), ...(why && { detail: why }) };
  }
  // Unknown: what was said goes along, as plain visible text.
  return { text: t.errorOther, ...(message && { detail: visible(message).slice(0, 300) }) };
}
