# Etapa 02 — CLI `yai` (primeiro produto utilizável)

**Objetivo:** o binário `yai` com TUI interativa, modo headless (`yai exec`), servidor ACP para editores e os comandos de gerenciamento. Ao final, dá para usar a Yai no dia a dia pelo terminal.

**Depende de:** Etapa 01.

**Ler antes:** `docs/plano/15-interacao-guiada.md` (inteiro); `docs/plano/12-cli.md` (inteiro); `docs/plano/13-design-system.md` §5.1–§5.2; `docs/plano/10-permissoes.md` §2–§3.4; `docs/plano/04-agente.md` §2.

**Fora do escopo:** repo map e compactação (Etapa 03, mas deixe `/contexto` e `/compactar` preparados), sandbox (Etapa 04), skills/MCP/agentes (Etapa 05; deixe os subcomandos como "em breve"), app desktop.

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 02.1 | Esqueleto `yai-cli` com `clap`: comandos e opções globais de `12-cli.md` §3; `CoreClient` `InProcess` por padrão e `--connect` reservado; config `~/.yai/config.toml` + projeto + `YAI_*` (§7) | `yai --help` em pt-BR (e en com `--lang en`); precedência de config testada |
| 02.2 | `yai exec` (§5): `-p`, stdin com limite, `--output-format text\|json\|stream-json`, `--input-format stream-json`, `--json-schema`, `--resume/-c`, `--bare`, `--permission-mode`, `--allowed-tools/--disallowed-tools`; padrão **Não perguntar** em headless com `permission_denials`; códigos de saída da tabela §5 | Testes ponta a ponta com `FakeBackend` para cada formato; esquema JSON documentado; SIGINT/SIGTERM retornam 130/143 |
| 02.3 | TUI base (ratatui + crossterm) em **modo inline**: entrada multilinha, streaming de texto com Markdown e realce (`pulldown-cmark`, `syntect`), scrollback nativo, redimensionamento, `--plain`, `NO_COLOR` | Snapshot tests com `TestBackend`; sessão de 30 min sem vazamento de memória perceptível |
| 02.3b | Tema da TUI via crate `yai-tokens` com tokens **provisórios** mínimos no formato DTCG (`13-design-system.md` §5.1–5.2), com níveis truecolor/256/16/`NO_COLOR`. Nenhuma cor literal no código da TUI | Trocar um token provisório muda a TUI após regenerar |
| 02.4 | TUI do agente: chamadas de ferramenta recolhidas/expansíveis, **diffs coloridos**, lista de tarefas fixada, raciocínio recolhido, Ctrl+R para histórico completo | Snapshot das principais telas |
| 02.5 | **Cartão de aprovação** inline (`10` §3.4) com teclas 1/2/3 e "não perguntar de novo" mostrando o padrão exato; **Shift+Tab** alterna modos; barra de status (modelo, modo colorido, % de contexto, tok/s, estado do `llama-server`) | Aprovar, negar com instrução e alternar modos funcionam; modo aparece na barra |
| 02.6 | Entradas especiais: `@arquivo` com busca fuzzy (`fuzzy-matcher`/`skim`), `/comandos` de §4.3 (os da Etapa 05 como "em breve"), `!shell`, `#memória`, **Esc** interrompe, **Esc Esc** volta e edita uma mensagem com desfazer via checkpoint | Testes de cada atalho; interromper no meio de uma ferramenta deixa o estado consistente |
| 02.7 | Comandos de gerenciamento: `yai models list/pull/rm/bench`, `yai hw`, `yai config`, `yai doctor` (GPU, `llama-server`, permissões do SO, versão) | `yai models pull` mostra progresso; `doctor` aponta um problema real simulado |
| 02.8 | **`yai acp`**: servidor ACP por stdio com a crate `agent-client-protocol`; sessões, prompts, streaming, tool calls, diffs, pedidos de permissão mapeados | Funciona no Zed como agente externo; teste com o cliente de exemplo do SDK |
| 02.9 | Carregamento do modelo **em segundo plano** enquanto o usuário digita; meta de abrir a TUI em < 150 ms | Medido no CI (sem contar o modelo) |
| 02.10 | Distribuição: binários por plataforma no CI, script de instalação (sh e PowerShell), fórmula Homebrew, manifesto winget/Scoop, `yai update` com verificação de assinatura | Instalar do zero numa VM limpa de cada SO e rodar `yai` |
| 02.11 | **Cartão de perguntas** na TUI (`15` §1.1): opções numeradas, linha "Outro", "Pular", contador e navegação entre perguntas, seleção múltipla, tela de revisão, atalhos `↑↓ Enter Esc` | Snapshot de cada estado; só teclado; leitor de tela anunciado onde houver suporte |
| 02.12 | **Sugestões de próximo prompt** (`15` §2): texto fantasma em caixa vazia, **Tab** aceita (nunca envia), digitar apaga, precedência do Tab (`15` §2.2), filtros e `[ui.suggestions]`; no início usa o modelo principal quando ocioso, **desligado por padrão em P0** | Enter em caixa vazia nunca envia a sugestão; cancelamento ao digitar; contadores locais no `/uso` |
| 02.13 | ACP: mapear `ask_user` para **elicitação** quando o cliente anunciar a capacidade, e para pergunta numerada em texto quando não (`15` §1.6) | Funciona no Zed nos dois casos; nunca pede modo não anunciado |

## Definição de pronto

- [ ] `yai` abre, conversa com o modelo local, edita arquivos com aprovação e desfaz.
- [ ] `yai exec` funciona em script e CI, com JSON estável e códigos de saída corretos.
- [ ] A Yai aparece e funciona no Zed via ACP.
- [ ] Instalação de um comando nos 3 SOs.
- [ ] **Marco M1 atingido**: usar a CLI por uma semana em um projeto real e registrar problemas como issues.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/12-cli.md e os documentos em "Ler antes" de docs/plano/etapas/02-cli.md.
Implemente a Etapa 02 (CLI yai) tarefa por tarefa (02.1 → 02.13).
Use ratatui + crossterm em modo inline (histórico no scrollback do terminal). Todas as dependências
precisam ter licença permissiva (não use nucleo, que é MPL-2.0).
A CLI usa o yai-core em processo via CoreClient; não duplique lógica de agente na CLI.
Teste a TUI com TestBackend + insta e o modo exec com o FakeBackend.
Rode fmt, clippy, test e deny ao fim de cada tarefa. Ao final, verifique a "Definição de pronto".
```
