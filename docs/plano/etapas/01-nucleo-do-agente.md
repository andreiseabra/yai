# Etapa 01 — Núcleo do agente

**Objetivo:** o agente funcionando dentro do `yai-core` (sem interface gráfica): ferramentas de leitura, edição e shell, loop com tool calling sob gramática, permissões básicas, checkpoints e prompts pt-BR. Testável por API e por testes com o `FakeBackend`.

**Depende de:** Etapa 00.

**Ler antes:** `docs/plano/15-interacao-guiada.md` §1; `docs/plano/04-agente.md` (§1–§4, §13); `docs/plano/10-permissoes.md` (§2 modos Planejar/Manual/Aceitar edições, §3 regras); `docs/plano/03-eficiencia.md` §8 (gramática); `docs/plano/01-arquitetura.md` §6.

**Fora do escopo:** TUI (Etapa 02), repo map e compactação (Etapa 03), sandbox do SO e modo Automático (Etapa 04), skills e MCP (Etapa 05).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 01.1 | Ferramentas de leitura em `yai-tools`: `read_file` (números de linha, paginação), `list_dir`, `glob`, `grep` (crates do ripgrep, respeita `.gitignore`). Saída no formato ACI de `04` §1 | Testes de snapshot (`insta`); nunca retornam vazio; limites de saída respeitados |
| 01.2 | `edit_file` e `write_file` com as regras de `04` §4: unicidade, leitura prévia + checagem de mtime/hash, tolerância a espaços com aviso, checagem tree-sitter antes/depois com rollback | Suíte com ≥ 30 casos (sucesso, ambíguo, não encontrado, arquivo alterado por fora, sintaxe quebrada) |
| 01.3 | `run_command` com PTY (`portable-pty`; ConPTY no Windows), cwd fixo no workspace, ambiente filtrado, timeout, segundo plano, truncamento cabeça+cauda com o resto em arquivo temporário legível | Saída de 10 mil linhas truncada corretamente; timeout mata a árvore de processos nos 3 SOs |
| 01.4 | Confinamento de caminho (canonicalização, symlinks, `..`) aplicado a todas as ferramentas de arquivo | `../../etc/passwd` e symlink para fora são bloqueados, com testes |
| 01.5 | Permissões (`yai-core::permissions`): modos Planejar/Manual/Aceitar edições; regras deny > ask > allow com sintaxe `Ferramenta(padrão)`; escopos usuário/projeto/local; evento `ApprovalNeeded` e resposta; "não perguntar de novo" gravando o padrão exato | Tabela de testes de precedência (`10` §3.2) passando; deny em qualquer escopo vence |
| 01.6 | Checkpoints: cópia de cada arquivo antes de editar, fora do projeto em `~/.yai/checkpoints/<projeto>` (armazenamento próprio; `gix` foi descartado por trazer licença fora da lista), `undo_to(checkpoint)` | Desfazer 5 edições restaura os arquivos byte a byte, inclusive arquivos criados |
| 01.7 | Loop do agente (`04` §2) em `yai-agent`: streaming, tool calling nativo **com gramática/JSON Schema estrito**, leituras em paralelo, limite de passos, detector de laço, interrupção, `todo_write`, `ask_user` | Com `FakeBackend`: cenários roteirizados de sucesso, erro de ferramenta, laço e interrupção. Com LLM real (`llm-tests`): "crie um hello world em Rust e rode" no P1 |
| 01.8 | Prompts de sistema em `resources/prompts/` (pt-BR e en, esqueleto de `04` §13), detecção de idioma do usuário, comandos de verificação do projeto detectados (Cargo, npm, pytest...) e oferecidos ao modelo | Resposta em pt-BR com identificadores em inglês; comandos de verificação aparecem no prompt |
| 01.9 | Persistência de sessões (SQLite + transcrição JSONL por sessão), retomada de sessão | Reabrir uma sessão interrompida continua com o histórico correto |
| 01.10 | **`ask_user`** (`15` §1): ferramenta com schema estrito (1–4 perguntas, 2–4 opções, "Outro"), eventos `question.requested/answered/cancelled` no `yai-protocol`, persistência da pergunta pendente na transcrição, política de subagentes e **`--on-question fail\|first\|skip`** para headless | Pergunta pendente sobrevive a reabrir a sessão; resposta inválida é rejeitada; teste com `FakeBackend` cobrindo as três políticas |

## Definição de pronto

- [ ] Agente resolve tarefas simples com LLM local, via teste de integração.
- [ ] Nenhuma escrita fora do workspace é possível pelas ferramentas.
- [ ] Toda edição pode ser desfeita.
- [ ] Taxa de chamadas de ferramenta inválidas ≈ 0 com gramática ligada (medir num teste com 20 tarefas).

## Prompt para o Claude Code

```text
Leia o CLAUDE.md e os documentos em "Ler antes" de docs/plano/etapas/01-nucleo-do-agente.md.
Implemente a Etapa 01 tarefa por tarefa (01.1 → 01.10). O núcleo é uma biblioteca (yai-core);
não crie interface de usuário nesta etapa. Use o FakeBackend da Etapa 00 para testar o loop sem LLM.
Siga o formato ACI das ferramentas (docs/plano/04-agente.md §1 e §3) e a precedência de permissões
(docs/plano/10-permissoes.md §3). Rode fmt, clippy, test e deny ao fim de cada tarefa e confira o critério
de aceite. Ao final, verifique a "Definição de pronto" e me mostre os resultados.
```
