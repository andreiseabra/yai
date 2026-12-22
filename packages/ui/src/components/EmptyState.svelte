<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, text, children }: { title: string; text?: string; children?: Snippet } = $props();
</script>

<div class="empty">
  <h3>{title}</h3>
  {#if text}<p class="muted">{text}</p>{/if}
  {@render children?.()}
</div>
