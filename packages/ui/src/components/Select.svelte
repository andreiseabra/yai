<script lang="ts">
  import { Select } from "bits-ui";
  import Icon from "./Icon.svelte";

  let {
    label,
    options,
    value = $bindable(""),
    typeahead = true,
    disabled = false,
  }: {
    label: string;
    options: { value: string; label: string }[];
    value?: string;
    /** Off where typing over the closed control must not change anything. */
    typeahead?: boolean;
    disabled?: boolean;
  } = $props();
  const chosen = $derived(options.find((option) => option.value === value)?.label);
</script>

<Select.Root type="single" {disabled} bind:value items={typeahead ? options : []}>
  <Select.Trigger class="button button-secondary" aria-label={label}>
    {chosen ?? label}<Icon name="chevron-down" size="sm" />
  </Select.Trigger>
  <Select.Portal>
    <Select.Content class="menu" sideOffset={4}>
      {#each options as option (option.value)}
        <Select.Item class="menu-item" value={option.value} label={option.label}>
          {#snippet children({ selected })}
            {option.label}
            {#if selected}<span class="menu-check"><Icon name="check" size="sm" /></span>{/if}
          {/snippet}
        </Select.Item>
      {/each}
    </Select.Content>
  </Select.Portal>
</Select.Root>
