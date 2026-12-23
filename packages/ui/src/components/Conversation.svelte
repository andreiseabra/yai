<!-- What was said and done. Everything from the model and its tools is drawn as
  text: no markup of theirs is read and no address is opened. -->
<script lang="ts">
  import { explained, type Item } from "../agent/state";
  import { type Lang, messages } from "../i18n";
  import Icon from "./Icon.svelte";
  import ChatMessage from "./ChatMessage.svelte";
  import type { ParseMarkdown } from "../markdown";
  import Markdown from "./Markdown.svelte";
  import ToolCallCard from "./ToolCallCard.svelte";

  let {
    items,
    hidden = false,
    lang = "pt-BR",
    waiting = false,
    markdown,
  }: {
    items: Item[];
    hidden?: boolean;
    lang?: Lang;
    /** A message is on its way and nothing of the answer shows. */
    waiting?: boolean;
    markdown?: ParseMarkdown;
  } = $props();
  const t = $derived(messages[lang]);
  const asked = $derived(explained(items));

  function said(item: Extract<Item, { kind: "notice" }>): string {
    if (item.notice === "interrupted") return t.interrupted;
    if (item.notice === "compacted") return t.compacted;
    if (item.notice === "truncated") return t.answerTruncated;
    const known: Record<string, string> = {
      busy: t.errorBusy,
      in_use: t.errorInUse,
      unknown_session: t.errorSessionGone,
      unavailable: t.errorUnavailable,
      unknown_workspace: t.errorWorkspace,
      unknown_attachment: t.errorAttachmentUnknown,
      attachments_too_large: t.errorAttachmentsTooLarge,
      model_loading: t.errorModelLoading,
    };
    return known[item.code ?? ""] ?? item.text ?? t.errorOther;
  }

  /** Follows the end while the user is there, and leaves them be while they read above. */
  function follow(box: HTMLElement) {
    let atEnd = true;
    const scrolled = () => (atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < box.clientHeight / 4);
    const changed = new MutationObserver(() => atEnd && (box.scrollTop = box.scrollHeight));
    box.addEventListener("scroll", scrolled);
    changed.observe(box, { childList: true, subtree: true, characterData: true });
    // A card for the user shrinks the box from below.
    const resized = new ResizeObserver(() => atEnd && (box.scrollTop = box.scrollHeight));
    resized.observe(box);
    box.scrollTop = box.scrollHeight;
    return () => {
      box.removeEventListener("scroll", scrolled);
      changed.disconnect();
      resized.disconnect();
    };
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (it scrolls) -->
<div class="conversation" role="log" aria-label={t.conversation} tabindex="0" {@attach follow}>
  <div class="conversation-column">
    {#if hidden}<p class="muted">{t.historyHidden}</p>{/if}
    {#each items as item (item.id)}
      {#if item.kind === "user"}
        <ChatMessage from="user" {lang}>{item.text}{#if item.files}<ul class="chips" aria-label={t.attachments}>
              {#each item.files as file, at (at)}<li class="chip"><Icon name="file" size="sm" /><span>{file}</span></li>{/each}
            </ul>{/if}</ChatMessage>
      {:else if item.kind === "agent"}
        <ChatMessage from="agent" {lang}><Markdown text={item.text} parse={markdown} /></ChatMessage>
      {:else if item.kind === "reasoning"}
        <details class="reasoning muted">
          <summary>{t.reasoning}</summary>
          <p class="message">{item.text}</p>
        </details>
      {:else if item.kind === "answers"}
        <ChatMessage from="user" {lang}>{item.answers.map((a) => `${a.question} ${a.answer ?? `(${t.skipped})`}`).join("\n")}</ChatMessage>
      {:else if item.kind === "tool" && !asked.has(item.id)}
        <ToolCallCard call={item.call} result={item.result} denied={item.denied} past={item.past} split {lang} />
      {:else if item.kind === "notice"}
        <p class={item.notice === "error" ? "notice-error" : "muted"}>{said(item)}</p>
      {/if}
    {/each}
    {#if waiting}
      <p class="typing" role="status"><span class="sr-only">{t.typing}</span><span></span><span></span><span></span></p>
    {/if}
  </div>
</div>
