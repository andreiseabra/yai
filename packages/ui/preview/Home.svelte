<!-- The wireframe's first screen, with its sample data. -->
<script lang="ts">
  import Composer from "../src/components/Composer.svelte";
  import Rail from "../src/components/Rail.svelte";
  import Sidebar from "../src/components/Sidebar.svelte";
  import Titlebar from "../src/components/Titlebar.svelte";
</script>

<div class="shell">
  <Titlebar title="Nova sessão" />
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
</div>
