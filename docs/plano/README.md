# Plano de implementação: Yai, IDE de IA local

> Pesquisa feita em 20/12/2026. Modelos e ferramentas de IA mudam todo mês, então revalide versões e licenças antes de fixar dependências.
> **Nome:** *Yai* é a palavra para "onça" na língua dos Desana, do tronco linguístico Tukano (Amazônia). O mascote é a onça-pintada. Ao divulgar o produto, cite a origem do nome e o povo Desana.

## O que é

Um app desktop **local-first**, escrito em **Rust**, para desenvolvimento de software assistido por IA:

- **Agente de código** que lê, edita e cria arquivos, roda comandos, planeja e verifica (estilo Claude Code).
- **Editor de código** integrado (árvore de arquivos, editor, terminal, diffs).
- **Extensível**: o usuário cria e baixa **agentes**, **skills** (padrão Agent Skills) e conecta ou cria **servidores MCP**.
- **pt-BR como idioma padrão** e inglês como segundo idioma.
- **Escala com o hardware**: de um PC de 8 GB sem GPU até estações com GPU grande, por meio de perfis.
- **API própria** para rodar o "cérebro" numa máquina e usar de outra.
- **Níveis de permissão** no estilo do Claude Code (Planejar, Manual, Aceitar edições, Automático, Não perguntar, Acesso total) com sandbox do sistema operacional.
- **Celular**: acompanhar e aprovar o agente de qualquer lugar e, numa fase posterior, deixar o agente controlar o computador.
- **CLI `yai`** (TUI + modo headless + ACP para editores) como primeiro produto, antes do app desktop.
- **Design system próprio** (seu) para a interface do app (CLI, desktop, celular), entregue em tokens DTCG e especificações de componentes.
- Etapas seguintes: **editor de design** (estilo Figma, design ↔ código), **voz** (STT/TTS), **visão/OCR**, **geração de imagens** e **3D**.

## Restrições que guiam todas as decisões

1. **Só licenças permissivas** (MIT, Apache-2.0, BSD, ISC, Unlicense, CC-BY-4.0 para pesos) no que é **distribuído junto** com o app. Componentes GPL ficam fora do binário e, no máximo, viram integrações opcionais instaladas pelo usuário (ex.: Sculta via MCP). *Não é aconselhamento jurídico: valide com um advogado antes de vender.*
2. **A solução mais simples que entrega qualidade.** Antes de usar um modelo de IA, pergunte se um algoritmo determinístico resolve (ex.: design → código é um compilador, não um LLM).
3. **Maximizar resultado por byte de memória e por joule.** Toda feature declara seu custo de RAM/VRAM e roda dentro de um orçamento por perfil.
4. **Windows, Linux e macOS (Apple Silicon)** desde o início.

## Arquivos deste plano

| Arquivo | Conteúdo |
|---|---|
| [`CLAUDE.md`](../../CLAUDE.md) | Instruções para o Claude Code: copie para a raiz do repositório |
| [`01-arquitetura.md`](01-arquitetura.md) | Arquitetura geral, processos, crates, estrutura do repositório, segurança |
| [`02-modelos.md`](02-modelos.md) | Catálogo de modelos por função e por perfil de hardware, licenças, estratégia pt-BR |
| [`03-eficiencia.md`](03-eficiencia.md) | Técnicas de eficiência com a base matemática: quantização, KV cache, MoE, decodificação especulativa, contexto |
| [`04-agente.md`](04-agente.md) | Design do harness: loop, ferramentas, edição, permissões, skills, agentes, MCP, memória, avaliação |
| [`05-design-editor.md`](05-design-editor.md) | Editor de design tipo Figma e a ponte design ↔ código (fase 2) |
| [`06-multimodal.md`](06-multimodal.md) | Voz, visão/OCR, geração de imagem e 3D (fases 3+) |
| [`07-api-remota.md`](07-api-remota.md) | Servidor/API para usar o app a partir de outra máquina |
| [`08-roadmap.md`](08-roadmap.md) | Ordem das 18 etapas, dependências e marcos |
| [`etapas/`](etapas/) | **Um arquivo por etapa**, com tarefas, critérios de aceite e prompt pronto para o Claude Code |
| [`09-referencias.md`](09-referencias.md) | Artigos e fontes |
| [`10-permissoes.md`](10-permissoes.md) | Modos de permissão, regras allow/ask/deny, sandbox do SO, níveis por app, dispositivos remotos |
| [`11-celular-e-controle.md`](11-celular-e-controle.md) | App de celular, conexão de qualquer lugar (iroh), agente controlando o computador, área de trabalho remota |
| [`12-cli.md`](12-cli.md) | Versão CLI: TUI, modo headless, ACP, comandos, distribuição |
| [`13-design-system.md`](13-design-system.md) | Design system da interface do app: formato de entrega (tokens DTCG, especificações de componentes) e integração com CLI, app e celular |
| [`14-identidade-visual.md`](14-identidade-visual.md) | Paleta de cores (claro/escuro, com contraste), tipografia padrão (fontes livres equivalentes às de Claude, Codex e Grok) e tokens DTCG prontos |
| [`15-interacao-guiada.md`](15-interacao-guiada.md) | Perguntas estruturadas (cartão com opções, "Outro", "Pular") e sugestões de próximo prompt aceitas com Tab |
| [`16-navegador-embutido.md`](16-navegador-embutido.md) | Navegador do agente e painel no app (Chromium por CDP), Playwright, segurança e testes de interface |
| [`17-modelos-em-camadas.md`](17-modelos-em-camadas.md) | Camadas Rápido/Padrão/Profundo, roteamento, cascata com verificador e escalonador de memória |
| [`18-nomes-dos-modelos.md`](18-nomes-dos-modelos.md) | Nomes de exibição da Yai (fauna brasileira) para cada modelo, regras de exibição e cuidados de licença |

