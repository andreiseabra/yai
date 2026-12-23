/**
 * The open folder and its files. It lives outside the panel that shows it, so
 * closing a tab of the panel loses nothing.
 */
import type { EditorState, StateEffect, Text } from "@codemirror/state";
import type { Lang } from "../i18n";
import type { ApiError, FsEntry, FsFile, FsListing, FsMatch, FsOpened, FsSearchResult, FsWriteRequest, FsWritten } from "../protocol";
import { createState } from "./state";

/** Where the files come from. A refusal is thrown as an `ApiError`. */
export interface EditorIO {
  /** The user picks a folder; `null` when they give up. */
  openFolder(): Promise<FsOpened | null>;
  /** The folders used before; absent where there are none to offer. */
  recent?(): Promise<Recent[]>;
  /** Opens one of them again, by its id: the screen never names a path. */
  select?(id: string): Promise<FsOpened>;
  /** No folder. */
  clear?(): Promise<unknown>;
  list(workspace: number, dir: string): Promise<FsListing>;
  read(workspace: number, path: string): Promise<FsFile>;
  write(workspace: number, file: Omit<FsWriteRequest, "workspace">): Promise<FsWritten>;
  /** The folder is no longer needed. */
  close(workspace: number): Promise<unknown>;
  search(workspace: number, query: string): Promise<FsSearchResult>;
}

export class Doc {
  readonly path: string;
  state: EditorState = $state.raw() as EditorState;
  /** The text on disk, as last read or written. */
  saved: Text = $state.raw() as Text;
  info: Pick<FsFile, "version" | "line_ending" | "bom"> = $state.raw() as FsFile;
  saving = $state(false);
  /** Where the view was, kept while another file is shown. */
  scroll?: StateEffect<unknown>;

  constructor(file: FsFile, lang: Lang) {
    this.path = file.path;
    this.load(file, lang);
  }

  load(file: FsFile, lang: Lang) {
    this.state = createState(file.path, file.text, lang);
    this.saved = this.state.doc;
    this.info = { version: file.version, line_ending: file.line_ending, bom: file.bom };
    this.scroll = undefined;
  }

  get dirty(): boolean {
    return !this.state.doc.eq(this.saved);
  }
}

export type Recent = { id: string; name: string; path: string; current: boolean };
type PickFolder = () => Promise<FsOpened | null>;

/** A question that has to be answered before something is lost. */
export type Pending =
  | { kind: "close"; path: string }
  | { kind: "folder"; opened?: FsOpened; pick?: PickFolder | "none" }
  | { kind: "conflict"; path: string };

export function errorCode(error: unknown): string {
  const code = (error as Partial<ApiError> | null)?.code;
  return typeof code === "string" ? code : "unavailable";
}

export class Editor {
  folder = $state.raw<FsOpened | null>(null);
  /** A map: a folder may be called `constructor`. */
  listings = $state.raw<ReadonlyMap<string, FsListing>>(new Map());
  expanded = $state.raw<string[]>([]);
  docs = $state.raw<Doc[]>([]);
  current = $state<string>();
  /** The code of the last refusal, and the file it was about. */
  error = $state.raw<{ code: string; path?: string }>();
  pending = $state.raw<Pending>();
  recent = $state.raw<Recent[]>([]);
  results = $state.raw<FsSearchResult>();
  searching = $state(false);
  /** Asks the view to show the cursor; counts so the same place can be asked twice. */
  reveal = $state(0);
  lang: Lang = "pt-BR";

  #io: EditorIO;
  #asked = 0;

  constructor(io: EditorIO) {
    this.#io = io;
  }

  get doc(): Doc | undefined {
    return this.docs.find((doc) => doc.path === this.current);
  }

  get dirty(): boolean {
    return this.docs.some((doc) => doc.dirty);
  }

  /** Asks first when the folder now open has changes that would be lost. */
  async openFolder(pick?: PickFolder): Promise<void> {
    if (this.dirty) {
      this.pending = { kind: "folder", pick };
      return;
    }
    await this.#pick(pick);
  }

  async selectFolder(id: string): Promise<void> {
    const select = this.#io.select;
    if (select) await this.openFolder(() => select(id));
  }

  async clearFolder(): Promise<void> {
    if (!this.folder) return;
    if (this.dirty) {
      this.pending = { kind: "folder", pick: "none" };
      return;
    }
    await this.#clear();
  }

