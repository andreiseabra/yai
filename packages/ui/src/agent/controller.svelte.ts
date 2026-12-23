/** The session on screen and what the user does with it, over whatever carries it to the server. */
import { visible } from "../approval";
import type { AgentEvent, Answer, ApiError, ContextUse, Decision, Message, PermissionMode, Session } from "../protocol";
import { fail, notify } from "../notices.svelte";
import { apply, type Chat, emptyChat, fromHistory, push } from "./state";

export type AgentIO = {
  sessions(): Promise<Session[]>;
  /** `workspace` is a folder the user picked, or null for a chat without tools. */
  start(workspace: number | null, mode: PermissionMode): Promise<string>;
  resume(session: string, mode: PermissionMode): Promise<Message[]>;
  /** From now on `on` gets the session's events; the session watched before is left. */
  watch(session: string, on: (event: AgentEvent) => void): Promise<void>;
  send(session: string, text: string, attachments: string[]): Promise<unknown>;
  /** The system's file dialog: what was taken, and what was refused and why. */
  attach(): Promise<Picked>;
  detach(id: string): Promise<unknown>;
  /** What surrounds a session; null before one starts. */
  activity(session: string | null): Promise<Activity>;
  interrupt(session: string): Promise<void>;
  approve(session: string, request: string, decision: Decision): Promise<void>;
  answer(session: string, question: string, answers: Record<string, Answer>): Promise<void>;
  mode(session: string, mode: PermissionMode): Promise<void>;
  context(session: string): Promise<ContextUse>;
  /** Guesses the next prompt; `tab_enter` is the user's own setting. */
  suggest(session: string): Promise<Guess>;
  /** Drops the guess on its way: the server stops working on it. */
  cancelSuggestion(): Promise<void>;
  rename(session: string, title: string): Promise<unknown>;
  remove(session: string): Promise<unknown>;
  pin(session: string, pinned: boolean): Promise<unknown>;
  archive(session: string): Promise<unknown>;
  /** A copy of the session, ready to be opened. */
  fork(session: string): Promise<Session>;
};

export type Attached = { id: string; name: string; size: number };
export type Rejected = { name: string; reason: "binary" | "too_large" | "unreadable" | "too_many" };
export type Picked = { files: Attached[]; rejected: Rejected[] };

export type Activity = {
  folder: { name: string; path: string } | null;
  branch: string | null;
  instructions: string[];
  memory: string[];
  connectors: { name: string; state: string }[];
  outputs: string[];
};

export type Guess = { suggestion: string | null; tab_enter: boolean };

export type Folder = { workspace: number; name: string };

/** The last part of a path of any of the three systems. */
const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1);

export class Agent {
  chat = $state<Chat>(emptyChat());
  current = $state<string>();
  sessions = $state<Session[]>([]);
  mode = $state<PermissionMode>("manual");
  /** The folder of the session on screen; a session never changes it. */
  folder = $state<string>();
  #draft = $state("");
  /** The guess of the next prompt: ghost text, never sent by itself. */
  suggestion = $state("");
  tabEnter = $state(false);
  /** Files that go with the next message. */
  attachments = $state.raw<Attached[]>([]);
  #picking = false;
  /** Counts the times the pending files were let go: a dialog asked before is stale. */
  #dropped = 0;
  /** The folder last told; null before the first. */
  #workspace: number | null = null;
  #told = false;
  activity = $state.raw<Activity>();
  #looked = 0;
  /** Counts the guesses asked for and given up. */
  #guess = 0;
  #guessing = false;
  /** The window in tokens, once the session says. */
  window = $state(0);
  /** A session is being opened or started. */
  opening = $state(false);
  /** Counts the conversations shown: what arrives for an earlier one is dropped. */
  #shown = 0;
  /** Counts the times the events were asked for: only the latest ones are read. */
  #watching = 0;
  /** The last mode the session took, and the changes on their way to it. */
  #accepted: PermissionMode = "manual";
  #changes: Promise<void> = Promise.resolve();
  #asked = 0;

  constructor(private io: AgentIO) {}

