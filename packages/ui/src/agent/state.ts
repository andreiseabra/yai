/** The conversation on screen, built from the server's events. No agent logic: it only keeps what to draw. */
import { visible } from "../approval";
import { describeCall, type Summary } from "../summary";
import type { AgentEvent, ApprovalRequest, Message, QuestionRequest, ToolCall, ToolResult } from "../protocol";

/** What the screen keeps, so that a long conversation does not grow without end. */
export const LIMITS = { items: 500, text: 200_000, output: 20_000, todos: 100 };

export type Item = { id: number } & (
  /** `files`: the names of what was attached to the message. */
  /** `echo`: pushed by this screen, not yet repeated by the server. */
  | { kind: "user" | "agent" | "reasoning"; text: string; files?: string[]; echo?: boolean }
  /** `past`: it ran, or stopped, without an outcome to show. */
  | ({ kind: "tool"; call: ToolCall; result?: ToolResult; denied?: boolean; past?: boolean } & Size)
  /** A question of the agent and what was said to it; null was skipped. */
  | { kind: "answers"; answers: { question: string; answer: string | null }[] }
  | { kind: "notice"; notice: "interrupted" | "compacted" | "truncated"; before?: number; after?: number }
);
type New = Item extends infer I ? (I extends Item ? Omit<I, "id"> : never) : never;

/** Counted before the arguments are cut. */
type Size = Pick<Summary, "lines" | "bytes" | "removed" | "added">;
/** Sent while a turn runs, and not yet taken by the server. */
/** `next`: the server started a turn with it; the running one has yet to be seen ending. */
export type Queued = { id: number; text: string; files?: string[]; next?: boolean };

export type Todo = { text: string; status: "pending" | "running" | "done" };

export type Chat = {
  items: Item[];
  next: number;
  busy: boolean;
  approvals: ApprovalRequest[];
  question: QuestionRequest | null;
  /** The last question asked: the card closes before its answer comes back. */
  asked?: QuestionRequest;
  todos: Todo[];
  queued: Queued[];
  /** `next` as it stood after each turn that ended: where the following one's items begin. */
  ends: number[];
  /** A call the model is still writing. */
  preparing?: { name: string; target?: string; chars: number };
  /** Tokens of the context window in use. */
  used: number;
  speed?: number;
  /** Older items were dropped from the screen. */
  hidden: boolean;
};

export function emptyChat(): Chat {
  return { items: [], next: 1, busy: false, approvals: [], question: null, todos: [], queued: [], ends: [], used: 0, hidden: false };
}

export function push(chat: Chat, item: New): void {
  chat.items.push({ ...item, id: chat.next++ } as Item);
  if (chat.items.length > LIMITS.items) {
    chat.items.splice(0, chat.items.length - LIMITS.items);
    chat.hidden = true;
  }
}

const cut = (text: string, most: number) => (text.length > most ? `${text.slice(0, most)}…` : text);

/** The last item, unless a turn has ended since: the next one does not add to it. */
function current(chat: Chat): Item | undefined {
  const last = chat.items.at(-1);
  return last && last.id >= (chat.ends.at(-1) ?? 0) ? last : undefined;
}

function stream(chat: Chat, kind: "agent" | "reasoning", text: string): void {
  const last = current(chat);
  if (last?.kind !== kind) push(chat, { kind, text: cut(text, LIMITS.text) });
  // Past the limit it ends in "…" and takes no more.
  else if (last.text.length <= LIMITS.text) last.text = cut(last.text + text, LIMITS.text);
}

/** A call's card holds no more than the screen needs; the approval card gets the whole. */
function short(call: ToolCall): ToolCall {
  const args = call.arguments;
  if ((JSON.stringify(args) ?? "").length <= LIMITS.output) return call;
  if (typeof args !== "object" || args === null || Array.isArray(args))
    return { ...call, arguments: { command: cut(JSON.stringify(args), LIMITS.output) } };
  const entries = Object.entries(args);
  const most = Math.floor(LIMITS.output / entries.length);
  const cutDown = entries.map(([key, value]) => {
    const text = typeof value === "string" ? value : (JSON.stringify(value) ?? "");
    return [key, text.length > most ? cut(text, most) : value];
  });
  return { ...call, arguments: Object.fromEntries(cutDown) };
}

