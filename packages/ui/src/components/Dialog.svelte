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
    focusClose = false,
    wide = false,
  }: {
    /** Absent when the dialog is opened by the program. */
    trigger?: string;
    title: string;
    description?: string;
    close: string;
    open?: boolean;
    children?: Snippet;
    /** The focus starts on the button that changes nothing. */
    focusClose?: boolean;
    wide?: boolean;
  } = $props();
  let closer = $state<HTMLElement | null>(null);

  function focus(event: Event) {
    if (!focusClose) return;
    event.preventDefault();
    closer?.focus();
  }
</script>

<Dialog.Root bind:open>
  {#if trigger}<Dialog.Trigger class="button button-secondary">{trigger}</Dialog.Trigger>{/if}
  <Dialog.Portal>
    <Dialog.Overlay class="overlay" />
    <Dialog.Content class={wide ? "dialog dialog-wide" : "dialog"} onOpenAutoFocus={focus}>
      <Dialog.Title class="dialog-title">{title}</Dialog.Title>
      {#if description}
        <Dialog.Description class="muted">{description}</Dialog.Description>
      {/if}
      {@render children?.()}
      <Dialog.Close class="button button-secondary dialog-close" bind:ref={closer}>{close}</Dialog.Close>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
