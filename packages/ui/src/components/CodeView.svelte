<!-- CodeMirror over the current file. The state belongs to the file, not to the view. -->
<script lang="ts">
  import { EditorView } from "@codemirror/view";
  import { untrack } from "svelte";
  import type { Doc } from "../editor/controller.svelte";

  let { doc, reveal = 0 }: { doc: Doc; reveal?: number } = $props();

  let view = $state.raw<EditorView>();
  let shown: Doc | undefined;
  let revealed = 0;

  function mount(parent: HTMLElement) {
    // Made once: what changes afterwards is followed below, not by making it again.
    const first = untrack(() => doc);
    const editor = new EditorView({
      parent,
      state: untrack(() => first.state),
      dispatchTransactions: (transactions, view) => {
        view.update(transactions);
        if (shown) shown.state = view.state;
      },
    });
    shown = first;
    view = editor;
    return () => {
      if (shown) shown.scroll = editor.scrollSnapshot();
      editor.destroy();
      shown = undefined;
      view = undefined;
    };
  }

  $effect(() => {
    const state = doc.state;
    const asked = reveal;
    if (!view) return;
    const other = shown !== doc;
    if (other && shown) shown.scroll = view.scrollSnapshot();
    shown = doc;
    // Not ours: another file, a reload, or another view of the same file.
    if (view.state !== state) view.setState(state);
    if (other && doc.scroll) view.dispatch({ effects: doc.scroll });
    if (asked !== revealed) {
      revealed = asked;
      view.dispatch({ effects: EditorView.scrollIntoView(view.state.selection.main.head, { y: "center" }) });
      view.focus();
    }
  });
</script>

<div class="code-editor" {@attach mount}></div>
