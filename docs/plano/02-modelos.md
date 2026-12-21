# 02 — Modelos

> Estado em dezembro de 2026. **Confira a licença no model card antes de distribuir.** Itens marcados com ⚠ não tiveram a licença confirmada na fonte primária durante esta pesquisa.

## 1. Critérios de escolha

1. **Licença permissiva** (Apache-2.0, MIT; CC-BY-4.0 aceitável para pesos, exige atribuição).
2. **Tool calling nativo** e bom em seguir formato, que é o que mais quebra agentes com modelos pequenos.
3. **Multilíngue com bom pt-BR**.
4. **Arquitetura eficiente para inferência local**: MoE com poucos parâmetros ativos e/ou **atenção híbrida** (camadas lineares tipo Gated DeltaNet + algumas camadas de atenção completa), que reduz muito o KV cache.
5. **Suporte no llama.cpp** (GGUF) no dia do lançamento ou perto disso.

Uma observação sobre MoE: memória é paga pelos parâmetros **totais**, enquanto velocidade e FLOPs dependem dos **ativos**. Um 35B-A3B precisa caber (na VRAM + RAM), mas gera tokens quase na velocidade de um modelo de 3B.

## 2. LLM principal (código + agente) por perfil

| Perfil | Modelo recomendado | Licença | Tamanho em disco (aprox.) | Por quê |
|---|---|---|---|---|
| **P0** 8 GB RAM, CPU | **Qwen3.5-4B** Q5_K_M (ou Q4_K_M) | Apache-2.0 | ~2,7–3,2 GB | Melhor modelo na faixa de 4B; atenção híbrida → KV pequeno |
| P0 alt. | Gemma 4 **E4B** | Apache-2.0 | ~3 GB | Function calling nativo, multimodal (inclusive áudio) |
| **P1** 16 GB RAM | **Qwen3.5-9B** Q4_K_M | Apache-2.0 | ~5,5–6 GB | Bom em tool calling e uso de ferramentas para o tamanho |
| P1 alt. | Gemma 4 **12B** Q4 | Apache-2.0 | ~7 GB | Alternativa equilibrada, áudio nativo |
| **P2** GPU 8–12 GB + 32 GB RAM | **Qwen4-35B-A3B** Q4_K_M com experts na RAM (`--n-cpu-moe`) | Apache-2.0 | ~20–21 GB | MoE com ~3–3,8B ativos, multimodal, contexto nativo de 1M |
| P2 alt. | Qwen3.6-35B-A3B | ⚠ Apache-2.0 esperado | ~20 GB | Geração anterior, bem testada no llama.cpp |
| **P3** GPU 24 GB / Mac 32 GB+ | **Qwen3.6-27B** (denso) Q4_K_M ou Qwen3.8-27B | ⚠ / Apache-2.0 | ~16,8 GB | Denso forte em código agêntico, cabe numa GPU de 24 GB |
| P3 alt. | Qwen4-35B-A3B inteiro na VRAM | Apache-2.0 | ~20 GB | Mais rápido que o denso; compare na sua avaliação |
| P3 alt. | Gemma 4 **31B** | Apache-2.0 | ~17 GB | Alternativa de outro fornecedor, útil para diversificar |
| **P4** 48 GB+ / Mac 64 GB+ | **Qwen3-Coder-Next** (80B-A3B) Q4_K_M | Apache-2.0 | ~46 GB | Especializado em agentes de código; atenção híbrida (KV muito pequeno) |

**Fora do alcance local, mas compatíveis via API:** DeepSeek V4.x (MIT), GLM-5.x (MIT), Kimi K3.x (licença própria). Útil para o modo "servidor remoto" (`07-api-remota.md`), e não para distribuir.

### Pontos de atenção levantados na pesquisa

