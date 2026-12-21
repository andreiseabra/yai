# Etapa 00 — Fundação

**Objetivo:** um workspace Rust compilando nos 3 sistemas, com o núcleo como biblioteca, detecção de hardware, gerenciamento de modelos e um `llama-server` gerenciado respondendo a um chat simples.

**Depende de:** nada.

**Ler antes:** `CLAUDE.md`; `docs/plano/01-arquitetura.md` (§1, §3, §4, §5); `docs/plano/12-cli.md` §2 (núcleo como biblioteca); `docs/plano/02-modelos.md` §2 e §10; `docs/plano/03-eficiencia.md` §1.

**Fora do escopo:** agente, ferramentas, TUI, app desktop, servidor HTTP com autenticação.

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 00.1 | Workspace Cargo com as crates de `01` §3, ajustadas por `12-cli.md` §2: `yai-core` (lib), `yai-server` (lib+bin, vazia por ora), `yai-cli` (bin `yai`, vazio), `yai-protocol`, `yai-runtime`, `yai-inference`, `yai-tools`, `yai-agent`, `yai-context`, `yai-ext`, `yai-mcp`, `yai-eval`. `deny.toml` com allowlist de licenças. CI (GitHub Actions) com matriz Windows/Linux/macOS rodando fmt, clippy, test e deny | CI verde nos 3 SOs; adicionar uma crate GPL de teste faz o `cargo deny` falhar |
| 00.2 | `yai-protocol`: tipos de sessão, mensagem, evento (`Token`, `ToolCall`, `ToolResult`, `ApprovalNeeded`, `Result`, `Error`), ferramenta, decisão de permissão. Serde + `ts-rs` exportando TypeScript para `apps/desktop/src/lib/protocol/` | Teste de serialização ida e volta; o `.ts` é regenerado por `cargo test -p yai-protocol` |
| 00.3 | `yai-runtime::hardware`: RAM total/livre, núcleos físicos, ISA (AVX2/AVX-512/NEON), GPU (fabricante, VRAM, backend CUDA/ROCm/Vulkan/Metal), memória unificada e **benchmark curto de banda de memória** | `yai-cli` provisório imprime o relatório; valores coerentes em pelo menos 2 máquinas |
| 00.4 | `resources/profiles.toml` (P0–P4, formato de `02` §10) + seleção de perfil pelo hardware e orçamento de memória (`01` §5.2) | Testes unitários com hardwares simulados escolhem o perfil esperado |
| 00.5 | Gerenciador de modelos: baixar GGUF do Hugging Face com retomada e verificação SHA-256, importar `.gguf` local, listar, apagar, guardar metadados (licença, data de verificação) em SQLite | Download interrompido e retomado bate o hash; listar mostra a licença |
| 00.6 | Gerenciador do `llama-server`: baixar o binário certo por SO/backend (versão fixada) ou usar um do sistema; iniciar com os parâmetros do perfil numa porta efêmera em `127.0.0.1`; health check; reinício automático com backoff; log em arquivo | Matar o processo → volta em < 5 s; parar a Yai encerra o filho em todos os SOs |
| 00.7 | `yai-inference`: trait `InferenceBackend` (`01` §1) com streaming; `LlamaServerBackend`; `OpenAiCompatBackend`; **`FakeBackend`** com respostas roteirizadas (incluindo tool calls) para testes | Teste com `FakeBackend` no CI; teste `llm-tests` com Qwen3.5-0.8B conversa e faz streaming |
| 00.8 | `yai-core` (lib): objeto `Core` que inicializa runtime + backend e expõe `chat_once()` provisório; trait `CoreClient` (`12-cli.md` §2) com implementação `InProcess` | `yai-cli` provisório: `yai chat "olá"` responde via modelo local |

## Definição de pronto

- [ ] CI verde nos 3 SOs, com `cargo deny` ativo.
- [ ] `yai hw` mostra hardware e perfil; `yai chat "olá"` responde com modelo local.
- [ ] Nenhuma constante de modelo no código: tudo em `profiles.toml`.
- [ ] README do repositório com instruções de build.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md e os documentos listados em "Ler antes" de docs/plano/etapas/00-fundacao.md.
Implemente a Etapa 00 (Fundação), tarefa por tarefa, na ordem da tabela (00.1 → 00.8).
Para cada tarefa: implemente, escreva testes, rode cargo fmt, clippy -D warnings, test e deny,
e confira o critério de aceite. Não implemente nada listado em "Fora do escopo".
Antes de adicionar qualquer dependência, verifique a licença (só permissivas).
Se algo no plano estiver desatualizado (crate mudou, flag do llama-server mudou), ajuste o código
de forma sensata e atualize o documento do plano correspondente.
Ao final, percorra a "Definição de pronto" e me mostre o resultado de cada item.
```
