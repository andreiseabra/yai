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
  import type { Agent } from "../src/agent/controller.svelte";
  import ApprovalCard from "../src/components/ApprovalCard.svelte";
  import Conversation from "../src/components/Conversation.svelte";
  import ModelBadge from "../src/components/ModelBadge.svelte";
  import ModeSelector from "../src/components/ModeSelector.svelte";
  import QuestionCard from "../src/components/QuestionCard.svelte";
  import TodoList from "../src/components/TodoList.svelte";
  import { visible } from "../src/approval";
  import Settings from "../src/components/Settings.svelte";
  import OnboardingGuide from "../src/components/Onboarding.svelte";
  import type { Onboarding } from "../src/onboarding/controller.svelte";
  import type { Models } from "../src/models/controller.svelte";
  import type { Extensions } from "../src/extensions/controller.svelte";

  let {
    live = false,
    lang = "pt-BR",
    status,
    editor = sampleEditor(),
    terminal,
    agent,
    ready = false,
    model,
    context = 0,
    models,
    extensions,
    onboarding,
    onlanguage,
  }: {
    live?: boolean;
    lang?: Lang;
    status?: Snippet;
    editor?: Editor;
    terminal?: TerminalIO;
    agent?: Agent;
    /** The server takes messages. */
    ready?: boolean;
    /** The model's display name and window. */
    model?: string;
    context?: number;
    /** The settings area: models and audit. */
    models?: Models;
    extensions?: Extensions;
    /** The first-run guide, over the conversation while open. */
    onboarding?: Onboarding;
    onlanguage?: (lang: Lang) => void;
  } = $props();
  let area = $state<"agent" | "settings">("agent");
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

  let tasks = $state(true);
  const chat = $derived(agent?.chat);
  const talking = $derived(!!chat && (chat.items.length > 0 || agent?.current !== undefined));
  const approval = $derived(chat?.approvals[0]);
  // A question card has taken the message box's place at least once.
  let carded = $state(false);
  $effect.pre(() => {
    if (chat?.question) carded = true;
  });
  const listed = $derived(
    agent?.sessions.map((session) => ({ id: session.id, label: visible(session.title ?? t.untitled) })) ?? [],
  );
  const title = $derived(listed.find((entry) => entry.id === agent?.current)?.label ?? t.newSession);
  // A new session takes the folder open in the editor; a started one keeps its own.
  const folder = $derived(agent?.current === undefined ? editor.folder?.name : agent.folder);
</script>

<svelte:window bind:innerWidth={width} />

<div class={["shell", open && "shell-split", narrow && "shell-narrow", covering && "shell-covered"]}>
  <Titlebar
    title={onboarding?.open ? t.guide : area === "settings" ? t.settings : title}
    {tasks}
    ontasks={chat?.todos.length ? () => (tasks = !tasks) : undefined}
    {lang}
    {status}
    soon={live}
    panel={open}
    onpanel={() => (open = !open)}
  />
  <Rail
    {lang}
    soon={live}
    enabled={models ? ["settings"] : []}
    current={area}
    onselect={(chosen) => {
      if (chosen === "agent" || (chosen === "settings" && models)) {
        // Going elsewhere skips the guide.
        if (onboarding?.open) void onboarding.finish();
        area = chosen;
      }
    }}
  />
  <Sidebar
    {lang}
    soon={live}
    pinned={live ? [] : pinned}
    recent={live ? listed : recent}
    current={listed.some((entry) => entry.id === agent?.current) ? agent?.current : undefined}
    onnew={agent &&
      (() => {
        if (onboarding?.open) void onboarding.finish();
        area = "agent";
        agent.newSession();
      })}
    onselect={(id) => {
      if (onboarding?.open) void onboarding.finish();
      area = "agent";
      const session = agent?.sessions.find((session) => session.id === id);
      if (session) void agent?.open(session);
    }}
    locked={agent?.locked}
  />
  <main class={["main", onboarding?.open || area === "settings" ? "main-settings" : talking && "main-chat"]}>
    {#if onboarding?.open}
      <OnboardingGuide {onboarding} {lang} {onlanguage} onfinish={() => (area = "agent")} />
    {:else if area === "settings" && models}
      <Settings
        {models}
        {extensions}
        {lang}
        sessions={listed}
        workspace={editor.folder?.workspace}
        folder={editor.folder?.name}
        onguide={onboarding?.reopen}
      />
    {:else}
    {#if talking && chat}
      <Conversation items={chat.items} hidden={chat.hidden} {lang} />
    {:else}
      <h2 class="greeting">{greeting}</h2>
    {/if}
    {#if agent && chat}
      <div class="dock">
        {#if tasks && chat.todos.length}
          <div class="card"><TodoList items={chat.todos} {lang} /></div>
        {/if}
        {#if agent.mode === "full_access" && folder}
          <p class="notice-error" role="status">{t.fullAccess}</p>
        {/if}
        {#if approval}
          <!-- A card of its own for each request: no focus or text goes from one to the next. -->
          {#key `${agent.current}/${approval.id}`}
            <ApprovalCard request={approval} {lang} ondecide={(d) => void agent.decide(approval.id, d)} />
          {/key}
        {/if}
        {#if chat.question}
          {#key chat.question.question_id}
            <QuestionCard autofocus questions={chat.question.questions} {lang} onanswer={(a) => void agent.answer(a)} />
          {/key}
          <!-- Also for a session picked up while it waits: nothing says it is running. -->
          <div><Button onclick={() => agent.stop()}>{t.stop}</Button></div>
        {:else}
          <Composer
            {lang}
            bind:text={agent.draft}
            pending
            disabled={!ready}
            busy={chat.busy}
            refocus={carded}
            suggestion={agent.suggestion}
            enterSends={agent.tabEnter}
            onkey={() => agent.stopGuessing()}
            {folder}
            onfolder={agent.current === undefined && !chat.busy ? () => void editor.openFolder() : undefined}
            context={{ used: chat.used, total: agent.window || context }}
            onsend={(text) => void agent.send(text, editor.folder ?? null)}
            onstop={() => void agent.stop()}
          >
            {#snippet controls()}
              {#if folder}
                <ModeSelector {lang} disabled={agent.opening} bind:mode={() => agent.mode, (mode) => void agent.setMode(mode)} />
              {/if}
              {#if model}
                <ModelBadge
                  name={model}
                  speed={chat.speed}
                  {lang}
                  onclick={models && (() => (area = "settings"))}
                />
              {/if}
            {/snippet}
          </Composer>
        {/if}
      </div>
    {:else if live}
      <Composer {lang} soon />
    {:else}
      <Composer model="Tucano" mode="Automático" context={{ used: 8192, total: 32768 }} />
    {/if}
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
