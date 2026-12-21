# Etapa 10 — Editor de design

**Objetivo:** canvas tipo Figma no app desktop, com design ↔ código: o usuário ou o agente desenha, e um compilador determinístico gera código fiel.

**Depende de:** Etapa 07.

**Ler antes:** `docs/plano/05-design-editor.md` (inteiro). (O `13-design-system.md` vale só para a interface do editor, não para o canvas.)

**Fora do escopo:** colaboração em tempo real; importação de `.fig`.

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 10.1 | `yai-design`: modelo do documento (`05` §3), formato `.yai-design`, layout com `taffy`, medição de texto em Rust | Testes de layout flex/grid batem com o navegador em 20 casos (tolerância de 1 px) |
| 10.2 | Canvas **DOM/CSS** na webview: frames, texto, formas, imagens; seleção, mover, redimensionar, zoom/pan, desfazer/refazer | Desenhar uma tela de login à mão em < 5 min; reabrir idêntica |
| 10.3 | Auto layout (flex/grid), tokens do **projeto do usuário** no formato DTCG 2025.10 com temas; importar/exportar DTCG (Figma, Penpot) | Importar os tokens de um design system de teste; trocar o tema atualiza todos os usos |
| 10.4 | Componentes, variantes, props e instâncias | Alterar o componente propaga para as instâncias |
| 10.5 | **Compilador** design → HTML/CSS e React + Tailwind (`05` §6) | Diferença visual < 2% (SSIM) em 10 telas de teste |
| 10.6 | **DSL** de design + gramática + ferramentas `design_*` (também via MCP) + **lint** (`05` §5) | Em 10 pedidos, ≥ 8 telas passam no lint sem correção manual (P2) |
| 10.7 | Mapeamento componente de design ↔ componente de código do projeto; pós-processamento opcional pelo LLM (semântica, acessibilidade) | Código gerado importa os componentes reais do projeto |
| 10.8 | Código → design pelo DOM renderizado (`05` §7) | Importar 5 telas de um app real com layout fiel |
| 10.9 | (Opcional) Imagem → design (`05` §8) | Avaliar custo-benefício antes de construir |

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/05-design-editor.md e docs/plano/etapas/10-editor-de-design.md.
Implemente a Etapa 10 tarefa por tarefa (10.1 → 10.8; a 10.9 só se eu pedir).
Princípio central: o documento usa semântica de layout do CSS, então design → código é um compilador
determinístico. O LLM não entra no caminho crítico. Meça fidelidade visual com SSIM.
```
