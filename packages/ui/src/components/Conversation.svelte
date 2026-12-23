<!-- What was said and done. Everything from the model and its tools is drawn as
  text: no markup of theirs is read and no address is opened. -->
<script lang="ts">
  import { type Chat, explained, type Item, type Queued } from "../agent/state";
  import { type Lang, messages } from "../i18n";
  import { visible } from "../approval";
  import { bytes } from "../models/format";
  import { step } from "./step";
  import Icon from "./Icon.svelte";
  import ChatMessage from "./ChatMessage.svelte";
  import type { ParseMarkdown } from "../markdown";
  import Markdown from "./Markdown.svelte";
  import ToolCallCard from "./ToolCallCard.svelte";

  let {
    items,
    hidden = false,
    lang = "pt-BR",
    working = null,
    queued = [],
    preparing,
    markdown,
  }: {
    items: Item[];
    hidden?: boolean;
    lang?: Lang;
    /** What the running turn is doing, when no tool line says it. */
    working?: "thinking" | "writing" | "preparing" | null;
    preparing?: Chat["preparing"];
    queued?: Queued[];
    markdown?: ParseMarkdown;
  } = $props();
  const t = $derived(messages[lang]);
  const asked = $derived(explained(items));

  const said = (item: Extract<Item, { kind: "notice" }>) =>
    ({ interrupted: t.interrupted, compacted: t.compacted, truncated: t.answerTruncated })[item.notice];

  const doing = $derived.by(() => {
    if (working === "writing") return t.writing;
    if (working !== "preparing" || !preparing) return t.thinking;
    const told = { parts: [], target: preparing.target && visible(preparing.target) };
    return `${step(lang, preparing.name, told, "running")}… · ${bytes(preparing.chars, lang)}`;
  });

  /** The user is reading above the end. */
  let above = $state(false);
  let box: HTMLElement;

  function toEnd() {
    const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    box.scrollTo({ top: box.scrollHeight, behavior: still ? "auto" : "smooth" });
    // The button goes away: the keyboard stays in the conversation.
    box.focus({ preventScroll: true });
  }

  /** Follows the end while the user is there, and leaves them be while they read above. */
  function follow(element: HTMLElement) {
    box = element;
    let atEnd = true;
    const scrolled = () => {
      atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < box.clientHeight / 8;
      above = !atEnd;
    };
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
<div class="conversation-area">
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
        <ToolCallCard call={item.call} result={item.result} denied={item.denied} past={item.past} size={item} split {lang} />
      {:else if item.kind === "notice"}
        <p class="muted">{said(item)}</p>
      {/if}
    {/each}
    {#if working}
      <p class="typing" role="status">
        <span class="typing-dots" aria-hidden="true"><span></span><span></span><span></span></span>
        <span class="muted step-title">{doing}</span>
      </p>
    {/if}
    {#each queued as one (one.id)}
      <ChatMessage from="user" {lang}>{one.text}{#if one.files}<ul class="chips" aria-label={t.attachments}>
            {#each one.files as file, at (at)}<li class="chip"><Icon name="file" size="sm" /><span>{file}</span></li>{/each}
          </ul>{/if}{#if !one.next}<span class="queued-mark">{t.queued}</span>{/if}</ChatMessage>
    {/each}
  </div>
</div>
{#if above}
  <button class="icon-button to-end" type="button" aria-label={t.toEnd} title={t.toEnd} onclick={toEnd}>
    <Icon name="arrow-down" />
  </button>
{/if}
</div>
