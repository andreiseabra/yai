<!-- Collapsed by default; the outcome shows without opening. -->
<script lang="ts">
  import { command } from "../approval";
  import { type Lang, messages } from "../i18n";
  import type { ToolCall, ToolResult } from "../protocol";
  import Badge from "./Badge.svelte";
  import DiffView from "./DiffView.svelte";

  let {
    call,
    result,
    lang = "pt-BR",
  }: { call: ToolCall; result?: ToolResult; lang?: Lang } = $props();
  const t = $derived(messages[lang]);
</script>

<details class="card tool-call">
  <summary>
    <span class="code-name">{call.name}</span>
    {#if !result}
      <Badge label={t.running} />
    {:else if result.is_error}
      <Badge label={t.failed} tone="danger" />
    {:else}
      <Badge label={t.done} tone="success" />
    {/if}
  </summary>
  <pre class="code">{command(call.arguments)}</pre>
  {#if result?.diff}
    <DiffView diff={result.diff} {lang} />
  {:else if result}
    <pre class="code">{result.content}</pre>
  {/if}
</details>
