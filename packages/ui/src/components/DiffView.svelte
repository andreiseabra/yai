<script lang="ts">
  import { type Line, parseDiff, sideBySide } from "../diff";
  import { type Lang, messages } from "../i18n";

  let {
    diff,
    split = false,
    lang = "pt-BR",
  }: { diff: string; split?: boolean; lang?: Lang } = $props();
  const lines = $derived(parseDiff(diff));
  const sign = { added: "+", removed: "−", context: " ", hunk: " " };
</script>

{#snippet cell(line: Line | undefined, number: number | undefined)}
  <td class="diff-number">{number ?? ""}</td>
  <td class="diff-text diff-{line?.kind ?? 'none'}">{line ? sign[line.kind] + line.text : ""}</td>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_tabindex (a long line scrolls sideways) -->
<div class="diff" role="region" aria-label={messages[lang].changes} tabindex="0">
  <table>
    <tbody>
      {#if split}
        {#each sideBySide(lines) as pair, index (index)}
          <tr>
            {#if pair.left?.kind === "hunk"}
              <td class="diff-hunk" colspan="4">{pair.left.text}</td>
            {:else}
              {@render cell(pair.left, pair.left?.old)}
              {@render cell(pair.right, pair.right?.new)}
            {/if}
          </tr>
        {/each}
      {:else}
        {#each lines as line, index (index)}
          <tr>
            {#if line.kind === "hunk"}
              <td class="diff-hunk" colspan="3">{line.text}</td>
            {:else}
              <td class="diff-number">{line.old ?? ""}</td>
              {@render cell(line, line.new)}
            {/if}
          </tr>
        {/each}
      {/if}
    </tbody>
  </table>
</div>
