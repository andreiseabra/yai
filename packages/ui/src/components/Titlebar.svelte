<script lang="ts">
  import type { Snippet } from "svelte";
  import { type Lang, messages, unavailable } from "../i18n";
  import { DropdownMenu } from "bits-ui";
  import type { Entry, SessionAction } from "../sessions";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";
  import SessionItems from "./SessionItems.svelte";

  let {
    title,
    lang = "pt-BR",
    panel = false,
    onpanel,
    soon = false,
    status,
    tasks = false,
    ontasks,
    session,
    onaction,
    locked = false,
    running = false,
  }: {
    title: string;
    lang?: Lang;
    panel?: boolean;
    onpanel?: () => void;
    /** Nothing here works yet: shown disabled. */
    soon?: boolean;
    status?: Snippet;
    tasks?: boolean;
    ontasks?: () => void;
    /** The started conversation on screen: only it has options. */
    session?: Entry;
    onaction?: (entry: Entry, action: SessionAction) => void;
    locked?: boolean;
    running?: boolean;
  } = $props();
  const t = $derived(messages[lang]);
  const name = $derived((label: string) => (soon ? unavailable(lang, label) : label));
</script>

<header class="titlebar">
  <div class="titlebar-history">
    <IconButton label={name(t.back)} disabled={soon} icon="arrow-left" />
    <IconButton label={name(t.forward)} disabled={soon} icon="arrow-right" />
  </div>
  <div class="titlebar-main">
    <div class="titlebar-group">
      <h1 class="session-title">{title}</h1>
      {#if session && onaction}
        <DropdownMenu.Root>
          <DropdownMenu.Trigger class="icon-button" aria-label={t.sessionOptions}><Icon name="ellipsis" /></DropdownMenu.Trigger>
          <SessionItems kind="dropdown" entry={session} {lang} {locked} {running} onaction={(action) => onaction(session, action)} />
        </DropdownMenu.Root>
      {/if}
    </div>
    <div class="titlebar-group">
      {@render status?.()}
      <IconButton label={ontasks ? t.activity : name(t.activity)} disabled={soon && !ontasks} icon="list-todo" pressed={ontasks ? tasks : undefined} onclick={ontasks} />
      <IconButton label={onpanel ? t.rightPanel : name(t.rightPanel)} disabled={soon && !onpanel} icon="panel-right" pressed={panel} onclick={onpanel} />
    </div>
  </div>
</header>
