/** A plain Enter. WebKit reports the one that ends a composition as key code 229. */
export function isSendKey(event: KeyboardEvent): boolean {
  return event.key === "Enter" && !event.shiftKey && !event.isComposing && event.keyCode !== 229;
}

/** The text to send for a key press in the message box, or null to do nothing. */
export function submission(event: KeyboardEvent, text: string): string | null {
  // Enter while an input method is composing confirms the word, not the message.
  if (!isSendKey(event)) return null;
  return text.trim() || null;
}

/** Whether a key puts the suggested next prompt into the box. It never sends it. */
export function acceptsSuggestion(event: KeyboardEvent, text: string, suggestion: string): boolean {
  if (text !== "" || suggestion === "" || event.shiftKey || event.isComposing) return false;
  if (event.ctrlKey || event.metaKey || event.altKey) return false;
  return event.key === "Tab" || event.key === "ArrowRight";
}

/** The second click of a double click: what it lands on may have just changed. */
export function repeatedClick(event: { detail: number }): boolean {
  return event.detail > 1;
}