const STATUS: Record<string, Todo["status"]> = { pending: "pending", in_progress: "running", completed: "done" };

function todos(call: ToolCall): Todo[] | undefined {
  if (call.name !== "todo_write") return;
  const items = (call.arguments as { items?: unknown } | null)?.items;
  if (!Array.isArray(items)) return;
  return items.slice(0, LIMITS.todos).flatMap((item) => {
    const status = STATUS[String(item?.status)];
    return status && typeof item.content === "string" ? [{ text: cut(visible(item.content), 500), status }] : [];
  });
}

function called(chat: Chat, call: ToolCall, past?: boolean): void {
  chat.todos = todos(call) ?? chat.todos;
  const { lines, bytes, removed, added } = describeCall(call);
  push(chat, { kind: "tool", call: short(call), past, lines, bytes, removed, added });
}

/** The latest call with this id: a model may use the same ids in every answer. */
function tool(chat: Chat, id: string) {
  const found = chat.items.filter((item) => item.kind === "tool" && item.call.id === id).at(-1);
  return found?.kind === "tool" ? found : undefined;
}

function answeredBy(chat: Chat, result: ToolResult): void {
  const item = tool(chat, result.call_id);
  if (!item) return;
  item.result = {
    ...result,
    content: cut(result.content, LIMITS.output),
    diff: result.diff === undefined ? undefined : cut(result.diff, LIMITS.text),
  };
}

/** The turn is over: nothing waits and nothing is still running. */
function ended(chat: Chat): void {
  chat.busy = false;
  chat.preparing = undefined;
  chat.approvals = [];
  chat.question = null;
  for (const item of chat.items) if (item.kind === "tool" && !item.result) item.past = true;
  chat.ends.push(chat.next);
  const at = chat.queued.findIndex((one) => one.next);
  if (at < 0) return;
  const [{ text, files }] = chat.queued.splice(at, 1) as [Queued];
  push(chat, { kind: "user", text, echo: true, ...(files && { files }) });
  chat.busy = true;
}

/** Whether the final answer is already on screen: it is what was streamed last. */
function streamed(chat: Chat, text: string): boolean {
  const last = chat.items.at(-1);
  return last?.kind === "agent" && (last.text.length > LIMITS.text || last.text.endsWith(text));
}

/** The server took a message into the conversation. */
function taken(chat: Chat, text: string, attachments?: string[]): void {
  chat.busy = true;
  const at = chat.queued.findIndex((one) => one.text === text);
  if (at >= 0) {
    const [{ files }] = chat.queued.splice(at, 1) as [Queued];
    return push(chat, { kind: "user", text, ...(files && { files }) });
  }
  const last = chat.items.filter((item) => item.kind === "user").at(-1);
  if (last?.kind === "user" && last.echo && last.text === text) {
    last.echo = false;
    return;
  }
  const files = attachments?.map(visible);
  push(chat, { kind: "user", text, ...(files?.length && { files }) });
}

