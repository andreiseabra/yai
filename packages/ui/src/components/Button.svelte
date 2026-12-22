<script lang="ts">
  import { Button } from "bits-ui";
  import type { Snippet } from "svelte";

  let {
    variant = "secondary",
    disabled = false,
    onclick,
    children,
  }: {
    variant?: "primary" | "secondary" | "ghost" | "danger";
    disabled?: boolean;
    onclick?: () => void;
    children?: Snippet;
  } = $props();
</script>

<Button.Root class="button button-{variant}" type="button" {disabled} {onclick}>
  {@render children?.()}
</Button.Root>
