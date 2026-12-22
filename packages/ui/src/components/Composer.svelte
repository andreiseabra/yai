<script lang="ts">
  import { type Lang, messages } from "../i18n";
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
  } = $props();
  const t = $derived(messages[lang]);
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
      aria-label={t.message}
      placeholder={suggestion || t.placeholder}
      bind:value={text}
      onkeydown={keydown}
    ></textarea>
    <div class="toolbar">
      <IconButton label={t.attach} icon="plus" />
      <button class="select" type="button">
        <Icon name="folder" /><span class="select-label">{folder ?? t.noFolder}</span><Icon name="chevron-down" size="sm" />
      </button>
      <span class="push"></span>
      <IconButton label={t.dictate} icon="mic" />
      <IconButton label={t.voice} icon="audio-lines" />
    </div>
  </div>
  <div class="toolbar toolbar-end">
    {#if model}
      <button class="select" type="button">{model}<Icon name="chevron-down" size="sm" /></button>
    {/if}
    {#if mode}
      <button class="select" type="button">{mode}</button>
    {/if}
    <ContextRing used={context.used} total={context.total} {lang} />
  </div>
</div>
