<!-- The user's shell, drawn by xterm.js. What it prints is not trusted: links do not open, the
  clipboard is never written by the program and its window title is ignored. -->
<script lang="ts">
  import { FitAddon } from "@xterm/addon-fit";
  import { Terminal } from "@xterm/xterm";
  import "@xterm/xterm/css/xterm.css";
  import { untrack } from "svelte";
  import { type Lang, messages } from "../i18n";
  import { clipboardAction, osOf } from "../terminal/keys";
  import { connect, type TerminalIO } from "../terminal/session";
  import { terminalTheme } from "../terminal/theme";

  let { io, workspace, lang = "pt-BR" }: { io: TerminalIO; workspace: number; lang?: Lang } = $props();

  let host = $state<HTMLDivElement>();

  // One shell for the tab's life: opening another folder does not end it.
  $effect(() => {
    const element = host;
    if (!element) return;
    return untrack(() => start(element));
  });

  function start(element: HTMLDivElement) {
    const style = getComputedStyle(element);
    const token = (name: string) => style.getPropertyValue(name).trim();
    const terminal = new Terminal({
      theme: terminalTheme(token),
      fontFamily: token("--font-family-mono"),
      fontSize: parseFloat(style.fontSize),
      minimumContrastRatio: 4.5,
      cursorBlink: !matchMedia("(prefers-reduced-motion: reduce)").matches,
      scrollback: 5000,
      // Links written by programs (OSC 8) lead nowhere.
      linkHandler: { activate: () => {} },
    });
    // Programs may not write the clipboard (OSC 52).
    terminal.parser.registerOscHandler(52, () => true);
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    terminal.open(element);
    terminal.textarea?.setAttribute("aria-label", messages[lang].terminal);

    const os = osOf(navigator.userAgent);
    terminal.attachCustomKeyEventHandler((event) => {
      const action = clipboardAction(event, os, terminal.hasSelection());
      if (!action) return true;
      // A paste is left to the webview, which needs no permission for its own.
      if (action === "copy") {
        event.preventDefault();
        if (terminal.hasSelection()) void navigator.clipboard.writeText(terminal.getSelection());
        terminal.clearSelection();
      }
      return false;
    });

    // A hidden tab has no size: it is measured when shown.
    const resize = () => {
      if (element.clientWidth && element.clientHeight) fit.fit();
    };
    resize();
    const sized = new ResizeObserver(resize);
    sized.observe(element);
    const light = matchMedia("(prefers-color-scheme: light)");
    const recolor = () => (terminal.options.theme = terminalTheme(token));
    light.addEventListener("change", recolor);
    // The bundled font may arrive after the first measure.
    void document.fonts.ready.then(() => {
      terminal.options.fontFamily = token("--font-family-mono");
      resize();
    });

    const t = () => messages[lang];
    const close = connect(terminal, io, workspace, {
      exited: (code) => t().terminalExited.replace("{code}", String(code)),
      failed: (code) => (code === "too_many_terminals" ? t().terminalTooMany : t().terminalFailed),
    });
    terminal.focus();

    return () => {
      sized.disconnect();
      light.removeEventListener("change", recolor);
      close();
      terminal.dispose();
    };
  }
</script>

<div class="terminal-live" bind:this={host}></div>
