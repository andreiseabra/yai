<script lang="ts">
  import { Button } from "bits-ui";
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    label,
    icon,
    size = "md",
    current = false,
    onclick,
    children,
  }: {
    label: string;
    icon?: string;
    size?: "md" | "lg";
    current?: boolean;
    onclick?: () => void;
    children?: Snippet;
  } = $props();
</script>

<Button.Root
  class="icon-button"
  type="button"
  aria-label={label}
  title={label}
  aria-current={current ? "page" : undefined}
  {onclick}
>
  {#if icon}<Icon name={icon} {size} />{:else}{@render children?.()}{/if}
</Button.Root>
