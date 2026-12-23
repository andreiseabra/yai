<!-- The arguments of a call as they are, decoded, each in a bounded box. -->
<script lang="ts">
  import type { Lang } from "../i18n";
  import type { Summary } from "../summary";

  let { parts }: { parts: Summary["parts"]; lang?: Lang } = $props();
</script>

{#each parts as part (part.key)}
  <div class="call-part">
    {#if part.key}<p class="muted">{part.key}</p>{/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (it scrolls) -->
    <pre class="code" tabindex="0">{part.text}</pre>
  </div>
{/each}
