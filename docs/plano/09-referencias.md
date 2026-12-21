# 09 — Referências

As fontes abaixo foram consultadas em 20/12/2026, durante a pesquisa deste plano. Modelos e ferramentas mudam rápido: revalide antes de fixar versões.

## Artigos científicos

### Eficiência de inferência
- **EAGLE-3**: Li et al., *Scaling up Inference Acceleration of LLMs via Training-Time Test*, 2025. https://arxiv.org/abs/2503.01840
- **SpecForge**: framework de treino de cabeças EAGLE-3, 2026. https://arxiv.org/abs/2603.18567
- **KIVI**: Liu et al., *A Tuning-Free Asymmetric 2bit Quantization for KV Cache*, 2024. https://arxiv.org/abs/2402.02750
- **KVQuant**: Hooper et al., *Towards 10 Million Context Length LLM Inference with KV Cache Quantization*. https://arxiv.org/abs/2401.18079
- **Kitty**: *Accurate and Efficient 2-bit KV Cache Quantization with Dynamic Channel-wise Precision Boost*, 2025. https://arxiv.org/abs/2511.18643
- **TurboQuant**: Zandieh, Daliri, Hadian, Mirrokni (Google), *Online Vector Quantization with Near-optimal Distortion Rate*, ICLR 2026. Resumo e discussão: https://infoq.com/news/2026/04/turboquant-compression-kv-cache · implementação para llama.cpp: https://github.com/ggml-org/llama.cpp/discussions/20969
- **AWQ**: Lin et al., *Activation-aware Weight Quantization*. https://arxiv.org/abs/2306.00978
- **Estudo de quantização de 1B a 405B** (GPTQ, AWQ, SmoothQuant, FP8). https://arxiv.org/abs/2409.11055
- **Quantize with Confidence? Quantização para geração de código**, 2026. https://arxiv.org/abs/2607.14181
- **"Give Me BF16 or Give Me Death"?** Trade-offs de quantização. https://arxiv.org/abs/2411.02355
- **Survey de quantização de LLMs**, 2026. https://arxiv.org/abs/2612.04985
- **XGrammar**: Dong et al., *Flexible and Efficient Structured Generation Engine for LLMs*. https://arxiv.org/abs/2411.15100
- **XGrammar 2**: geração estruturada dinâmica para agentes, 2026. https://arxiv.org/abs/2601.04426
- **MoE em CPU+GPU de consumidor**. https://arxiv.org/abs/2512.16473

### Agentes e contexto
- **SWE-agent**: Yang et al., *Agent-Computer Interfaces Enable Automated Software Engineering*, NeurIPS 2024. https://arxiv.org/abs/2405.15793
- **SWE-Edit**: *Rethinking Code Editing for Efficient SWE-Agent* (Microsoft), 2026. https://arxiv.org/abs/2604.26102
- **LOCA-bench**: Zeng, Huang, He, *Benchmarking Language Agents Under Controllable and Extreme Context Growth*, 2026. https://arxiv.org/abs/2602.07962
- **Repo map do Aider** (tree-sitter + PageRank). https://aider.chat/docs/repomap.html · implementação em Rust: https://docs.rs/crate/repo-mapper/latest

### Design → código
- **Design2Code**: Si et al., *Benchmarking Multimodal Code Generation for Automated Front-End Engineering*. https://arxiv.org/abs/2403.03163
- **DesignBench**: Xiao et al., *A Comprehensive Benchmark for MLLM-based Front-end Code Generation*. https://arxiv.org/abs/2506.06251

### Modelos (relatórios técnicos)
- **Qwen3-ASR** Technical Report, 2026. https://arxiv.org/abs/2601.21337
- **Qwen3-TTS** Technical Report, 2026. https://arxiv.org/abs/2601.15621
- **Qwen3 Embedding**. https://arxiv.org/abs/2506.05176
- **PaddleOCR-VL** (0,9B). https://arxiv.org/abs/2510.14528 · **PaddleOCR-VL-1.5**: https://arxiv.org/abs/2601.21957

### Português
- **PoETa v2**: avaliação de LLMs em português (40+ tarefas). https://arxiv.org/abs/2511.17808
- **Tucano 2**: LLMs abertos para português (0,5–3,7B). https://arxiv.org/abs/2603.03543
- **Sabiá-4** Technical Report (pt-BR). https://arxiv.org/abs/2603.10213

