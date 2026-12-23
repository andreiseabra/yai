<!-- An answer drawn from the block tree: every string of the model is text, never markup,
  and no address can be followed. Until the first tree arrives the text is shown as it is. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { visible } from "../approval";
  import type { Block, Inline, ParseMarkdown } from "../markdown";

  let { text, parse, initial }: { text: string; parse?: ParseMarkdown; initial?: Block[] } = $props();
  /** Between two parses of a text still being written. */
  const EVERY = 150;
  let blocks = $state.raw<Block[] | undefined>(untrack(() => initial));
  let timer: ReturnType<typeof setTimeout> | undefined;
  let asked = 0;
  let last = 0;

  $effect(() => {
    void text;
    // One timer at a time: it takes the text as it is when it fires.
    if (!parse || timer !== undefined) return;
    timer = setTimeout(run, Math.max(0, last + EVERY - performance.now()));
  });
  $effect(() => () => clearTimeout(timer));

  async function run() {
    timer = undefined;
    last = performance.now();
    const mine = ++asked;
    try {
      const parsed = await parse!(text);
      if (mine === asked) blocks = parsed;
    } catch {
      if (mine === asked) blocks = undefined;
    }
  }
</script>

{#snippet inline(parts: Inline[])}{#each parts as part, at (at)}{#if part.type === "text"}{part.text}{:else if part.type === "code"}<code class="md-code">{part.text}</code>{:else if part.type === "strong"}<strong>{@render inline(part.inline)}</strong>{:else if part.type === "emphasis"}<em>{@render inline(part.inline)}</em>{:else if part.type === "strike"}<s>{@render inline(part.inline)}</s>{:else if part.type === "link"}{@render inline(part.inline)} <span class="md-url">({visible(part.url)})</span>{:else}<br />{/if}{/each}{/snippet}

{#snippet tree(list: Block[])}
  {#each list as block, at (at)}
    {#if block.type === "paragraph"}
      <p>{@render inline(block.inline)}</p>
    {:else if block.type === "heading"}
      <!-- The session's title is the page's h1. -->
      <svelte:element this={`h${Math.min(6, Math.max(1, block.level) + 1)}`} class="md-heading">{@render inline(block.inline)}</svelte:element>
    {:else if block.type === "list"}
      <svelte:element this={block.ordered ? "ol" : "ul"} start={block.ordered ? (block.start ?? 1) : undefined}>
        {#each block.items as item, at (at)}<li>{@render tree(item)}</li>{/each}
      </svelte:element>
    {:else if block.type === "code"}
      <pre class="code"><code>{block.text}</code></pre>
    {:else if block.type === "quote"}
      <blockquote>{@render tree(block.blocks)}</blockquote>
    {:else if block.type === "table"}
      <div class="md-table">
        <table>
          <thead><tr>{#each block.header as cell, at (at)}<th>{@render inline(cell)}</th>{/each}</tr></thead>
          <tbody>
            {#each block.rows as row, at (at)}<tr>{#each row as cell, at (at)}<td>{@render inline(cell)}</td>{/each}</tr>{/each}
          </tbody>
        </table>
      </div>
    {:else}
      <hr />
    {/if}
  {/each}
{/snippet}

{#if blocks}<div class="markdown">{@render tree(blocks)}</div>{:else}{text}{/if}
