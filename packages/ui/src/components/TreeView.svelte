<!-- A file tree. Folders are native disclosures, so the keyboard works without extra code. -->
<script lang="ts" module>
  export type Node = { id: string; name: string; children?: Node[] };
</script>

<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import Self from "./TreeView.svelte";

  let {
    nodes,
    current,
    open = [],
    nested = false,
    lang = "pt-BR",
    onopen,
  }: {
    nodes: Node[];
    current?: string;
    /** Folders that start open. */
    open?: string[];
    nested?: boolean;
    lang?: Lang;
    onopen?: (id: string) => void;
  } = $props();
</script>

<ul class="tree" aria-label={nested ? undefined : messages[lang].files}>
  {#each nodes as node (node.id)}
    <li>
      {#if node.children}
        <details open={open.includes(node.id)}>
          <summary class="tree-row">{node.name}</summary>
          <Self nodes={node.children} {current} {open} {lang} {onopen} nested />
        </details>
      {:else}
        <button
          class="tree-row"
          type="button"
          aria-current={node.id === current ? "true" : undefined}
          onclick={() => onopen?.(node.id)}
        >
          {node.name}
        </button>
      {/if}
    </li>
  {/each}
</ul>
