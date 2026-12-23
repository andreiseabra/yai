// The settings screen's state: the models and the audit log, asked of the server.
import type {
  ApiError,
  AuditEntry,
  AuditQuery,
  AuditRestored,
  ModelsOverview,
} from "../protocol";

/** Models are named by id alone: the screen cannot name a file or an address. */
export interface ModelsIO {
  overview(): Promise<ModelsOverview>;
  pull(id: string): Promise<ModelsOverview>;
  cancel(): Promise<ModelsOverview>;
  installRuntime(): Promise<ModelsOverview>;
  use(id: string): Promise<ModelsOverview>;
  bench(id: string): Promise<ModelsOverview>;
  audit(query: AuditQuery): Promise<AuditEntry[]>;
  undo(id: number): Promise<AuditRestored>;
}

/** Whether something is still going on, worth asking about again. */
export function working(all: ModelsOverview | undefined): boolean {
  return !!all && (all.task !== null || !!all.download?.running);
}

export class Models {
  overview = $state<ModelsOverview>();
  entries = $state<AuditEntry[]>();
  restored = $state<string[]>();
  error = $state<ApiError>();
  /** A request is on its way: no second one. */
  asking = $state(false);
  #query: AuditQuery = { session: null, tool: null, outcome: null, workspace: null, limit: 200 };

  constructor(readonly io: ModelsIO) {}

  async #try(work: () => Promise<void>): Promise<void> {
    try {
      await work();
    } catch (error) {
      const { code, message } = (error ?? {}) as Partial<ApiError>;
      this.error = { code: code ?? "failed", message: message ?? String(error) };
    }
  }

  async #ask(request: () => Promise<ModelsOverview>): Promise<void> {
    if (this.asking) return;
    this.asking = true;
    this.error = undefined;
    await this.#try(async () => {
      this.overview = await request();
    });
    this.asking = false;
  }

  /** Asks again without forgetting why the last action was refused. */
  refresh = (): Promise<void> =>
    this.#try(async () => {
      this.overview = await this.io.overview();
    });

  pull = (id: string) => this.#ask(() => this.io.pull(id));
  /** Never held back by another request: stopping is always possible. */
  cancel = (): Promise<void> =>
    this.#try(async () => {
      this.overview = await this.io.cancel();
    });
  installRuntime = () => this.#ask(() => this.io.installRuntime());
  use = (id: string) => this.#ask(() => this.io.use(id));
  bench = (id: string) => this.#ask(() => this.io.bench(id));

  async list(query: AuditQuery = this.#query): Promise<void> {
    this.#query = query;
    this.error = undefined;
    await this.#try(async () => {
      this.entries = await this.io.audit(query);
    });
  }

  async undo(id: number): Promise<void> {
    this.restored = undefined;
    this.error = undefined;
    let done: string[] | undefined;
    await this.#try(async () => {
      done = (await this.io.undo(id)).files;
    });
    const refused = this.error;
    await this.list();
    this.restored = done;
    this.error = refused ?? this.error;
  }
}
