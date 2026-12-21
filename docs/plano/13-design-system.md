# 13 — Design system da Yai

O design system é **seu**: você cria o visual (cores, tipografia, componentes), e este documento define **o formato de entrega** e **como ele entra no código** da interface da Yai: CLI, app desktop e celular. Assim, o Claude Code consegue implementar a partir do que você entregar, sem adivinhar.

> **Escopo:** este design system é **só da interface do próprio app**. Ele **não tem relação** com o editor de design (Etapa 10) nem com o agente que cria designs para os projetos do usuário: esses trabalham com os design systems **dos usuários**, definidos no `05-design-editor.md`.

## 1. Princípios

1. **Uma fonte da verdade**: tokens no formato padrão **DTCG**; tudo (CSS, TypeScript, Rust da TUI) é **gerado** a partir deles, nunca copiado à mão.
2. **Semântica antes de valores**: componentes usam tokens com nome de **papel** (`color.text.muted`, `color.surface.raised`), e não de valor (`gray-500`). Trocar o tema só muda o mapeamento.
3. **Acessível por padrão**: WCAG 2.2 AA, com contraste verificado **automaticamente** no CI.
4. **Leve**: componentes sem estilos de terceiros, e CSS gerado pequeno (combina com a escolha do Tauri).
5. **Funciona em três superfícies**: TUI (terminal), app desktop e celular.

## 2. Formato dos tokens: DTCG 2025.10

O Design Tokens Community Group publicou em outubro de 2025 a **primeira versão estável** da especificação (2025.10), em módulos de **formato**, **cor** e **resolver**. O resolver descreve como os tokens se comportam em contextos diferentes, como temas claro e escuro. A especificação é implementada por Figma, Penpot, Sketch, Style Dictionary, Terrazzo, Tokens Studio e outros. Ou seja: você pode desenhar no Figma ou no Penpot e exportar direto nesse formato.

Exemplo (`tokens/primitivos/cor.tokens.json`):

```json
{
  "cor": {
    "$type": "color",
    "azul": {
      "500": { "$value": { "colorSpace": "oklch", "components": [0.62, 0.19, 255] } }
    }
  }
}
```

Exemplo semântico (`tokens/semantico/claro.tokens.json`):

```json
{
  "color": {
    "accent": { "default": { "$type": "color", "$value": "{cor.azul.500}" } },
    "text":   { "default": { "$type": "color", "$value": "{cor.cinza.900}" },
                "muted":   { "$type": "color", "$value": "{cor.cinza.600}" } }
  }
}
```

Recomendação: definir as cores primitivas em **OKLCH**, um espaço perceptualmente uniforme. Isso facilita gerar escalas com passos visualmente iguais e ajustar o contraste mexendo só na luminosidade `L`.

## 3. O que você entrega (contrato)

Coloque tudo em `design-system/` na raiz do repositório:

```
design-system/
├─ tokens/
│  ├─ primitivos/          # cor (OKLCH), espaçamento, raio, tipografia, sombra, movimento, z-index, breakpoints
│  ├─ semantico/           # claro.tokens.json, escuro.tokens.json, alto-contraste.tokens.json
│  ├─ componentes/         # tokens específicos (button.padding, card.radius...), opcional
│  └─ resolver.json        # temas (DTCG Resolver Module)
├─ terminal.tokens.json    # mapeamento semântico → 16 cores ANSI (ver §5.2)
├─ componentes/            # uma especificação .md por componente (§4)
├─ icones/                 # SVG 24×24 com stroke consistente + LICENSE
├─ fontes/                 # arquivos .woff2 + OFL.txt de cada família (padrão: Geist Sans, Newsreader, JetBrains Mono; ver 14)
├─ wireframes/             # seus wireframes (imagens/PDF/links do Figma) + LEIA-ME.md (ver §3.3)
└─ diretrizes/
   ├─ acessibilidade.md
   ├─ voz-e-tom.md         # microcopy em pt-BR (e en): tom, termos técnicos, mensagens de erro
   └─ movimento.md         # durações, curvas, quando animar e respeito a "reduzir movimento"
```

**Licenças**: fontes sob **SIL OFL 1.1** (ex.: Geist, JetBrains Mono, Inter) podem ser embarcadas no app; ícones próprios ou de conjunto permissivo. Inclua o arquivo de licença ao lado. A **paleta e a tipografia padrão** (com tokens DTCG prontos e a pesquisa sobre as fontes de Claude, Codex e Grok) estão em [`14-identidade-visual.md`](14-identidade-visual.md); use-as como base e sobrescreva com as suas.

