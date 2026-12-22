/** Share of the first pane, in percent: neither pane can be squeezed away. */
export function clampShare(share: number): number {
  return Number.isFinite(share) ? Math.min(80, Math.max(20, share)) : 50;
}
