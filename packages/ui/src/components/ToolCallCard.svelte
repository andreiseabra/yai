<!-- A step of the agent: one line saying what it does, opened for the detail. -->
<script lang="ts">
  import { visible } from "../approval";
  import { type Lang, messages } from "../i18n";
  import type { ToolCall, ToolResult } from "../protocol";
  import { describeCall, type Summary } from "../summary";
  import Badge from "./Badge.svelte";
  import CallParts from "./CallParts.svelte";
  import DiffView from "./DiffView.svelte";
  import Icon from "./Icon.svelte";
  import { step } from "./step";

  let {
    call,
    result,
    lang = "pt-BR",
    split = false,
    denied = false,
    past = false,
    size,
  }: {
    call: ToolCall;
    result?: ToolResult;
    lang?: Lang;
    /** The diff's two sides beside each other. */
    split?: boolean;
    denied?: boolean;
    /** It is over and how it went is not known. */
    past?: boolean;
    /** Counted before the arguments were cut. */
    size?: Pick<Summary, "lines">;
  } = $props();
  const t = $derived(messages[lang]);
  const told = $derived(describeCall(call));
  const running = $derived(!denied && !past && !result);
  const failed = $derived(denied || !!result?.is_error);
  const title = $derived(step(lang, call.name, told, running ? "running" : failed ? "failed" : "done"));
  const lines = $derived(size?.lines ?? told.lines);
  // What a tool printed is as untrusted as what it asks to run.
  const drawn = (text: string) => visible(text.replace(/\r\n/g, "\n"));
</script>

<details class="step">
  <summary title={visible(call.name)}>
    <span class="step-mark">
      {#if running}
        <span class="spinner" aria-hidden="true"></span><span class="sr-only">{t.running}</span>
      {:else if failed}
        <Icon name="x" size="sm" />
      {:else if !past}
        <Icon name="check" size="sm" /><span class="sr-only">{t.done}</span>
      {/if}
    </span>
    <span class="step-title">{title}{#if call.name === "write_file" && lines !== undefined}&nbsp;· {t.lines.replace("{count}", String(lines))}{/if}</span>
    {#if denied}
      <Badge label={t.denied} tone="danger" />
    {:else if failed}
      <Badge label={t.failed} tone="danger" />
    {/if}
  </summary>
  {#if told.command !== undefined}<pre class="code">{told.command}</pre>{/if}
  <CallParts parts={told.parts} />
  {#if result?.diff}
    <DiffView diff={drawn(result.diff)} {split} {lang} />
  {:else if result}
    <pre class="code">{drawn(result.content)}</pre>
  {/if}
</details>
