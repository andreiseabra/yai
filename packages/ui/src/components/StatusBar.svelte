<script lang="ts">
  import { type Lang, messages } from "../i18n";

  let { items, lang = "pt-BR" }: { items: string[]; lang?: Lang } = $props();
</script>

<footer class="statusbar" aria-label={messages[lang].statusBar}>
  {#each items as item, index (index)}<span>{item}</span>{/each}
</footer>
