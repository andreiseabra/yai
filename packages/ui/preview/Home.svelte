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

  import { type Snippet, untrack } from "svelte";
  import { type Lang, messages } from "../src/i18n";
  import type { Agent } from "../src/agent/controller.svelte";
  import ApprovalCard from "../src/components/ApprovalCard.svelte";
  import Conversation from "../src/components/Conversation.svelte";
  import Dialog from "../src/components/Dialog.svelte";
  import FolderMenu from "../src/components/FolderMenu.svelte";
  import ModelMenu from "../src/components/ModelMenu.svelte";
  import SessionDialogs from "../src/components/SessionDialogs.svelte";
  import ModeSelector from "../src/components/ModeSelector.svelte";
  import QuestionCard from "../src/components/QuestionCard.svelte";
  import ActivityPanel from "../src/components/ActivityPanel.svelte";
  import CommandPalette from "../src/components/CommandPalette.svelte";
  import { recall, remember } from "../src/remember";
  import { visible } from "../src/approval";
  import { working } from "../src/agent/state";
  import { notify } from "../src/notices.svelte";
  import Notices from "../src/components/Notices.svelte";
  import type { ParseMarkdown } from "../src/markdown";
  import { baseName, type Entry, type SessionAction } from "../src/sessions";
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
    markdown,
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
    /** Draws the answers' Markdown; without it they show as text. */
    markdown?: ParseMarkdown;
  } = $props();
  let settings = $state(false);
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
  const sample: Entry[] = [
    { id: "2", label: "Pesquisa na rede", workspace: "/sample/Projeto", pinned: true, mode: "manual" },
    { id: "3", label: "VPS adequada", pinned: true },
    { id: "4", label: "Teste de implementação" },
  ];

  let open = $state(false);
  let panel = $state(emptyPanel());
  // Kept here: the chosen width outlives the panel.
  let share = $state(50);
  let width = $state(0);
  let expanded = $state(false);
  // The panel covers the chat in a narrow window, or when dragged over it.
  const covering = $derived(open && (expanded || panelCovers(width)));
  const narrow = $derived(!sidebarFits(width));

  let activity = $state(false);
  let collapsed = $state(recall("yai.sidebar.collapsed", false));
  let searching = $state(false);
  const chat = $derived(agent?.chat);
  const talking = $derived(!!chat && (chat.items.length > 0 || chat.busy || agent?.current !== undefined));
  const approval = $derived(chat?.approvals[0]);
  // A question card has taken the message box's place at least once.
  let carded = $state(false);
  $effect.pre(() => {
    if (chat?.question) carded = true;
  });
  const listed: Entry[] = $derived(
    agent?.sessions.map((session) => ({
      id: session.id,
      label: visible(session.title ?? t.untitled),
      title: session.title,
      workspace: visible(session.workspace),
      pinned: session.pinned,
      // Another one is picked up in manual.
      mode: session.id === agent.current ? agent.mode : ("manual" as const),
    })) ?? [],
  );
  const shown = $derived(live ? listed : sample);
  /** Only a started conversation has options. */
  const open_session = $derived(listed.find((entry) => entry.id === agent?.current));
  let asking = $state.raw<{ kind: "rename" | "archive" | "delete"; entry: Entry }>();

  function act(entry: Entry, action: SessionAction) {
    if (!agent) return;
    if (action.kind === "rename" || action.kind === "archive" || action.kind === "delete") asking = { kind: action.kind, entry };
    else if (action.kind === "pin") void agent.pin(entry.id, !entry.pinned);
    else if (action.kind === "fork") void agent.fork(entry.id);
    else void agent.setSessionMode(entry.id, action.mode);
  }
  const title = $derived(listed.find((entry) => entry.id === agent?.current)?.label ?? t.newSession);
  // A new session takes the folder open in the editor; a started one keeps its own.
  const folder = $derived(agent?.current === undefined ? editor.folder?.name : agent.folder);

  $effect(() => {
    const workspace = editor.folder?.workspace;
    untrack(() => agent?.inFolder(workspace));
  });

  // Asked again for another session or folder, and when a turn ends.
  $effect(() => {
    void [agent?.current, chat?.busy, editor.folder?.workspace];
    if (activity && agent) untrack(() => void agent.loadActivity());
  });

  function choose(id: string) {
    if (onboarding?.open) void onboarding.finish();
    const session = agent?.sessions.find((session) => session.id === id);
    if (session) void agent?.open(session);
  }
  // What the other areas could not do is said in the box at the top.
  $effect(() => {
    const error = editor.error;
    if (error) untrack(() => notify({ code: error.code, subject: error.path && visible(error.path) }));
  });
  $effect(() => {
    const error = models?.error;
    if (error) untrack(() => notify({ code: error.code, message: visible(error.message) }));
  });
  $effect(() => {
    const error = extensions?.error;
    if (error) untrack(() => notify({ code: error.code, message: visible(error.message) }));
  });
  // Texts, so that asking again does not say the same one twice.
  const broken = $derived(extensions?.overview?.problems.map(visible).join("\n"));
  const listFailed = $derived(models?.overview?.error);
  const downloadFailed = $derived(models?.overview?.download?.error);
  const calibrationFailed = $derived(models?.overview?.calibration?.error);
  $effect(() => {
    if (broken) untrack(() => notify({ message: broken }));
  });
  $effect(() => {
    if (listFailed) untrack(() => notify({ message: visible(listFailed) }));
  });
  $effect(() => {
    if (downloadFailed) untrack(() => notify({ code: "download_failed", message: downloadFailed }));
  });
  $effect(() => {
    if (calibrationFailed) untrack(() => notify({ code: "calibration_failed", message: calibrationFailed }));
  });

  const found = $derived(
    shown.map((entry) => ({
      id: entry.id,
      label: entry.label,
      hint: baseName(entry.workspace ?? ""),
      disabled: agent?.locked && entry.id !== agent.current,
    })),
  );