### 3.1 Tokens mínimos esperados

| Categoria | Tokens semânticos |
|---|---|
| Superfícies | `surface.base`, `surface.raised`, `surface.overlay`, `surface.sunken` |
| Texto | `text.default`, `text.muted`, `text.subtle`, `text.inverse`, `text.link` |
| Bordas | `border.default`, `border.strong`, `border.focus` |
| Ação | `accent.default`, `accent.hover`, `accent.pressed`, `accent.text` |
| Estados | `success`, `warning`, `danger`, `info` (cada um com `bg`, `fg`, `border`) |
| **Agente** (específicos da Yai) | `agent.thinking`, `agent.tool`, `agent.approval`, `mode.plan`, `mode.manual`, `mode.accept-edits`, `mode.auto`, `mode.full-access` (este último deve ser chamativo, ver `10-permissoes.md` §2) |
| Diff | `diff.added.bg/fg`, `diff.removed.bg/fg`, `diff.changed.bg` |
| Código | paleta de realce (`syntax.keyword`, `syntax.string`, `syntax.comment`, ...) |
| Escalas | `space.0…12` (múltiplos de 4), `radius.sm/md/lg/full`, `font.size.xs…3xl`, `font.weight`, `line-height`, `shadow.1…3`, `motion.duration.fast/base/slow`, `motion.easing.standard/emphasized` |

### 3.2 Componentes da Yai (o que especificar)

**Base**: Button, IconButton, Input, Textarea, Select, Checkbox, Radio, Switch, Slider, Tabs, Tooltip, Popover, Menu, Dialog, Toast, Badge, Avatar, Spinner/Progress, Skeleton, EmptyState, Kbd (tecla).

**Estrutura**: SplitPane, Sidebar, TreeView (árvore de arquivos), TabBar de editor, StatusBar, CommandPalette.

**Específicos do agente**: ChatMessage (usuário/agente), **ToolCallCard** (recolhido/expandido), **ApprovalCard** (`10-permissoes.md` §3.4), **DiffView** (unificado e lado a lado), TodoList, ModeSelector, ContextMeter (% da janela), ModelBadge (modelo + tok/s), CodeBlock (com copiar), TerminalPanel, **QuestionCard** (pergunta estruturada: título, contador, opções numeradas, "Outro", "Pular", revisão; ver `15-interacao-guiada.md` §1.1), **SuggestionGhost** (texto fantasma aceito com Tab; `15` §2), BrowserPanel (moldura do navegador embutido: barra de endereço, *viewport*, console; o conteúdo da página não usa os tokens, `16` §2.3).

**Celular**: ApprovalCard compacto, QuestionCard em *bottom sheet*, SessionListItem, BottomSheet.

### 3.3 Wireframes

Os wireframes definem **estrutura e fluxo** das telas (posição dos painéis, hierarquia, navegação); os **tokens** definem a aparência (cor, fonte, espaço). Em `design-system/wireframes/` coloque as imagens ou PDFs (ou links do Figma/Penpot) e um `LEIA-ME.md` com: nome de cada tela, para qual superfície ela serve (CLI, desktop ou celular), o fluxo entre telas e o que é obrigatório e o que é só sugestão. Regra para o Claude Code: seguir o wireframe na **estrutura**, usar só tokens na **aparência**, e registrar em `LACUNAS.md` qualquer divergência ou estado não desenhado (vazio, erro, carregando), sem inventar.

## 4. Especificação de cada componente

Um arquivo por componente em `design-system/componentes/<nome>.md`:

```markdown
---
nome: ApprovalCard
status: pronto | rascunho
---
## Anatomia      (partes nomeadas: cabeçalho, descrição, comando, ações)
## Variantes     (shell, edição, rede, mcp; compacto para celular)
## Estados       (padrão, foco, carregando, desabilitado, erro)
## Tokens        (lista dos tokens usados por parte)
## Comportamento (teclado: 1/2/3, Enter, Esc; foco inicial; leitor de tela)
## Conteúdo      (textos pt-BR/en, limites de tamanho)
## Referência visual (link do Figma/Penpot ou imagem em design-system/componentes/img/)
```

