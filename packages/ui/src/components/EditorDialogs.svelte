<!-- The questions asked before changes are lost. Shown once, whatever the panel shows. -->
<script lang="ts">
  import { visible } from "../approval";
  import type { Editor } from "../editor/controller.svelte";
  import { type Lang, messages } from "../i18n";
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";

  let { editor, lang = "pt-BR" }: { editor: Editor; lang?: Lang } = $props();
  const t = $derived(messages[lang]);
  const asked = $derived.by(() => {
    const pending = editor.pending;
    if (!pending) return;
    if (pending.kind === "conflict") {
      return {
        title: t.conflictTitle,
        text: t.conflictText.replace("{name}", () => visible(pending.path)),
        keep: t.overwrite,
        discard: t.reloadFile,
        // Writing over someone else's change is never the answer to a stray Enter.
        cautious: true,
      };
    }
    const text =
      pending.kind === "close" ? t.unsavedFile.replace("{name}", () => visible(pending.path)) : t.unsavedFolder;
    return { title: t.unsavedTitle, text, keep: t.save, discard: t.discard };
  });
</script>

{#if asked}
  <Dialog
    title={asked.title}
    description={asked.text}
    close={t.cancel}
    focusClose={asked.cautious}
    bind:open={() => true, (open) => !open && editor.dismiss()}
  >
    <div class="row">
      <Button variant={asked.cautious ? "secondary" : "primary"} onclick={() => editor.keep()}>{asked.keep}</Button>
      <Button variant="danger" onclick={() => editor.discard()}>{asked.discard}</Button>
    </div>
  </Dialog>
{/if}
