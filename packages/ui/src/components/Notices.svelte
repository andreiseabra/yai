<!-- Errors, at the top right. Each closes by itself unless the pointer or the focus is on it. -->
<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import { dismiss, holdable, notices } from "../notices.svelte";
  import { problem } from "../problems";
  import IconButton from "./IconButton.svelte";

  let { lang = "pt-BR" }: { lang?: Lang } = $props();
  const t = $derived(messages[lang]);

  const closing = (id: number) => (box: HTMLElement) => {
    const timer = holdable(() => dismiss(id), 5000);
    const on: [string, () => void][] = [
      ["pointerenter", () => timer.hold("pointer")],
      ["pointerleave", () => timer.release("pointer")],
      ["focusin", () => timer.hold("focus")],
      ["focusout", () => timer.release("focus")],
    ];
    for (const [event, run] of on) box.addEventListener(event, run);
    return () => {
      timer.stop();
      for (const [event, run] of on) box.removeEventListener(event, run);
    };
  };
</script>

<div class="notices">
  {#each notices.list as notice (notice.id)}
    {const said = $derived(problem(lang, notice))}
    <div class="notice-box" role="alert" {@attach closing(notice.id)}>
      <div>
        {#if notice.subject}<p class="card-title">{notice.subject}</p>{/if}
        <p>{said.text}</p>
        {#if said.detail}<p class="muted">{said.detail}</p>{/if}
      </div>
      <IconButton label={t.closeNotice} icon="x" onclick={() => dismiss(notice.id)} />
    </div>
  {/each}
</div>
