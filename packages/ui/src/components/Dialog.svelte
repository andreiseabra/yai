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
    actions,
    closable = true,
  }: {
    /** Stand beside the close button, on one row. */
    actions?: Snippet;
    /** False when what is inside closes it by itself. */
    closable?: boolean;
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
    <Dialog.Content class={["dialog", wide && "dialog-wide", !closable && "dialog-framed"].filter(Boolean).join(" ")} onOpenAutoFocus={focus}
      onInteractOutside={(event) => {
        // Closing an error box is not leaving the dialog.
        if ((event.target as Element | null)?.closest?.(".notices")) event.preventDefault();
      }}
    >
      <Dialog.Title class="dialog-title">{title}</Dialog.Title>
      {#if description}
        <Dialog.Description class="muted">{description}</Dialog.Description>
      {/if}
      {@render children?.()}
      {#if actions}
        <div class="dialog-actions">
          <Dialog.Close class="button button-secondary" bind:ref={closer}>{close}</Dialog.Close>
          {@render actions()}
        </div>
      {:else if closable}
        <Dialog.Close class="button button-secondary dialog-close" bind:ref={closer}>{close}</Dialog.Close>
      {/if}
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
