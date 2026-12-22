<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import { isSendKey, submission } from "../submit";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";

  let {
    model = "",
    mode = "",
    folder,
    used = 0,
    lang = "pt-BR",
    onsend,
  }: {
    model?: string;
    mode?: string;
    folder?: string;
    /** Share of the context window in use, 0 to 100. */
    used?: number;
    lang?: Lang;
    onsend?: (text: string) => void;
  } = $props();
  const t = $derived(messages[lang]);
  let text = $state("");

  function keydown(event: KeyboardEvent) {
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
      placeholder={t.placeholder}
      bind:value={text}
      onkeydown={keydown}
    ></textarea>
    <div class="toolbar">
      <IconButton label={t.attach} icon="plus" />
      <button class="select" type="button">
        <Icon name="folder" />{folder ?? t.noFolder}<Icon name="chevron-down" size="sm" />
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
    <span
      class="context-ring"
      style="--context-used: {used}%"
      role="img"
      aria-label={t.contextUsed.replace("{percent}", String(used))}
    ></span>
  </div>
</div>
