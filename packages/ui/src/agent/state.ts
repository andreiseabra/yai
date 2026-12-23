/** The conversation on screen, built from the server's events. No agent logic: it only keeps what to draw. */
import { visible } from "../approval";
import type { AgentEvent, ApprovalRequest, Message, QuestionRequest, ToolCall, ToolResult } from "../protocol";

/** What the screen keeps, so that a long conversation does not grow without end. */
export const LIMITS = { items: 500, text: 200_000, output: 20_000, todos: 100 };

export type Item = { id: number } & (
  /** `files`: the names of what was attached to the message. */
  | { kind: "user" | "agent" | "reasoning"; text: string; files?: string[] }
  /** `past`: it ran, or stopped, without an outcome to show. */
  | { kind: "tool"; call: ToolCall; result?: ToolResult; denied?: boolean; past?: boolean }
  /** A question of the agent and what was said to it; null was skipped. */
  | { kind: "answers"; answers: { question: string; answer: string | null }[] }
  | { kind: "notice"; notice: "interrupted" | "compacted" | "truncated" | "error"; text?: string; code?: string; before?: number; after?: number }
);
type New = Item extends infer I ? (I extends Item ? Omit<I, "id"> : never) : never;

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
  /** Tokens of the context window in use. */
  used: number;
  speed?: number;
  /** Older items were dropped from the screen. */
  hidden: boolean;
};

export function emptyChat(): Chat {
  return { items: [], next: 1, busy: false, approvals: [], question: null, todos: [], used: 0, hidden: false };
}

export function push(chat: Chat, item: New): void {
  chat.items.push({ ...item, id: chat.next++ } as Item);
  if (chat.items.length > LIMITS.items) {
    chat.items.splice(0, chat.items.length - LIMITS.items);
    chat.hidden = true;
  }
}

const cut = (text: string, most: number) => (text.length > most ? `${text.slice(0, most)}…` : text);

function stream(chat: Chat, kind: "agent" | "reasoning", text: string): void {
  const last = chat.items.at(-1);
  if (last?.kind !== kind) push(chat, { kind, text: cut(text, LIMITS.text) });
  // Past the limit it ends in "…" and takes no more.
  else if (last.text.length <= LIMITS.text) last.text = cut(last.text + text, LIMITS.text);
}

/** A call's card holds no more than the screen needs; the approval card gets the whole. */
function short(call: ToolCall): ToolCall {
  const whole = JSON.stringify(call.arguments) ?? "";
  return whole.length > LIMITS.output ? { ...call, arguments: { command: cut(whole, LIMITS.output) } } : call;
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
  push(chat, { kind: "tool", call: short(call), past });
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
  chat.approvals = [];
  chat.question = null;
  for (const item of chat.items) if (item.kind === "tool" && !item.result) item.past = true;
}

/** Whether the final answer is already on screen: it is what was streamed last. */
function streamed(chat: Chat, text: string): boolean {
  const last = chat.items.at(-1);
  return last?.kind === "agent" && (last.text.length > LIMITS.text || last.text.endsWith(text));
}

export function apply(chat: Chat, event: AgentEvent): void {
  switch (event.type) {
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
    case "error":
      push(chat, { kind: "notice", notice: "error", text: cut(visible(event.message), LIMITS.output) });
      ended(chat);
      break;
  }
}

/** A turn is going and nothing on screen says so: the answer is being thought of. */
export function waiting({ busy, items, question, approvals }: Chat): boolean {
  if (!busy || question || approvals.length) return false;
  const last = items.at(-1);
  if (last?.kind === "agent") return false;
  return !(last?.kind === "tool" && !last.result && !last.past);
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
