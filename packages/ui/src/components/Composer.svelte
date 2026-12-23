<script lang="ts">
  import { type Snippet, untrack } from "svelte";
  import { type Lang, messages, unavailable } from "../i18n";
  import { acceptsSuggestion, isSendKey, sendsSuggestion, submission } from "../submit";
  import Icon from "./Icon.svelte";
  import ContextRing from "./ContextRing.svelte";
  import IconButton from "./IconButton.svelte";

  let {
    model = "",
    mode = "",
    folder,
    context = { used: 0, total: 0 },
    suggestion = "",
    enterSends = false,
    onkey,
    refocus = false,
    lang = "pt-BR",
    onsend,
    soon = false,
    text = $bindable(""),
    controls,
    pending = false,
    disabled = false,
    busy = false,
    onstop,
    onfolder,
    folders,
  }: {
    model?: string;
    mode?: string;
    folder?: string;
    /** Tokens of the context window in use, and its size. */
    context?: { used: number; total: number };
    lang?: Lang;
    /** Ghost text for the next prompt, accepted with Tab or the right arrow. */
    suggestion?: string;
    onsend?: (text: string) => void;
    /** The user's `tab_enter`: Enter alone takes and sends the suggestion. */
    enterSends?: boolean;
    /** It comes back after a card: the keyboard, left nowhere, comes to it. */
    refocus?: boolean;
    /** A key was pressed in the box. */
    onkey?: () => void;
    soon?: boolean;
    text?: string;
    /** Stands where the model and the mode are. */
    controls?: Snippet;
    /** Attachments and voice do not work yet. */
    pending?: boolean;
    /** Nothing can be sent for now. */
    disabled?: boolean;
    /** A turn is running: it can be stopped. */
    busy?: boolean;
    onstop?: () => void;
    onfolder?: () => void;
    /** Stands where the folder button is. */
    folders?: Snippet;
  } = $props();
  const t = $derived(messages[lang]);
  const name = $derived((label: string) => (soon ? unavailable(lang, label) : label));
  const extra = $derived((label: string) => (soon || pending ? unavailable(lang, label) : label));

  function takeFocus(box: HTMLTextAreaElement) {
    // Untracked: only as it appears.
    if (untrack(() => refocus) && document.activeElement === document.body) box.focus();
  }

  let shownAt = 0;
  $effect(() => {
    void suggestion;
    shownAt = performance.now();
  });

  /** Something to send, and nothing in the way of sending it. */
  const written = $derived(text.trim() !== "" && !busy);
  function send() {
    const message = text.trim();
    if (!message || !onsend) return;
    text = "";
    onsend(message);
  }

  function keydown(event: KeyboardEvent) {
    if (!["Shift", "Control", "Alt", "Meta"].includes(event.key)) onkey?.();
    if (onsend && !busy && sendsSuggestion(event, text, suggestion, enterSends, performance.now() - shownAt)) {
      event.preventDefault();
      onsend(suggestion);
      return;
    }
    if (busy && event.key === "Escape" && !event.repeat && !event.isComposing) {
      event.preventDefault();
      onstop?.();
      return;
    }
    if (acceptsSuggestion(event, text, suggestion)) {
      event.preventDefault();
      text = suggestion;
      return;
    }
    const message = submission(event, text);
    // An empty box must not get a new line from a plain Enter either.
    if (isSendKey(event)) event.preventDefault();
    // While a turn runs, what is typed stays in the box.
    if (message === null || !onsend || busy) return;
    text = "";
    onsend(message);
  }
</script>

<div class="prompt">
  <div class="composer">
    <textarea
      {@attach takeFocus}
      rows="2"
      aria-label={name(t.message)}
      title={soon ? name(t.message) : undefined}
      disabled={soon || disabled}
      placeholder={suggestion ? (onsend ? `${suggestion}  [Tab]` : suggestion) : t.placeholder}
      bind:value={text}
      onkeydown={keydown}
    ></textarea>
    <div class="toolbar">
      <IconButton label={extra(t.attach)} disabled={soon || pending} icon="plus" />
      {#if folders}
        {@render folders()}
      {:else}
        <button class="select" type="button" disabled={soon || (pending && !onfolder)} onclick={onfolder}>
          <Icon name="folder" /><span class="select-label">{folder ?? t.noFolder}</span><Icon name="chevron-down" size="sm" />
        </button>
      {/if}
      <span class="push"></span>
      <IconButton label={extra(t.dictate)} disabled={soon || pending} icon="mic" />
      {#if written}
        <button class="icon-button send-button" type="button" aria-label={t.send} title={t.send} disabled={soon || disabled} onclick={send}>
          <Icon name="arrow-up" />
        </button>
      {:else}
        <IconButton label={extra(t.voice)} disabled={soon || pending} icon="audio-lines" />
      {/if}
      {#if busy}
        <button class="icon-button stop-button" type="button" aria-label={t.stop} title={t.stop} onclick={onstop}>
          <Icon name="stop" />
        </button>
      {/if}
    </div>
  </div>
  <div class="toolbar toolbar-end">
    {@render controls?.()}
    {#if model}
      <button class="select" type="button" disabled={soon}>{model}<Icon name="chevron-down" size="sm" /></button>
    {/if}
    {#if mode}
      <button class="select" type="button" disabled={soon}>{mode}</button>
    {/if}
    {#if !soon}
      <ContextRing used={context.used} total={context.total} {lang} />
    {/if}
  </div>
</div>
