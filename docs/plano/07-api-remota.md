# 07 — API e uso remoto

## 1. Ideia

O `yai-server` (que expõe a biblioteca `yai-core`, ver `12-cli.md` §2) já é o servidor HTTP/WebSocket usado pela UI local. Usar de outra máquina é **o mesmo servidor ouvindo em outra interface, com autenticação**.

## 2. Dois modos remotos

| Modo | O que trafega | Onde ficam os arquivos e onde rodam os comandos | Quando usar |
|---|---|---|---|
| **A. Inferência remota** (recomendado primeiro) | Só prompts e respostas do modelo | Na máquina do usuário (notebook) | Notebook fraco + PC/servidor com GPU em casa ou no escritório |
| B. Workspace remoto | Eventos da sessão, arquivos, terminal | No servidor | Projeto que vive no servidor (como "remote dev") |

No **modo A**, a Yai do notebook (CLI ou app) usa o `OpenAiCompatBackend` apontando para `/v1` do servidor. Ferramentas, arquivos e permissões continuam locais. É o modo mais simples e mais seguro, porque o servidor nunca executa comandos de quem acessa.

## 3. Endpoints

| Rota | Uso | Escopo de token |
|---|---|---|
| `POST /v1/chat/completions`, `/v1/embeddings`, `/v1/models` | Compatível com OpenAI: proxy para o modelo carregado (filas e limites aplicados pela Yai) | `inference` |
| `GET/POST /api/sessions`, `WS /api/sessions/{id}/events` | Sessões do agente (modo B e UI local) | `full` |
| `/api/fs/*`, `/api/terminal/*` | Arquivos e PTY do workspace (modo B) | `full` |
| `/mcp` | Servidor MCP via HTTP *streamable* (`04` §9.3) | `mcp` |
| `GET /api/health`, `/api/metrics` | Estado, modelo carregado, tok/s, memória | `inference` |

Os tipos vêm de `yai-protocol` (serde → TypeScript com `ts-rs`) e são publicados como OpenAPI.

## 4. Segurança

1. **Padrão fechado**: escuta só em `127.0.0.1`. O remoto exige ativação explícita na UI ou em `--listen`.
2. **Tokens com escopo** (`inference`, `mcp`, `full`), revogáveis, guardados com hash no servidor. O token `full` dá controle de um agente que executa comandos, então deve ser tratado como uma senha de root.
3. **Pareamento**: o servidor mostra um código curto ou QR; o cliente o confirma e recebe o token. Assim, ninguém digita token na mão.
4. **TLS**: `rustls` com certificado autoassinado gerado na primeira execução. O **fingerprint aparece no pareamento** e o cliente o fixa (*TOFU*). Isso evita depender de uma CA.
5. **Rede**: a recomendação é usar uma VPN (WireGuard, ou Tailscale/Headscale, que o usuário instala à parte) e escutar só na interface da VPN. **Não expor à internet pública.** A UI mostra um alerta se a interface escolhida for pública.
6. **Limites**: taxa por token, tamanho máximo de requisição, fila com prioridade (sessão interativa local > remota > tarefas em lote).
7. **Auditoria**: log local de quem chamou o quê (sem conteúdo dos prompts, por padrão).

## 5. Descoberta na rede local

Anúncio via **mDNS** (crate `mdns-sd`, MIT/Apache-2.0) como `_yai._tcp`, desligado por padrão. A UI do notebook lista "servidores Yai encontrados".

## 6. Modo headless (servidor)

```bash
yai serve --profile auto --listen 100.64.0.10:7420 --tls auto
yai token create --scope inference --name notebook-joao
yai service install     # systemd (Linux), launchd (macOS), Serviço do Windows
```

## 7. Concorrência

- O `llama-server` atende várias sequências em paralelo (`-np N`), com pesos compartilhados e KV por sequência. A Yai calcula `N` pelo orçamento de memória: `N = ⌊(orçamento − pesos) / KV(ctx_por_slot)⌋`.
- **Afinidade de slot por sessão**: sempre mandar a mesma sessão para o mesmo slot preserva o cache de prefixo (`03` §6.1).
- Com mais clientes do que slots, a fila é justa (*round-robin* por cliente) e há um tempo máximo de espera configurável.
