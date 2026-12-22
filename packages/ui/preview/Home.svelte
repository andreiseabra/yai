<!-- The wireframe's first screen: the chat, and the panel beside it. The catalogue shows it with
  sample data; the app (`live`) shows it empty, with what does not work yet disabled. -->
<script lang="ts">
  import BrowserPanel from "../src/components/BrowserPanel.svelte";
  import Composer from "../src/components/Composer.svelte";
  import Rail from "../src/components/Rail.svelte";
  import RightPanel from "../src/components/RightPanel.svelte";
  import Sidebar from "../src/components/Sidebar.svelte";
  import Terminal from "../src/components/Terminal.svelte";
  import TerminalPanel from "../src/components/TerminalPanel.svelte";
  import Button from "../src/components/Button.svelte";
  import type { TerminalIO } from "../src/terminal/session";
  import Titlebar from "../src/components/Titlebar.svelte";
  import { panelCovers, sidebarFits } from "../src/layout";
  import { emptyPanel } from "../src/panel";
  import EditorDialogs from "../src/components/EditorDialogs.svelte";
  import EmptyState from "../src/components/EmptyState.svelte";
  import type { Editor } from "../src/editor/controller.svelte";
  import EditorPanel from "./EditorPanel.svelte";
  import { sampleEditor } from "./sample";

  import type { Snippet } from "svelte";
  import { type Lang, messages } from "../src/i18n";

  let {
    live = false,
    lang = "pt-BR",
    status,
    editor = sampleEditor(),
    terminal,
  }: { live?: boolean; lang?: Lang; status?: Snippet; editor?: Editor; terminal?: TerminalIO } = $props();
  const t = $derived(messages[lang]);
  const hour = new Date().getHours();
  const greeting = $derived(
    !live
      ? "Boa tarde, Andrei!"
      : hour >= 5 && hour < 12
        ? t.goodMorning
        : hour >= 12 && hour < 18
          ? t.goodAfternoon
          : t.goodEvening,
  );
  const pinned = [
    { id: "1", label: "Projeto", icon: "folder-open" },
    { id: "2", label: "Pesquisa na rede", nested: true },
    { id: "3", label: "VPS adequada" },
  ];
  const recent = [{ id: "4", label: "Teste de implementação" }];

  let open = $state(false);
  let panel = $state(emptyPanel());
  // Kept here: the chosen width outlives the panel.
  let share = $state(50);
  let width = $state(0);
  let expanded = $state(false);
  // The panel covers the chat in a narrow window, or when dragged over it.
  const covering = $derived(open && (expanded || panelCovers(width)));
  const narrow = $derived(!sidebarFits(width));
</script>

<svelte:window bind:innerWidth={width} />

<div class={["shell", open && "shell-split", narrow && "shell-narrow", covering && "shell-covered"]}>
  <Titlebar
    title={t.newSession}
    {lang}
    {status}
    soon={live}
    panel={open}
    onpanel={() => (open = !open)}
  />
  <Rail {lang} soon={live} />
  <Sidebar {lang} soon={live} pinned={live ? [] : pinned} recent={live ? [] : recent} />
  <main class="main">
    <h2 class="greeting">{greeting}</h2>
    {#if live}
      <Composer {lang} soon />
    {:else}
      <Composer model="Tucano" mode="Automático" context={{ used: 8192, total: 32768 }} />
    {/if}
  </main>
  {#if panel.tabs.length || open}
    <!-- Hidden rather than removed: closing the panel keeps its tabs. -->
    <div class="panel-slot" hidden={!open}>
      <RightPanel bind:panel bind:share bind:expanded {lang} soon={live ? (terminal ? ["browser"] : ["browser", "terminal"]) : []}>
        {#snippet content(kind)}
          {#if kind === "editor"}
            <EditorPanel {editor} {lang} {live} />
          {:else if kind === "terminal" && terminal}
            {#if editor.folder}
              <Terminal io={terminal} workspace={editor.folder.workspace} {lang} />
            {:else}
              <EmptyState title={t.terminalFolder}>
                <Button variant="primary" onclick={() => editor.openFolder()}>{t.openFolder}</Button>
              </EmptyState>
            {/if}
          {:else if live}
            <EmptyState title={t.nothingYet} />
          {:else if kind === "browser"}
            <BrowserPanel />
          {:else}
            <TerminalPanel output={"projeto % cargo test\ntest result: ok. 3 passed; 0 failed"} />
          {/if}
        {/snippet}
      </RightPanel>
    </div>
  {/if}
</div>
<EditorDialogs {editor} {lang} />
