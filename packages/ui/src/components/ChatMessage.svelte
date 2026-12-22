<script lang="ts">
  import type { Snippet } from "svelte";
  import { type Lang, messages } from "../i18n";

  let {
    from,
    lang = "pt-BR",
    children,
  }: { from: "user" | "agent"; lang?: Lang; children: Snippet } = $props();
  const t = $derived(messages[lang]);
</script>

<article class="message message-{from}">
  <span class="sr-only">{from === "user" ? t.you : t.agentName}</span>{@render children()}
</article>
