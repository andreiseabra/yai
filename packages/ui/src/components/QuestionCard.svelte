<!-- `docs/plano/15-interacao-guiada.md` §1.1. It takes the composer's place while open. -->
<script lang="ts">
  import { isShortcut, visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import { type Answer, emptyAnswer, finalAnswer, pick, type Question } from "../question";
  import { isSendKey, repeatedClick } from "../submit";
  import Icon from "./Icon.svelte";

  let {
    questions,
    lang = "pt-BR",
    onanswer,
  }: { questions: Question[]; lang?: Lang; onanswer?: (answers: Answer[]) => void } = $props();
  const t = $derived(messages[lang]);
  const id = $props.id();
  let current = $state(0);
  let answers = $state<Answer[]>([]);
  let card = $state<HTMLElement>();

  const question = $derived(questions[current]);
  const answer = $derived(answers[current] ?? emptyAnswer());
  // With several questions, a last screen lists the answers before sending.
  const reviewing = $derived(current === questions.length);

  const all = () => questions.map((_, index) => finalAnswer(answers[index]));

  // New questions start clean.
  $effect.pre(() => {
    void questions;
    current = 0;
    answers = [];
  });

  function go(index: number) {
    current = Math.max(0, Math.min(index, questions.length > 1 ? questions.length : 0));
    // Focus stays in the card when the focused control goes away.
    card?.focus();
  }

  function advance() {
    if (questions.length === 1) onanswer?.(all());
    else go(current + 1);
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
    if (!isShortcut(event)) return;
    if (event.key === "Escape") {
      // Never sends: a held or repeated Esc must not answer for the user.
      event.preventDefault();
      if (!event.repeat && !reviewing) skip();
      return;
    }
    if (event.target instanceof HTMLInputElement || !card) return;
    // With several allowed, Space marks and Enter confirms (`15` §1.1).
    const onOption = event.target instanceof HTMLElement && event.target.matches(".option");
    if (question?.multi_select && onOption && event.key === "Enter") {
      event.preventDefault();
      if (!event.repeat) advance();
      return;
    }
    const option = question?.options[Number(event.key) - 1];
    if (option && !event.repeat) {
      event.preventDefault();
      choose(option.label);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const items = [...card.querySelectorAll<HTMLElement>(".option")];
      const at = items.indexOf(document.activeElement as HTMLElement);
      const step = event.key === "ArrowDown" ? 1 : -1;
      items[at < 0 ? 0 : (at + step + items.length) % items.length]?.focus();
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
      <button class="option" type="button" onclick={() => go(index)}>
        <span class="muted">{visible(item.header)}</span>
        {!given.skipped
          ? visible([...given.selected, given.other_text].filter(Boolean).join(", "))
          : t.skipped}
      </button>
    {/each}
    <button class="button button-primary" type="button" onclick={() => onanswer?.(all())}>
      {t.send}
    </button>
  {:else if question}
    {#if question.kind === "choice"}
      {#each question.options as option, index (option.label)}
        <button
          class="option"
          type="button"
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
          aria-label={t.other}
          placeholder={question.suggested ? visible(question.suggested) : `${t.other}…`}
          value={answer.other_text ?? ""}
          oninput={(event) => typed(event.currentTarget.value)}
          onkeydown={fieldKey}
        />
      {/if}
      <button class="button button-ghost" type="button" onclick={skip}>{t.skip}</button>
      {#if question.multi_select || question.kind === "text"}
        <button class="button button-primary" type="button" onclick={advance}>{t.confirm}</button>
      {/if}
    </div>
    <p class="muted shortcuts">{t.shortcuts}</p>
  {/if}
</div>
