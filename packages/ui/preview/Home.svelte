<!-- The wireframe's first screen, with its sample data: the chat, and the panel beside it. -->
<script lang="ts">
  import BrowserPanel from "../src/components/BrowserPanel.svelte";
  import Composer from "../src/components/Composer.svelte";
  import Rail from "../src/components/Rail.svelte";
  import RightPanel from "../src/components/RightPanel.svelte";
  import Sidebar from "../src/components/Sidebar.svelte";
  import TerminalPanel from "../src/components/TerminalPanel.svelte";
  import Titlebar from "../src/components/Titlebar.svelte";
  import { tooNarrow } from "../src/layout";
  import { emptyPanel } from "../src/panel";
  import EditorPanel from "./EditorPanel.svelte";

  let open = $state(false);
  let panel = $state(emptyPanel());
  // Kept here: the chosen width outlives the panel.
  let share = $state(50);
  let width = $state(0);
  const full = $derived(tooNarrow(width, open));
  let squeezed = false;

  // Shrinking the window past the limit puts the chat over everything; the panel keeps its tabs
  // and comes back over the whole screen from the same button.
  $effect(() => {
    const narrow = tooNarrow(width, true);
    if (narrow && !squeezed) open = false;
    squeezed = narrow;
  });
</script>

<svelte:window bind:innerWidth={width} />

<div class={["shell", open && "shell-split", full && "shell-full", full && open && "shell-panel"]}>
  <Titlebar title="Nova sessão" panel={open} onpanel={() => (open = !open)} />
  <Rail />
  <Sidebar
    pinned={[
      { id: "1", label: "Projeto", icon: "folder-open" },
      { id: "2", label: "Pesquisa na rede", nested: true },
      { id: "3", label: "VPS adequada" },
    ]}
    recent={[{ id: "4", label: "Teste de implementação" }]}
  />
  <main class="main">
    <h2 class="greeting">Boa tarde, Andrei!</h2>
    <Composer model="Tucano" mode="Automático" context={{ used: 8192, total: 32768 }} />
  </main>
  {#if panel.tabs.length || open}
    <!-- Hidden rather than removed: closing the panel keeps its tabs. -->
    <div class="panel-slot" hidden={!open}>
      <RightPanel bind:panel bind:share onclose={full ? () => (open = false) : undefined}>
        {#snippet content(kind)}
          {#if kind === "editor"}
            <EditorPanel />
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
