---
name: criar-servidor-mcp
description: Creates an MCP server (stdio) that offers tools to agents, in Python, TypeScript or Rust, with the official SDK. Use when asked for an MCP server.
---

# Create an MCP server

1. Settle what the server offers: each tool's name, arguments and result. Ask only what is missing.
2. Create the skeleton with `yai mcp new <name> --language python` (or `typescript`, `rust`; Python if none is asked): it writes `mcp/<name>/` with the official SDK and registers it in `.yai/mcp.json`.
3. Replace the example tool with the ones asked for. Each checks its input, returns short text and errors that say what to do. Nothing but the protocol goes to the standard output.
4. Do not install dependencies without asking. `yai mcp new` says which command prepares the server.
5. Prove it with `yai mcp test <name>`, which lists the tools and calls each with an example. Fix until it passes.
