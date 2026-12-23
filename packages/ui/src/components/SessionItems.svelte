<!-- What can be done to a session: the same list under "⋯" and on the right button. -->
<script lang="ts">
  import { ContextMenu, DropdownMenu } from "bits-ui";
  import "../input";
  import { type Lang, messages } from "../i18n";
  import { modes } from "../modes";
  import type { PermissionMode } from "../protocol";
  import type { Entry, SessionAction } from "../sessions";
  import Icon from "./Icon.svelte";

  let {
    kind,
    entry,
    lang = "pt-BR",
    onaction,
    locked = false,
    running = false,
  }: {
    kind: "dropdown" | "context";
    entry: Entry;
    lang?: Lang;
    onaction: (action: SessionAction) => void;
    /** Another session cannot be opened now. */
    locked?: boolean;
    /** This one has a turn going: it stays where it is. */
    running?: boolean;
  } = $props();
  // Both have the same parts; only the thing that opens them differs.
  const Menu = $derived((kind === "context" ? ContextMenu : DropdownMenu) as typeof DropdownMenu);
  const t = $derived(messages[lang]);
  const options = $derived(modes(lang));
  const mode = $derived(entry.mode ?? "manual");
</script>

<Menu.Portal>
  <Menu.Content class="menu" sideOffset={4} align="start">
    <Menu.Item class="menu-item" onSelect={() => onaction({ kind: "pin" })}>{entry.pinned ? t.unpin : t.pin}</Menu.Item>
    <Menu.Item class="menu-item" onSelect={() => onaction({ kind: "rename" })}>{t.rename}</Menu.Item>
    <Menu.Separator class="menu-separator" />
    <Menu.Item class="menu-item" disabled={locked} onSelect={() => onaction({ kind: "fork" })}>{t.fork}</Menu.Item>
    <!-- Without a folder there are no tools, so no mode to hold. -->
    {#if entry.workspace}
      <Menu.Sub>
        <Menu.SubTrigger class="menu-item" disabled={locked}>
          {t.permissionMode}
          <span class="menu-value">{options.find((option) => option.value === mode)?.label}<span class="menu-into"><Icon name="chevron-down" size="sm" /></span></span>
        </Menu.SubTrigger>
        <Menu.SubContent class="menu menu-described" sideOffset={4}>
          <Menu.RadioGroup value={mode} onValueChange={(next) => onaction({ kind: "mode", mode: next as PermissionMode })}>
            {#each options as option (option.value)}
              <Menu.RadioItem class="menu-item" value={option.value}>
                {#snippet children({ checked })}
                  <span class="menu-text">{option.label}<span class="menu-hint">{option.hint}</span></span>
                  {#if checked}<span class="menu-check"><Icon name="check" size="sm" /></span>{/if}
                {/snippet}
              </Menu.RadioItem>
            {/each}
          </Menu.RadioGroup>
        </Menu.SubContent>
      </Menu.Sub>
    {/if}
    <Menu.Separator class="menu-separator" />
    <Menu.Item class="menu-item" disabled={running} onSelect={() => onaction({ kind: "archive" })}>{t.archive}</Menu.Item>
    <Menu.Item class="menu-item menu-item-danger" disabled={running} onSelect={() => onaction({ kind: "delete" })}>{t.deleteSession}</Menu.Item>
  </Menu.Content>
</Menu.Portal>
