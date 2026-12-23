import { Channel, invoke } from "@tauri-apps/api/core";
import type { AgentIO } from "../../../packages/ui/src/agent/controller.svelte";
import type { ParseMarkdown } from "../../../packages/ui/src/markdown";
import type { AgentEvent } from "../../../packages/ui/src/protocol";

/** The agent, through the Rust side: it holds the server's token. */
export const markdown: ParseMarkdown = (text) => invoke("markdown_blocks", { text });

export const agent: AgentIO = {
  sessions: () => invoke("agent_sessions"),
  start: (workspace, mode) => invoke("agent_start", { workspace, mode }),
  resume: (session, mode) => invoke("agent_resume", { session, mode }),
  watch: (session, on) => {
    const events = new Channel<AgentEvent>();
    events.onmessage = on;
    return invoke("agent_watch", { session, events });
  },
  send: (session, text, attachments) => invoke("agent_send", { session, text, attachments }),
  attach: () => invoke("attach_pick"),
  detach: (id) => invoke("attach_remove", { id }),
  activity: (session) => invoke("session_activity", { session }),
  interrupt: (session) => invoke("agent_interrupt", { session }),
  approve: (session, request, decision) => invoke("agent_approve", { session, request, decision }),
  answer: (session, question, answers) => invoke("agent_answer", { session, question, answers }),
  mode: (session, mode) => invoke("agent_mode", { session, mode }),
  context: (session) => invoke("agent_context", { session }),
  suggest: (session) => invoke("agent_suggest", { session }),
  cancelSuggestion: () => invoke("agent_suggest_cancel"),
  rename: (session, title) => invoke("agent_session_rename", { session, title }),
  remove: (session) => invoke("agent_session_delete", { session }),
  pin: (session, pinned) => invoke("agent_session_pin", { session, pinned }),
  archive: (session) => invoke("agent_session_archive", { session }),
  fork: (session) => invoke("agent_session_fork", { session }),
};
