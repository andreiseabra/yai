<!-- The code editor tab of the right panel, laid out like VS Code. Without an `editor` it shows a sample
  project; the app gives it the folder the user opened. -->
<script lang="ts">
  import { visible } from "../src/approval";
  import CodeView from "../src/components/CodeView.svelte";
  import Button from "../src/components/Button.svelte";
  import Field from "../src/components/Field.svelte";
  import FileIcon from "../src/components/FileIcon.svelte";
  import IconButton from "../src/components/IconButton.svelte";
  import StatusBar from "../src/components/StatusBar.svelte";
  import TabBar from "../src/components/TabBar.svelte";
  import Tabs from "../src/components/Tabs.svelte";
  import TreeView, { type Node } from "../src/components/TreeView.svelte";
  import type { Editor } from "../src/editor/controller.svelte";
  import { languageOf } from "../src/editor/languages";
  import { fileIcon } from "../src/fileIcon";
  import { type Lang, messages, unavailable } from "../src/i18n";
  import { sampleEditor } from "./sample";

  let {
    editor = sampleEditor(),
    lang = "pt-BR",
    live = false,
  }: { editor?: Editor; lang?: Lang; live?: boolean } = $props();
  const t = $derived(messages[lang]);
  const soon = (name: string) => unavailable(lang, name);

  let explorer = $state(true);
  let searchView = $state(false);
  let query = $state("");
  // In a narrow panel the explorer lies over the code.
  let width = $state(0);
  let measured = false;
  $effect(() => {
    // A panel that opens narrow shows the code first, if there is any.
    if (!width || measured) return;
    measured = true;
    if (width < 480 && editor.docs.length) explorer = false;
  });
  // The terminal and the problems below are still a sample.
  let bottom = $state(true);
  let panelTab = $state("terminal");

  const name = (id: string) => id.slice(id.lastIndexOf("/") + 1);
  const nodes = $derived.by(() => {
    const under = (dir: string): Node[] =>
      editor.children(dir).map((entry) => ({
        id: entry.path,
        name: visible(entry.name),
        ...(entry.dir ? { children: under(entry.path) } : {}),
      }));
    return under("");
  });
  const truncated = $derived(["", ...editor.expanded].some((dir) => editor.truncated(dir)));
  const tabs = $derived(editor.docs.map((doc) => ({ id: doc.path, name: visible(name(doc.path)), unsaved: doc.dirty })));
  const current = $derived(editor.doc);

  const status = $derived.by(() => {
    const items = live ? [] : ["main", t.diagnostics];
    if (!current) return items;
    const head = current.state.selection.main.head;
    const line = current.state.doc.lineAt(head);
    const ending = { lf: "LF", crlf: "CRLF", cr: "CR", mixed: t.mixedEndings }[current.info.line_ending];
    return [
      ...items,
      t.position.replace("{line}", String(line.number)).replace("{column}", String(head - line.from + 1)),
      current.info.bom ? "UTF-8 BOM" : "UTF-8",
      ending,
      languageOf(current.path)?.name ?? t.plainText,
    ];
  });

  const errors = $derived<Record<string, string>>({
    binary: t.errorBinary,
    not_utf8: t.errorNotUtf8,
    too_large: t.errorTooLarge,
    not_found: t.errorNotFound,
    outside: t.errorOutside,
    private: t.errorPrivate,
    protected: t.errorProtected,
    read_only: t.errorReadOnly,
    unknown_workspace: t.errorWorkspace,
    unavailable: t.errorUnavailable,
  });

  async function show(path: string) {
    await editor.openFile(path);
    if (width && width < 480 && editor.current === path) explorer = false;
  }

  async function found(at: number) {
    const match = editor.results?.matches[at];
    if (!match) return;
    await editor.openMatch(match);
    if (width && width < 480) explorer = false;
  }

  function keydown(event: KeyboardEvent) {
    if (!(event.metaKey || event.ctrlKey) || event.altKey) return;
    const key = event.key.toLowerCase();
    if (key === "s") void editor.save();
    else if (key === "f" && event.shiftKey) [explorer, searchView] = [true, true];
    else return;
    event.preventDefault();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions (shortcuts of what is inside) -->
<div class="editor-screen" bind:clientWidth={width} onkeydown={keydown}>
  <aside class="explorer" aria-label={t.explorer} hidden={!explorer}>
    <div class="explorer-head">
      <h2>{t.explorer}</h2>
      <span class="explorer-actions">
        <IconButton label={t.openFolder} icon="folder-open" onclick={() => editor.openFolder()} />
        <IconButton
          label={t.searchFolder}
          icon="search"
          pressed={searchView}
          disabled={!editor.folder}
          onclick={() => (searchView = !searchView)}
        />
      </span>
    </div>
    {#if !editor.folder}
      <div class="explorer-empty">
        <Button variant="primary" onclick={() => editor.openFolder()}>{t.openFolder}</Button>
      </div>
    {:else if searchView}
      <form
        class="explorer-search"
        onsubmit={(event) => {
          event.preventDefault();
          void editor.search(query);
        }}
      >
        <Field label={t.searchFor} bind:value={query} />
      </form>
      <div class="explorer-tree" aria-live="polite">
        {#if editor.searching}
          <p class="muted">{t.searching}</p>
        {:else if editor.results}
          <ul class="tree">
            {#each editor.results.matches as match, at (at)}
              <li>
                <button class="tree-row search-match" type="button" onclick={() => found(at)}>
                  <span class="muted">{visible(match.path)}:{match.line}</span>
                  <span class="search-text">{visible(match.text)}</span>
                </button>
              </li>
            {:else}
              <li class="muted">{t.noResults}</li>
            {/each}
          </ul>
          {#if editor.results.truncated}<p class="muted">{t.truncated}</p>{/if}
        {/if}
      </div>
    {:else}
      <div class="explorer-head">
        <h2>{visible(editor.folder.name)}</h2>
        <span class="explorer-actions">
          <IconButton label={soon(t.newFile)} icon="file-plus" disabled />
          <IconButton label={soon(t.newFolder)} icon="folder-plus" disabled />
          <IconButton label={t.refresh} icon="refresh-cw" onclick={() => editor.refresh()} />
          <IconButton label={t.collapseAll} icon="copy-minus" onclick={() => (editor.expanded = [])} />
        </span>
      </div>
      <div class="explorer-tree">
        <TreeView
          {nodes}
          {lang}
          current={editor.current}
          open={editor.expanded}
          onopen={show}
          ontoggle={(dir, open) => editor.toggle(dir, open)}
        />
        {#if truncated}<p class="muted">{t.truncated}</p>{/if}
      </div>
    {/if}
    <p class="explorer-section">{soon(t.outline)}</p>
    <p class="explorer-section">{soon(t.timeline)}</p>
  </aside>
  <div class="editor-main">
    <div class="editor-bar">
      <IconButton label={t.explorer} icon="panel-left" pressed={explorer} onclick={() => (explorer = !explorer)} />
      <TabBar {tabs} {lang} current={editor.current} onselect={show} onclose={(path) => editor.close(path)} />
      {#if live}
        <IconButton label={soon(t.bottomPanel)} icon="panel-bottom" disabled />
      {:else}
        <IconButton label={t.bottomPanel} icon="panel-bottom" pressed={bottom} onclick={() => (bottom = !bottom)} />
      {/if}
    </div>
    <p class="editor-error" role="alert" hidden={!editor.error}>
      {#if editor.error}
        {editor.error.path ? `${visible(editor.error.path)}: ` : ""}{errors[editor.error.code] ?? t.errorOther}
      {/if}
    </p>
    {#if current}
      <p class="breadcrumbs">
        {visible(current.path.split("/").slice(0, -1).join(" › "))}
        {#if current.path.includes("/")}›{/if}
        <FileIcon name={fileIcon(name(current.path))} />{visible(name(current.path))}
      </p>
      <CodeView doc={current} reveal={editor.reveal} />
    {:else}
      <p class="editor-empty">{t.noFile}</p>
    {/if}
    {#if !live}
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
    {/if}
    <StatusBar items={status} {lang} />
  </div>
</div>
