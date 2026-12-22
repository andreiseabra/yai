<!-- The code editor, laid out like VS Code's. Sample project; the real editor (CodeMirror)
  and terminal (xterm.js) come with the app. -->
<script lang="ts">
  import IconButton from "../src/components/IconButton.svelte";
  import FileIcon from "../src/components/FileIcon.svelte";
  import Rail from "../src/components/Rail.svelte";
  import StatusBar from "../src/components/StatusBar.svelte";
  import TabBar from "../src/components/TabBar.svelte";
  import Tabs from "../src/components/Tabs.svelte";
  import TreeView, { type Node } from "../src/components/TreeView.svelte";
  import { fileIcon } from "../src/fileIcon";
  import { messages } from "../src/i18n";

  const t = messages["pt-BR"];
  const soon = (name: string) => t.soon.replace("{name}", name);

  const file = (id: string): Node => ({ id, name: id.slice(id.lastIndexOf("/") + 1) });
  const folder = (id: string, children: Node[] = []): Node => ({ ...file(id), children });
  const nodes: Node[] = [
    folder("dist"),
    folder("docs", [file("docs/guia.md")]),
    folder("node_modules"),
    folder("public", [file("public/logo.svg")]),
    folder("scripts", [file("scripts/build.sh")]),
    folder("src", [file("src/main.rs"), file("src/app.ts"), file("src/App.svelte"), file("src/app.css")]),
    folder("tests", [file("tests/soma.py")]),
    file(".gitignore"),
    file("Cargo.lock"),
    file("Cargo.toml"),
    file("index.html"),
    file("LICENSE"),
    file("package.json"),
    file("README.md"),
    file("vite.config.ts"),
  ];
  const sources: Record<string, string> = {
    "src/main.rs": 'fn soma(a: u32, b: u32) -> u32 {\n    a + b\n}\n\nfn main() {\n    println!("{}", soma(1, 2));\n}',
    "src/app.ts": 'export const nome = "yai";',
  };

  let open = $state(["src/main.rs", "src/app.ts"]);
  let current = $state<string | undefined>("src/main.rs");
  let explorer = $state(true);
  let bottom = $state(true);
  let panelTab = $state("terminal");
  let tree = $state(0);
  let expanded = $state(["src"]);

  const name = (id: string) => file(id).name;
  const tabs = $derived(open.map((id) => ({ id, name: name(id) })));
  const lines = $derived(current ? (sources[current] ?? "").split("\n") : []);

  const languages: Record<string, string> = { rust: "Rust", typescript: "TypeScript" };
  const status = $derived([
    "main",
    t.diagnostics,
    ...(current
      ? [t.position.replace("{line}", "1").replace("{column}", "1"), "UTF-8", languages[fileIcon(name(current))] ?? ""]
      : []),
  ].filter(Boolean));

  function show(id: string) {
    if (!open.includes(id)) open.push(id);
    current = id;
  }

  function close(id: string) {
    const at = open.indexOf(id);
    open = open.filter((other) => other !== id);
    if (current === id) current = open[Math.min(at, open.length - 1)];
  }

  /** Drawn again from scratch, with every folder closed. */
  function collapse() {
    expanded = [];
    tree += 1;
  }
</script>

<div class="editor-screen">
  <header class="editor-top">
    <div>
      <IconButton label={soon(t.back)} icon="arrow-left" disabled />
      <IconButton label={soon(t.forward)} icon="arrow-right" disabled />
    </div>
    <input class="input editor-search" type="text" aria-label={soon(t.search)} placeholder="projeto" disabled />
    <div>
      <IconButton label={t.leftPanel} icon="panel-left" pressed={explorer} onclick={() => (explorer = !explorer)} />
      <IconButton label={t.bottomPanel} icon="panel-bottom" pressed={bottom} onclick={() => (bottom = !bottom)} />
      <IconButton label={soon(t.rightPanel)} icon="panel-right" disabled />
    </div>
  </header>
  <Rail />
  <aside class="explorer" aria-label={t.explorer} hidden={!explorer}>
      <div class="explorer-head"><h2>{t.explorer}</h2></div>
      <div class="explorer-head">
        <h2>projeto</h2>
        <span class="explorer-actions">
          <IconButton label={soon(t.newFile)} icon="file-plus" disabled />
          <IconButton label={soon(t.newFolder)} icon="folder-plus" disabled />
          <IconButton label={soon(t.refresh)} icon="refresh-cw" disabled />
          <IconButton label={t.collapseAll} icon="copy-minus" onclick={collapse} />
        </span>
      </div>
      <div class="explorer-tree">
        {#key tree}
          <TreeView {nodes} {current} open={expanded} onopen={show} />
        {/key}
      </div>
      <p class="explorer-section">{soon(t.outline)}</p>
      <p class="explorer-section">{soon(t.timeline)}</p>
  </aside>
  <main class="editor-main">
    <TabBar {tabs} {current} onselect={show} onclose={close} />
    {#if current}
      <p class="breadcrumbs">
        {current.split("/").slice(0, -1).join(" › ")}
        {#if current.includes("/")}›{/if}
        <FileIcon name={fileIcon(name(current))} />{name(current)}
      </p>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (it scrolls) -->
      <ol class="code-lines" tabindex="0" aria-label={name(current)}>
        {#each lines as line, index (index)}<li>{line}</li>{/each}
      </ol>
    {:else}
      <p class="editor-empty">{t.noFile}</p>
    {/if}
    <section class="bottom-panel" aria-label={t.bottomPanel} hidden={!bottom}>
        <Tabs
          label={t.bottomPanel}
          bind:value={panelTab}
          tabs={[
            { value: "problems", label: t.problems },
            { value: "output", label: t.output },
            { value: "debug", label: t.debugConsole },
            { value: "terminal", label: t.terminal },
            { value: "ports", label: t.ports },
          ]}
        >
          {#snippet panel(tab)}
            {#if tab === "terminal"}
              <pre class="code">projeto % cargo test
test result: ok. 3 passed; 0 failed</pre>
            {:else}
              <p class="muted">{tab === "problems" ? t.noProblems : t.nothingYet}</p>
            {/if}
          {/snippet}
        </Tabs>
    </section>
  </main>
  <StatusBar items={status} />
</div>
