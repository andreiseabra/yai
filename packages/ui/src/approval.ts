export type Choice = "once" | "always" | "deny";

/** A bare key: Cmd+1 switches tabs, it does not answer anything. */
export function isShortcut(event: KeyboardEvent): boolean {
  return !(event.metaKey || event.ctrlKey || event.altKey || event.isComposing);
}

/** Control, format, invisible and direction characters can make the screen differ
 * from what runs. Line breaks and tabs stay. */
const DISGUISE = /(?![\n\t])[\p{Cc}\p{Cf}\p{Default_Ignorable_Code_Point}\u2028\u2029]/gu;

export function visible(text: string): string {
  return text.replace(DISGUISE, (c) => {
    const code = c.codePointAt(0)!.toString(16);
    return code.length > 4 ? `\\u{${code}}` : "\\u" + code.padStart(4, "0");
  });
}

/** The answer a key stands for. Enter is left to the focused button on purpose. */
export function approvalChoice(key: string, pattern: string | undefined): Choice | null {
  if (key === "1") return "once";
  if (key === "2") return pattern === undefined ? null : "always";
  if (key === "3" || key === "Escape") return "deny";
  return null;
}

/** What will run, in full: the command of a shell call, else every argument. */
export function command(args: unknown): string {
  const only =
    typeof args === "object" && args !== null && Object.keys(args).length === 1
      ? (args as { command?: unknown }).command
      : undefined;
  return visible(typeof only === "string" ? only : JSON.stringify(args, null, 2));
}
