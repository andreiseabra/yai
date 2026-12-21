# Etapa 11 — Voz

**Objetivo:** modo de conversa por voz em pt-BR, em streaming, com interrupção (barge-in), sem nenhuma dependência GPL no binário.

**Depende de:** Etapa 06 (funciona na CLI; na UI, depois da Etapa 07).

**Ler antes:** `docs/plano/06-multimodal.md` §1; `docs/plano/02-modelos.md` §6.

**Fora do escopo:** clonagem de voz; tradução simultânea.

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 11.1 | Áudio no `yai-core` com `cpal`; VAD Silero (ONNX via `ort`); revezamento de memória com o LLM pelo scheduler | Detecção de fala estável com ruído moderado |
| 11.2 | STT com whisper.cpp (`whisper-rs`), com o vocabulário do projeto como contexto inicial; Qwen3-ASR nos perfis P2+ | WER em pt-BR medido em 50 frases técnicas próprias |
| 11.3 | **G2P pt-BR em Rust** (regras + dicionário de exceções + normalizador de números, siglas e símbolos) | Teste com 500 palavras de referência; sem espeak-ng |
| 11.4 | TTS: Kokoro-82M com o G2P próprio (P0/P1); Qwen3-TTS-0.6B (P2+) | 20 frases técnicas inteligíveis num teste de escuta |
| 11.5 | Orquestração em streaming: STT incremental, TTS por frase, respostas curtas no modo voz, remoção de código da fala, barge-in, cancelamento de eco | Latência mediana < 3 s em P1 e < 1,5 s em P2 |
| 11.6 | Interface: `yai voz` / `/voz` na CLI; botão de microfone no app e no celular | Conversa completa de 5 turnos sem tocar no teclado |

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/06-multimodal.md §1 e docs/plano/etapas/11-voz.md.
Implemente a Etapa 11 tarefa por tarefa (11.1 → 11.6). Atenção a licenças: o Kokoro normalmente usa
espeak-ng (GPL-3.0) para o G2P; NÃO use o espeak-ng. Implemente o G2P de pt-BR em Rust (tarefa 11.3).
Meça latência e WER com números.
```
