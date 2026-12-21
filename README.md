<p align="center">
  <img src="assets/brand/yai-logo.svg" alt="Yai: mascote onça-pintada" width="160">
</p>

<h1 align="center">Yai</h1>

<p align="center">Um ambiente de desenvolvimento com IA que roda no seu computador.</p>

<p align="center"><b>Português</b> · <a href="README.en.md">English</a></p>

> **Estado: em desenvolvimento, ainda sem versão utilizável.** O plano está fechado e a implementação está começando pela [Etapa 00](docs/plano/etapas/00-fundacao.md). O que está descrito abaixo é o objetivo do projeto, não o que já funciona.

## O nome

*Yai* é a palavra para "onça" na língua do povo **Desana**, do tronco linguístico Tukano, na Amazônia. O mascote é a onça-pintada.

## O que a Yai vai ser

- **Agente de código** que lê, edita e cria arquivos, roda comandos, planeja e verifica o próprio trabalho.
- **Local-first e sem telemetria:** os modelos rodam na sua máquina. Só os downloads de modelos que você pedir usam a rede.
- **Do notebook de 8 GB à estação com GPU**, com perfis de hardware que escolhem modelo e quantização.
- **Português do Brasil como idioma padrão**, e inglês.
- **CLI `yai`** primeiro (terminal, modo headless e editores via ACP); depois app desktop e celular.
- **Extensível:** agentes, skills (padrão [Agent Skills](https://agentskills.io)) e servidores MCP.
- **Permissões em níveis** com sandbox do sistema operacional e desfazer para toda edição.
- **Windows, Linux e macOS** (Apple Silicon).

Mais adiante: editor de design com geração de código, voz, visão e OCR, imagens, 3D, navegador embutido e controle do computador.

## Como é feita

| Parte | Escolha |
|---|---|
| Núcleo, CLI e servidor | Rust (`ratatui`, `axum`) |
| Inferência | [llama.cpp](https://github.com/ggml-org/llama.cpp) (`llama-server`) como processo filho |
| App desktop | Tauri 2 + Svelte 5 |
| Modelos | Famílias abertas como Qwen e Gemma, com licença registrada por modelo |

Na interface, cada modelo tem um nome da fauna brasileira (Beija-flor, Tucano, Capivara, Harpia). O modelo base real e a licença dele aparecem nos detalhes; nenhum foi treinado pela Yai. Veja [nomes dos modelos](docs/plano/18-nomes-dos-modelos.md).

## Roadmap

| Marco | Etapas | Entrega | Estado |
|---|---|---|---|
| M1 | [00–02](docs/plano/etapas/) | CLI com agente local | começando |
| M2 | 03–06 | CLI 1.0: eficiente, segura, extensível e avaliada | planejado |
| M3 | 06b–09 | Design system, app desktop, API remota e celular | planejado |
| depois | 10–15 | Editor de design, voz, visão, 3D, controle do computador, navegador | planejado |

Detalhes e dependências em [`docs/plano/08-roadmap.md`](docs/plano/08-roadmap.md).

## Preparar o ambiente

O workspace ainda é um esqueleto, sem funcionalidade. Estas são as ferramentas que o projeto usa:

- [Rust](https://rustup.rs) estável, com `clippy` e `rustfmt`
- [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny), CMake e [pnpm](https://pnpm.io)
- `llama-server`, do llama.cpp

No macOS, depois de instalar o Rust:

```bash
brew install cargo-deny cmake pnpm llama.cpp
```

Para compilar e verificar:

```bash
cargo build --workspace
cargo test --workspace
cargo deny check
```

## Contribuir

O projeto está no começo, então a melhor ajuda agora é revisar o [plano](docs/plano/README.md) e abrir uma issue.

- Uma tarefa por vez, seguindo os arquivos em [`docs/plano/etapas/`](docs/plano/etapas/), com o critério de aceite conferido.
- Código, identificadores e commits em inglês; textos da interface em pt-BR e inglês.
- Só dependências com licença permissiva. Nada GPL, AGPL ou LGPL no binário.
- Regras completas em [`CLAUDE.md`](CLAUDE.md).

## Licença

Você escolhe entre [MIT](LICENSE-MIT) e [Apache 2.0](LICENSE-APACHE). Contribuições enviadas ao projeto são aceitas sob essa mesma licença dupla, sem termos adicionais.

Os pesos dos modelos e as dependências mantêm as licenças deles.
