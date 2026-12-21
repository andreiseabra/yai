# 05 — Editor de design e ponte design ↔ código (Etapa 10)

## 1. Objetivos

1. O **usuário** desenha telas num canvas infinito (frames, auto layout, componentes, tokens).
2. O **agente** desenha do zero a partir de um pedido ("tela de login com e-mail, senha e 'esqueci a senha'").
3. **Design → código**: gerar código fiel e idiomático para o projeto aberto.
4. **Código → design**: trazer uma tela existente do app para o canvas e editá-la.
5. **Imagem → design**: transformar um print ou mockup em design editável (mais caro, perfis P2+).

## 2. A decisão que simplifica tudo

> **O documento de design usa a mesma semântica de layout do CSS (flexbox e grid).**

Se um frame de design *é* um contêiner flex/grid, com os mesmos parâmetros (direção, gap, padding, alinhamento, tamanho fixo/hug/fill), então **design → código é um compilador determinístico**, e não uma tarefa de IA. O LLM fica fora do caminho crítico e entra só onde agrega: nomes semânticos, divisão em componentes, ligação com dados e lógica, e convenções do projeto.

Por que isso importa: os benchmarks mostram que gerar código de UI a partir de imagens ainda é difícil para modelos multimodais. O **Design2Code** criou o primeiro benchmark com páginas reais e mediu a fidelidade de elementos, texto, posição e cor. O **DesignBench** (2025–2026) encontrou desempenho **bem menor em frameworks** (React, Vue, Angular) do que em HTML/CSS puro. Um modelo local pequeno ficaria ainda mais atrás. Um compilador acerta 100% do layout, sempre e em milissegundos.

O **Penpot** segue a mesma filosofia (design que "fala CSS nativamente", com Flex e Grid Layout que viram código diretamente), o que valida a escolha.

## 3. Modelo do documento

Crate `yai-design` (Rust), tipos serializados com serde:

```rust
pub enum Node {
    Frame { id, name, layout: Layout, style: Style, children: Vec<NodeId>, clip: bool },
    Text { id, name, content: RichText, style: TextStyle },
    Shape { id, name, kind: ShapeKind /* Rect, Ellipse, Path(svg d) */, style: Style },
    Image { id, name, asset: AssetId, fit: ImageFit },
    Instance { id, name, component: ComponentId, overrides: Props },
}
pub enum Layout {
    Absolute,                                   // filhos posicionados por constraints
    Flex { dir, gap, padding, align, justify, wrap },
    Grid { columns, rows, gap, padding },
}
pub enum Size { Fixed(f32), Hug, Fill, Min(f32), Max(f32) }  // ↔ width/height/flex no CSS
```

- **Tokens/variáveis** (cores, espaçamentos, tipografia, raios) com modos (claro/escuro), **no formato padrão DTCG 2025.10**. Viram variáveis CSS ou tema do Tailwind, e podem ser importados/exportados de Figma e Penpot. São os tokens **do projeto do usuário**; o design system da interface da Yai (`13-design-system.md`) é outra coisa e não entra no canvas.
- **Componentes** com **variantes** e **props** (texto, booleano, instância trocável).
- **Arquivo** `.yai-design`: zip com `document.json` (uma página por arquivo JSON, formatado, com IDs estáveis, o que facilita diff no git) e `assets/`.
- **Layout no núcleo**: `taffy` (MIT) implementa flexbox e grid em Rust e calcula as caixas sem precisar da UI, de modo que o agente pode consultar geometria no modo headless. Texto é medido com uma biblioteca de shaping em Rust (`cosmic-text` ou `parley`, verificar licenças). Pequenas diferenças em relação ao navegador são aceitáveis; a renderização da UI é a referência visual.
- **Colaboração em tempo real**: fora do escopo inicial. Se vier, use um CRDT (`yrs` ou `automerge`, verificar licenças) sobre o mesmo modelo.

## 4. Renderização do canvas

