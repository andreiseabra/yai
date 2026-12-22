<script lang="ts">
  import { Popover } from "bits-ui";
  import { percent } from "../context";
  import { type Lang, messages } from "../i18n";
  import ContextDetails from "./ContextDetails.svelte";

  let { used, total, lang = "pt-BR" }: { used: number; total: number; lang?: Lang } = $props();
  const share = $derived(percent(used, total));
  const label = $derived(messages[lang].contextUsed.replace("{percent}", String(share)));
</script>

<Popover.Root>
  <Popover.Trigger class="icon-button" aria-label={label} title={label}>
    <span class="context-ring" style="--context-used: {share}%" aria-hidden="true"></span>
  </Popover.Trigger>
  <Popover.Portal>
    <Popover.Content class="popover" side="top" align="end" sideOffset={8}>
      <ContextDetails {used} {total} {lang} />
    </Popover.Content>
  </Popover.Portal>
</Popover.Root>
