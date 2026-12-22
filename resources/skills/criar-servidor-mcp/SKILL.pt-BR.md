---
name: criar-servidor-mcp
description: Cria um servidor MCP (stdio) que expõe ferramentas a agentes, em Python, TypeScript ou Rust, com o SDK oficial. Use quando pedirem um servidor MCP.
---

# Criar servidor MCP

1. Defina o que o servidor expõe: nome de cada ferramenta, argumentos e retorno. Pergunte só o que faltar.
2. Use o SDK oficial: Python `mcp` (`from mcp.server.fastmcp import FastMCP`), TypeScript `@modelcontextprotocol/sdk`, Rust `rmcp`. Sem indicação, use Python.
3. Grave o código (padrão: `mcp/<nome>/server.py`). Cada ferramenta valida a entrada, devolve texto curto e erros que dizem o que fazer. Nada vai para a saída padrão além do protocolo.
4. Não instale dependências sem pedir.
5. Mostre como registrar em `.yai/mcp.json` (`command` e `args`) e avise que a conexão de clientes MCP na Yai ainda não está disponível.