## Referências clássicas (de conhecimento geral; não reverificadas nesta sessão, confira os IDs)
- LoRA: Hu et al., 2021, arXiv:2106.09685
- QLoRA: Dettmers et al., 2023, arXiv:2305.14314
- GPTQ: Frantar et al., 2022, arXiv:2210.17323
- Decodificação especulativa: Leviathan et al., 2022, arXiv:2211.17192; Chen et al., 2023, arXiv:2302.01318
- FlashAttention: Dao et al., 2022, arXiv:2205.14135
- PagedAttention/vLLM: Kwon et al., 2023, arXiv:2309.06180
- Lost in the Middle: Liu et al., 2023, arXiv:2307.03172
- ReAct: Yao et al., 2022, arXiv:2210.03629
- Gated DeltaNet: Yang et al., 2024, arXiv:2412.06464
- RouteLLM: Ong et al., 2024, arXiv:2406.18665

## Modelos e licenças (model cards e anúncios)
- Qwen4-35B-A3B (Apache-2.0, 1M de contexto, MoE multimodal): https://raw.githubusercontent.com/huggingface/blog/main/qwen4.md · https://letsdatascience.com/news/alibaba-qwen-releases-open-weight-qwen4-35b-a3b-under-apache-dfa38350 · https://thenewstack.io/?p=22845468
- Qwen3.6-27B: https://www.alibabacloud.com/blog/qwen-3-6-27b-flagship-level-coding-in-a-27b-dense-model_603063 · https://simonwillison.net/b/9420
- Qwen3.5 small (0,8B–9B, Apache-2.0): https://huggingface.co/Qwen/Qwen3.5-0.8B · https://rits.shanghai.nyu.edu/ai/qwen-3-5-small-models-9b-parameters-that-beat-120b/ · https://artificialanalysis.ai/pt/articles/qwen3-5-small-models
- Qwen3-Coder-Next (80B-A3B, Apache-2.0): https://huggingface.co/Qwen/Qwen3-Coder-Next-GGUF · https://sebastianraschka.com/llm-architecture-gallery/models/qwen3-next-80b-a3b/
- Gemma 4 (Apache-2.0): https://ai.google.dev/gemma/docs/core/model_card_4 · https://blog.google/innovation-and-ai/technology/developers-tools/gemma-4/
- Panorama de modelos de código abertos (dez/2026): https://www.morphllm.com/best-open-source-coding-model-2026 · https://hashnode.com/blog/best-open-weight-llms · https://www.thundercompute.com/blog/best-open-source-llms
- Kokoro-82M (pesos Apache-2.0; dependência GPL no espeak-ng): https://huggingface.co/hexgrad/Kokoro-82M · voz pt-PT sem GPL: https://huggingface.co/logus2k/kokoro_tts_eu_pt
- Licenças de TTS: https://www.promptquorum.com/pt/power-local-llm/piper-vs-kokoro-tts · https://www.bitdoze.com/best-open-source-tts/
- STT aberto em 2026: https://pinggy.io/blog/best_open_source_self_hosted_speech_to_text_models/ · https://www.marktechpost.com/2026/07/23/best-open-speech-recognition-asr-models-in-2026-wer-languages-latency-and-license-compared/
- OCR aberto em 2026: https://blog.roboflow.com/best-open-source-ocr-models/
- Geração de imagens: https://github.com/leejet/stable-diffusion.cpp · https://huggingface.co/leejet/Z-Image-Turbo-GGUF · https://d-central.tech/local-image-generation-models/

### Permissões, sandbox e uso remoto
- Claude Code, permissões (modos, sintaxe, precedência, escopos): https://code.claude.com/docs/en/permissions
- Claude Code, sandboxing (Seatbelt/bubblewrap, arquivos + rede): https://code.claude.com/docs/en/sandboxing · https://www.anthropic.com/research/claude-code-sandboxing
- Claude Code, Remote Control (sessão local controlada pelo celular): https://code.claude.com/docs/en/remote-control
- Codex CLI, sandbox e aprovações: https://developers.openai.com/codex/concepts/sandboxing · https://developers.openai.com/codex/agent-approvals-security

### Agentes que usam o computador (computer use)
- **RedTeamCUA**: testes adversariais de agentes de computador, ICLR 2026. https://arxiv.org/abs/2505.21936
- **VPI-Bench**: injeção visual de prompt em agentes de computador, ICLR 2026. https://arxiv.org/abs/2506.02456
- **OSWorld-Human**: eficiência de agentes de computador (latência por tipo de observação). https://arxiv.org/abs/2506.16042
- **Screen2AX**: árvore de acessibilidade gerada por visão no macOS. https://arxiv.org/abs/2507.16704
- **Windows Agent Arena** (UI Automation + Set-of-Marks). https://arxiv.org/abs/2409.08264
- **OpenCUA**: bases abertas para agentes de computador. https://arxiv.org/abs/2508.09123
- **GUI-Owl-1.5 / Mobile-Agent-v3.5**. https://arxiv.org/abs/2602.16855
- **EvoCUA** (Apache-2.0, OSWorld 56,7%): https://github.com/meituan/EvoCUA
- **UI-TARS**: https://github.com/bytedance/ui-tars
- Construção de agentes de navegador (árvore de acessibilidade do navegador). https://arxiv.org/abs/2511.19477

