// The state of the screens for skills, agents, MCP servers and hooks.
import { visible } from "../approval";
import type { ApiError, ExtOverview, SkillStaged } from "../protocol";

/** A folder is named by number; the screen can never name a file. */
export interface ExtensionsIO {
  overview(workspace: number | null): Promise<ExtOverview>;
  /** Asks the system for a folder or a `.zip`; null when none was picked. */
  pick(zip: boolean): Promise<SkillStaged | null>;
  install(stage: number, unseen: boolean): Promise<{ names: string[] }>;
  discard(stage: number): Promise<unknown>;
  removeSkill(name: string): Promise<unknown>;
  removeServer(name: string): Promise<unknown>;
  accept(workspace: number, id: string): Promise<unknown>;
}

/** The command as it runs, an argument that is not one plain word quoted. */
export function commandLine(command: string, args: string[]): string {
  return visible(
    [command, ...args]
      .map((part) => (/^[\w@%+=:,./-]+$/.test(part) ? part : JSON.stringify(part)))
      .join(" "),
  );
}

export class Extensions {
  overview = $state<ExtOverview>();
  /** What waits for a yes. */
  review = $state<SkillStaged>();
  installed = $state<string[]>();
  error = $state<ApiError>();
  asking = $state(false);
  /** The folder the list was asked for. */
  workspace = $state<number>();

  constructor(readonly io: ExtensionsIO) {}

  async #try(work: () => Promise<void>): Promise<void> {
    try {
      await work();
    } catch (error) {
      const { code, message } = (error ?? {}) as Partial<ApiError>;
      this.error = { code: code ?? "failed", message: message ?? String(error) };
    }
  }

  /** One action at a time, and the list asked again after it, even if refused. */
  async #act(work: () => Promise<void>): Promise<void> {
    if (this.asking) return;
    this.asking = true;
    this.error = undefined;
    this.installed = undefined;
    await this.#try(work);
    await this.#load();
    this.asking = false;
  }

  #load(): Promise<void> {
    const workspace = this.workspace;
    return this.#try(async () => {
      const all = await this.io.overview(workspace ?? null);
      if (workspace === this.workspace) this.overview = all;
    });
  }

  list(workspace: number | undefined): Promise<void> {
    if (workspace !== this.workspace) this.overview = undefined;
    this.workspace = workspace;
    this.error = undefined;
    return this.#load();
  }

  /** The files of the review that could not be shown. */
  get unseen(): string[] {
    return (this.review?.skills ?? []).flatMap((skill) =>
      skill.files.filter((file) => file.content === null).map((file) => `${skill.name}/${file.path}`),
    );
  }

  pick = (zip: boolean) =>
    this.#act(async () => {
      this.review = (await this.io.pick(zip)) ?? this.review;
    });

  /** `confirmed`: the yes also to the files that were not shown. */
  install = async (confirmed = false): Promise<void> => {
    const stage = this.review?.stage;
    const unseen = this.unseen.length > 0;
    if (stage === undefined || (unseen && !confirmed)) return;
    await this.#act(async () => {
      // Used up either way: the server takes a review once.
      this.review = undefined;
      this.installed = (await this.io.install(stage, unseen)).names;
    });
  };

  cancel = async (): Promise<void> => {
    const stage = this.review?.stage;
    if (stage === undefined) return;
    this.review = undefined;
    await this.#try(async () => {
      await this.io.discard(stage);
    });
  };

  removeSkill = (name: string) =>
    this.#act(async () => {
      await this.io.removeSkill(name);
    });

  removeServer = (name: string) =>
    this.#act(async () => {
      await this.io.removeServer(name);
    });

  /** `workspace` is the folder whose item was shown. */
  accept = async (workspace: number, id: string): Promise<void> => {
    if (workspace !== this.workspace) return;
    await this.#act(async () => {
      await this.io.accept(workspace, id);
    });
  };
}
