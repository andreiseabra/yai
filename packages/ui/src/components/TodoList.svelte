<script lang="ts">
  import { type Lang, messages } from "../i18n";

  let {
    items,
    lang = "pt-BR",
  }: {
    items: { text: string; status: "pending" | "running" | "done" }[];
    lang?: Lang;
  } = $props();
  const t = $derived(messages[lang]);
  const mark = { pending: "○", running: "◐", done: "●" };
</script>

<ul class="todos" aria-label={t.todos}>
  {#each items as item, index (index)}
    <li class="todo todo-{item.status}">
      <span aria-hidden="true">{mark[item.status]}</span>
      <span class="sr-only">{t[item.status]}:</span>
      <span>{item.text}</span>
    </li>
  {/each}
</ul>