## Como usar com o Claude Code

1. Crie o repositório vazio e copie `CLAUDE.md` para a raiz.
2. Coloque esta pasta em `docs/plano/` dentro do repositório.
3. Peça ao Claude Code uma fase por vez, por exemplo:
   abra `etapas/00-fundacao.md` e cole no Claude Code o prompt do fim do arquivo. Depois, `01`, `02` (a CLI) e assim por diante.
4. Ao fim de cada tarefa, confira os **critérios de aceite** do roadmap antes de seguir.

## Decisões principais (resumo)

| Tema | Decisão | Por quê |
|---|---|---|
| Primeira interface | **CLI `yai`** (ratatui) com modo headless e ACP | Mais barata de construir; valida o agente; base do eval e do CI; funciona em editores via ACP |
| Shell desktop | **Tauri 2** + frontend web leve (Svelte 5 + TS), depois da CLI | Instalador e RAM ociosa muito menores que Electron; backend em Rust |
| Núcleo | **Biblioteca Rust** (`yai-core`) usada em processo pela CLI e exposta por `yai-server` (axum) para app, celular e remoto | Uma lógica só para todas as interfaces |
| Inferência | **llama.cpp** (`llama-server`) como processo filho gerenciado | MIT, roda em CPU/CUDA/ROCm/Vulkan/Metal, GGUF, offload de MoE, decodificação especulativa, gramáticas |
| LLM padrão | Família **Qwen** (Apache-2.0) + **Gemma 4** (Apache-2.0) como alternativa | Melhor relação qualidade/tamanho com licença permissiva; multilíngue; tool calling nativo |
| Protocolo de ferramentas | **MCP** via `rmcp` (SDK oficial em Rust) | Padrão do ecossistema |
| Skills | Padrão aberto **Agent Skills** (`SKILL.md`) | Portabilidade com outros agentes |
| Contexto de código | **Repo map** (tree-sitter + PageRank personalizado) + busca lexical; embeddings opcionais | Barato e eficaz; embeddings só quando ajudam |
| Edição | **Busca/substituição exata** + validação sintática antes de gravar | Formato mais robusto para modelos pequenos |
| Perguntas e sugestões | Cartão `ask_user` com opções numeradas + sugestão fantasma aceita com **Tab** (nunca envia sozinha) | Menos digitação; evita execução acidental |
| Navegador | **Chromium por CDP** em Rust (`yai-browser`) + painel no app; Playwright só para testes | O Tauri não expõe CDP no macOS/Linux; formato de acessibilidade é barato para modelos pequenos |
| Camadas de modelo | **Rápido / Padrão / Profundo** com cascata verificada por testes | Gasta o modelo grande só onde ajuda, medido no eval |
| Design (fase 2) | Grafo de cena com layout **flex/grid (semântica CSS)** e compilador determinístico para código | Elimina o LLM do caminho crítico de design → código |
