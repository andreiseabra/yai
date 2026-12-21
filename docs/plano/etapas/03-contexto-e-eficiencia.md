# Etapa 03 — Contexto e eficiência

**Objetivo:** extrair o máximo do hardware: prompts que reaproveitam cache, contexto relevante e compacto, compactação automática, orçamento de raciocínio, decodificação especulativa e calibração automática de MoE e KV cache.

**Depende de:** Etapa 02.

**Ler antes:** `docs/plano/03-eficiencia.md` (inteiro); `docs/plano/04-agente.md` §3 (carregamento preguiçoso).

**Fora do escopo:** embeddings obrigatórios (ficam opcionais), LoRA (Etapa 06).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 03.1 | Montagem de prompt **append-only** com prefixo estável (`03` §6.1) + uso do cache de prompt e de slots do `llama-server` (salvar/restaurar o slot por sessão) | Medir: prefill do turno N ∝ texto novo; reabrir sessão sem refazer o prefill do prefixo |
| 03.2 | Repo map em `yai-context`: tree-sitter (defs/refs) para ≥ 10 linguagens, grafo `petgraph`, **PageRank personalizado** por iteração de potência, seleção por orçamento de tokens, cache incremental por mtime | Em 3 repositórios reais, arquivos relevantes no top 10 em ≥ 80% de 30 consultas rotuladas |
| 03.3 | Índice BM25 (`tantivy`) com tokenização de identificadores (camelCase/snake_case) + ferramenta `search` com fusão RRF; indexação em segundo plano só com a máquina ociosa | Benchmark de 30 consultas; indexar um repositório de 100 mil linhas sem travar a TUI |
| 03.4 | (Opcional por perfil) embeddings com Qwen3-Embedding-0.6B via `llama-server --embedding`, dimensão 256–512 | Ganho medido no benchmark de busca; desligado por padrão em P0/P1 |
| 03.5 | Truncamento de saídas + "recibos" para resultados antigos + **compactação** por subagente com formato fixo, disparada em θ·C_eff; comandos `/compactar` e `/contexto` | Sessão de 2 h não estoura o contexto; o resumo preserva decisões (checagem manual em 5 sessões) |
| 03.6 | Orçamento de raciocínio por tipo de passo + configuração por família de modelo (preservar ou não o raciocínio no histórico) | Tokens de raciocínio economizados medidos em 20 tarefas |
| 03.7 | Especulação: n-gram nas edições; MTP quando o modelo suportar; γ adaptativo por taxa de aceitação | tok/s maior em tarefas de edição, saída idêntica com temperatura 0 |
| 03.8 | Calibração automática no `yai models bench`: `--n-cpu-moe`, cache de experts, tipo de KV cache, threads; resultado salvo no perfil | Calibração < 2 min; configuração escolhida ≥ a padrão em tok/s |
| 03.9 | Carregamento preguiçoso de ferramentas (`tool_search`) | Prefixo com 30 ferramentas extras cabe em < 1.500 tokens |
| 03.10 | Métricas por turno (tokens de entrada/saída/raciocínio, cache hit, tok/s de prefill e geração) no `/uso` e no JSON do `exec` | Valores conferem com o log do `llama-server` |

## Definição de pronto

- [ ] Relatório antes/depois (tempo por tarefa, tokens, memória) em `docs/resultados/etapa-03.md`, em 10 tarefas reais nos perfis P1 e P2.
- [ ] Nenhuma regressão de qualidade nas tarefas de teste.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/03-eficiencia.md e docs/plano/etapas/03-contexto-e-eficiencia.md.
Implemente a Etapa 03 tarefa por tarefa (03.1 → 03.10). Para cada técnica, implemente a medição
ANTES de otimizar, para que o ganho seja comprovado com números. Mantenha o prompt append-only:
nada variável no meio do prefixo. Rode fmt, clippy, test e deny ao fim de cada tarefa.
Ao final, gere docs/resultados/etapa-03.md com a comparação antes/depois.
```