### Conectividade, captura e entrada
- iroh (P2P QUIC, hole punching, relay auto-hospedável, MIT/Apache-2.0): https://github.com/n0-computer/iroh · https://docs.rs/crate/iroh/latest
- Tauri 2 mobile (estado do suporte): https://v2.tauri.app/blog/tauri-2-0-0-release-candidate/
- `xcap` (captura, Apache-2.0): https://docs.rs/crate/xcap/latest · `pinray` (captura, MIT): https://docs.rs/crate/pinray/latest
- `enigo` (entrada): https://github.com/enigo-rs/enigo · portal XDG RemoteDesktop/ScreenCast no Wayland: https://docs.rs/lamco-portal
- WebRTC em Rust: https://github.com/webrtc-rs/webrtc · https://docs.rs/crate/str0m/latest

### Design system
- Design Tokens (DTCG) 2025.10, primeira versão estável: https://www.w3.org/community/design-tokens/2025/10/28/design-tokens-specification-reaches-first-stable-version/ · formato: https://www.designtokens.org/tr/2025.10/ · resolver: https://www.w3.org/community/reports/design-tokens/CG-FINAL-resolver-20251028/
- Ferramentas compatíveis: https://www.designtokens.org/faq/ · Terrazzo (MIT): https://terrazzo.app · Style Dictionary (Apache-2.0): https://styledictionary.com
- Bits UI (Svelte, headless, MIT): https://bits-ui.com

### CLI
- Codex CLI reescrito em Rust (motivação): https://www.infoq.com/news/2025/06/codex-cli-rust-native-rewrite
- Arquitetura do `codex-rs` (cli, tui com Ratatui, exec headless, app-server): https://codex.danielvaughan.com/2026/03/28/codex-rs-rust-rewrite-architecture/
- Claude Code, modo não interativo (`-p`, formatos de saída, `--bare`, códigos de saída): https://code.claude.com/docs/en/headless
- Agent Client Protocol (ACP): https://zed.dev/acp · https://github.com/agentclientprotocol/agent-client-protocol · SDK Rust: https://crates.io/crates/agent-client-protocol
- Ratatui: https://ratatui.rs

## Ferramentas, protocolos e infraestrutura
- MCP, especificação 2026-07-28: https://blog.modelcontextprotocol.io/posts/2026-07-28/ · changelog: https://modelcontextprotocol.io/specification/2026-07-28/changelog.md
- `rmcp` (SDK oficial Rust): https://docs.rs/crate/rmcp/latest · https://github.com/modelcontextprotocol/rust-sdk
- Agent Skills: https://agentskills.io · https://github.com/agentskills/agentskills
- llama.cpp, offload de MoE: https://huggingface.co/blog/Doctor-Shotgun/llamacpp-moe-offload-guide · https://www.developersdigest.tech/blog/llama-cpp-moe-offload-n-cpu-moe-vs-moe-cache-2026 · https://aiweekly.co/alerts/qwen3-moe-cpu-expert-offload-doubles-decode-speed-on-12gb-vram
- `llama-cpp-2` (bindings Rust, MIT OR Apache-2.0): https://docs.rs/crate/llama-cpp-2/latest
- Tauri × Electron: https://tech-insider.org/tauri-vs-electron-2026/ · https://dev.to/gethopp/tauri-vs-electron-performance-bundle-size-and-the-real-trade-offs-1el4
- Context rot e compactação: https://openrouter.ai/blog/tutorials/context-rot/
- Sculta: https://sculta.org/ · https://github.com/wrong-nebula/sculta
- Editores de design abertos: OpenPencil https://github.com/jrabau/open-pencil · FigCraft https://github.com/storytold/figcraft · Grida https://github.com/gridaco/grida · Penpot https://penpot.app

## Identidade visual
- Pesquisa de tipografia (Claude, OpenAI/Codex, Grok), licenças das fontes livres e demais fontes: ver `14-identidade-visual.md` §4.

## Interação guiada, navegador e camadas de modelo
- Perguntas estruturadas, sugestões com Tab, elicitação MCP/ACP: `15-interacao-guiada.md` §4.
- Playwright MCP, Chrome DevTools for agents, CDP no Tauri, `chromiumoxide`: `16-navegador-embutido.md` §10.
- Roteamento e cascatas (RouteLLM, Hybrid LLM, BEST-Route, Terminus-4B): `17-modelos-em-camadas.md` §10.
