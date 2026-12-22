<!-- Opened by Ctrl+K or Cmd+K, wired by whoever uses it. -->
<script lang="ts">
  import { Command, Dialog } from "bits-ui";
  import { type Lang, messages } from "../i18n";

  let {
    commands,
    open = $bindable(false),
    lang = "pt-BR",
    onrun,
  }: {
    commands: { id: string; label: string }[];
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
      <Dialog.Title class="sr-only">{t.commands}</Dialog.Title>
      <Command.Root label={t.commands}>
        <Command.Input class="input grow" placeholder={t.searchCommands} />
        <Command.List>
          <Command.Viewport>
            <Command.Empty class="muted">{t.noCommands}</Command.Empty>
            {#each commands as command (command.id)}
              <Command.Item class="menu-item" value={command.id} keywords={[command.label]} onSelect={() => run(command.id)}>
                {command.label}
              </Command.Item>
            {/each}
          </Command.Viewport>
        </Command.List>
      </Command.Root>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>
