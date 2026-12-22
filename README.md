<p align="center">
  <img src="assets/brand/yai-logo.svg" alt="Yai: mascote onça-pintada" width="160">
</p>

<h1 align="center">Yai</h1>

<p align="center">Um ambiente de desenvolvimento com IA que roda no seu computador.</p>

<p align="center"><b>Português</b> · <a href="README.en.md">English</a></p>

> **Estado: em desenvolvimento, ainda sem versão utilizável.** O plano está fechado e a [Etapa 00](docs/plano/etapas/00-fundacao.md) (fundação) está feita. O que está descrito abaixo é o objetivo do projeto; veja [o que já funciona](#o-que-já-funciona).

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
| M1 | [00–02](docs/plano/etapas/) | CLI com agente local | etapa 00 feita |
| M2 | 03–06 | CLI 1.0: eficiente, segura, extensível e avaliada | planejado |
| M3 | 06b–09 | Design system, app desktop, API remota e celular | planejado |
| depois | 10–15 | Editor de design, voz, visão, 3D, controle do computador, navegador | planejado |

Detalhes e dependências em [`docs/plano/08-roadmap.md`](docs/plano/08-roadmap.md).

## Instalar

Em breve: ainda não há uma versão publicada. Os scripts de instalação, o `yai update` e o pipeline de release já estão prontos (ver [`dist/README.md`](dist/README.md)). Por enquanto, compile do código.

## Preparar o ambiente

Você precisa do [Rust](https://rustup.rs) (a versão certa é instalada pelo `rust-toolchain.toml`) e de um compilador C (Xcode Command Line Tools no macOS, `build-essential` no Linux, Build Tools do Visual Studio no Windows). Para verificar licenças, [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny).

```bash
cargo build --release
cargo test --workspace
cargo deny check
```

## O que já funciona

A Yai no terminal: agente com ferramentas e permissões sobre um modelo local. O binário fica em `target/release/yai`.

```bash
yai server install          # baixa o llama-server na versão fixada (ou use o seu, com YAI_LLAMA_SERVER)
yai models pull Qwen3.5-4B  # baixa um modelo (alguns GB), com retomada e SHA-256
yai                         # abre a interface na pasta atual
yai exec -p "explique este projeto"  # sem interface, para scripts
yai doctor                  # diz o que falta ou está quebrado
```

`yai acp` serve a Yai a editores que falam o Agent Client Protocol (ainda não testado no Zed).

Também há `yai models list | import | rm | bench`, `yai hw` e `yai config get | set`. Na interface, `/ajuda` lista os comandos. Os arquivos ficam em `~/.yai` (ou na pasta de `YAI_HOME`). No macOS e no Linux os comandos do agente rodam num sandbox; no Windows ainda não. Veja [segurança](docs/seguranca.md).

Skills, agentes, servidores MCP e hooks: [como estender a Yai](docs/extensoes.md), com [exemplos](examples/).

## Contribuir

O projeto está no começo, então a melhor ajuda agora é revisar o [plano](docs/plano/README.md) e abrir uma issue.

- Uma tarefa por vez, seguindo os arquivos em [`docs/plano/etapas/`](docs/plano/etapas/), com o critério de aceite conferido.
- Código, identificadores e commits em inglês; textos da interface em pt-BR e inglês.
- Só dependências com licença permissiva. Nada GPL, AGPL ou LGPL no binário.
- Regras completas em [`CLAUDE.md`](CLAUDE.md).

## Licença

Você escolhe entre [MIT](LICENSE-MIT) e [Apache 2.0](LICENSE-APACHE). Contribuições enviadas ao projeto são aceitas sob essa mesma licença dupla, sem termos adicionais.

Os pesos dos modelos e as dependências mantêm as licenças deles.