Esse formato serve ao Claude Code, que implementa os componentes a partir do texto.

## 5. Como o design system entra no código

### 5.1 Pipeline de tokens: crate `yai-tokens` (Rust)

Para não depender de Node no build e servir também a TUI em Rust, uma crate própria:

```
design-system/tokens/*.json ──► yai-tokens (parse DTCG 2025.10 + resolver + validação)
                                  ├─► packages/ui/src/tokens.css     (variáveis CSS por tema)
                                  ├─► packages/ui/src/tokens.ts      (tipos e constantes)
                                  ├─► crates/yai-cli/src/theme.rs  (cores da TUI, ver §5.2)
                                  └─► relatório de contraste (falha o CI se não passar)
```

- Gerado por `cargo xtask tokens` e verificado no CI (os arquivos gerados não podem divergir dos tokens).
- **Alternativa pronta** para o lado web, se preferir: Terrazzo (MIT, CLI para tokens DTCG com saída CSS, Sass, JS/TS, Swift e Tailwind) ou Style Dictionary (Apache-2.0). A crate Rust continua necessária para a TUI.
- **Verificação de contraste** com a fórmula do WCAG (ver `05-design-editor.md` §5.3): todo par texto/fundo declarado nas especificações precisa de ≥ 4,5:1 (texto normal) ou ≥ 3:1 (texto grande e elementos gráficos), em **todos** os temas.

### 5.2 TUI (terminal)

Terminais variam: alguns têm 24 bits de cor (*truecolor*), outros 256 ou só 16. O tema da CLI é gerado em três níveis, detectados em tempo de execução (`COLORTERM`, `TERM`, `NO_COLOR`):

| Nível | Fonte |
|---|---|
| Truecolor | Tokens semânticos convertidos de OKLCH para sRGB |
| 256 cores | Cor mais próxima da paleta xterm-256 (distância em OKLab) |
| 16 cores | `terminal.tokens.json` (mapeamento manual seu: `text.muted → bright black` etc.), respeitando o tema de cores do próprio terminal |
| `NO_COLOR` | Sem cor; estados indicados por símbolos (`✓ ✗ ● ▸`) e negrito |

Detectar fundo claro ou escuro do terminal (consulta OSC 11, quando suportada) para escolher o tema.

### 5.3 App desktop e celular (Svelte 5)

- Pacote `packages/ui` no monorepo pnpm, usado por `apps/desktop` e pelo app/PWA de celular.
- **Bits UI** (MIT) como base **headless**: comportamento e acessibilidade (foco, teclado, ARIA) sem estilos, para que o visual seja 100% do seu design system.
- Estilo com **CSS puro + variáveis geradas** (sem framework de CSS no runtime). Tema trocado por atributo `data-theme` no `<html>`.
- Respeitar `prefers-reduced-motion`, `prefers-color-scheme` e `prefers-contrast`.
- **Catálogo de componentes** (Histoire ou Storybook, ambos MIT ⚠ confirmar) com todas as variantes e estados, publicado como documentação.
- **Regressão visual**: capturas de cada componente em cada tema com Playwright, comparadas no CI.

### 5.4 Separação do editor de design

A **interface** do editor de design (barras de ferramentas, painéis, menus) é parte do app e usa este design system, como qualquer outra tela. O **conteúdo** do canvas e o que o agente desenha para os projetos do usuário **não** usam este design system: seguem os tokens e componentes do projeto do usuário (`05-design-editor.md`).

## 6. Ordem de trabalho

| Quando | O quê | Quem |
|---|---|---|
| Desde já, em paralelo | Desenhar os tokens, componentes e diretrizes no Figma/Penpot | Você |
| Etapa 02 (CLI) | Tema **provisório** da TUI pela crate `yai-tokens`, com tokens padrão mínimos | Claude Code |
| **Etapa 06b** | Implementar o design system completo a partir da sua entrega (`etapas/06b-design-system.md`) | Claude Code |
| Etapa 07 em diante | App desktop e celular usam só `packages/ui` e os tokens (incluindo a interface, não o canvas, do editor de design) | Claude Code |

Se a sua entrega não estiver pronta na Etapa 06b, o Claude Code implementa com **tokens provisórios neutros** seguindo este contrato; depois, trocar pelos seus é só substituir os arquivos em `design-system/tokens/` e regenerar.
