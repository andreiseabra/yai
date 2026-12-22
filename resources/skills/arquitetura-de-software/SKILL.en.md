---
name: arquitetura-de-software
description: Designs or reviews the architecture of a system, with C4 diagrams, decisions as ADRs and trade-offs. Use when deciding structure, technology or module boundaries.
---

# Software architecture

1. Read what exists (README, manifests, main folders) before proposing.
2. Note requirements and constraints. Ask with `ask_user` only what you cannot find and would change the answer.
3. Write the document (default: `docs/architecture.md`) with:
   - **Context**: the problem and who uses it.
   - **Components** (C4, context and container levels), as text or Mermaid.
   - **Decisions** as ADRs: title, context, decision, discarded alternatives, consequences.
   - **Risks** and how to check each.
4. Prefer the simplest solution that works. Do not invent requirements.
