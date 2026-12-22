<script lang="ts">
  import { Dialog } from "bits-ui";
  import type { Snippet } from "svelte";

  let {
    trigger,
    title,
    description,
    close,
    open = $bindable(false),
    children,
  }: {
    trigger: string;
    title: string;
    description?: string;
    close: string;
    open?: boolean;
    children?: Snippet;
  } = $props();
</script>

<Dialog.Root bind:open>
  <Dialog.Trigger class="button button-secondary">{trigger}</Dialog.Trigger>
  <Dialog.Portal>
    <Dialog.Overlay class="overlay" />
    <Dialog.Content class="dialog">
      <Dialog.Title class="dialog-title">{title}</Dialog.Title>
      {#if description}
        <Dialog.Description class="muted">{description}</Dialog.Description>
      {/if}
      {@render children?.()}
      <Dialog.Close class="button button-secondary dialog-close">{close}</Dialog.Close>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
