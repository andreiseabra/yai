<p align="center">
  <img src="assets/brand/yai-logo.svg" alt="Yai jaguar mascot" width="160">
</p>

<h1 align="center">Yai</h1>

<p align="center">An AI development environment that runs on your own computer.</p>

<p align="center"><a href="README.md">Português</a> · <b>English</b></p>

> **Status: in development, no usable release yet.** The plan is written and [stage 00](docs/plano/etapas/00-fundacao.md) (foundation) is done. What follows is the goal; see [what works today](#what-works-today). The planning documents are in Portuguese.

## The name

*Yai* means "jaguar" in the language of the **Desana** people, of the Tukanoan family, in the Amazon. The mascot is a jaguar.

## What Yai is meant to be

- A **coding agent** that reads, edits and creates files, runs commands, plans and verifies its work.
- **Local-first, no telemetry:** models run on your machine. The only network use is model downloads you ask for.
- **From an 8 GB laptop to a GPU workstation**, with hardware profiles that pick model and quantization.
- **Brazilian Portuguese by default**, plus English.
- The **`yai` CLI** first (terminal UI, headless mode, editors over ACP), then desktop and mobile apps.
- **Extensible** with agents, [Agent Skills](https://agentskills.io) and MCP servers.
- **Permission levels**, an OS sandbox and undo for every edit.
- **Windows, Linux and macOS** (Apple Silicon).

Later: design editor with code generation, voice, vision and OCR, image generation, 3D, built-in browser and computer control.

## Stack

Rust core, CLI and server; [llama.cpp](https://github.com/ggml-org/llama.cpp) for inference; Tauri 2 and Svelte 5 for the desktop app; open-weight models such as Qwen and Gemma. Models get Brazilian wildlife display names in the UI, with the real base model and its license shown in the details. Yai did not train any of them.

## Roadmap

| Milestone | Stages | Delivers |
|---|---|---|
| M1 | 00–02 | CLI with a local agent |
| M2 | 03–06 | CLI 1.0: efficient, sandboxed, extensible, evaluated |
| M3 | 06b–09 | Design system, desktop app, remote API, mobile |
| later | 10–15 | Design editor, voice, vision, 3D, computer control, browser |

See the [roadmap](docs/plano/08-roadmap.md).

## Install

Coming soon: no version is published yet. The install scripts, `yai update` and the release pipeline are ready (see [`dist/README.md`](dist/README.md), in Portuguese). For now, build from source.

## What works today

Yai in the terminal: an agent with tools and permissions on a local model. You need [Rust](https://rustup.rs) and a C compiler.

```bash
cargo build --release       # the binary is target/release/yai
yai server install          # download the pinned llama-server (or set YAI_LLAMA_SERVER)
yai models pull Qwen3.5-4B  # download a model (a few GB), resumable and SHA-256 checked
yai                         # open the interface in the current folder
yai exec -p "explain this project"  # no interface, for scripts
yai doctor                  # what is missing or broken
```

`yai acp` serves Yai to editors that speak the Agent Client Protocol (not yet tested in Zed).

There are also `yai models list | import | rm | bench`, `yai hw` and `yai config get | set`. Inside the interface, `/help` lists the commands. On macOS and Linux the agent's commands run in a sandbox; on Windows not yet. See [security](docs/seguranca.md) (in Portuguese).

Skills, agents, MCP servers and hooks: [extending Yai](docs/extensoes.md) (in Portuguese), with [examples](examples/).

## Contributing

Reviewing the [plan](docs/plano/README.md) and opening issues is the most useful help right now. Code and commits are in English. Dependencies must be permissively licensed. Project rules are in [`CLAUDE.md`](CLAUDE.md).

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option. Contributions are accepted under the same dual license, with no additional terms. Model weights and dependencies keep their own licenses.
