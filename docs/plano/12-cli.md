# 12 — Versão CLI (`yai`)

## 1. Por que a CLI vem primeiro

A CLI passa a ser **a próxima etapa depois do núcleo do agente** e o **primeiro produto utilizável**, antes do app desktop:

1. **É a interface mais barata** para validar o que mais importa, o agente. Uma TUI em Rust leva semanas; um app desktop com editor, árvore de arquivos e terminal, meses.
2. **As referências do setor são CLIs.** O Codex CLI foi **reescrito de Node/TypeScript para Rust**, citando ganhos de desempenho e segurança e o fim da dependência do Node. O Claude Code nasceu no terminal.
3. **O modo headless** (`yai exec`) é a base do **harness de avaliação**, do CI e da automação. Sem ele, a Etapa 06 (avaliação) não existe.
4. **ACP** permite usar a Yai **dentro de editores** (Zed, JetBrains, Neovim) antes mesmo de existir o app desktop.
5. Funciona via **SSH** em servidores e máquinas sem interface gráfica.

## 2. Referência de arquitetura: o Codex CLI (`codex-rs`)

O `codex-rs` é um workspace Cargo com um binário "multiferramenta" (`codex-cli`) que despacha para subcomandos: a TUI interativa (`codex-tui`, feita com **Ratatui**), o modo headless para automação (`codex-exec`), um servidor MCP e um servidor de aplicação via JSON-RPC para IDEs. O **núcleo** (sessão, loop do agente, ferramentas, aprovações) fica numa crate separada, consumida por todas as interfaces.

A Yai segue o mesmo desenho:

```
crates/
  yai-core/        ← BIBLIOTECA: sessões, agente, ferramentas, permissões, runtime
  yai-server/      ← binário/lib: expõe yai-core via HTTP/WS (axum)   [antes era parte do yai-core]
  yai-cli/         ← binário `yai`: clap, despacha para:
     ├─ tui/         ←   interativo (ratatui + crossterm)
     ├─ exec/        ←   headless (text | json | stream-json)
     ├─ acp/         ←   servidor ACP (stdio) para editores
     └─ cmds/        ←   models, mcp, skills, agents, config, doctor, eval, serve
```

**Mudança em relação a `01-arquitetura.md`:** o `yai-core` passa a ser uma **biblioteca**. A CLI roda o núcleo **no próprio processo** por padrão (inicia mais rápido, sem daemon). Com `--connect <url>`, fala com um `yai-server` já rodando (o do app desktop, ou um servidor remoto da `07-api-remota.md`). As duas formas usam a mesma interface:

```rust
#[async_trait]
pub trait CoreClient {            // implementado por InProcess(yai_core::Core) e Remote(http/ws)
    async fn start_session(&self, opts: SessionOpts) -> Result<SessionId>;
    async fn send(&self, id: SessionId, input: UserInput) -> Result<()>;
    fn events(&self, id: SessionId) -> BoxStream<'static, Event>;   // tokens, tool calls, pedidos de aprovação...
    async fn respond_approval(&self, id: SessionId, req: ApprovalId, d: Decision) -> Result<()>;
    async fn interrupt(&self, id: SessionId) -> Result<()>;
}
```

## 3. Comandos

| Comando | Função |
|---|---|
| `yai` | TUI interativa no diretório atual |
| `yai "corrija os testes"` | TUI já com um primeiro pedido |
| `yai exec -p "..."` | Headless (§5) |
| `yai -c` / `yai --resume [id]` | Continuar a última sessão / uma sessão específica |
| `yai models list \| pull <id> \| import <arquivo> \| rm <id> \| bench` | Gerenciar modelos; `bench` mede tok/s e calibra o perfil |
| `yai hw` | Relatório de hardware e perfil escolhido |
| `yai mcp add \| list \| remove \| serve` | Configurar servidores MCP; `serve` expõe a Yai como servidor MCP |
| `yai skills add <git\|zip\|pasta> \| list \| new` | Skills |
| `yai agents list \| new` | Agentes personalizados |
| `yai acp` | Servidor ACP por stdio (§6) |
| `yai serve` | Sobe o `yai-server` (API para desktop, celular e remoto) |
| `yai pair` | Mostra o QR de pareamento do celular (`11-celular-e-controle.md`) |
| `yai eval run <dir>` | Roda o harness de avaliação |
| `yai config get \| set` / `yai doctor` | Configuração / diagnóstico (GPU, llama-server, sandbox, permissões do SO) |