| Opção | Prós | Contras |
|---|---|---|
| **A. DOM/CSS** dentro da webview (cada frame vira elementos HTML reais; zoom/pan com `transform`) | Paridade **exata** com o código gerado; texto e fontes idênticos ao navegador; rápido de construir | Fica lento com dezenas de milhares de nós visíveis |
| B. Canvas2D/WebGL2 próprio em TS | Escala melhor | Reimplementar texto e layout; divergir do navegador |
| C. Motor Rust → WASM (Skia ou vello) | Melhor desempenho | Muito trabalho; é o caminho de Grida (Rust + Skia + WASM) e do renderizador WASM do Penpot |

**Decisão:** começar com **A** (tarefa 10.2), já que designs de telas de app têm centenas a poucos milhares de nós. Isolar o renderizador atrás de uma interface para migrar para C se a medição mostrar necessidade, aproveitando o mesmo modelo de documento.

Projetos abertos para estudar ou aproveitar (verificar licenças e estado antes de usar código):
- **OpenPencil**: editor de design "AI-native", alternativa ao Figma, **MIT**, já usa **Tauri v2**.
- **FigCraft**: reimplementação do fluxo do Figma em **Rust puro**, MIT OR Apache-2.0, em alfa.
- **Grida**: motor de canvas em Rust + Skia + WASM, com formato próprio em FlatBuffers.
- **Penpot**: MPL-2.0 (copyleft fraco, por arquivo). Bom como referência de produto e de formato (ZIP com JSON aberto); evite copiar código se a regra for "só permissivas".

## 5. O agente como designer

### 5.1 DSL compacta em vez de JSON

JSON de árvore de UI gasta muitos tokens. A Yai define uma **DSL tipo JSX** que mapeia 1:1 para o modelo do documento, gasta ~2–3× menos tokens que o JSON equivalente (estimativa a confirmar) e tem uma **gramática** para decodificação restrita (ver `03-eficiencia.md` §8):

```
<Frame name="Login" layout=col gap=$space.4 pad=$space.6 w=360 fill=$color.surface radius=$radius.lg>
  <Text style=$type.h1>Entrar</Text>
  <Instance of=Input label="E-mail" placeholder="voce@exemplo.com" w=fill/>
  <Instance of=Input label="Senha" type=password w=fill/>
  <Frame layout=row justify=between w=fill>
    <Instance of=Checkbox label="Lembrar de mim"/>
    <Instance of=Link text="Esqueci a senha"/>
  </Frame>
  <Instance of=Button variant=primary text="Entrar" w=fill/>
</Frame>
```

### 5.2 Ferramentas de design (também expostas via MCP)

| Ferramenta | Função |
|---|---|
| `design_tree(page?, node?, depth?)` | Árvore resumida (IDs, nomes, tipos, layout) |
| `design_tokens()` / `design_components()` | Design system disponível (o agente deve **reusar**, não inventar) |
| `design_insert(parent, dsl)` | Cria nós a partir da DSL |
| `design_update(id, props)` / `design_delete(id)` / `design_move(id, parent, index)` | Edição |
| `design_render(node)` | Imagem PNG do frame (para modelos com visão) |
| `design_lint(node)` | Verificações automáticas (§5.3) |
| `design_to_code(node, target)` | Chama o compilador (§6) |

### 5.3 Verificação barata antes de visão

Primeiro as **regras determinísticas** (custo ~0), só depois a crítica visual por VLM (cara), se o modelo for multimodal e o perfil permitir:

- **Contraste WCAG**: luminância relativa `L = 0,2126·R + 0,7152·G + 0,0722·B` (canais linearizados) e razão `(L₁ + 0,05)/(L₂ + 0,05)`, exigindo ≥ 4,5 para texto normal e ≥ 3 para texto grande.
- **Grade de espaçamento**: valores fora da escala de tokens (ex.: múltiplos de 4).
- **Overflow**: texto ou filhos que excedem o frame (pelas caixas calculadas pelo taffy).
- **Alvos de toque** ≥ 44×44 px em telas mobile.
- **Uso de tokens**: cores ou fontes "soltas" que deveriam ser tokens.
- **Consistência**: componentes duplicados à mão em vez de instâncias.

