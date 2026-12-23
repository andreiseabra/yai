<script lang="ts">
  import { Tabs } from "bits-ui";
  import type { Snippet } from "svelte";

  let {
    label,
    tabs,
    value = $bindable(),
    panel,
    end,
  }: {
    /** Stands at the end of the tabs' line. */
    end?: Snippet;
    label: string;
    tabs: { value: string; label: string }[];
    value?: string;
    panel: Snippet<[string]>;
  } = $props();
</script>

<Tabs.Root class="tabs" bind:value={() => value ?? tabs[0]?.value ?? "", (next) => (value = next)}>
  <div class="tabs-bar">
    <Tabs.List class="tabs-list" aria-label={label}>
      {#each tabs as tab (tab.value)}
        <Tabs.Trigger class="tab" value={tab.value}>{tab.label}</Tabs.Trigger>
      {/each}
    </Tabs.List>
    {@render end?.()}
  </div>
  {#each tabs as tab (tab.value)}
    <Tabs.Content class="tab-panel" value={tab.value}>{@render panel(tab.value)}</Tabs.Content>
  {/each}
</Tabs.Root>
