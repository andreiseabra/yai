<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import "../input";
  import { type Lang, messages } from "../i18n";
  import { modes } from "../modes";
  import type { PermissionMode } from "../protocol";
  import Icon from "./Icon.svelte";

  let {
    mode = $bindable("manual"),
    lang = "pt-BR",
    disabled = false,
  }: { mode?: PermissionMode; lang?: Lang; disabled?: boolean } = $props();
  const t = $derived(messages[lang]);
  const options = $derived(modes(lang));
  const chosen = $derived(options.find((option) => option.value === mode)?.label);
</script>

<DropdownMenu.Root>
  <DropdownMenu.Trigger class="select" aria-label={t.mode} {disabled}>
    {chosen}<Icon name="chevron-down" size="sm" />
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="menu" side="top" align="end" sideOffset={8}>
      <DropdownMenu.RadioGroup bind:value={() => mode, (next) => (mode = next as PermissionMode)}>
        {#each options as option (option.value)}
          <DropdownMenu.RadioItem class="menu-item" value={option.value}>
            {#snippet children({ checked })}
              {option.label}
              {#if checked}<span class="menu-check"><Icon name="check" size="sm" /></span>{/if}
            {/snippet}
          </DropdownMenu.RadioItem>
        {/each}
      </DropdownMenu.RadioGroup>
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>
