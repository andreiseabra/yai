# 06 — Voz, visão, imagem e 3D (Etapas 11 a 13)

Regra geral: **cada feature declara seu orçamento de memória** e o scheduler (`01` §5) garante que, nos perfis pequenos, os modelos se revezem em vez de ficarem todos carregados.

---

## 1. Modo de conversa por voz (Etapa 11)

### 1.1 Pipeline em cascata (streaming de ponta a ponta)

```
microfone → [cancelamento de eco] → VAD → STT ─┐
                                               ▼
alto-falante ← TTS (por frase) ← segmentador de frases ← LLM (streaming)
      ▲                                          │
      └──── barge-in: VAD detecta fala durante a reprodução → cancela TTS e LLM
```

Por que cascata e não um modelo "fala-para-fala": cada peça é pequena, trocável e tem licença permissiva. Além disso, o texto intermediário alimenta o mesmo agente, com as mesmas ferramentas, e não um segundo cérebro.

### 1.2 Orçamento de latência

```
T_resposta ≈ t_fim_de_fala (VAD, 300–500 ms de silêncio)
           + t_STT(último trecho)
           + t_prefill(LLM) + t_tokens_até_o_fim_da_1ª_frase
           + t_TTS(1º bloco de áudio)
```

Táticas:
- **STT incremental**: transcrever em blocos enquanto o usuário fala, deixando só o último bloco para depois do silêncio.
- **Prefixo estável e cache de prompt** (`03` §6.1): o prefill do turno fica só com o texto novo.
- **TTS por frase**: começar a falar assim que a primeira frase termina.
- **Respostas curtas no modo voz**: o prompt pede de 1 a 3 frases e manda os detalhes (código, listas) para a tela.

Meta: < 1,5 s em P2+, < 3 s em P1.

### 1.3 Escolhas por perfil

| Perfil | VAD | STT | TTS |
|---|---|---|---|
| P0 | Silero (MIT) | whisper.cpp **base/small** (MIT) | Kokoro-82M (Apache-2.0) + G2P próprio (§1.4) |
| P1 | Silero | whisper.cpp **small** ou **large-v3-turbo** quantizado | Kokoro-82M + G2P próprio |
| P2+ | Silero | **Qwen3-ASR-0.6B** (Apache-2.0, suporta português) ou Whisper large-v3-turbo | **Qwen3-TTS-12Hz-0.6B** (Apache-2.0, português, streaming) |

Notas:
- O whisper.cpp (MIT) é a escolha "roda em qualquer lugar", com bindings Rust (`whisper-rs`). Num M3 Pro, o large-v3-turbo transcreveu um clipe de 11 s em 0,85 s.
- **Vocabulário técnico**: o Whisper aceita um texto de contexto inicial. Passe nomes de símbolos do repo map e termos do projeto para melhorar o reconhecimento de nomes como `useEffect` ou `tokio::spawn`.
- O **Qwen3-ASR-0.6B** foi publicado com foco no melhor equilíbrio entre precisão e tamanho e tem latência baixa até o primeiro token. Existe um fine-tune comunitário para português (verifique a licença do fine-tune).
- **Parakeet TDT 0.6B v3** (CC-BY-4.0) é muito rápido em CPU para idiomas europeus. É permitido com atribuição.
- **Evitar**: Piper (repositório atual GPL-3.0), XTTS v2 (licença não comercial), F5-TTS (CC-BY-NC).

### 1.4 Armadilha de licença no Kokoro: o G2P

Os **pesos** do Kokoro são Apache-2.0, mas o pacote oficial usa o **espeak-ng (GPL-3.0)** para converter texto em fonemas em vários idiomas, inclusive o português brasileiro. Embutir o espeak-ng contaminaria o app com GPL. Opções, da mais recomendada para a menos:

1. **G2P próprio para pt-BR em Rust** (permissivo). A ortografia do português é bastante regular, então regras + dicionário de exceções + normalizador de números, siglas e símbolos cobrem bem o uso. Precedente: um projeto comunitário fez exatamente isso para **pt-PT** (Kokoro + G2P Apache-2.0, sem GPL). É preciso replicar para pt-BR, cuja pronúncia é diferente.
2. **Qwen3-TTS** nos perfis com GPU, sem depender de G2P externo (⚠ confirmar no código).
3. **espeak-ng instalado pelo usuário** e chamado como processo separado. É juridicamente mais delicado; consulte um advogado antes.

### 1.5 Outros detalhes

- **Cancelamento de eco**: sem ele, o TTS dispara o VAD. Use o AEC do sistema quando houver; senão, o módulo de processamento de áudio do WebRTC (BSD, ⚠ verificar a crate) ou "modo fone de ouvido".
- **Captura de áudio**: `cpal` (Apache-2.0) no `yai-core`, e não na webview, para funcionar também em modo remoto.
- **Normalização de texto para TTS**: código, URLs e símbolos não devem ser lidos literalmente. O segmentador remove blocos de código e diz "o código está na tela".

---

## 2. Visão e OCR (Etapa 12)

### 2.1 Primeiro, não adicione modelo

Qwen3.5, Qwen4 e Gemma 4 são **nativamente multimodais**. Se o LLM do perfil aceita imagens, "explique este print de erro" ou "o que tem nesta tela" usam o modelo que já está carregado. Custo extra zero de memória.

