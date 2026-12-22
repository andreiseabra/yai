# 01 — Arquitetura

## 1. Visão em camadas

```
┌──────────────────────────────────────────────────────────────────────┐
│  yai-ui  (Tauri 2 + Svelte 5 + TS)                                 │
│  árvore de arquivos · editor (CodeMirror 6) · terminal (xterm.js)    │
│  chat/agente · diffs · gerenciador de modelos · [fase 2] canvas      │
└───────────────▲──────────────────────────────────────────────────────┘
                │  HTTP + WebSocket (localhost; remoto opcional, ver 07)
┌───────────────┴──────────────────────────────────────────────────────┐
│  yai-core  (daemon Rust: tokio + axum)                             │
│  ┌────────────┐ ┌─────────────┐ ┌───────────┐ ┌───────────────────┐  │
│  │ agent      │ │ context     │ │ tools     │ │ extensions        │  │
│  │ loop,      │ │ repo map,   │ │ fs, edit, │ │ skills, agentes,  │  │
│  │ planner,   │ │ busca,      │ │ shell,    │ │ MCP client/server,│  │
│  │ subagentes │ │ compactação │ │ git, lsp  │ │ hooks             │  │
│  └─────┬──────┘ └──────┬──────┘ └─────┬─────┘ └─────────┬─────────┘  │
│        └───────────────┴──────┬───────┴─────────────────┘            │
│  ┌────────────────────────────┴──────────────────────────────────┐   │
│  │ runtime: perfis de hardware, orçamento de memória, scheduler  │   │
│  │ de modelos (carrega/descarrega), downloads, métricas          │   │
│  └────────────────────────────┬──────────────────────────────────┘   │
└───────────────────────────────┼──────────────────────────────────────┘
                                │ OpenAI-compatible HTTP (127.0.0.1, porta efêmera)
┌───────────────────────────────┴──────────────────────────────────────┐
│  processos filhos (sidecars) gerenciados pelo runtime                │
│  llama-server (LLM) · llama-server --embedding · whisper.cpp (fase 3)│
│  sd.cpp (fase 4) · servidores MCP do usuário (stdio/HTTP)            │
└──────────────────────────────────────────────────────────────────────┘
```

### Por que o núcleo é um daemon separado da UI

- **API remota de graça**: a UI local já fala HTTP/WebSocket com o núcleo, então outra máquina usa a mesma API (ver `07-api-remota.md`).
- **Isolamento de falhas**: se a UI travar, o agente continua; se o `llama-server` cair, o runtime reinicia só ele.
- **Headless**: o mesmo binário roda em servidor sem interface (`yai-core serve`).
- No desktop, o Tauri inicia o `yai-core` como sidecar e o encerra ao sair (ou o deixa rodando, se o usuário ativar "manter em segundo plano").

### Por que a inferência roda num processo filho (sidecar) e não embutida

| Critério | Sidecar `llama-server` | Embutido (`llama-cpp-2`) |
|---|---|---|
| Crash do backend de GPU | Reinicia o processo | Derruba o app inteiro |
| Atualizar o llama.cpp (muda toda semana) | Trocar binário | Recompilar o app |
| Recursos prontos (API OpenAI, tool calling, gramáticas, `--n-cpu-moe`, especulação, cache de prompt, slots) | Sim | Tem que reimplementar boa parte |
| Overhead | IPC HTTP local (desprezível perto da inferência) | Nenhum |

**Decisão:** sidecar no MVP. Atrás de um trait `InferenceBackend` para permitir, depois, um backend embutido (`llama-cpp-2`, licença MIT OR Apache-2.0) ou MLX no macOS sem mudar o resto do código.

```rust
#[async_trait]
pub trait InferenceBackend: Send + Sync {
    async fn chat(&self, req: ChatRequest) -> Result<ChatStream>;      // streaming de tokens
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>>;
    async fn tokenize(&self, text: &str) -> Result<Vec<u32>>;         // contagem exata de tokens
    fn capabilities(&self) -> BackendCaps;  // ctx máx., visão, tool calling nativo, gramática
}
```

Também existe um `OpenAiCompatBackend` genérico, que deixa o usuário apontar para qualquer servidor compatível (outra máquina da rede, vLLM, LM Studio, ou uma API na nuvem se ele quiser).

## 2. Nota sobre Tauri × Electron

