<!-- Collapsed by default; the outcome shows without opening. -->
<script lang="ts">
  import { command, visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import type { ToolCall, ToolResult } from "../protocol";
  import Badge from "./Badge.svelte";
  import DiffView from "./DiffView.svelte";

  let {
    call,
    result,
    lang = "pt-BR",
    split = false,
    denied = false,
    past = false,
  }: {
    call: ToolCall;
    result?: ToolResult;
    lang?: Lang;
    /** The diff's two sides beside each other. */
    split?: boolean;
    denied?: boolean;
    /** It is over and how it went is not known. */
    past?: boolean;
  } = $props();
  const t = $derived(messages[lang]);
  // What a tool printed is as untrusted as what it asks to run.
  const drawn = (text: string) => visible(text.replace(/\r\n/g, "\n"));
</script>

<details class="card tool-call">
  <summary>
    <span class="code-name">{visible(call.name)}</span>
    {#if denied}
      <Badge label={t.denied} tone="danger" />
    {:else if past}
      <!-- No outcome to claim. -->
    {:else if !result}
      <Badge label={t.running} />
    {:else if result.is_error}
      <Badge label={t.failed} tone="danger" />
    {:else}
      <Badge label={t.done} tone="success" />
    {/if}
  </summary>
  <pre class="code">{command(call.arguments)}</pre>
  {#if result?.diff}
    <DiffView diff={drawn(result.diff)} {split} {lang} />
  {:else if result}
    <pre class="code">{drawn(result.content)}</pre>
  {/if}
</details>