  async attach(): Promise<void> {
    // One dialog at a time.
    if (this.#picking) return;
    this.#picking = true;
    const asked = this.#dropped;
    try {
      const { files, rejected } = await this.io.attach();
      if (asked !== this.#dropped) return this.#release(files);
      this.attachments = [...this.attachments, ...files];
      for (const file of rejected) notify({ code: `attach_${file.reason}`, subject: visible(file.name) });
    } catch (error) {
      this.#fail(error);
    } finally {
      this.#picking = false;
    }
  }

  async detach(id: string): Promise<void> {
    this.attachments = this.attachments.filter((file) => file.id !== id);
    await this.io.detach(id).catch(() => {});
  }

  /** Tells the other side to forget files that will not be sent. */
  #release(files: Attached[]): void {
    for (const file of files) void this.io.detach(file.id).catch(() => {});
  }

  /** What was picked belongs to what was on screen. */
  #drop(): void {
    this.#dropped++;
    this.#release(this.attachments);
    this.attachments = [];
  }

  /** The folder chosen for a new session; another one lets the pending files go. */
  inFolder(workspace: number | undefined): void {
    const next = workspace ?? null;
    if (this.#told && next !== this.#workspace) this.#drop();
    this.#told = true;
    this.#workspace = next;
  }

  /** Only the answer to the latest asking is kept. */
  async loadActivity(): Promise<void> {
    const asked = ++this.#looked;
    try {
      const activity = await this.io.activity(this.current ?? null);
      if (asked === this.#looked) this.activity = activity;
    } catch {
      if (asked === this.#looked) this.activity = undefined;
    }
  }

  get draft(): string {
    return this.#draft;
  }

  /** Typing comes first: the guess would only be in the way. */
  set draft(text: string) {
    this.#draft = text;
    if (text !== "") this.dismiss();
  }

  /** Gives up on the guess on its way; one already shown stays. */
  stopGuessing(): void {
    if (!this.#guessing) return;
    this.#guessing = false;
    this.#guess++;
    void this.io.cancelSuggestion().catch(() => {});
  }

  dismiss(): void {
    this.stopGuessing();
    this.suggestion = "";
  }

  /** In the background: nothing waits for it, and it failing is just none. */
  async #suggest(session: string): Promise<void> {
    this.dismiss();
    const asked = ++this.#guess;
    this.#guessing = true;
    try {
      const { suggestion, tab_enter } = await this.io.suggest(session);
      if (asked !== this.#guess) return;
      const quiet = !this.chat.busy && !this.chat.question && !this.chat.approvals.length && this.#draft === "";
      this.tabEnter = tab_enter;
      this.suggestion = quiet && suggestion ? visible(suggestion) : "";
    } catch {
      // No guess.
    } finally {
      if (asked === this.#guess) this.#guessing = false;
    }
  }

  /** A turn that would be stopped by leaving it. A question waits instead. */
  get locked(): boolean {
    return this.opening || (this.chat.busy && !this.chat.question);
  }

  #fail(error: unknown): void {
    fail(error);
  }

  async #watch(session: string): Promise<void> {
    const shown = this.#shown;
    const watching = ++this.#watching;
    await this.io.watch(session, (event) => {
      if (shown !== this.#shown || watching !== this.#watching) return;
      // Dropped messages come back to the box, to be sent again.
      if (event.type === "queued_dropped") {
        this.draft = [this.#draft, ...event.messages].filter(Boolean).join("\n");
        // Their files went with them over there.
        const lost = this.chat.queued.some((one) => one.files && event.messages.includes(one.text));
        if (lost) notify({ code: "queued_files_lost" });
      }
      apply(this.chat, event);
      if (event.type === "error") {
        notify({ code: event.code, message: visible(event.message) });
      }
      if (this.chat.busy || this.chat.question) this.dismiss();
      if (event.type === "result" && !event.truncated && this.#draft === "") void this.#suggest(session);
      if (event.type === "result" || event.type === "interrupted" || event.type === "error") {
        void this.#measure(session);
        void this.refresh();
      }
    });
  }

  async #measure(session: string): Promise<void> {
    const shown = this.#shown;
    try {
      const use = await this.io.context(session);
      if (shown !== this.#shown) return;
      this.window = use.window;
      this.chat.used = use.system + use.conversation + use.tool_results;
    } catch {
      // Only a number on screen: the next turn asks again.
    }
  }

  async refresh(): Promise<void> {
    try {
      // The cap is for what piles up: what the user pinned always shows.
      let others = 0;
      this.sessions = (await this.io.sessions()).filter((session) => session.pinned || others++ < 100);
    } catch {
      // The list stays as it was.
    }
  }

  #show(chat: Chat): void {
    this.#shown++;
    this.dismiss();
    this.#drop();
    this.chat = chat;
    this.window = 0;
    this.activity = undefined;
    // A permissive mode does not follow to another conversation.
    this.mode = this.#accepted = "manual";
  }

  newSession(): void {
    if (this.locked) return;
    this.#show(emptyChat());
    this.current = undefined;
    this.folder = undefined;
  }

  async open(session: Session): Promise<void> {
    if (this.locked || session.id === this.current) return;
    this.opening = true;
    try {
      const history = await this.io.resume(session.id, "manual");
      this.#show(fromHistory(history));
      this.current = session.id;
      this.folder = baseName(session.workspace);
      await this.#watch(session.id);
      await this.#measure(session.id);
    } catch (error) {
      this.#fail(error);
    } finally {
      this.opening = false;
    }
  }

  async send(text: string, folder: Folder | null): Promise<void> {
    this.dismiss();
    if (this.chat.question || this.opening || (this.chat.busy && this.current === undefined)) {
      this.draft = text;
      return;
    }
    if (this.chat.busy) return this.#queue(this.current!, text);
    this.draft = "";
    const files = this.attachments;
    this.attachments = [];
    this.chat.busy = true;
    const dropped = this.#dropped;
    try {
      let session = this.current;
      if (session === undefined) {
        this.opening = true;
        // Without a folder there are no tools, so no mode to hold.
        session = await this.io.start(folder?.workspace ?? null, folder ? this.mode : "manual");
        await this.#watch(session);
        this.current = session;
        this.folder = folder?.name;
      } else {
        // The stream may have ended. Watching again stops nothing: no turn runs.
        await this.#watch(session);
        await this.#changes;
      }
      push(this.chat, { kind: "user", text, echo: true, ...(files.length && { files: files.map((file) => visible(file.name)) }) });
      await this.io.send(session, text, files.map((file) => file.id));
      void this.refresh();
    } catch (error) {
      this.chat.busy = false;
      const last = this.chat.items.at(-1);
      if (last?.kind === "user" && last.text === text) this.chat.items.pop();
      this.draft = text;
      // Forgotten over there, or picked for what is no longer on screen: they do not come back.
      if ((error as ApiError | undefined)?.code === "unknown_attachment" || dropped !== this.#dropped) this.#release(files);
      else this.attachments = [...files, ...this.attachments];
      this.#fail(error);
    } finally {
      this.opening = false;
    }
  }

  /** Sent while a turn runs: it waits on screen until the server takes it. */
  async #queue(session: string, text: string): Promise<void> {
    this.draft = "";
    const files = this.attachments;
    this.attachments = [];
    const chat = this.chat;
    const id = chat.next++;
    chat.queued.push({ id, text, ...(files.length && { files: files.map((file) => visible(file.name)) }) });
    const dropped = this.#dropped;
    const ended = chat.ends.length;
    try {
      const reply = await this.io.send(session, text, files.map((file) => file.id));
      // Not queued: the turn had just ended, and this one started another.
      const at = chat.queued.findIndex((one) => one.id === id);
      if (at < 0 || (reply as { queued?: boolean } | undefined)?.queued) return;
      const boundary = chat.ends[ended];
      // The running turn has yet to be seen ending: the message waits for that.
      if (boundary === undefined) return void (chat.queued[at]!.next = true);
      // It ended during the wait: the message goes before what the new turn has said.
      const [one] = chat.queued.splice(at, 1);
      push(chat, { kind: "user", text, echo: true, ...(one?.files && { files: one.files }) });
      const bubble = chat.items.pop()!;
      const after = chat.items.findIndex((item) => item.id >= boundary);
      chat.items.splice(after < 0 ? chat.items.length : after, 0, bubble);
    } catch (error) {
      chat.queued = chat.queued.filter((one) => one.id !== id);
      if (dropped !== this.#dropped) this.#release(files);
      else {
        this.attachments = [...files, ...this.attachments];
        if (this.draft === "") this.draft = text;
      }
      this.#fail(error);
    }
  }

  async stop(): Promise<void> {
    if (this.current === undefined) return;
    try {
      await this.io.interrupt(this.current);
    } catch (error) {
      this.#fail(error);
    }
  }

  /** Answers the request with this id, if it still waits: never twice. */
  async decide(request: string, decision: Decision): Promise<void> {
    const at = this.chat.approvals.findIndex((waiting) => waiting.id === request);
    if (at < 0 || this.current === undefined) return;
    const [waiting] = this.chat.approvals.splice(at, 1);
    const shown = this.#shown;
    try {
      await this.io.approve(this.current, request, decision);
    } catch (error) {
      if (shown !== this.#shown) return;
      // Unanswered, it goes back on screen.
      if ((error as ApiError).code !== "no_such_approval" && waiting && this.chat.busy)
        this.chat.approvals.unshift(waiting);
      this.#fail(error);
    }
  }

  async answer(answers: Answer[]): Promise<void> {
    const request = this.chat.question;
    if (!request || this.current === undefined) return;
    this.chat.question = null;
    const byId = Object.fromEntries(request.questions.map((q, at) => [q.id, answers[at]!]));
    const shown = this.#shown;
    try {
      await this.io.answer(this.current, request.question_id, byId);
    } catch (error) {
      if (shown !== this.#shown) return;
      if ((error as ApiError).code !== "no_such_question") this.chat.question = request;
      this.#fail(error);
    }
  }

  /** Something done to a session of the list; the list is asked again after it. */
  async #change(work: () => Promise<unknown>): Promise<boolean> {
    try {
      await work();
      return true;
    } catch (error) {
      this.#fail(error);
      return false;
    } finally {
      await this.refresh();
    }
  }

  async rename(session: string, title: string): Promise<void> {
    await this.#change(() => this.io.rename(session, title));
  }

  async pin(session: string, pinned: boolean): Promise<void> {
    await this.#change(() => this.io.pin(session, pinned));
  }

  /** Gone from the list; the one on screen gives way to a new session. */
  async #gone(session: string, work: () => Promise<unknown>): Promise<void> {
    // Leaving a running turn would stop it.
    if (session === this.current && this.locked) return;
    if ((await this.#change(work)) && session === this.current) this.newSession();
  }

  remove = (session: string) => this.#gone(session, () => this.io.remove(session));
  archive = (session: string) => this.#gone(session, () => this.io.archive(session));

  async fork(session: string): Promise<void> {
    if (this.locked) return;
    let copy: Session | undefined;
    await this.#change(async () => (copy = await this.io.fork(session)));
    if (copy) await this.open(copy);
  }

  /** A session is picked up in manual: another one is opened first, so the mode is seen. */
  async setSessionMode(session: string, mode: PermissionMode): Promise<void> {
    const other = this.sessions.find((one) => one.id === session);
    if (session !== this.current && other) await this.open(other);
    if (session === this.current) await this.setMode(mode);
  }

  /** Changes reach the server one at a time, in the order they were made. */
  async setMode(mode: PermissionMode): Promise<void> {
    // The session being opened or started has not got its mode yet.
    if (this.opening) return;
    this.mode = mode;
    const session = this.current;
    if (session === undefined) {
      this.#accepted = mode;
      return;
    }
    const shown = this.#shown;
    const asked = ++this.#asked;
    this.#changes = this.#changes.then(async () => {
      try {
        await this.io.mode(session, mode);
        if (shown === this.#shown) this.#accepted = mode;
      } catch (error) {
        if (shown !== this.#shown) return;
        if (asked === this.#asked) this.mode = this.#accepted;
        this.#fail(error);
      }
    });
    await this.#changes;
  }
}
