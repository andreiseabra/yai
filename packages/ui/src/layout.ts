/** Widths the script needs; a test keeps them equal to the design tokens. */
export const SIZES = { rail: 48, sidebar: 240, "chat-min": 360, popover: 288 };

const beside = SIZES.rail + SIZES.sidebar + SIZES["chat-min"];

/** A window that cannot hold the chat and the narrowest panel. A width of 0 is not measured yet. */
export function panelCovers(window: number): boolean {
  return window > 0 && window < beside + SIZES.popover;
}

/** Whether dragging asks for so much that the chat goes: past the widest panel, and a bit more. */
export function pastLimit(panel: number, window: number): boolean {
  return panel > window - beside + SIZES.rail;
}

export function sidebarFits(window: number): boolean {
  return window === 0 || window >= beside;
}