**Custo de uma imagem em tokens**: encoders do tipo ViT dividem a imagem em blocos de `p×p` pixels, gerando `≈ (W/p)·(H/p)` tokens (antes de eventuais fusões). Dobrar a resolução **quadruplica** o prefill da imagem. Então:
- Reduza a imagem para a menor resolução que preserve o necessário. Screenshots de UI raramente precisam de mais de ~1–1,5 megapixel.
- Recorte a região de interesse quando possível (ex.: só o painel com erro).

### 2.2 OCR dedicado (quando o LLM não tem visão, ou para velocidade e precisão em texto)

| Caso | Solução | Custo |
|---|---|---|
| Texto de UI e prints (rápido) | **PP-OCR** (detecção + reconhecimento) exportado para ONNX, via `ort` | ~10–20 MB, CPU |
| Documentos com layout, tabelas, fórmulas | **PaddleOCR-VL** (0,9B), que lidera benchmarks de parsing de documentos com uma fração do tamanho de VLMs gerais | ~1–2 GB |
| Alternativa em Rust puro | `ocrs` (⚠ verificar licença e suporte a pt) | pequeno |

Um guia de agosto de 2026 observa que **modelos dedicados de ~1B superam VLMs gerais** em parsing de documentos e exigem muito menos memória e computação. É o princípio "solução mais simples" na prática.

### 2.3 Usos dentro do app

- Anexar prints ao chat (bug visual, erro de terminal fora do app).
- **Imagem → design** (`05` §8): o OCR dá textos e caixas exatos, e o VLM só monta a estrutura.
- Extrair texto de PDFs escaneados para a busca do projeto.

---

## 3. Geração de imagens (Etapa 12)

### 3.1 Antes de gerar com difusão

Para **assets de UI**, a solução mais simples não usa modelo de imagem:
- **Ícones**: conjunto embutido com licença permissiva (`05` §9).
- **Ilustrações simples, logos e formas**: o LLM escreve **SVG** diretamente (vetorial, editável, leve).
- **Placeholders**: geração procedural (gradientes, padrões).

### 3.2 Quando gerar

Runtime **stable-diffusion.cpp** (MIT, baseado em ggml, bindings Rust `diffusion-rs`), com suporte a FLUX, Z-Image, Qwen-Image e outros.

| Perfil | Modelo | Notas |
|---|---|---|
| P1 (CPU) | desligado por padrão; FLUX.1 [schnell] Q4 com aviso de lentidão | minutos por imagem |
| P2 | **Z-Image-Turbo** (Apache-2.0) GGUF | há guia oficial do sd.cpp para GPU de 4 GB |
| P3+ | FLUX.1 [schnell] / FLUX.2 [klein] 4B; Qwen-Image para texto dentro da imagem | ver `02` §7 |

Custo: `tempo ≈ passos × custo_por_passo(resolução)`. Modelos destilados (1–8 passos) custam uma ordem de grandeza menos que modelos de 30–50 passos. Nos perfis P1/P2, **descarregar o LLM** antes de gerar.

---

## 4. Modelagem 3D (Etapa 13)

### 4.1 Sculta: o que é e como encaixa

O **Sculta** é um motor de modelagem 3D poliédrica **headless, em Rust puro**, voltado a agentes de IA, CAD paramétrico e impressão 3D. Ele avalia scripts procedurais (Sculta-Pipe) que o agente escreve, roda em WebAssembly, nativo ou via CLI npm, e vem com um **servidor MCP de 4 ferramentas** (`eval`, `inspect`, `tx`, `export`). Exporta GLB, STL, 3MF, STEP, OBJ, PNG em 4 vistas e SVG cotado.

**Mas a licença é GPL-3.0.** Pela regra "só permissivas no que é distribuído":
- **Não embutir nem linkar** o Sculta no binário.
- Oferecer como **integração MCP opcional**: a Yai mostra um atalho "Adicionar Sculta" que registra o servidor MCP (instalado pelo próprio usuário via npm). A comunicação é por stdio entre processos separados. *A interpretação jurídica de "agregação" vs. "obra derivada" deve ser confirmada por um advogado.*
- Como o MCP é padrão, o agente da Yai já sabe usá-lo sem código específico.

### 4.2 Base permissiva embutida (se a Etapa 13 justificar)

A mesma ideia (LLM escreve um script paramétrico → motor avalia → prévia → crítica) com peças permissivas:

| Peça | Opção | Licença |
|---|---|---|
| Linguagem de script | `rhai` (scripting embutido em Rust) | MIT / Apache-2.0 |
| Booleanas de malha (CSG) robustas | **Manifold** | ⚠ Apache-2.0 (confirmar) |
| Exportar glTF/GLB | crate `gltf` | MIT / Apache-2.0 |
| Visualizador na UI | three.js | MIT |

Laço de verificação barato: `inspect` (contagem de faces, malha fechada/manifold, dimensões, volume) antes de qualquer crítica visual. Para jogos, o foco realista é **props low-poly, blockout de níveis e peças paramétricas**. Personagens orgânicos exigem modelos de imagem→3D, quase sempre com licenças restritivas, e ficam fora do plano até haver opção permissiva testada.
