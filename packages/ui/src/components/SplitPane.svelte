<!-- Two panes side by side; drag the divider or use the arrow keys. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { type Lang, messages } from "../i18n";
  import { clampShare } from "../split";

  let {
    first,
    second,
    share = $bindable(50),
    lang = "pt-BR",
  }: { first: Snippet; second: Snippet; share?: number; lang?: Lang } = $props();
  let root = $state<HTMLElement>();

  function drag(event: PointerEvent) {
    if (!root || !(event.buttons & 1)) return;
    const box = root.getBoundingClientRect();
    share = clampShare(((event.clientX - box.left) / box.width) * 100);
  }

  function keydown(event: KeyboardEvent) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    share = clampShare(share + (event.key === "ArrowLeft" ? -5 : 5));
  }
</script>

<div class="split-pane" bind:this={root} style="--split: {clampShare(share)}%">
  <div class="split-first">{@render first()}</div>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="split-handle"
    role="separator"
    tabindex="0"
    aria-orientation="vertical"
    aria-label={messages[lang].resize}
    aria-valuemin="20"
    aria-valuemax="80"
    aria-valuenow={Math.round(clampShare(share))}
    onkeydown={keydown}
    onpointerdown={(event) => event.currentTarget.setPointerCapture(event.pointerId)}
    onpointermove={drag}
  ></div>
  <div class="split-second">{@render second()}</div>
</div>