Medições independentes de 2026 relatam, para Tauri 2, instaladores dezenas de vezes menores, RAM ociosa bem menor e cold start mais rápido que Electron. Dois cuidados:

1. A **UI do Tauri continua sendo web** (WebView2 no Windows, WKWebView no macOS, WebKitGTK no Linux). O ganho vem de não embarcar um Chromium e de fazer o trabalho pesado em Rust, não de a interface "virar nativa". Por isso, **tudo que é pesado roda no `yai-core`**: indexação, busca, diff, parsing, layout de design.
2. Cada sistema usa **um motor web diferente**, o que causa diferenças de renderização e de APIs disponíveis. Exemplo: WebGPU não está disponível de forma uniforme. Use **WebGL2/Canvas2D** como base e trate WebGPU como melhoria progressiva. Teste a UI nos três sistemas no CI.

## 3. Estrutura do repositório (cargo workspace + pnpm)

> **Atualização:** com a CLI como primeira interface, o `yai-core` virou **biblioteca**, e o servidor HTTP passou para a crate `yai-server`; a CLI fica em `yai-cli`. Ver `12-cli.md` §2. A árvore abaixo continua válida para as demais crates.

```
yai/
├─ CLAUDE.md
├─ Cargo.toml                    # workspace
├─ crates/
│  ├─ yai-core/                # binário do daemon (axum), wiring
│  ├─ yai-agent/               # loop do agente, planner, subagentes, compactação
│  ├─ yai-tools/               # ferramentas: fs, edit, shell, git, search, lsp
│  ├─ yai-context/             # repo map (tree-sitter + PageRank), índice BM25, embeddings
│  ├─ yai-runtime/             # perfis de HW, scheduler de modelos, sidecars, downloads
│  ├─ yai-inference/           # trait InferenceBackend + impls (llama-server, openai-compat)
│  ├─ yai-ext/                 # skills, agentes customizados, hooks
│  ├─ yai-mcp/                 # cliente e servidor MCP (rmcp)
│  ├─ yai-protocol/            # tipos compartilhados da API (serde + ts-rs → TypeScript)
│  ├─ yai-eval/                # harness de avaliação (tarefas, métricas)
│  ├─ yai-browser/             # navegador do agente: Chromium por CDP, snapshot, política de origens (Etapa 15)
│  └─ yai-design/              # [fase 2] grafo de cena, layout (taffy), codegen
├─ apps/
│  └─ desktop/                   # Tauri 2 + Svelte 5
│     ├─ src-tauri/
│     └─ src/
├─ resources/
│  ├─ prompts/                   # prompts de sistema versionados (pt-BR e en)
│  ├─ grammars/                  # gramáticas GBNF / JSON Schemas das ferramentas
│  ├─ skills/                    # skills embutidas
│  └─ profiles.toml              # perfis de hardware → modelos/quantização/contexto
├─ evals/                        # tarefas de avaliação (pt-BR e en)
└─ docs/plano/                   # este plano
```

`yai-protocol` gera os tipos TypeScript com `ts-rs`, o que evita divergência entre backend e frontend.

## 4. Dependências principais (todas permissivas)

| Uso | Crate/lib | Licença |
|---|---|---|
| Runtime assíncrono | `tokio` | MIT |
| Servidor HTTP/WS | `axum`, `tower-http` | MIT |
| Shell desktop | `tauri` 2 | MIT / Apache-2.0 |
| Editor de código (UI) | CodeMirror 6 | MIT |
| Terminal (UI) | xterm.js | MIT |
| PTY | `portable-pty` | MIT |
| Parsing de código | `tree-sitter` + gramáticas | MIT |
| Busca no disco | crates `grep-*` / `ignore` (do ripgrep) | MIT / Unlicense |
| Índice lexical (BM25) | `tantivy` | MIT |
| Git | `gix` (gitoxide) | MIT / Apache-2.0 |
| MCP | `rmcp` (SDK oficial) | verificar no repositório (Apache-2.0/MIT esperado) |
| Grafos (PageRank) | `petgraph` | MIT / Apache-2.0 |
| Layout flex/grid (fase 2) | `taffy` | MIT |
| ONNX Runtime (OCR/VAD, fases 3–4) | `ort` | MIT / Apache-2.0 |
| Inferência LLM | llama.cpp (`llama-server`) | MIT |
| Banco local | `rusqlite` (SQLite) | MIT |
| Detecção de hardware | `sysinfo` + consultas a NVML/Metal/Vulkan | MIT |

