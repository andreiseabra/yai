# Etapa 06b — Design system

**Objetivo:** o design system da Yai implementado a partir da sua entrega em `design-system/`: tokens DTCG → CSS, TypeScript e tema da TUI; biblioteca de componentes `packages/ui` em Svelte 5; catálogo; testes de contraste e regressão visual.

**Depende de:** Etapa 02 (para o tema da TUI). Deve terminar **antes da Etapa 07** (app desktop).

**Ler antes:** `docs/plano/13-design-system.md` (inteiro); `design-system/` (sua entrega); `docs/plano/10-permissoes.md` §2 (cores dos modos).

**Fora do escopo:** telas completas do app (Etapa 07); qualquer ligação com o editor de design ou o agente de design (Etapa 10), que trabalham com os design systems dos usuários.

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 06b.1 | Validar a entrega: estrutura de `design-system/` (`13` §3), tokens DTCG 2025.10 válidos, resolver de temas, licenças de fontes e ícones. Incluir **teste de cobertura de glifos** (`fonttools`) das fontes para pt-BR (`14` §2.6) e conferir que cada família tem `OFL.txt`. Se faltar algo, gerar **tokens provisórios neutros** e listar as lacunas em `design-system/LACUNAS.md` | Relatório de validação; nada de licença incompatível; fonte sem todos os glifos pt-BR reprovada |
| 06b.2 | Crate `yai-tokens`: parser DTCG (formato + cor + resolver), referências `{...}`, conversão OKLCH → sRGB, validação de tipos; `cargo xtask tokens` | Testes com os exemplos oficiais da especificação; erro claro em token inválido |
| 06b.3 | Geradores: `tokens.css` (variáveis por tema via `data-theme`), `fonts.css` (`@font-face` com arquivos locais, `font-display: swap`; sem CDN), `tokens.ts` (tipos), `theme.rs` da TUI com truecolor, 256 e 16 cores, e `NO_COLOR` (`13` §5.2) | Arquivos gerados idênticos aos versionados (checagem no CI) |
| 06b.4 | **Contraste automático**: todos os pares texto/fundo das especificações, em todos os temas, pela fórmula WCAG | CI falha se algum par ficar abaixo de 4,5:1 (ou 3:1 quando aplicável) |
| 06b.5 | Trocar o tema provisório da CLI pelo gerado; detecção de fundo claro/escuro do terminal (OSC 11) | Snapshots da TUI nos 4 níveis de cor |
| 06b.6 | `packages/ui` (Svelte 5 + Bits UI): componentes **base** de `13` §3.2 conforme as especificações de `design-system/componentes/` | Cada componente com todas as variantes e estados; teclado e leitor de tela testados |
| 06b.7 | Componentes de **estrutura** e **do agente** (ToolCallCard, ApprovalCard, DiffView, ContextMeter, ModeSelector, **QuestionCard**, **SuggestionGhost**, BrowserPanel...) | Usam só tokens semânticos (lint que proíbe cores literais no CSS) |
| 06b.8 | Catálogo (Histoire ou Storybook) com todos os componentes × temas; `prefers-reduced-motion` e `prefers-contrast` respeitados | Catálogo publicado como site estático |
| 06b.9 | Regressão visual com Playwright (componente × tema) no CI | Mudança visual não intencional quebra o CI |

## Definição de pronto

- [ ] Trocar um token primitivo e rodar `cargo xtask tokens` atualiza CLI, app e catálogo sem tocar em mais nada.
- [ ] Nenhuma cor, espaçamento ou fonte literal fora de `design-system/tokens/`.
- [ ] Contraste AA garantido em todos os temas.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/13-design-system.md, docs/plano/14-identidade-visual.md e docs/plano/etapas/06b-design-system.md,
e examine a pasta design-system/ (a entrega do design system). Implemente a Etapa 06b tarefa por tarefa
(06b.1 → 06b.9). Este design system é só da interface do app (CLI, desktop, celular);
não o conecte ao editor de design nem ao agente de design. O design system é do autor do projeto: implemente fielmente o que está nas
especificações e nos tokens; quando algo faltar ou for ambíguo, NÃO invente estética: use tokens
provisórios neutros, registre a lacuna em design-system/LACUNAS.md e me avise.
Tokens no formato DTCG 2025.10 são a única fonte da verdade; tudo o mais é gerado.
```
