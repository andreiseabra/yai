# Etapa 07 — App desktop (Tauri)

**Objetivo:** o app gráfico com editor de código, árvore de arquivos, terminal, painel do agente, gerenciador de modelos e instaladores, como cliente do `yai-server`.

**Depende de:** Etapas 06 e 06b (design system).

**Ler antes:** `docs/plano/15-interacao-guiada.md`; `docs/plano/13-design-system.md` §5.3; `docs/plano/01-arquitetura.md` (§1, §2, §3); `docs/plano/07-api-remota.md` §3 (API usada pela UI); `docs/plano/10-permissoes.md` §3.4 (diálogo de aprovação).

**Fora do escopo:** editor de design (Etapa 10), acesso remoto com TLS (Etapa 08).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 07.1 | `yai-server` (axum): API HTTP + WebSocket de eventos em `127.0.0.1` com porta efêmera e token de sessão local; mesma API que a CLI usa com `--connect` | `yai --connect` funciona contra o servidor; testes de contrato da API |
| 07.2 | Shell Tauri 2 + Svelte 5 que inicia o `yai-server` como sidecar, mostra o estado e encerra o servidor ao sair (ou o mantém em segundo plano, se configurado) | Abrir/fechar o app nos 3 SOs sem processos órfãos |
| 07.3 | Abrir pasta, árvore de arquivos (dados do servidor, respeitando `.gitignore`), editor **CodeMirror 6** com abas, salvar, buscar | Editar e salvar arquivos de 10 linguagens com realce |
| 07.4 | Terminal integrado: PTY no servidor + **xterm.js** | `git status`, REPL e comando longo com cancelamento |
| 07.5 | Painel do agente: mensagens em streaming, ferramentas recolhidas, diffs lado a lado, lista de tarefas, cartões de aprovação, seletor de modo, barra de contexto/tok/s | Tarefa de 10 passos acompanhada e aprovada pela UI |
| 07.6 | Gerenciador de modelos e perfis (download, benchmark/calibração, troca de modelo) e tela de auditoria | Trocar de modelo sem reiniciar o app |
| 07.7 | Telas de skills, agentes, MCPs e hooks (instalar, revisar, ativar) | Instalar uma skill pela UI com tela de revisão |
| 07.8 | Onboarding: detecção de hardware, escolha de perfil, download do modelo, tour rápido; i18n pt-BR/en | Usuário novo vai da instalação ao 1º resultado em < 10 min (fora o download) |
| 07.9 | Instaladores (MSI, DMG assinado, AppImage/deb/rpm), atualização automática, testes de UI nos 3 SOs (Playwright/WebDriver) | Instalação limpa e atualização testadas em VMs |
| 07.10 | **Cartão de perguntas e sugestões Tab** no app (`15`), com os componentes `QuestionCard` e `SuggestionGhost` do design system | Mesmos comportamentos da TUI; teclado completo; testes de UI nos 3 SOs |

## Definição de pronto

- [ ] Paridade de recursos com a CLI no fluxo principal (conversar, aprovar, editar, desfazer).
- [ ] RAM ociosa do app (sem modelo) medida e registrada.
- [ ] **Marco M3 (parte 1)**: app desktop publicado.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/14-identidade-visual.md, a pasta design-system/wireframes/ (estrutura das telas; a aparência vem só dos tokens), docs/plano/01-arquitetura.md, docs/plano/07-api-remota.md §3 e
docs/plano/etapas/07-app-desktop.md. Implemente a Etapa 07 tarefa por tarefa (07.1 → 07.10).
Toda a UI usa apenas os componentes de packages/ui e os tokens do design system (nenhuma cor ou espaçamento literal). A UI é cliente do yai-server: nenhuma lógica de agente no frontend, e todo trabalho pesado fica em Rust.
Use os tipos TypeScript gerados por yai-protocol. Teste nos três sistemas operacionais.
Rode os checks de Rust e do frontend ao fim de cada tarefa.
```