Regra para o Claude Code: **antes de adicionar qualquer dependência, conferir a licença**. Rode `cargo deny check licenses` no CI com uma allowlist.

## 5. Gerenciador de runtime e perfis de hardware

### 5.1 Detecção

Na primeira execução, o runtime detecta:
- RAM total e livre, núcleos de CPU, suporte a AVX2/AVX-512/NEON.
- GPU: fabricante, VRAM, backend disponível (CUDA, ROCm/HIP, Vulkan, Metal).
- Memória unificada (Apple Silicon): a VRAM efetiva é uma fração da RAM.
- **Largura de banda de memória** (benchmark curto de leitura sequencial). É ela que limita a velocidade de geração (ver `03-eficiencia.md`).

### 5.2 Orçamento de memória

```
orçamento_ia = memória_disponível − reserva_SO − reserva_app − margem(10%)
```

> **Atualização (tarefa 00.4):** a escolha do **perfil** usa a memória instalada (RAM + VRAM dedicada), para não mudar conforme o que está aberto. A memória livre no momento vale para o scheduler, na hora de carregar.

O scheduler só carrega um modelo se `pesos + KV(ctx) + buffers ≤ orçamento_ia`. Em perfis pequenos, **modelos de funções diferentes não ficam carregados ao mesmo tempo** (ex.: STT é descarregado enquanto o LLM gera). Pesos via `mmap` voltam rápido do cache de página do sistema.

### 5.3 Perfis (detalhados em `02-modelos.md`)

| Perfil | Hardware típico | LLM principal |
|---|---|---|
| **P0 Mínimo** | 8 GB RAM, sem GPU | ~4B, Q4/Q5, ctx 8–16k |
| **P1 Básico** | 16 GB RAM, sem GPU ou iGPU | ~9B Q4, ctx 16–32k |
| **P2 Intermediário** | GPU 8–12 GB + 32 GB RAM | MoE ~35B-A3B com experts na RAM |
| **P3 Avançado** | GPU 24 GB ou Mac 32 GB+ | denso ~27B Q4 ou MoE 35B-A3B inteiro na VRAM |
| **P4 Workstation** | 48 GB+ VRAM ou Mac 64 GB+ | MoE ~80B-A3B (coder) |

`resources/profiles.toml` guarda isso como dado, não como código, para que atualizar modelos não exija recompilar.

## 6. Segurança (o agente executa código)

> O modelo completo de permissões (modos, regras, sandbox, níveis por app e por dispositivo) está em `10-permissoes.md`. Abaixo, só o resumo.

1. **Confinamento de caminho**: ferramentas de arquivo só acessam o workspace aberto (canonicalizar caminhos, rejeitar `..` e symlinks que escapam).
2. **Permissões por ferramenta**: `allow` / `ask` / `deny`, configuráveis por projeto. Por padrão: leitura `allow`; escrita e shell `ask`; rede `ask`.
3. **Checkpoints**: antes de cada edição, cópia do arquivo em `~/.yai/checkpoints/<projeto>` (fora do projeto e do git do usuário, para que um repositório clonado não traga cópias próprias). Vale para as ferramentas de edição; mudanças feitas por comandos não são desfeitas.
4. **Sandbox de shell (gradual)**:
   - MVP: confirmação + diretório de trabalho fixo + variáveis de ambiente filtradas + timeout.
   - Depois: Linux **Landlock** (+ seccomp), macOS **Seatbelt** (`sandbox-exec`), Windows **AppContainer/Job Objects**. Opção de rodar comandos num container (Docker/Podman) se o usuário tiver.
5. **Conteúdo não confiável**: saída de ferramentas, páginas web e arquivos são dados, não instruções. O prompt de sistema deixa isso explícito e marca o conteúdo externo com delimitadores.
6. **Skills e MCPs de terceiros**: exibir origem, permissões pedidas e scripts incluídos antes de instalar; nunca auto-executar na instalação.
7. **Segredos**: chaves e tokens no cofre do SO (Keychain / Credential Manager / Secret Service, via crate `keyring`), nunca em texto puro.

## 7. Telemetria e privacidade

Nada sai da máquina por padrão. Métricas locais (tokens/s, uso de memória, taxa de sucesso de ferramentas) ficam no SQLite e alimentam o autoajuste de perfis. Downloads de modelos são a única rede obrigatória, e mesmo eles podem ser feitos manualmente (importar `.gguf`).
