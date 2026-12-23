<!-- The new name of a session, and the yes before one is archived or deleted. -->
<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import type { Entry } from "../sessions";
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";

  let {
    pending = $bindable(),
    lang = "pt-BR",
    onrename,
    onarchive,
    ondelete,
  }: {
    pending?: { kind: "rename" | "archive" | "delete"; entry: Entry };
    lang?: Lang;
    onrename: (id: string, title: string) => void;
    onarchive: (id: string) => void;
    ondelete: (id: string) => void;
  } = $props();
  const t = $derived(messages[lang]);
  let title = $state("");
  $effect.pre(() => {
    if (pending?.kind === "rename") title = pending.entry.title ?? "";
  });
  const close = () => (pending = undefined);
</script>

{#if pending?.kind === "rename"}
  <Dialog title={t.renameTitle} close={t.cancel} bind:open={() => true, (open) => !open && close()}>
    <form
      class="dialog-form"
      onsubmit={(event) => {
        event.preventDefault();
        if (!title.trim()) return;
        onrename(pending!.entry.id, title.trim());
        close();
      }}
    >
      <input class="input" aria-label={t.sessionName} maxlength="80" bind:value={title} />
      <button class="button button-primary" type="submit" disabled={!title.trim()}>{t.save}</button>
    </form>
  </Dialog>
{:else if pending?.kind === "archive"}
  <Dialog
    title={t.archiveTitle.replace("{name}", () => pending!.entry.label)}
    description={t.archiveText}
    close={t.cancel}
    focusClose
    bind:open={() => true, (open) => !open && close()}
  >
    <Button
      onclick={() => {
        onarchive(pending!.entry.id);
        close();
      }}
    >
      {t.archive}
    </Button>
  </Dialog>
{:else if pending}
  <Dialog
    title={t.deleteTitle.replace("{name}", () => pending!.entry.label)}
    description={t.deleteText}
    close={t.cancel}
    focusClose
    bind:open={() => true, (open) => !open && close()}
  >
    <Button
      variant="danger"
      onclick={() => {
        ondelete(pending!.entry.id);
        close();
      }}
    >
      {t.deleteSession}
    </Button>
  </Dialog>
{/if}
