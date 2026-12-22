<script lang="ts">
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
  } = $props();
  const t = $derived(messages[lang]);
  const name = $derived((label: string) => (soon ? unavailable(lang, label) : label));
  let text = $state("");

  function keydown(event: KeyboardEvent) {
    if (acceptsSuggestion(event, text, suggestion)) {
      event.preventDefault();
      text = suggestion;
      return;
    }
    const message = submission(event, text);
    // An empty box must not get a new line from a plain Enter either.
    if (isSendKey(event)) event.preventDefault();
    if (message === null || !onsend) return;
    onsend(message);
    text = "";
  }
</script>

<div class="prompt">
  <div class="composer">
    <textarea
      rows="2"
      aria-label={name(t.message)}
      title={soon ? name(t.message) : undefined}
      disabled={soon}
      placeholder={suggestion || t.placeholder}
      bind:value={text}
      onkeydown={keydown}
    ></textarea>
    <div class="toolbar">
      <IconButton label={name(t.attach)} disabled={soon} icon="plus" />
      <button class="select" type="button" disabled={soon}>
        <Icon name="folder" /><span class="select-label">{folder ?? t.noFolder}</span><Icon name="chevron-down" size="sm" />
      </button>
      <span class="push"></span>
      <IconButton label={name(t.dictate)} disabled={soon} icon="mic" />
      <IconButton label={name(t.voice)} disabled={soon} icon="audio-lines" />
    </div>
  </div>
  <div class="toolbar toolbar-end">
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
