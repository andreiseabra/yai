# Etapa 05 — Extensibilidade: skills, agentes, MCP, hooks e memória

**Objetivo:** o usuário cria, baixa e compartilha skills e agentes, conecta e cria servidores MCP, configura hooks, e o agente trabalha nos modos Explorar/Planejar/Implementar/Revisar com subagentes.

**Depende de:** Etapas 03, 03b e 04 (subagentes usam as camadas de modelo).

**Ler antes:** `docs/plano/15-interacao-guiada.md` §1.6; `docs/plano/04-agente.md` §5–§11; `docs/plano/10-permissoes.md` §3 (regras `Mcp(...)` e `Task(...)`).

**Fora do escopo:** marketplace online (só instalação por pasta, git e zip).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 05.1 | Skills (padrão Agent Skills): descoberta (nome + descrição no prefixo), ativação (`skill(name)`), recursos (`scripts/`, `references/`), validação contra a especificação, aviso de tamanho | Skills de exemplo do repositório oficial funcionam sem alteração |
| 05.2 | Instalação de skills: pasta, URL git, zip; tela de revisão mostrando scripts e permissões antes de instalar; `yai skills add/list/remove/new` | Instalar uma skill com script não executa nada durante a instalação |
| 05.3 | Skills embutidas em pt-BR/en: `arquitetura-de-software`, `plano-de-implementacao`, `revisao-de-codigo`, `testes`, `criar-skill`, `criar-servidor-mcp` | Cada uma usada com sucesso numa tarefa de teste |
| 05.4 | Subagentes (`task`) com contexto isolado e ferramentas restritas; agentes personalizados em `.yai/agents/*.md` (`04` §7); `yai agents list/new`; `/agentes` | Subagente de exploração devolve resumo curto; agente personalizado respeita `tools` e `permissions` |
| 05.5 | Modos de trabalho Explorar/Planejar/Implementar/Revisar (`04` §5), com plano em `docs/plans/` e aprovação antes de implementar | Fluxo completo numa tarefa média, com revisor independente |
| 05.6 | **Cliente MCP** com `rmcp` (spec 2026-07-28): stdio e HTTP *streamable*, `mcp.json` de usuário e projeto, namespacing `mcp__srv__tool`, permissões, carregamento preguiçoso, saída tratada como não confiável; `yai mcp add/list/remove` | Conectar 3 servidores MCP públicos e usar uma ferramenta de cada |
| 05.7 | **Servidor MCP** da Yai (`yai mcp serve`): repo map, busca, leitura, e o modelo local como "subagente barato" | Outro cliente MCP lista e chama as ferramentas da Yai |
| 05.8 | **Criar MCPs**: templates Rust (`rmcp`), TypeScript e Python + cliente de teste embutido + registro automático no `mcp.json` | A skill `criar-servidor-mcp` gera um servidor que passa no cliente de teste |
| 05.9 | **Hooks** (`session_start`, `pre_tool`, `post_tool`, `stop`) com JSON na entrada/saída; hooks não furam regras deny/ask | Hook `post_tool` roda o formatador; hook `pre_tool` não libera ação negada |
| 05.10 | Memória: `YAI.md` (+ leitura de `AGENTS.md`/`CLAUDE.md`), memória do usuário, `#` na TUI, propostas de memória ao fim da sessão | Comandos de build/test aprendidos persistem entre sessões |
| 05.11 | **Elicitação MCP** (`15` §1.6): cliente trata `elicitation/create` em modo formulário (JSON Schema → cartão) e em modo URL (endereço completo, consentimento, navegador do sistema), identificando o servidor; dados sensíveis nunca no formulário | Servidor MCP de teste pede entrada e recebe a resposta; recusar e cancelar funcionam |

## Definição de pronto

- [ ] Documentação de usuário para criar skills, agentes, MCPs e hooks em `docs/`.
- [ ] Exemplos prontos em `examples/` (1 skill, 1 agente, 1 servidor MCP, 1 hook).

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/04-agente.md (§5 a §11) e docs/plano/etapas/05-extensibilidade.md.
Implemente a Etapa 05 tarefa por tarefa (05.1 → 05.11). Siga a especificação aberta Agent Skills
(agentskills.io) e a especificação MCP 2026-07-28 com o SDK oficial rmcp. Conteúdo vindo de skills,
MCPs e hooks de terceiros é não confiável: mostre ao usuário o que será executado antes de instalar.
Rode fmt, clippy, test e deny ao fim de cada tarefa. Ao final, crie os exemplos em examples/.
```
