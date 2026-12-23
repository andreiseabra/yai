<script lang="ts">
  import { type Snippet, untrack } from "svelte";
  import type { Attached, Rejected } from "../agent/controller.svelte";
  import { visible } from "../approval";
  import { type Lang, messages, unavailable } from "../i18n";
  import { bytes } from "../models/format";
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
    compact = false,
    attachments = [],
    rejected = [],
    onattach,
    onremove,
  }: {
    /** A started conversation: one row, and no folder to choose. */
    compact?: boolean;
    attachments?: Attached[];
    rejected?: Rejected[];
    /** Without it attaching is not offered. */
    onattach?: () => void;
    onremove?: (id: string) => void;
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
    /** Voice does not work yet, nor attaching without `onattach`. */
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

  const reasons = $derived({ binary: t.attachBinary, too_large: t.attachTooLarge, unreadable: t.attachUnreadable, too_many: t.attachTooMany });

  /** In one row the box is as tall as its text, up to the stylesheet's limit. */
  function grow(box: HTMLTextAreaElement) {
    $effect(() => {
      if (!compact) return;
      void text;
      box.style.height = "auto";
      box.style.height = `${box.scrollHeight}px`;
    });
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

{#snippet plus()}
  <IconButton
    label={soon || (pending && !onattach) ? unavailable(lang, t.attach) : t.attach}
    disabled={soon || (pending && !onattach)}
    onclick={onattach}
    icon="plus"
  />
{/snippet}

{#snippet box()}
  <textarea
    {@attach takeFocus}
    {@attach grow}
    rows={compact ? 1 : 2}
    aria-label={name(t.message)}
    title={soon ? name(t.message) : undefined}
    disabled={soon || disabled}
    placeholder={suggestion ? (onsend ? `${suggestion}  [Tab]` : suggestion) : t.placeholder}
    bind:value={text}
    onkeydown={keydown}
  ></textarea>
{/snippet}

{#snippet actions()}
  <IconButton label={extra(t.dictate)} disabled={soon || pending} icon="mic" />
  {#if written}
    <button class="icon-button send-button" type="button" aria-label={t.send} title={t.send} disabled={soon || disabled} onclick={send}>
      <Icon name="arrow-up" />
    </button>
  {:else if !(compact && busy)}
    <IconButton label={extra(t.voice)} disabled={soon || pending} icon="audio-lines" />
  {/if}
  {#if busy}
    <button class="icon-button stop-button" type="button" aria-label={t.stop} title={t.stop} onclick={onstop}>
      <Icon name="stop" />
    </button>
  {/if}
{/snippet}

<div class="prompt">
  <div class={["composer", compact && "composer-compact"]}>
    {#if attachments.length}
      <ul class="chips" aria-label={t.attachments}>
        {#each attachments as file (file.id)}
          <li class="chip">
            <Icon name="file" size="sm" />
            <span class="chip-name" title={visible(file.name)}>{visible(file.name)}</span>
            <span class="chip-size">{bytes(file.size, lang)}</span>
            <IconButton label={t.removeAttachment.replace("{name}", () => visible(file.name))} icon="x" onclick={() => onremove?.(file.id)} />
          </li>
        {/each}
      </ul>
    {/if}
    {#if rejected.length}
      <ul class="notice-error" role="alert">
        {#each rejected as file, at (at)}
          <li>{visible(file.name)}: {reasons[file.reason] ?? t.attachUnreadable}</li>
        {/each}
      </ul>
    {/if}
    {#if compact}
      <div class="composer-row">
        {@render plus()}
        {@render box()}
        {@render actions()}
      </div>
    {:else}
      {@render box()}
      <div class="toolbar">
        {@render plus()}
        {#if folders}
          {@render folders()}
        {:else}
          <button class="select" type="button" disabled={soon || (pending && !onfolder)} onclick={onfolder}>
            <Icon name="folder" /><span class="select-label">{folder ?? t.noFolder}</span><Icon name="chevron-down" size="sm" />
          </button>
        {/if}
        <span class="push"></span>
        {@render actions()}
      </div>
    {/if}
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