## 6. Design → código (compilador determinístico)

Pipeline: `documento → IR de UI → emissor por alvo`.

| Design | HTML/CSS | React + Tailwind |
|---|---|---|
| Frame Flex `dir=col gap=16 pad=24` | `display:flex; flex-direction:column; gap:16px; padding:24px` | `flex flex-col gap-4 p-6` |
| `Size::Fill` / `Hug` / `Fixed` | `flex:1 1 0` / `width:fit-content` / `width:Npx` | `flex-1` / `w-fit` / `w-[Npx]` |
| Token `$color.surface` | `var(--color-surface)` | `bg-surface` (tema) |
| Componente + variantes | classe/partial | `function Button({variant}: Props)` |
| Instância | uso do componente | `<Button variant="primary" />` |

Alvos na ordem: **HTML/CSS**, **React + Tailwind**, **Svelte**, depois Vue e outros, sob demanda.

Onde o LLM entra (opcional, pós-compilação):
1. **Semântica**: escolher `button`/`nav`/`h1`, atributos de acessibilidade (`aria-*`, `alt`).
2. **Integração com o projeto**: ler o repositório e trocar componentes genéricos pelos **componentes que já existem no código**, usando um mapeamento "componente de design ↔ arquivo de código", parecido com o Code Connect do Figma. Esse mapeamento é salvo no projeto e o compilador passa a emitir `import` dos componentes reais.
3. **Comportamento**: estado, eventos, chamadas de API. Isso é código de verdade, feito pelo agente normal com as ferramentas de edição.

## 7. Código → design

A forma **mais simples e robusta** é ler o **resultado renderizado**, e não o código-fonte:

1. Abrir a página do app (servidor de desenvolvimento do projeto) numa webview controlada.
2. Percorrer o DOM com `getComputedStyle` e `getBoundingClientRect`.
3. Converter para o modelo do documento: `display:flex` → Frame Flex; textos → Text; imagens → Image; cores e fontes repetidas → propostas de tokens.

Funciona para qualquer framework, porque só depende do HTML/CSS final. Agrupar em componentes (detectar subárvores repetidas por hash estrutural) é um passo posterior.

## 8. Imagem → design (P2+)

1. **OCR** extrai textos e caixas (`06-multimodal.md` §2).
2. O **VLM** propõe a estrutura na DSL, usando as caixas do OCR como âncoras.
3. **Laço de refinamento**: renderiza o design → compara com a imagem (SSIM e distância de caixas) → corrige → no máximo 3 iterações.

## 9. Importar e exportar

- **SVG**: importar e exportar (vetores e ícones).
- **Formato do Penpot** (ZIP + JSON aberto): importar, se a demanda justificar.
- **Figma**: o formato `.fig` é proprietário. Integração opcional via **API REST do Figma com o token do próprio usuário**, ou via MCP oficial do Figma, se o usuário tiver.
- **Ícones**: embutir um conjunto com licença permissiva (ex.: Lucide, licença ISC, ⚠ confirmar) para que o agente use ícones de verdade em vez de desenhá-los.

## 10. Sub-fases

| Sub-fase | Entrega | Critério de aceite |
|---|---|---|
| 2a | Modelo de documento, canvas DOM, frames/texto/formas, flex/grid, tokens, salvar/abrir | Desenhar uma tela de login à mão em < 5 min; reabrir idêntica |
| 2b | Componentes, variantes, instâncias; compilador HTML/CSS e React+Tailwind | Código gerado renderiza com diferença visual < 2% (SSIM) em 10 telas de teste |
| 2c | DSL + ferramentas de design + lint; agente desenha a partir de texto | Em 10 pedidos, ≥ 8 telas passam no lint sem correção manual (no perfil P2) |
| 2d | Código → design (DOM) e mapeamento de componentes | Importar 5 telas de um app real com layout fiel |
| 2e | Imagem → design | Opcional; avaliar custo-benefício antes de construir |
