/**
 * The terminal's colours, all from the tokens. Blue, magenta and cyan have no
 * token yet (`design-system/LACUNAS.md`): xterm's own stay.
 */
export function terminalTheme(token: (name: string) => string) {
  const text = token("--color-text-default");
  const muted = token("--color-text-muted");
  const danger = token("--color-status-danger");
  const success = token("--color-status-success");
  const accent = token("--color-accent-text");
  return {
    background: token("--color-bg-surface"),
    foreground: text,
    cursor: token("--color-accent-default"),
    cursorAccent: token("--color-text-on-accent"),
    selectionBackground: token("--color-border-strong"),
    black: token("--color-border-strong"),
    brightBlack: muted,
    red: danger,
    brightRed: danger,
    green: success,
    brightGreen: success,
    yellow: accent,
    brightYellow: accent,
    white: muted,
    brightWhite: text,
  };
}
