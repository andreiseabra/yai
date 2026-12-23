<!-- Settings: the models of this machine, what the agent did and what extends it. -->
<script lang="ts">
  import { type Lang, messages } from "../i18n";
  import type { Extensions } from "../extensions/controller.svelte";
  import type { Models } from "../models/controller.svelte";
  import Button from "./Button.svelte";
  import IconButton from "./IconButton.svelte";
  import AuditList from "./AuditList.svelte";
  import ExtensionList from "./ExtensionList.svelte";
  import ModelList from "./ModelList.svelte";
  import Tabs from "./Tabs.svelte";

  let {
    models,
    extensions,
    lang = "pt-BR",
    sessions = [],
    workspace,
    folder,
    tab = $bindable("models"),
    onguide,
    onclose,
  }: {
    /** Puts the close button at the end of the tabs' line. */
    onclose?: () => void;
    models: Models;
    extensions?: Extensions;
    lang?: Lang;
    sessions?: { id: string; label: string }[];
    /** The folder open in the editor. */
    workspace?: number;
    folder?: string;
    tab?: string;
    /** Opens the first-run guide again. */
    onguide?: () => void;
  } = $props();
  const t = $derived(messages[lang]);
  const sections = ["skills", "agents", "mcp", "hooks"] as const;
  const extending = $derived(sections.find((section) => section === tab));
</script>

<div class="settings settings-screen">
  <Tabs
    label={t.settings}
    tabs={[
      { value: "models", label: t.models },
      { value: "audit", label: t.audit },
      ...(extensions
        ? [
            { value: "skills", label: t.skills },
            { value: "agents", label: t.agents },
            { value: "mcp", label: t.mcp },
            { value: "hooks", label: t.hooks },
          ]
        : []),
    ]}
    bind:value={tab}
  >
    {#snippet panel(value)}
      <!-- Only the one shown: each asks the server when it appears. -->
      {#if value === tab && value === "models"}
        <ModelList {models} {lang} />
      {:else if value === tab && value === "audit"}
        <AuditList {models} {lang} {sessions} {workspace} />
      {:else if value === tab && extending && extensions}
        <ExtensionList ext={extensions} section={extending} {lang} {workspace} {folder} />
      {/if}
      {#if value === tab && onguide}
        <div class="row"><Button variant="ghost" onclick={onguide}>{t.openGuide}</Button></div>
      {/if}
    {/snippet}
    {#snippet end()}
      {#if onclose}<IconButton label={t.close} icon="x" onclick={onclose} />{/if}
    {/snippet}
  </Tabs>
</div>
