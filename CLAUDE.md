# CLAUDE.md — Yai

Instruções para o Claude Code neste repositório. O plano completo está em `docs/plano/`.

## O projeto

IDE de IA **local-first** em Rust: agente de código (estilo Claude Code) + editor + skills/agentes/MCP, com pt-BR como idioma padrão. Escala de PCs de 8 GB sem GPU até estações com GPU grande.

## Arquitetura em uma frase

`crates/yai-core` é uma **biblioteca** (agente, ferramentas, permissões, runtime e sidecars de inferência `llama-server`). A CLI `yai` (`crates/yai-cli`, ratatui) usa o núcleo em processo; `crates/yai-server` (axum) o expõe por HTTP/WebSocket para o app desktop (`apps/desktop`, Tauri 2 + Svelte 5), o celular e o acesso remoto. Detalhes em `docs/plano/01-arquitetura.md` e `docs/plano/12-cli.md` §2.

## Regras inegociáveis

1. **Licenças**: só dependências MIT, Apache-2.0, BSD, ISC, Zlib, Unlicense (pesos: também CC-BY-4.0). Exceções, crate a crate no `deny.toml`: Unicode-3.0 para `unicode-ident` e, só por causa do Tauri (aprovadas pelo dono), MPL-2.0 para `cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext` e `selectors`, e Unicode-3.0 para as crates ICU que ele puxa (`icu_*`, `litemap` e as demais listadas lá). Nada GPL/AGPL/LGPL/SSPL/não comercial no binário. Rode `cargo deny check licenses` antes de adicionar qualquer crate; para pacotes npm, confira a licença no `package.json`.
2. **Trabalho pesado no Rust**, não na webview: indexação, busca, diffs, parsing, layout.
3. **Prompt append-only**: nunca insira conteúdo variável no meio do prompt (quebra o cache de prefixo). Ver `docs/plano/03-eficiencia.md` §6.1.
4. **Ferramentas do agente**: JSON Schema estrito, saída curta e estável, nunca vazia, erros acionáveis. Ver `docs/plano/04-agente.md` §1 e §3.
5. **Segurança**: siga `docs/plano/10-permissoes.md` (modos, deny > ask > allow, sandbox do SO, ações que nenhum modo libera). Confinamento de caminho, checkpoint antes de editar, conteúdo externo (arquivos, web, **tela**) tratado como dado e não como instrução.
6. **Sem telemetria externa.** Nada sai da máquina, exceto downloads de modelos pedidos pelo usuário.
7. **Design system**: nenhuma cor, espaçamento ou fonte literal no código de UI (TUI, app, celular). Use os tokens gerados de `design-system/tokens/` (DTCG) e os componentes de `packages/ui`. Ver `docs/plano/13-design-system.md` e `docs/plano/14-identidade-visual.md` (paleta e fontes). Fontes só em SIL OFL, embarcadas localmente (nunca CDN); não use fontes proprietárias (Anthropic Sans, OpenAI Sans, Universal Sans etc.). Wireframes em `design-system/wireframes/` definem estrutura, não aparência. Esse design system é só da interface do app; o editor de design e o agente de design usam os design systems dos projetos dos usuários.
8. **Os três SOs** (Windows, Linux, macOS) são alvo desde o início: use APIs portáveis, `std::path` e testes no CI.
9. **Interação**: perguntas ao usuário só pela ferramenta `ask_user` (cartão estruturado); sugestões de próximo prompt são só texto, aceitas com Tab e **nunca enviadas sozinhas** (Enter em caixa vazia não envia). Ver `docs/plano/15-interacao-guiada.md`.
10. **Navegador e terceiros**: o navegador do agente é um Chromium controlado por CDP em Rust (`yai-browser`), nunca a webview do Tauri; todo conteúdo de página é dado não confiável. Ferramentas MCP de terceiros (Playwright MCP, Chrome DevTools MCP) só opcionais e com telemetria desligada. Ver `docs/plano/16-navegador-embutido.md`.
11. **Modelos**: camadas Rápido/Padrão/Profundo (`docs/plano/17-modelos-em-camadas.md`); trabalho de fundo nunca bloqueia o turno do usuário; cascata e roteamento só ficam como padrão se o `yai-eval` mostrar que não pioram o sucesso.
12. **Nomes de modelos**: na UI use o `display_name` da Yai (`docs/plano/18-nomes-dos-modelos.md`); logs, config e a tela de detalhes usam o `id` real. Nunca apresente um modelo como treinado pela Yai; mantenha licença e créditos (`yai about --licenses`).

## Comandos

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check licenses
pnpm -C apps/desktop install
pnpm -C apps/desktop check      # svelte-check + tsc
pnpm -C apps/desktop test
pnpm -C apps/desktop tauri dev  # app em modo desenvolvimento
```

## Como trabalhar aqui

- Siga as etapas em `docs/plano/etapas/` (ordem em `docs/plano/08-roadmap.md`): **uma tarefa por vez**, na ordem, e confira o critério de aceite ao terminar.
- Antes de implementar algo descrito no plano, leia a seção correspondente (o roadmap aponta qual).
- Mudou um tipo da API? Edite `crates/yai-protocol` e regenere os tipos TS (`cargo test -p yai-protocol`, que exporta via `ts-rs`).
- Parâmetros de modelo, perfis e quantização são **dados** em `resources/profiles.toml`, nunca constantes no código.
- Prompts ficam em `resources/prompts/` (pt-BR e en), versionados.
- Testes de integração que precisam de LLM usam o menor modelo do perfil P0 e ficam atrás da feature `llm-tests`.

## Estilo

- Rust edition 2021+, `thiserror` nas bibliotecas e `anyhow` nos binários, `tracing` para logs.
- Sem `unwrap()` fora de testes. Sem `unsafe` sem comentário `// SAFETY:`.
- Código, identificadores e mensagens de commit em inglês; textos da UI via i18n (pt-BR padrão, en).
