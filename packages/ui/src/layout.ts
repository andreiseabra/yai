/** Widths the script needs; a test keeps them equal to the design tokens. */
export const SIZES = { rail: 48, sidebar: 240, "chat-min": 360, popover: 288 };

/** Whether the chat cannot stay usable beside the sidebar (and the panel, when open). */
export function tooNarrow(width: number, panel: boolean): boolean {
  const beside = SIZES.rail + SIZES.sidebar + (panel ? SIZES.popover : 0);
  return width > 0 && width < beside + SIZES["chat-min"];
}