</script>

<svelte:window bind:innerWidth={width} />

<Notices {lang} />

<div class={["shell", open && "shell-split", collapsed && "shell-collapsed", narrow && "shell-narrow", covering && "shell-covered"]}>
  <Titlebar
    title={onboarding?.open ? t.guide : title}
    session={onboarding?.open ? undefined : open_session}
    onaction={act}
    locked={agent?.locked}
    running={chat?.busy}
    tasks={activity}
    ontasks={agent && (() => (activity = !activity))}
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
    onselect={(chosen) => {
      if (chosen === "agent" || (chosen === "settings" && models)) {
        // Going elsewhere skips the guide.
        if (onboarding?.open) void onboarding.finish();
        settings = chosen === "settings";
      }
    }}
  />
  <Sidebar
    {lang}
    soon={live}
    pinned={shown.filter((entry) => entry.pinned)}
    recent={shown.filter((entry) => !entry.pinned)}
    onaction={agent && act}
    busy={chat?.busy}
    current={listed.some((entry) => entry.id === agent?.current) ? agent?.current : undefined}
    onnew={agent &&
      (() => {
        if (onboarding?.open) void onboarding.finish();
        agent.newSession();
      })}
    onselect={choose}
    locked={agent?.locked}
    onsearch={agent && (() => (searching = true))}
    {collapsed}
    oncollapse={() => {
      collapsed = !collapsed;
      remember("yai.sidebar.collapsed", collapsed);
    }}
  />
  {#if activity && agent}
    <ActivityPanel
      activity={agent.activity}
      todos={chat?.todos}
      context={agent.current === undefined ? undefined : { used: chat?.used ?? 0, total: agent.window || context }}
      {lang}
    />
  {/if}
  <main class={["main", onboarding?.open ? "main-settings" : talking && "main-chat"]}>
    {#if onboarding?.open}
      <OnboardingGuide {onboarding} {lang} {onlanguage} />
    {:else}
    {#if talking && chat}
      <Conversation items={chat.items} hidden={chat.hidden} working={working(chat)} queued={chat.queued} preparing={chat.preparing} {markdown} {lang} />
    {:else}
      <h2 class="greeting">{greeting}</h2>
    {/if}
    {#if agent && chat}
      <div class="dock">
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
            compact={talking}
            attachments={agent.attachments}
            onattach={() => void agent.attach()}
            onremove={(id) => void agent.detach(id)}
            disabled={!ready}
            busy={chat.busy}
            refocus={carded}
            suggestion={agent.suggestion}
            enterSends={agent.tabEnter}
            onkey={() => agent.stopGuessing()}
            context={{ used: chat.used, total: agent.window || context }}
            onsend={(text) => void agent.send(text, editor.folder ?? null)}
            onstop={() => void agent.stop()}
          >
            {#snippet folders()}
              <FolderMenu {editor} {folder} {lang} disabled={agent.current !== undefined || chat.busy} />
            {/snippet}
            {#snippet controls()}
              {#if folder}
                <ModeSelector {lang} disabled={agent.opening} bind:mode={() => agent.mode, (mode) => void agent.setMode(mode)} />
              {/if}
              {#if model && models}
                <ModelMenu name={visible(model)} {models} {lang} />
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
{#if settings && models}
  <Dialog title={t.settings} close={t.close} wide closable={false} bind:open={settings}>
    <Settings
      {models}
      {extensions}
      {lang}
      sessions={listed}
      workspace={editor.folder?.workspace}
      folder={editor.folder?.name}
      onclose={() => (settings = false)}
      onguide={onboarding &&
        (() => {
          settings = false;
          void onboarding.reopen();
        })}
    />
  </Dialog>
{/if}
{#if agent}
  <CommandPalette
    bind:open={searching}
    commands={found}
    title={t.searchSessions}
    placeholder={t.searchSessions}
    empty={t.noSessions}
    {lang}
    onrun={choose}
  />
{/if}
<SessionDialogs
  bind:pending={asking}
  {lang}
  onrename={(id, title) => void agent?.rename(id, title)}
  onarchive={(id) => void agent?.archive(id)}
  ondelete={(id) => void agent?.remove(id)}
/>
<EditorDialogs {editor} {lang} />