- **Qwen4-35B-A3B gasta muitos tokens de raciocínio** (em média ~205 mil tokens de saída por tarefa num benchmark, dos quais ~160 mil eram raciocínio). Em hardware local isso vira minutos de espera, então o harness **precisa limitar o orçamento de raciocínio** (ver `03-eficiencia.md` §7).
- **Modelos pequenos alucinam fatos.** A Artificial Analysis mediu taxas de alucinação de 80–82% no AA-Omniscience para Qwen3.5 4B e 9B. Conclusão de design: **o agente não deve confiar na memória do modelo** para APIs e bibliotecas. Ele deve ler código, documentação local e saídas de compilador e testes.
- **Benchmarks de fornecedor ≠ seu caso de uso.** A escolha final de cada perfil sai do harness de avaliação próprio (`04-agente.md` §10).

## 3. Modelo de rascunho para decodificação especulativa

| Opção | Quando usar |
|---|---|
| **MTP embutido** (cabeças de *multi-token prediction* do próprio modelo) | Primeira escolha quando o modelo tem MTP (Qwen3.6, Qwen4, Qwen3-Next têm). O llama.cpp expõe isso, ex.: `--spec-type draft-mtp --spec-draft-n-max 3` |
| Modelo pequeno da mesma família (ex.: Qwen3.5-0.8B) | Para modelos sem MTP, se a memória sobrar |
| N-gram / lookup no próprio contexto | Grátis e ótimo para **edição de código**, onde o modelo repete trechos do arquivo |

## 4. Embeddings e reranking (opcional, para busca semântica)

| Modelo | Licença | Notas |
|---|---|---|
| **Qwen3-Embedding-0.6B** | Apache-2.0 | 100+ idiomas e linguagens de programação, contexto de 32k, dimensão ajustável (32–1024, *Matryoshka*): use 256–512 para economizar |
| Qwen3-Reranker-0.6B | Apache-2.0 | Reordena os top-k da busca; só nos perfis P2+ |

Comece **sem embeddings** (repo map + BM25 + ripgrep). Ative embeddings só se a avaliação mostrar ganho (ver `03-eficiencia.md` §6).

## 5. Visão e OCR (fase 4)

| Necessidade | Solução mais simples | Licença |
|---|---|---|
| Entender uma imagem/screenshot no chat | **O próprio LLM principal**: Qwen3.5, Qwen4 e Gemma 4 são nativamente multimodais. Não precisa de outro modelo | Apache-2.0 |
| OCR rápido de texto em imagem/UI | PP-OCR (PaddleOCR clássico) exportado para ONNX, rodando via `ort` | ⚠ Apache-2.0 (repositório PaddleOCR) |
| Documentos complexos (tabelas, fórmulas, layout) | **PaddleOCR-VL** (0,9B) | ⚠ verificar |

## 6. Voz (fase 3)

| Função | Recomendação | Licença | Notas |
|---|---|---|---|
| VAD (detectar fala) | Silero VAD (ONNX) | MIT | ~2 MB, CPU |
| STT universal | **Whisper large-v3-turbo** via whisper.cpp | MIT | Roda em todo lugar; ecossistema maduro |
| STT CPU fraca | Whisper small/base via whisper.cpp | MIT | P0/P1 |
| STT mais preciso | **Qwen3-ASR-0.6B / 1.7B** | Apache-2.0 | Suporta português; existe fine-tune pt da comunidade |
| STT alternativo | Parakeet TDT 0.6B v3 | CC-BY-4.0 | 25 idiomas europeus, muito rápido em CPU; exige atribuição |
| TTS pt-BR leve | **Kokoro-82M** | Apache-2.0 (pesos) | Tem vozes pt-BR, **mas o G2P padrão usa espeak-ng (GPL-3.0)**. Ver `06-multimodal.md` §1.4 |
| TTS pt-BR de qualidade | **Qwen3-TTS-12Hz-0.6B** | Apache-2.0 | Suporta português, streaming, clonagem de voz; melhor com GPU |
| Evitar | Piper (repositório atual é GPL-3.0), XTTS v2 (não comercial), F5-TTS (CC-BY-NC) | — | Licenças incompatíveis |

## 7. Geração de imagens (fase 4)