Opções globais: `--model`, `--profile`, `--permission-mode`, `--allowed-tools`, `--disallowed-tools`, `--add-dir`, `--connect`, `--lang pt-BR|en`, `--bare`, `--verbose`.

## 4. TUI interativa

### 4.1 Tecnologia

- **Ratatui** (MIT) + **crossterm** (MIT, funciona no Windows, macOS e Linux).
- **Modo inline**, não tela cheia: o histórico vai para o **scrollback normal do terminal** (copiar, rolar e buscar funcionam como sempre) e só a área inferior (entrada, aprovações, status) é redesenhada. É o modelo do Claude Code e do Codex atual. `--fullscreen` fica como opção.
- Realce de código: `syntect` (MIT). Markdown: `pulldown-cmark` (MIT). Diffs: `similar` (Apache-2.0). Busca fuzzy de arquivos: `fuzzy-matcher` ou `skim` (MIT). ⚠ Evitar `nucleo` (MPL-2.0) pela regra de licenças.

### 4.2 Interação

| Entrada | Ação |
|---|---|
| Enter / Shift+Enter (ou `\`+Enter) | Enviar / nova linha |
| `@caminho` | Anexar arquivo, com busca fuzzy |
| `/comando` | Comandos (§4.3) |
| `!comando` | Rodar shell diretamente (fora do agente; vai para o contexto como resultado) |
| `#texto` | Adicionar à memória do projeto (`YAI.md`) |
| **Shift+Tab** | Alternar modo: Manual → Aceitar edições → Planejar (→ Automático, se permitido) |
| **Esc** | Interromper o agente (mantém o estado) |
| Esc Esc | Voltar a uma mensagem anterior e editar (com desfazer de arquivos via checkpoint) |
| Ctrl+C duas vezes | Sair |
| Ctrl+R | Ver o histórico completo (saídas de ferramentas expandidas) |

### 4.3 Comandos de barra (pt-BR, com aliases em inglês)

`/ajuda` · `/modelo` · `/perfil` · `/permissoes` · `/modo` · `/compactar` · `/limpar` · `/desfazer` · `/contexto` (uso da janela, por categoria) · `/uso` (tokens, tok/s, tempo) · `/skills` · `/agentes` · `/mcp` · `/memoria` · `/plano` · `/revisar` · `/celular` (pareamento) · `/doctor` · `/sair`.

Skills e agentes do usuário também viram `/nome-da-skill`.

### 4.4 Elementos da tela

- **Barra de status**: modelo e quantização · modo de permissão (colorido; vermelho em Acesso total) · **% da janela de contexto usada** · tok/s da última resposta · estado do `llama-server`.
- **Cartão de aprovação** inline, com o comando, diff ou domínio e as opções de `10-permissoes.md` §3.4 (teclas 1/2/3).
- **Chamadas de ferramenta recolhidas** em uma linha (`● Leu src/main.rs (1–120)`), expandíveis.
- **Diffs coloridos** em cada edição; **lista de tarefas** (`todo_write`) fixada acima da entrada enquanto houver itens.
- **Raciocínio** do modelo recolhido por padrão ("pensou por 12 s"), visível com Ctrl+R.

### 4.5 Acessibilidade e terminais

- Respeitar `NO_COLOR` e `TERM=dumb`; `--plain` desliga a TUI e imprime texto linear (bom para leitores de tela e para logs).
- Detectar largura e redimensionamento; nunca quebrar em terminais de 80 colunas.
- Windows: testar no Windows Terminal, no PowerShell e no `cmd` clássico.

## 5. Modo headless (`yai exec`)

Inspirado no `claude -p` e no `codex exec`:

```bash
yai exec -p "Explique o módulo de autenticação"
git diff main | yai exec -p "revise este diff procurando bugs" --output-format json
yai exec -p "rode os testes e corrija as falhas" --permission-mode acceptEdits --allowed-tools "Shell(cargo test *)"
yai exec -p "extraia as funções públicas" --json-schema schema.json
yai exec --resume "$id" -p "agora documente-as"
```

- **Entrada**: argumento `-p`, `stdin` (limite de ~10 MB; acima disso, peça para passar um arquivo) ou `--input-format stream-json` (várias mensagens).
- **Saída**:
  - `text` (padrão): só a resposta final em stdout; progresso em stderr, se for um terminal.
  - `json`: um objeto `{ session_id, result, is_error, structured_output?, usage{input,output,reasoning}, duration_ms, tool_calls, permission_denials[] }`.
  - `stream-json`: um evento JSON por linha (`init`, `token`, `tool_call`, `tool_result`, `approval_needed`, `question.requested`, `permission_denied`, `result`), com o mesmo esquema do `yai-protocol`.
- **Sem ninguém para aprovar**: em headless, o padrão é **Não perguntar**: o que exigiria aprovação é **negado**, o modelo é avisado para não tentar de novo, e a negação aparece em `permission_denials`.
- **`--bare`**: não carrega hooks, MCPs, skills nem a memória do projeto (início rápido e previsível em CI, e mais seguro em repositórios não confiáveis).
- **Códigos de saída**:

| Código | Significado |
|---|---|
| 0 | Sucesso |
| 1 | Falha da tarefa (erro do modelo, limite de passos, verificação falhou) |
| 2 | Uso inválido (flag errada, esquema JSON inválido) |
| 3 | Modelo ou runtime indisponível (download, GPU, `llama-server`) |
| 4 | Pergunta sem resposta (`--on-question fail`, o padrão em headless); a pergunta vai no JSON de saída. Ver `15-interacao-guiada.md` §1.5 |
| 130 / 143 | Interrompido (SIGINT / SIGTERM); o turno em andamento fica registrado como interrompido |

## 6. ACP: a Yai dentro de editores

O **Agent Client Protocol** (criado pela Zed em agosto de 2025, licença Apache) padroniza a conversa entre editores e agentes: JSON-RPC 2.0 por stdin/stdout, com o editor iniciando o agente como subprocesso. Ele já é suportado pelo Zed, por JetBrains e pelo Neovim (via CodeCompanion), e há SDK oficial em Rust (`agent-client-protocol`).

`yai acp` implementa o lado agente:
- Sessões, envio de prompts e streaming de texto, chamadas de ferramenta e diffs.
- **Pedidos de permissão** mapeados para o diálogo do editor (a política de `10-permissoes.md` continua valendo no núcleo).
- Leitura e escrita de arquivos pelo editor (para respeitar buffers não salvos), quando o cliente oferecer.

Com isso, quem usa Zed ou JetBrains tem a Yai no editor **antes** da Etapa 07 (app desktop).

## 7. Configuração

```
~/.yai/config.toml          # usuário: modelo/perfil padrão, idioma, tema da TUI, modo padrão
<projeto>/.yai/config.toml  # projeto (no git)
<projeto>/.yai/settings.local.json   # permissões "não perguntar de novo" (fora do git)
```

Precedência e regras de permissão: `10-permissoes.md` §3.3. Variáveis de ambiente `YAI_*` sobrepõem o arquivo; flags sobrepõem tudo.

## 8. Distribuição

- **Binário único** por plataforma (Windows x64/ARM64, macOS ARM64, Linux x64/ARM64), gerado no CI com `cargo-dist` (⚠ verificar licença) ou workflow próprio.
- Instaladores: script `curl | sh` e PowerShell, **Homebrew**, **winget**, **Scoop**, `.deb`/`.rpm`; `cargo install yai-cli` para quem tem Rust.
- O `llama-server` é baixado na primeira execução conforme o backend detectado (CUDA, ROCm, Vulkan, Metal, CPU), ou usado do sistema se já existir.
- **Atualização**: `yai update` (verificando a assinatura) e aviso discreto quando há versão nova.
- Meta de **inicialização da TUI < 150 ms** (sem contar o carregamento do modelo, que é feito em segundo plano enquanto o usuário digita).

## 9. Testes da CLI

- **Snapshot da TUI** com o backend de teste do Ratatui (`TestBackend`) + `insta` (Apache-2.0).
- **Headless ponta a ponta** com um backend de inferência **falso** (respostas roteirizadas), para testar o loop, as permissões e os formatos de saída sem LLM.
- Testes com LLM real (o menor modelo do P0) atrás da feature `llm-tests`.
- Teste de conformidade **ACP** com o cliente de exemplo do SDK.
