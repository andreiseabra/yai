<!-- A file tree. Folders are native disclosures, so the keyboard works without extra code. -->
<script lang="ts" module>
  export type Node = { id: string; name: string; children?: Node[] };
</script>

<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import { fileIcon, folderIcon } from "../fileIcon";
  import FileIcon from "./FileIcon.svelte";
  import Icon from "./Icon.svelte";
  import Self from "./TreeView.svelte";

  let {
    nodes,
    current,
    open = [],
    nested = false,
    lang = "pt-BR",
    onopen,
    ontoggle,
  }: {
    nodes: Node[];
    current?: string;
    /** Folders that start open. */
    open?: string[];
    nested?: boolean;
    lang?: Lang;
    onopen?: (id: string) => void;
    /** A folder was opened or closed, for one whose children are read then. */
    ontoggle?: (id: string, open: boolean) => void;
  } = $props();
</script>

<ul class="tree" aria-label={nested ? undefined : messages[lang].files}>
  {#each nodes as node (node.id)}
    <li>
      {#if node.children}
        <details
          open={open.includes(node.id)}
          ontoggle={(event) => ontoggle?.(node.id, event.currentTarget.open)}
        >
          <summary class="tree-row">
            <span class="tree-chevron"><Icon name="chevron-down" size="sm" /></span>
            <FileIcon name={folderIcon(node.name, false)} kind="when-closed" />
            <FileIcon name={folderIcon(node.name, true)} kind="when-open" />
            {node.name}
          </summary>
          <Self nodes={node.children} {current} {open} {lang} {onopen} {ontoggle} nested />
        </details>
      {:else}
        <button
          class="tree-row"
          type="button"
          aria-current={node.id === current ? "true" : undefined}
          onclick={() => onopen?.(node.id)}
        >
          <span class="tree-chevron"></span>
          <FileIcon name={fileIcon(node.name)} />
          {node.name}
        </button>
      {/if}
    </li>
  {/each}
</ul>