export function apply(chat: Chat, event: AgentEvent): void {
  if (event.type === "tool_call" || event.type === "token") chat.preparing = undefined;
  // Only a running turn says these, even one this screen has not been told of.
  if (["token", "reasoning", "tool_call", "tool_preparing", "approval_needed"].includes(event.type)) chat.busy = true;
  // Not in the generated types yet.
  if ((event.type as string) === "discarded") {
    chat.preparing = undefined;
    if (current(chat)?.kind === "agent") chat.items.pop();
    return;
  }
  switch (event.type) {
    case "user_message":
      taken(chat, event.text, event.attachments);
      break;
    case "queued_dropped":
      for (const text of event.messages) {
        const at = chat.queued.findIndex((one) => !one.next && one.text === text);
        if (at >= 0) chat.queued.splice(at, 1);
      }
      break;
    case "tool_preparing":
      chat.preparing = { name: event.name, target: event.target, chars: event.chars };
      break;
    case "token":
      stream(chat, "agent", event.text);
      break;
    case "reasoning":
      stream(chat, "reasoning", event.text);
      break;
    case "tool_call":
      called(chat, event.call);
      break;
    case "tool_result":
      answeredBy(chat, event.result);
      chat.approvals = chat.approvals.filter((request) => request.call.id !== event.result.call_id);
      break;
    case "permission_denied": {
      const item = tool(chat, event.call.id);
      if (item) item.denied = true;
      break;
    }
    case "progress":
      chat.used = event.context_tokens;
      chat.speed = event.tokens_per_second ?? chat.speed;
      break;
    case "compacted":
      push(chat, { kind: "notice", notice: "compacted", before: event.before_tokens, after: event.after_tokens });
      break;
    case "approval_needed":
      chat.approvals.push(event.request);
      break;
    case "question_requested":
      chat.question = chat.asked = event.request;
      break;
    case "question_answered":
      if (chat.asked?.question_id === event.question_id) {
        const given = chat.asked.questions.map((question) => {
          const answer = event.answers[question.id];
          const words = [...(answer?.selected ?? []), answer?.other_text].filter(Boolean).join(", ");
          return {
            question: cut(visible(question.question), LIMITS.output),
            answer: !answer || answer.skipped ? null : cut(visible(words), LIMITS.output),
          };
        });
        push(chat, { kind: "answers", answers: given });
        chat.asked = undefined;
      }
      chat.question = null;
      chat.busy = true;
      break;
    case "question_cancelled":
      chat.question = null;
      break;
    case "result":
      if (event.text && !streamed(chat, event.text)) push(chat, { kind: "agent", text: cut(event.text, LIMITS.text) });
      if (event.truncated) push(chat, { kind: "notice", notice: "truncated" });
      ended(chat);
      break;
    case "interrupted":
      push(chat, { kind: "notice", notice: "interrupted" });
      ended(chat);
      break;
    // The controller says it in the box at the top.
    case "error":
      ended(chat);
      break;
  }
}

/** What to say a running turn is doing; null when a card or a tool's own line says it. */
export function working({ busy, items, question, approvals, preparing }: Chat): "thinking" | "writing" | "preparing" | null {
  if (!busy || question || approvals.length) return null;
  if (preparing) return "preparing";
  const last = items.at(-1);
  if (last?.kind === "tool" && !last.result && !last.past && !last.denied) return null;
  return last?.kind === "agent" ? "writing" : "thinking";
}

/** The `ask_user` cards with nothing to add: still running, or followed by the question and its
 * answer. One the mode answered by itself, or that failed, has only its card to show it. */
export function explained(items: Item[]): Set<number> {
  const hidden = new Set<number>();
  let asking: Extract<Item, { kind: "tool" }> | undefined;
  for (const item of items) {
    if (item.kind === "tool" && item.call.name === "ask_user") {
      asking = item;
      if (!item.result && !item.past) hidden.add(item.id);
    } else if (item.kind === "answers" && asking && !asking.result?.is_error) {
      hidden.add(asking.id);
    }
  }
  // The result comes after the answer: a failed one shows after all.
  for (const item of items) if (item.kind === "tool" && item.result?.is_error) hidden.delete(item.id);
  return hidden;
}

/** What was said in a session picked up. A system message stands for a summary. */
export function fromHistory(history: Message[]): Chat {
  const chat = emptyChat();
  for (const message of history) {
    if (message.role === "system") push(chat, { kind: "notice", notice: "compacted" });
    else if (message.role === "user") {
      // The names of what was attached; `content` is only what was typed.
      const files = (message as Message & { attachments?: string[] }).attachments?.map(visible);
      push(chat, { kind: "user", text: message.content, ...(files?.length && { files }) });
    }
    else if (message.role === "assistant") {
      if (message.content) push(chat, { kind: "agent", text: message.content });
      for (const call of message.tool_calls ?? []) called(chat, call, true);
    } else if (message.tool_call_id !== undefined) {
      // Whether it failed is not kept: the card shows no outcome.
      answeredBy(chat, { call_id: message.tool_call_id, content: message.content, is_error: false });
    }
  }
  return chat;
}
