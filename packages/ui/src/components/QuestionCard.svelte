<!-- `docs/plano/15-interacao-guiada.md` §1.1. It takes the composer's place while open. -->
<script lang="ts">
  import { tick } from "svelte";
  import { isShortcut, visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import { type Answer, emptyAnswer, filled, finalAnswer, nextOpen, pick, type Question } from "../question";
  import { isSendKey, READ_MS, repeatedClick } from "../submit";
  import Icon from "./Icon.svelte";

  let {
    questions,
    lang = "pt-BR",
    onanswer,
    autofocus = false,
  }: {
    questions: Question[];
    lang?: Lang;
    onanswer?: (answers: Answer[]) => void;
    /** It took the message box's place: the keyboard comes to it, if it was nowhere else. */
    autofocus?: boolean;
  } = $props();
  const t = $derived(messages[lang]);
  const id = $props.id();
  let current = $state(0);
  let answers = $state<Answer[]>([]);
  let card = $state<HTMLElement>();

  const question = $derived(questions[current]);
  const answer = $derived(answers[current] ?? emptyAnswer());
  // With several questions, a last screen lists the answers before sending.
  const reviewing = $derived(current === questions.length);

  // Keys typed before the card could be read do not answer it.
  let unread = 0;
  const early = () => unread > 0 && performance.now() - unread < READ_MS;

  // Nor does a second quick key send answers not yet looked over.
  let reviewedAt = 0;

  /** Enter or Space on sending, too soon after the review came up. */
  const hasty = (event: KeyboardEvent) =>
    (event.key === "Enter" || event.key === " ") &&
    event.target instanceof HTMLElement &&
    event.target.matches("[data-send]") &&
    performance.now() - reviewedAt < READ_MS;

  const rows = () => [...(card?.querySelectorAll<HTMLElement>("[data-row]") ?? [])];

  /** The first row of a question; sending, in the review. */
  async function focusRow() {
    await tick();
    const all = rows();
    (reviewing ? all.at(-1) : all[0])?.focus();
  }

  $effect(() => {
    void questions;
    if (!autofocus || (document.activeElement && document.activeElement !== document.body)) return;
    unread = performance.now();
    void focusRow();
  });

  /** Before anything on the card sees the key. */
  function guard(event: KeyboardEvent) {
    const typing = event.target instanceof HTMLInputElement;
    const held = event.repeat && !typing && (event.key === "Enter" || event.key === " ");
    // A shortcut is not typing, but Ctrl or Cmd with Enter or Space presses a button all the same.
    const presses = event.key === "Enter" || event.key === " ";
    const moving = event.key === "Tab" || event.key === "Shift" || (!presses && (event.ctrlKey || event.metaKey));
    const unseen = early() && !moving;
    // Whoever is still typing has not read it: the wait starts over.
    if (unseen) unread = performance.now();
    if (held || unseen || hasty(event)) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  const all = () => questions.map((_, index) => finalAnswer(answers[index]));

  // New questions start clean.
  $effect.pre(() => {
    void questions;
    current = 0;
    answers = [];
  });

  function go(index: number) {
    current = Math.max(0, Math.min(index, questions.length > 1 ? questions.length : 0));
    if (reviewing) reviewedAt = performance.now();
    // The focused control may be going away.
    card?.focus();
    void focusRow();
  }

  function advance() {
    if (questions.length === 1) onanswer?.(all());
    else go(nextOpen(answers, current, questions.length));
  }

  function choose(label: string) {
    if (!question) return;
    answers[current] = pick(answer, question, label);
    if (!question.multi_select) advance();
  }

  function skip() {
    answers[current] = { ...emptyAnswer(), skipped: true };
    advance();
  }

  function typed(text: string) {
    const selected = question?.multi_select ? answer.selected : [];
    answers[current] = { selected, other_text: text || null, skipped: false };
  }

  /** Tab takes the ghost text of a text question; Enter goes on once there is an answer. */
  function fieldKey(event: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    if (event.key === "Tab" && !event.shiftKey && !event.currentTarget.value && question?.suggested) {
      event.preventDefault();
      typed(visible(question.suggested));
    } else if (isSendKey(event) && (answer.other_text?.trim() || answer.selected.length)) {
      event.preventDefault();
      advance();
    }
  }

  function keydown(event: KeyboardEvent) {
    if (!isShortcut(event) || !card) return;
    if (event.key === "Escape") {
      // Never sends: a held or repeated Esc must not answer for the user.
      event.preventDefault();
      if (event.repeat) return;
      if (reviewing) go(current - 1);
      else skip();
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const items = rows();
      const at = items.indexOf(document.activeElement as HTMLElement);
      const next = at < 0 ? 0 : at + (event.key === "ArrowDown" ? 1 : -1);
      items[Math.max(0, Math.min(next, items.length - 1))]?.focus();
      return;
    }
    // In the free line the other keys are text.
    if (event.target instanceof HTMLInputElement) return;
    if ((event.key === "ArrowLeft" || event.key === "ArrowRight") && questions.length > 1) {
      event.preventDefault();
      go(current + (event.key === "ArrowRight" ? 1 : -1));
      return;
    }
    // With several allowed, Space marks and Enter confirms (`15` §1.1).
    const onOption = event.target instanceof HTMLElement && event.target.matches(".option");
    if (question?.multi_select && onOption && event.key === "Enter") {
      event.preventDefault();
      if (event.repeat) return;
      // Enter on an unmarked list takes the one in front.
      const front = question.options[rows().indexOf(event.target as HTMLElement)];
      if (!filled(answer) && front) answers[current] = pick(answer, question, front.label);
      advance();
      return;
    }
    const option = question?.options[Number(event.key) - 1];
    if (option && !event.repeat) {
      event.preventDefault();
      choose(option.label);
    }
  }

  /** Closing skips every question not answered yet. */
  function close() {
    onanswer?.(all());
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="card"
  role="group"
  tabindex="-1"
  aria-labelledby="{id}-title"
  onkeydown={keydown}
  onkeydowncapture={guard}
  onkeyupcapture={(event) => (early() || hasty(event)) && event.preventDefault()}
  onclickcapture={(event) => repeatedClick(event) && event.stopPropagation()}
  bind:this={card}
>
  <div class="card-head">
    <h2 class="question-title" id="{id}-title">
      {reviewing ? t.review : visible(question?.question ?? "")}
    </h2>
    {#if questions.length > 1}
      <button
        class="button button-ghost"
        type="button"
        aria-label={t.previous}
        disabled={current === 0}
        onclick={() => go(current - 1)}>‹</button
      >
      <span class="muted" aria-live="polite">
        {t.counter
          .replace("{current}", String(Math.min(current + 1, questions.length)))
          .replace("{total}", String(questions.length))}
      </span>
      <button
        class="button button-ghost"
        type="button"
        aria-label={t.next}
        disabled={reviewing}
        onclick={() => go(current + 1)}>›</button
      >
    {/if}
    <button class="button button-ghost" type="button" aria-label={t.close} onclick={close}>✕</button>
  </div>

  {#if reviewing}
    {#each questions as item, index (item.id)}
      {const given = $derived(finalAnswer(answers[index]))}
      <button class="option" type="button" data-row onclick={() => go(index)}>
        <span class="muted">{visible(item.header)}</span>
        {!given.skipped
          ? visible([...given.selected, given.other_text].filter(Boolean).join(", "))
          : t.skipped}
      </button>
    {/each}
    <button class="button button-primary" type="button" data-row data-send onclick={() => onanswer?.(all())}>
      {t.send}
    </button>
  {:else if question}
    {#if question.kind === "choice"}
      {#each question.options as option, index (option.label)}
        <button
          class="option"
          type="button"
          data-row
          aria-pressed={answer.selected.includes(option.label)}
          onclick={() => choose(option.label)}
        >
          <kbd class="kbd">{index + 1}</kbd>
          {#if question.multi_select}
            <span class="check-box" aria-hidden="true">
              {#if answer.selected.includes(option.label)}<Icon name="check" size="sm" />{/if}
            </span>
          {/if}
          <span>
            {visible(option.label)}
            {#if option.description}<span class="muted">{visible(option.description)}</span>{/if}
          </span>
        </button>
      {/each}
    {/if}
    <div class="row">
      {#if question.allow_other || question.kind === "text"}
        <input
          class="input grow"
          type="text"
          data-row
          maxlength="2000"
          aria-label={t.other}
          placeholder={question.suggested ? `${visible(question.suggested)}  [Tab]` : `${t.other}…`}
          value={answer.other_text ?? ""}
          oninput={(event) => typed(event.currentTarget.value)}
          onkeydown={fieldKey}
        />
      {/if}
      <button class="button button-ghost" type="button" data-row onclick={skip}>{t.skip}</button>
      {#if question.multi_select || question.kind === "text"}
        <button class="button button-primary" type="button" disabled={!filled(answer)} onclick={advance}>{t.confirm}</button>
      {/if}
    </div>
    <p class="muted shortcuts">{question.multi_select ? t.shortcutsMulti : t.shortcuts}</p>
  {/if}
</div>
