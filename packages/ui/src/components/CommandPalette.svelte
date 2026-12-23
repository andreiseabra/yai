<!-- Opened by Ctrl+K or Cmd+K, wired by whoever uses it. -->
<script lang="ts">
  import { Command, Dialog } from "bits-ui";
  import { type Lang, messages } from "../i18n";
  import { matches } from "../search";
  import Icon from "./Icon.svelte";

  let {
    commands,
    open = $bindable(false),
    lang = "pt-BR",
    onrun,
    title,
    placeholder,
    empty,
  }: {
    commands: { id: string; label: string; hint?: string; disabled?: boolean }[];
    title?: string;
    placeholder?: string;
    empty?: string;
    open?: boolean;
    lang?: Lang;
    onrun?: (id: string) => void;
  } = $props();
  const t = $derived(messages[lang]);

  function run(id: string) {
    open = false;
    onrun?.(id);
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Portal>
    <Dialog.Overlay class="overlay" />
    <Dialog.Content class="dialog palette">
      <Dialog.Title class="sr-only">{title ?? t.commands}</Dialog.Title>
      <!-- Only the words are searched: the id is no word of the user's. -->
      <Command.Root label={title ?? t.commands} filter={(_, search, words) => (matches(search, words ?? []) ? 1 : 0)}>
        <div class="palette-field">
          <Icon name="search" size="lg" />
          <Command.Input class="palette-input" placeholder={placeholder ?? t.searchCommands} aria-label={placeholder ?? t.searchCommands} />
        </div>
        <Command.List class="palette-list">
          <Command.Viewport>
            <Command.Empty class="muted menu-note">{empty ?? t.noCommands}</Command.Empty>
            {#each commands as command (command.id)}
              <Command.Item
                class="menu-item"
                value={command.id}
                keywords={[command.label, command.hint ?? ""]}
                disabled={command.disabled}
                onSelect={() => run(command.id)}
              >
                <span class="select-label">{command.label}</span>
                {#if command.hint}<span class="menu-value">{command.hint}</span>{/if}
              </Command.Item>
            {/each}
          </Command.Viewport>
        </Command.List>
      </Command.Root>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