  async loadRecent(): Promise<void> {
    try {
      this.recent = (await this.#io.recent?.()) ?? [];
    } catch {
      // The list stays as it was.
    }
  }

  async #clear(): Promise<void> {
    this.error = undefined;
    try {
      await this.#io.clear?.();
    } catch (error) {
      this.error = { code: errorCode(error) };
      return;
    }
    const before = this.folder;
    this.#empty(null);
    if (before) this.#release(before);
  }

  /** What was picked, after what was asked. */
  #proceed({ opened, pick }: { opened?: FsOpened; pick?: PickFolder | "none" }): Promise<void> {
    if (opened) return this.#switch(opened);
    return pick === "none" ? this.#clear() : this.#pick(pick);
  }

  async #pick(pick: PickFolder = () => this.#io.openFolder()): Promise<void> {
    this.error = undefined;
    // What the user has already agreed to lose, or has saved.
    const agreed = new Map(this.docs.map((doc) => [doc, doc.state.doc]));
    let opened: FsOpened | null;
    try {
      opened = await pick();
    } catch (error) {
      this.error = { code: errorCode(error) };
      return;
    }
    if (!opened) return;
    // Typed, or opened and typed, while the dialog was up.
    if (this.docs.some((doc) => doc.dirty && !agreed.get(doc)?.eq(doc.state.doc))) {
      this.pending = { kind: "folder", opened };
      return;
    }
    await this.#switch(opened);
  }

  #empty(folder: FsOpened | null) {
    this.folder = folder;
    this.listings = new Map();
    this.expanded = [];
    this.docs = [];
    this.current = undefined;
    this.results = undefined;
    this.searching = false;
  }

  async #switch(opened: FsOpened): Promise<void> {
    const before = this.folder;
    this.#empty(opened);
    if (before) this.#release(before);
    await this.list("");
  }

  /** The server forgets it; if it cannot, there is nothing to do about it. */
  #release(folder: FsOpened) {
    void this.#io.close(folder.workspace).catch(() => {});
  }

  /** Runs `work` on the open folder; its answer is dropped if another one opened. */
  async #in<T>(work: (workspace: number) => Promise<T>, path?: string): Promise<T | undefined> {
    const folder = this.folder;
    if (!folder) return;
    try {
      const value = await work(folder.workspace);
      return this.folder === folder ? value : undefined;
    } catch (error) {
      if (this.folder === folder) this.error = { code: errorCode(error), path };
    }
  }

  async list(dir: string): Promise<void> {
    const listing = await this.#in((id) => this.#io.list(id, dir), dir);
    if (listing) this.listings = new Map(this.listings).set(dir, listing);
  }

  /** A folder of the tree was opened or closed. */
  async toggle(dir: string, open: boolean): Promise<void> {
    if (open === this.expanded.includes(dir)) return;
    this.expanded = open ? [...this.expanded, dir] : this.expanded.filter((d) => d !== dir);
    if (open) await this.list(dir);
  }

  children(dir: string): FsEntry[] {
    return this.listings.get(dir)?.entries ?? [];
  }

  truncated(dir: string): boolean {
    return this.listings.get(dir)?.truncated ?? false;
  }

  /** Reads the folders in view again, and the files without changes. */
  async refresh(): Promise<void> {
    this.error = undefined;
    await Promise.all(["", ...this.expanded].map((dir) => this.list(dir)));
    for (const doc of this.docs.filter((doc) => !doc.dirty)) {
      const file = await this.#in((id) => this.#io.read(id, doc.path), doc.path);
      if (file && !doc.dirty && file.version !== doc.info.version) doc.load(file, this.lang);
    }
  }

  async openFile(path: string, at?: { line: number; column: number }): Promise<void> {
    this.error = undefined;
    // Only the last file asked for takes the screen.
    const asked = ++this.#asked;
    let doc = this.docs.find((doc) => doc.path === path);
    if (!doc) {
      const file = await this.#in((id) => this.#io.read(id, path), path);
      if (!file) return;
      doc = this.docs.find((doc) => doc.path === path);
      if (!doc) {
        doc = new Doc(file, this.lang);
        this.docs = [...this.docs, doc];
      }
    }
    if (asked !== this.#asked) return;
    this.current = path;
    if (at) {
      const line = doc.state.doc.line(Math.min(Math.max(at.line, 1), doc.state.doc.lines));
      const anchor = Math.min(line.from + at.column - 1, line.to);
      doc.state = doc.state.update({ selection: { anchor } }).state;
      doc.scroll = undefined;
      this.reveal += 1;
    }
  }

  /** `false` when the file on disk is not what was saved. */
  async save(path = this.current): Promise<boolean> {
    const doc = this.docs.find((doc) => doc.path === path);
    if (!doc) return false;
    return !doc.dirty || this.#write(doc, doc.info.version);
  }

  /** Without a `version`, the file is made again. */
  async #write(doc: Doc, version: string | null): Promise<boolean> {
    const folder = this.folder;
    if (!folder || doc.saving) return false;
    this.error = undefined;
    doc.saving = true;
    // What is typed while this is on its way stays unsaved.
    const text = doc.state.doc;
    try {
      const { line_ending, bom } = doc.info;
      const written = await this.#io.write(folder.workspace, {
        path: doc.path,
        text: text.toString(),
        version,
        line_ending,
        bom,
      });
      doc.info = { ...doc.info, version: written.version };
      doc.saved = text;
      return true;
    } catch (error) {
      const code = errorCode(error);
      if (code === "conflict") this.pending = { kind: "conflict", path: doc.path };
      else this.error = { code, path: doc.path };
      return false;
    } finally {
      doc.saving = false;
    }
  }

  close(path: string): void {
    if (this.docs.find((doc) => doc.path === path)?.dirty) this.pending = { kind: "close", path };
    else this.#drop(path);
  }

  #drop(path: string) {
    const at = this.docs.findIndex((doc) => doc.path === path);
    this.docs = this.docs.filter((doc) => doc.path !== path);
    if (this.current === path) this.current = this.docs[Math.min(at, this.docs.length - 1)]?.path;
  }

  dismiss(): void {
    // A folder picked and then not used.
    if (this.pending?.kind === "folder" && this.pending.opened) this.#release(this.pending.opened);
    this.pending = undefined;
  }

  /** The user agreed to lose their changes. */
  async discard(): Promise<void> {
    const pending = this.pending;
    this.pending = undefined;
    if (pending?.kind === "close") this.#drop(pending.path);
    else if (pending?.kind === "folder") await this.#proceed(pending);
    else if (pending?.kind === "conflict") await this.#reload(pending.path);
  }

  async #reload(path: string) {
    const doc = this.docs.find((doc) => doc.path === path);
    const file = await this.#in((id) => this.#io.read(id, path), path);
    if (doc && file) doc.load(file, this.lang);
  }

  /** Saves what the pending question was about, then goes on. */
  async keep(): Promise<void> {
    const pending = this.pending;
    this.pending = undefined;
    if (pending?.kind === "close") {
      if (await this.save(pending.path)) this.#drop(pending.path);
    } else if (pending?.kind === "folder") {
      for (const doc of this.docs.filter((doc) => doc.dirty)) {
        if (!(await this.save(doc.path))) {
          if (pending.opened) this.#release(pending.opened);
          return;
        }
      }
      if (this.dirty) return;
      await this.#proceed(pending);
    } else if (pending?.kind === "conflict") {
      await this.#overwrite(pending.path);
    }
  }

  /** Over what is on disk now, because the user said so. */
  async #overwrite(path: string): Promise<void> {
    const doc = this.docs.find((doc) => doc.path === path);
    const folder = this.folder;
    if (!doc || !folder) return;
    let file: FsFile;
    try {
      file = await this.#io.read(folder.workspace, path);
    } catch (error) {
      const code = errorCode(error);
      // Gone, or no longer text: it is made again, with what is on screen.
      if (["not_found", "binary", "not_utf8", "too_large"].includes(code)) await this.#write(doc, null);
      else this.error = { code, path };
      return;
    }
    if (this.folder !== folder) return;
    const before = doc.info;
    doc.info = { version: file.version, line_ending: file.line_ending, bom: file.bom };
    if (!(await this.#write(doc, file.version))) doc.info = before;
  }

  async search(query: string): Promise<void> {
    this.error = undefined;
    this.searching = true;
    const results = await this.#in((id) => this.#io.search(id, query));
    this.results = results;
    this.searching = false;
  }

  async openMatch(found: FsMatch): Promise<void> {
    await this.openFile(found.path, found);
  }

  /** Fills the editor at once, for the catalogue's sample. */
  show(folder: FsOpened, listings: Record<string, FsListing>, files: FsFile[], expanded: string[]) {
    this.folder = folder;
    this.listings = new Map(Object.entries(listings));
    this.expanded = expanded;
    this.docs = files.map((file) => new Doc(file, this.lang));
    this.current = files[0]?.path;
  }
}
