<script lang="ts">
  import type { Snippet } from "svelte";
  import { type Lang, messages, unavailable } from "../i18n";
  import { acceptsSuggestion, isSendKey, submission } from "../submit";
  import Icon from "./Icon.svelte";
  import ContextRing from "./ContextRing.svelte";
  import IconButton from "./IconButton.svelte";

  let {
    model = "",
    mode = "",
    folder,
    context = { used: 0, total: 0 },
    suggestion = "",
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
  } = $props();
  const t = $derived(messages[lang]);
  const name = $derived((label: string) => (soon ? unavailable(lang, label) : label));
  const extra = $derived((label: string) => (soon || pending ? unavailable(lang, label) : label));

  function keydown(event: KeyboardEvent) {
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
      rows="2"
      aria-label={name(t.message)}
      title={soon ? name(t.message) : undefined}
      disabled={soon || disabled}
      placeholder={suggestion || t.placeholder}
      bind:value={text}
      onkeydown={keydown}
    ></textarea>
    <div class="toolbar">
      <IconButton label={extra(t.attach)} disabled={soon || pending} icon="plus" />
      <button class="select" type="button" disabled={soon || (pending && !onfolder)} onclick={onfolder}>
        <Icon name="folder" /><span class="select-label">{folder ?? t.noFolder}</span><Icon name="chevron-down" size="sm" />
      </button>
      <span class="push"></span>
      <IconButton label={extra(t.dictate)} disabled={soon || pending} icon="mic" />
      <IconButton label={extra(t.voice)} disabled={soon || pending} icon="audio-lines" />
      {#if busy}
        <IconButton label={t.stop} icon="square" onclick={onstop} />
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
