<!-- The folder of a new session: a recent one, none, or one picked in the system's dialog. -->
<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import "../input";
  import { visible } from "../approval";
  import type { Editor } from "../editor/controller.svelte";
  import { type Lang, messages } from "../i18n";
  import Icon from "./Icon.svelte";

  let {
    editor,
    folder,
    lang = "pt-BR",
    disabled = false,
  }: { editor: Editor; folder?: string; lang?: Lang; disabled?: boolean } = $props();
  const t = $derived(messages[lang]);
</script>

<DropdownMenu.Root onOpenChange={(open) => open && void editor.loadRecent()}>
  <DropdownMenu.Trigger class="select" {disabled}>
    <Icon name="folder" /><span class="select-label">{folder ?? t.noFolder}</span><Icon name="chevron-down" size="sm" />
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content class="menu" side="top" align="start" sideOffset={8}>
      {#if editor.recent.length}
        <DropdownMenu.Group>
          <DropdownMenu.GroupHeading class="menu-label">{t.recent}</DropdownMenu.GroupHeading>
          {#each editor.recent.slice(0, 5) as recent (recent.id)}
            <DropdownMenu.CheckboxItem
              class="menu-item"
              checked={recent.current && !!editor.folder}
              title={visible(recent.path)}
              onSelect={() => {
                if (!recent.current || !editor.folder) void editor.selectFolder(recent.id);
              }}
            >
              <span class="menu-lead"><Icon name="folder" /><span class="select-label">{visible(recent.name)}</span></span>
              {#if recent.current && editor.folder}<span class="menu-check"><Icon name="check" size="sm" /></span>{/if}
            </DropdownMenu.CheckboxItem>
          {/each}
        </DropdownMenu.Group>
        <DropdownMenu.Separator class="menu-separator" />
      {/if}
      <DropdownMenu.CheckboxItem class="menu-item" checked={!editor.folder} onSelect={() => void editor.clearFolder()}>
        <span class="menu-lead"><Icon name="square-pen" />{t.noFolder}</span>
        {#if !editor.folder}<span class="menu-check"><Icon name="check" size="sm" /></span>{/if}
      </DropdownMenu.CheckboxItem>
      <DropdownMenu.Item class="menu-item" onSelect={() => void editor.openFolder()}>
        <span class="menu-lead"><Icon name="folder-open" />{t.openFolderMore}</span>
      </DropdownMenu.Item>
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>