| Modelo | Licença | Notas |
|---|---|---|
| **Z-Image-Turbo** (6B) | Apache-2.0 | Há guia oficial do stable-diffusion.cpp para rodar em GPU de 4 GB |
| **FLUX.1 [schnell]** | Apache-2.0 | 1–4 passos; GGUF quantizado no sd.cpp |
| FLUX.2 [klein] 4B | Apache-2.0 (segundo fontes secundárias ⚠) | Baixa latência |
| Qwen-Image | Apache-2.0 | 20B, ótimo com texto na imagem; só P3+ |
| **Evitar** | FLUX.1 [dev] (não comercial), SDXL/SD3.5 (OpenRAIL/Community License, com restrições) | — |

Runtime: **stable-diffusion.cpp** (MIT, baseado em ggml, com bindings Rust `diffusion-rs`).

## 8. 3D (fase 5)

Não há um "modelo" obrigatório aqui. A abordagem mais simples é **o LLM gerar scripts paramétricos** que um motor geométrico avalia. Detalhes em `06-multimodal.md` §4 (Sculta é GPL-3.0, então entra só como MCP opcional instalado pelo usuário).

## 9. Estratégia para pt-BR

1. **Base multilíngue**: Qwen3.5 declara 201 idiomas; Gemma 4, 140+. Os dois respondem bem em português.
2. **Prompt de sistema em pt-BR** com regra explícita: *"Responda em português do Brasil. Mantenha em inglês identificadores de código, nomes de APIs, comandos e mensagens de erro originais."*
3. **Medir antes de treinar.** Monte um conjunto de avaliação próprio:
   - ~50 tarefas de código pedidas em pt-BR (bug fix, feature, teste, refatoração) verificadas por testes automáticos;
   - ~50 perguntas de explicação/arquitetura avaliadas por rubrica;
   - um subconjunto do **PoETa v2** (40+ tarefas em português) para regressão de idioma.
4. **LoRA só se houver falha sistemática** (ex.: mistura de idiomas, termos traduzidos errado, formato de tool call quebrando em pt). Receita em `03-eficiencia.md` §9.
5. Referências de modelos focados em português, para estudo e não para uso direto em código: Tucano 2 (0,5–3,7B, totalmente aberto) e Sabiá-4 (pt-BR, relatório técnico de 2026).

## 10. Formato `profiles.toml` (exemplo)

```toml
[[profile]]
id = "P1"
when = { ram_gb_min = 14, vram_gb_max = 6 }
[profile.llm]
repo = "Qwen/Qwen3.5-9B-GGUF"        # verificar o repositório oficial de GGUF
file = "Qwen3.5-9B-Q4_K_M.gguf"
ctx = 32768
kv_cache_type = "q8_0"
threads = "auto"
reasoning_budget = 2048               # tokens de raciocínio por turno
spec = { type = "ngram", draft_max = 8 }
[profile.embedding]
enabled = false

[[profile]]
id = "P2"
when = { vram_gb_min = 8, vram_gb_max = 16, ram_gb_min = 28 }
[profile.llm]
repo = "Qwen/Qwen4-35B-A3B-GGUF"
file = "Qwen4-35B-A3B-Q4_K_M.gguf"
ctx = 65536
n_gpu_layers = 999
n_cpu_moe = "auto"                    # calibrado no primeiro uso, ver 03 §4
kv_cache_type = "q8_0"
spec = { type = "draft-mtp", draft_max = 3 }
```

> **Atualização (21/12/2026, tarefa 00.4):** o formato em uso é o de `resources/profiles.toml`, que prevalece sobre o exemplo e a tabela acima. Conferido no Hugging Face: o `Qwen4-35B-A3B` em Q4_K_M tem ~30,6 GiB (não ~20 GB), por isso o P3 usa o `Qwen3.6-27B` (Apache-2.0, confirmada). O repositório oficial `Qwen` não publica GGUF para 3.5, 3.6 e 4; os arquivos vêm de `ggml-org` e `unsloth`, fixados por `revision`.

## Camadas de modelo (Rápido, Padrão, Profundo)

A tabela por perfil acima indica o modelo **principal**. Cada modelo tem um **nome de exibição da Yai** (`18-nomes-dos-modelos.md`); os nomes reais desta tabela continuam sendo os identificadores internos. Como cada perfil combina camadas (um modelo pequeno para trabalho de fundo, o principal para o agente e um maior ou remoto para raciocínio difícil), ver `17-modelos-em-camadas.md`.
