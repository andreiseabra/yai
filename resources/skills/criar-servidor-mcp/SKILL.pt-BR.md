---
name: criar-servidor-mcp
description: Cria um servidor MCP (stdio) que expõe ferramentas a agentes, em Python, TypeScript ou Rust, com o SDK oficial. Use quando pedirem um servidor MCP.
---

# Criar servidor MCP

1. Defina o que o servidor expõe: nome de cada ferramenta, argumentos e retorno. Pergunte só o que faltar.
2. Crie o esqueleto com `yai mcp new <nome> --language python` (ou `typescript`, `rust`; sem indicação, Python): ele grava `mcp/<nome>/` com o SDK oficial e registra em `.yai/mcp.json`.
3. Troque a ferramenta de exemplo pelas pedidas. Cada uma valida a entrada, devolve texto curto e erros que dizem o que fazer. Nada vai para a saída padrão além do protocolo.
4. Não instale dependências sem pedir. O `yai mcp new` diz qual comando prepara o servidor.
5. Prove com `yai mcp test <nome>`, que lista as ferramentas e chama cada uma com um exemplo. Corrija até passar.
