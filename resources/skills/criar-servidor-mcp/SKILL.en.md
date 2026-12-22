---
name: criar-servidor-mcp
description: Creates an MCP server (stdio) that offers tools to agents, in Python, TypeScript or Rust, with the official SDK. Use when asked for an MCP server.
---

# Create an MCP server

1. Settle what the server offers: each tool's name, arguments and result. Ask only what is missing.
2. Use the official SDK: Python `mcp` (`from mcp.server.fastmcp import FastMCP`), TypeScript `@modelcontextprotocol/sdk`, Rust `rmcp`. Default to Python.
3. Write the code (default: `mcp/<name>/server.py`). Each tool validates its input, returns short text and errors that say what to do. Nothing but the protocol goes to standard output.
4. Do not install dependencies without asking.
5. Show how to register it in `.yai/mcp.json` (`command` and `args`) and say that connecting MCP clients is not available in Yai yet.
