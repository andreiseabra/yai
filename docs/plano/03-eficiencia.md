# 03 — Eficiência: mais resultado com o mesmo hardware

Este é o documento central do plano. Cada técnica traz **a intuição, a matemática e a decisão de implementação**. A ordem segue o impacto esperado em hardware de consumidor.

Notação usada:

| Símbolo | Significado |
|---|---|
| `P_tot`, `P_at` | parâmetros totais e ativos por token (iguais em modelos densos) |
| `b_w`, `b_kv` | bits por peso e por elemento do KV cache |
| `L_att` | nº de camadas com atenção completa (softmax) |
| `n_kv`, `d_h` | nº de cabeças de K/V (GQA) e dimensão de cada cabeça |
| `T` | tokens no contexto |
| `BW` | largura de banda da memória (bytes/s) |
| `F` | FLOP/s efetivos do processador |

---

## 1. Modelo de custo: de onde vêm a memória e o tempo

### 1.1 Memória

```
M_total ≈ P_tot · b_w/8  +  M_KV(T)  +  M_buffers
M_KV(T) = 2 · L_att · n_kv · d_h · T · b_kv/8        (o 2 é K e V)
```

**Exemplo (modelo denso de 8B típico, 32 camadas, GQA com 8 cabeças KV, d_h=128, KV em fp16):**
`2 · 32 · 8 · 128 · 2 bytes = 131 072 bytes ≈ 128 KiB por token` → 16k tokens ≈ 2 GiB, 64k ≈ 8 GiB.

**Atenção híbrida muda a conta.** Modelos como Qwen3.5 (pequenos), Qwen3-Next/Coder-Next e Qwen4 trocam a maioria das camadas por atenção linear (Gated DeltaNet), cujo estado tem **tamanho fixo** e não cresce com `T`. Só as poucas camadas de atenção completa pagam KV por token. No Qwen3.5-9B, por exemplo, 8 de 32 camadas são de atenção completa, o que dá ~4× menos KV do que um denso equivalente. Para o Qwen3-Next 80B-A3B, a galeria de arquiteturas de Sebastian Raschka lista **~24 KiB/token em bf16**.

**Decisão:** priorizar modelos híbridos nos perfis com pouca memória. É o maior ganho "de graça" disponível hoje para contexto longo em máquina modesta.

### 1.2 Tempo: geração (decode) é limitada por memória

Para gerar **um** token, o processador precisa ler todos os pesos ativos e o KV cache:

```
bytes_por_token ≈ P_at · b_w/8  +  M_KV(T)/... (só camadas de atenção completa)
tokens/s ≤ BW / bytes_por_token          (limite superior tipo "roofline")
```

**Exemplos (limites teóricos, a prática fica em ~50–80% disso):**

| Caso | bytes/token | BW | Teto |
|---|---|---|---|
| Denso 9B Q4 (~5,5 GB) em DDR5 dual-channel | 5,5 GB | ~70 GB/s | ~13 tok/s |
| MoE 35B-A3B Q4 (~2 GB ativos) na mesma RAM | ~2 GB | ~70 GB/s | ~35 tok/s |
| Denso 27B Q4 (~16,8 GB) em GPU com ~900 GB/s | 16,8 GB | 900 GB/s | ~53 tok/s |

Consequências de projeto:
- **MoE é o melhor amigo da CPU**: na CPU, a memória é abundante e a banda é escassa, e o MoE só lê os experts ativos.
- **Banda importa mais que núcleos** na geração. O runtime mede `BW` na instalação para prever a velocidade de cada perfil (ver `01-arquitetura.md` §5).

### 1.3 Tempo: leitura do prompt (prefill) é limitada por computação

```
FLOPs_prefill ≈ 2 · P_at · T_prompt   (+ termo de atenção ∝ L_att · T² · d)
```

O prefill processa muitos tokens de uma vez (operação matriz × matriz), então é limitado por `F`, não por `BW`. **Em CPU, o prefill é o gargalo de agentes**: ler um arquivo de 4k tokens num 9B custa ~7·10¹³ FLOPs, que podem levar dezenas de segundos em CPU. Por isso o §6 (cache de prefixo e seleção de contexto) é tão importante: **o token mais barato é o que não precisa ser processado de novo**.

Com GPU, o llama.cpp delega o prefill à GPU mesmo quando parte dos pesos está na RAM (copiando os pesos para processar o lote), o que torna CPU+GPU híbrido muito sensível ao tamanho do lote.

---

## 2. Quantização de pesos

### 2.1 A matemática

Quantização uniforme com passo `Δ = (max − min)/(2^b − 1)`: o erro de arredondamento é ~uniforme em `[−Δ/2, Δ/2]`, então

```
E[(w − q(w))²] = Δ²/12
```

Cada bit a menos dobra `Δ` e **quadruplica** o erro quadrático. Duas ideias reduzem `Δ` sem gastar bits:

1. **Quantização por grupo/bloco** (32–256 pesos compartilham escala e zero): `max − min` local é bem menor que o global, porque outliers ficam confinados ao bloco. Os *k-quants* do GGUF fazem isso em dois níveis (super-blocos com escalas quantizadas).
2. **Ponderar pela importância**. O que importa é o erro na **saída** da camada, `‖WX − QX‖²`, e não no peso:
   - **GPTQ** minimiza `‖WX − Q(W)X‖²` coluna a coluna usando a Hessiana `H = 2XXᵀ` (aproximação de segunda ordem, à la Optimal Brain Surgeon): quantiza um peso e corrige os restantes para compensar.
   - **AWQ** observa que ~1% dos canais (os de ativação grande) dominam o erro e os **escala** antes de quantizar: `Q(w·s)·(x/s)`. Isso protege os pesos salientes sem precisão mista.
   - **imatrix (llama.cpp)**: calcula `E[a_i²]` por canal num texto de calibração e minimiza o erro ponderado `Σ_i E[a_i²]·(w_i − q(w_i))²`. É a versão GGUF da mesma ideia.

### 2.2 O que a literatura mostra

- Num estudo de 2026 sobre geração de código, quantizar para 4 bits **preservou em grande parte o pass@1** em Qwen2.5-Coder-7B e CodeLlama-7B, mas o método importa: um dos métodos causou as únicas perdas significativas de correção, e outros pioraram métricas de manutenibilidade.
- Um estudo de 1B a 405B parâmetros relata que **modelos pequenos podem sofrer quedas fortes de acurácia em 4 bits**, enquanto modelos de 70B ficam estáveis.

### 2.3 Decisões

| Perfil | Quantização recomendada | Motivo |
|---|---|---|
| P0 (4B) | **Q5_K_M** se couber; senão Q4_K_M com imatrix | Modelos pequenos sofrem mais com 4 bits |
| P1 (9B) | Q4_K_M (imatrix) | Equilíbrio |
| P2–P4 (27B+, MoE) | Q4_K_M; testar IQ4_XS ou Q3_K_M só se não couber | Modelos maiores toleram melhor |

- Prefira **GGUF oficial ou com imatrix** e, quando existir, **versões QAT** (treinadas cientes da quantização, como as que o Google publica para Gemma): elas perdem menos que a quantização pós-treino.
- **Valide no seu eval** (`04-agente.md` §10): para cada perfil, compare Q4 × Q5 × Q8 em tarefas reais. A métrica é taxa de tarefas resolvidas, não perplexidade.

---

## 3. Quantização do KV cache

### 3.1 Por que K e V são diferentes

O artigo **KIVI** mostrou que as **chaves** têm outliers concentrados em **canais** fixos, enquanto os **valores** não. Daí a regra: **K por canal, V por token**. Com isso, KIVI chega a 2 bits e reduz o pico de memória em ~2,6× em Llama/Mistral/Falcon.

Mas trabalhos de 2025–2026 mostram que **2 bits degradam modelos de raciocínio** em contexto longo (quedas de ~8–13 pontos em AIME com 32k tokens de geração), enquanto **4 bits mantêm a acurácia**.

**TurboQuant** (Google, ICLR 2026) aplica uma **rotação aleatória** antes de quantizar. Depois da rotação, cada coordenada segue uma distribuição conhecida (Beta), o que permite um **codebook ótimo de Lloyd-Max** sem calibração. O resultado relatado é ~3,5 bits por valor com perda quase nula e redução de ≥6× no KV. Há implementações comunitárias para llama.cpp; acompanhe a integração oficial.

### 3.2 Decisões

- Padrão: `K=q8_0, V=q8_0` (perda desprezível, metade da memória de fp16). Exige flash attention ligada no llama.cpp para quantizar V.
- Contexto longo em P0/P1: `q4_0` (avaliar no eval).
- **Nunca 2 bits** para o agente principal.
- Em modelos híbridos (Qwen3.5, Qwen4, Coder-Next), o KV já é pequeno, então o ganho de quantizá-lo é menor. Priorize a quantização dos pesos.

---

## 4. Offload de MoE: colocar cada tensor no lugar certo

### 4.1 Formulação

Num MoE, a cada token e em cada camada o roteador escolhe `k` de `E` experts. Atenção, embeddings e o *shared expert* são usados **sempre**; cada expert roteado, só com probabilidade ≈ `k/E`.

Tempo por token com parte dos experts na RAM:

```
t ≈ Σ_camadas [ bytes_sempre_usados / BW_gpu ]
  + Σ_camadas_com_experts_na_CPU [ k · bytes_por_expert / BW_cpu ]
  + Σ_camadas_com_experts_na_GPU [ k · bytes_por_expert / BW_gpu ]
```

Daí a **regra gulosa ótima**: coloque na GPU primeiro o que é usado sempre (atenção, normas, shared expert, KV), e só depois preencha a VRAM que sobrar com experts. É exatamente o que `-ngl 999 --n-cpu-moe N` faz no llama.cpp: tudo na GPU, menos os experts das primeiras `N` camadas.

### 4.2 Contraintuitivo e medido

Um desenvolvedor relatou que, num Qwen3-35B-A3B com GPU de 12 GB, **aumentar** `--n-cpu-moe` de 8 para 30 (mandando **mais** experts para a CPU) **dobrou** a geração de 17 para 34 tok/s. A explicação provável é contenção de banda e de memória na GPU. Conclusão: **o valor ótimo de `N` tem que ser medido, não deduzido.**

### 4.3 Decisões

- **Autocalibração** no primeiro uso de um modelo MoE: o runtime faz uma busca (ternária ou em grade grossa) sobre `N`, mede tok/s de prefill e de geração num prompt padrão, e salva o melhor `N` no perfil. Leva ~1–2 min, uma única vez.
- O llama.cpp adicionou um **cache de experts "quentes" na GPU** (`--moe-cache-mib`), útil quando só uma fração dos experts cabe. Inclua-o na calibração quando disponível na versão empacotada.
- Em Apple Silicon (memória unificada), o problema não existe: tudo fica no mesmo pool.

---

## 5. Decodificação especulativa (sem perda de qualidade)

### 5.1 A matemática

Um modelo de rascunho propõe `γ` tokens e o modelo-alvo verifica todos **numa única passada**. Com taxa de aceitação `α` por token (supondo independência), o número esperado de tokens gerados por passada do alvo é

```
E[tokens] = (1 − α^(γ+1)) / (1 − α)
```

Se `c` é o custo de uma passada do rascunho relativo ao alvo, o ganho esperado é

```
speedup ≈ (1 − α^(γ+1)) / ((1 − α) · (γ·c + 1))
```

O esquema de aceitação/rejeição (*rejection sampling*) garante que a distribuição de saída é **idêntica** à do modelo-alvo, ou seja, não há perda de qualidade.

**Por que funciona tão bem localmente:** a geração é limitada por banda (§1.2), então verificar `γ+1` tokens custa quase o mesmo que gerar 1, porque os pesos são lidos uma vez só.

### 5.2 Variantes, da mais simples à mais forte

| Técnica | Custo extra | Quando |
|---|---|---|
| **N-gram / prompt lookup** (rascunho = continuação de um trecho que já apareceu no contexto) | ~0 | **Edição de código**: o modelo reescreve linhas que estão no arquivo, então `α` é altíssimo nesses trechos |
| **MTP** (cabeças de multi-token prediction treinadas junto com o modelo) | pequeno, já vem no modelo | Primeira escolha quando o modelo tem (Qwen3.6/Qwen4/Qwen3-Next) |
| Modelo pequeno da mesma família | memória do rascunho | Modelos sem MTP, perfis com folga |
| **EAGLE-3** (cabeça treinada sobre features de várias camadas do alvo) | treinar a cabeça | O artigo relata até 6,5× de speedup; depende de cabeças prontas para o modelo |

Uma comparação de 2026 (direcional, em modelos diferentes) observou **aceitação ~0,60 para MTP contra ~0,28 para EAGLE-3**, e alertou que números de EAGLE-3 variam com a versão do motor de inferência.

### 5.3 Decisões

- Ativar **MTP** quando o modelo tiver; senão, **n-gram** sempre ligado para tarefas de edição.
- **`γ` adaptativo**: estimar `α` online (média móvel das últimas N verificações) e escolher `γ* = argmax_γ speedup(α, γ, c)` (busca em γ ∈ {1..8}). Se `α` cair abaixo de ~0,3, desligar a especulação temporariamente.
- Especulação e gramática (§8) são compatíveis; há implementações que sobrepõem o cálculo da máscara (CPU) com a verificação (GPU).

---

## 6. Contexto: processar menos tokens e os tokens certos

### 6.1 Prefixo estável + cache de prompt

O KV de um prefixo idêntico pode ser **reutilizado** entre chamadas. Organize **todo** prompt assim:

```
[sistema][definições de ferramentas][índice de skills][memória do projeto]  ← estável, nunca muda na sessão
[resumo compactado (se houver)]                                              ← muda raramente
[turnos da conversa, append-only]                                            ← só cresce no fim
```

- Nunca insira nada no **meio** (timestamps, contadores, "arquivos abertos agora"). Qualquer mudança invalida o cache de tudo que vem depois.
- Use os recursos de cache de prompt e de slots do `llama-server` (reuso de prefixo e salvar/restaurar o estado do slot em disco por sessão). Ao reabrir um projeto, restaurar o slot evita refazer o prefill do prefixo.
- Ganho: o custo de prefill de cada turno passa de `O(T_total)` para `O(T_novo)`.

### 6.2 Repo map: o mapa do código que cabe no orçamento

Técnica do Aider, adaptada:

1. **tree-sitter** extrai **definições** (funções, classes, tipos) e **referências** de cada arquivo.
2. Monta-se um grafo dirigido `G` com arestas `arquivo_que_referencia → arquivo_que_define`, ponderadas pelo número de referências.
3. Roda-se **PageRank personalizado**:

   ```
   r = (1 − d) · p + d · Mᵀ r
   ```

   onde `M` é a matriz de transição (normalizada por linha), `d ≈ 0,85`, e `p` é o vetor de personalização: massa concentrada nos arquivos que estão "em foco" (abertos, citados pelo usuário, editados recentemente). Resolve-se por iteração de potência até `‖r_{t+1} − r_t‖₁ < ε`.
4. **Seleção sob orçamento**: escolhe as definições com maior `r` por token até encher `B` tokens (mochila resolvida de forma gulosa por `r/custo`, que é quase ótima aqui) e renderiza só as **assinaturas**, sem corpos.

Já existe uma implementação Rust (`repo-mapper`) que segue essa especificação e pode servir de referência. O orçamento `B` depende do perfil: 1k tokens no P0, 2–4k no P2+.

### 6.3 Busca: lexical primeiro, semântica se compensar

- **ripgrep** (crates `grep`/`ignore`) para busca exata/regex: custo zero de indexação.
- **BM25** (tantivy) para "onde está X conceitualmente" com nomes e comentários:

  ```
  BM25(q,d) = Σ_{t∈q} IDF(t) · f(t,d)·(k₁+1) / ( f(t,d) + k₁·(1 − b + b·|d|/avgdl) )
  ```

  com `k₁≈1,2`, `b≈0,75`, e tokenização que **quebra camelCase/snake_case**.
- **Embeddings** (Qwen3-Embedding-0.6B, dimensão 256–512) só nos perfis P2+ ou sob demanda, indexando em segundo plano com a máquina ociosa.
- **Fusão híbrida** por *Reciprocal Rank Fusion*: `score(d) = Σ_i 1/(k + rank_i(d))`, com `k=60`. Não exige calibrar escalas entre BM25 e cosseno.

### 6.4 Compactação e "context rot"

Modelos **pioram antes de encher a janela**. O LOCA-bench (2026) mostrou queda contínua de acurácia de agentes quando o contexto cresce de 8k para 256k, com trajetórias de 76k a 617k tokens. A conclusão prática é que **janela anunciada ≠ janela efetiva**.

Política:
- `C_eff` = contexto efetivo do perfil (configurável; comece com ~50–60% do `ctx` carregado).
- Quando `T > θ·C_eff` (θ≈0,8): **compactar**. Um subagente resume a sessão num formato fixo (objetivo, decisões, arquivos tocados, estado atual, pendências, erros conhecidos), e a conversa recomeça com `[prefixo estável][resumo]`.
- **Saída de ferramentas truncada na origem**: no máximo N linhas (cabeça + cauda + "… X linhas omitidas") e o resto salvo em arquivo temporário que o agente pode ler com paginação. O SWE-agent observou que mostrar **~100 linhas por vez** num visualizador de arquivo funcionava melhor do que despejar arquivos inteiros.
- Resultados antigos de ferramentas viram "recibos" curtos (`[leu src/x.rs linhas 1–100]`) depois de algumas rodadas.

---

## 7. Orçamento de raciocínio (thinking)

Modelos com modo de raciocínio podem gastar muito mais tokens pensando do que respondendo. O Qwen4-35B-A3B foi medido com ~160 mil tokens de raciocínio por tarefa num benchmark. Localmente, a 30 tok/s, isso dá ~1,5 h.

- **Orçamento por tipo de passo**: chamadas de ferramenta simples (ler, buscar) → raciocínio desligado ou ≤256 tokens; planejamento e depuração difícil → 2–8k tokens; o usuário pode aumentar.
- O llama.cpp tem opções de orçamento/desligamento de raciocínio e de template (`--reasoning-budget`, `chat_template_kwargs`). Confira os nomes na versão empacotada.
- **Preservação de raciocínio**: o Qwen3.6 oferece uma opção para manter o raciocínio de mensagens anteriores, o que reduz regeneração redundante em fluxos iterativos. O Gemma 4, ao contrário, pede que pensamentos antigos **não** voltem ao histórico. Isso precisa ser configurado **por família de modelo** no template.

---

## 8. Saída estruturada garantida (decodificação com gramática)

Modelos pequenos erram formato de chamada de ferramenta, e cada erro custa uma volta inteira (prefill + geração). A solução é **impedir o erro em vez de corrigi-lo**:

- A cada passo, a gramática (JSON Schema → gramática livre de contexto → autômato de pilha) define o conjunto de tokens válidos, e os inválidos recebem probabilidade zero.
- O **XGrammar** mede menos de 40 µs por token para JSON Schema, desprezível perto do tempo de um token local (~30–100 ms).
- O llama.cpp suporta gramáticas GBNF e JSON Schema, e há integração com **llguidance** (inclusive na crate `llama-cpp-2`).

Decisões:
- Toda ferramenta tem **JSON Schema estrito** (`additionalProperties: false`, enums em vez de texto livre quando possível).
- Usar o tool calling nativo do template do modelo **com gramática ativa**. Se o modelo não tiver tool calling nativo, usar uma gramática que aceita `texto livre | <tool_call>{json conforme schema}</tool_call>`.
- Métrica de eval: **taxa de chamadas inválidas** deve ser ~0.

---

## 9. Ajuste fino eficiente (quando a avaliação pedir)

### 9.1 LoRA

Em vez de atualizar `W ∈ ℝ^{d×k}`, aprende-se `ΔW = B·A` com `B ∈ ℝ^{d×r}`, `A ∈ ℝ^{r×k}` e `r ≪ min(d,k)`:

```
parâmetros treináveis = r·(d + k)    vs.   d·k
```

Para `d=k=4096, r=16`: 131 mil contra 16,8 milhões por matriz (~0,8%). Inicializa-se `B=0`, então o modelo começa idêntico ao original. O adaptador pode ser **fundido** (`W' = W + (α/r)·BA`) sem custo na inferência ou mantido separado. O llama.cpp carrega adaptadores LoRA em GGUF e permite **trocar o adaptador sem recarregar o modelo base**.

### 9.2 QLoRA

O modelo base fica congelado em **4 bits (NF4)** e só o LoRA treina em bf16. Isso cabe numa GPU de consumidor (7–9B em ~10–16 GB de VRAM).

### 9.3 Quando e o quê

| Sintoma no eval | Intervenção |
|---|---|
| Mistura português e inglês na resposta | Primeiro, prompt; se persistir, LoRA com ~2–5k exemplos pt-BR de instrução → resposta |
| Formato de edição/tool call errado com frequência | Gramática (§8) antes de treinar. Se ainda errar a **escolha** da edição, treino por reforço: o SWE-Edit (2026) treinou o Qwen3-8B com GRPO para escolher entre busca/substituição e reescrita do arquivo inteiro e melhorou o sucesso de edição em 12,5 pontos percentuais |
| Desconhece um framework interno | **Não treine**: use skills + documentação no contexto (RAG). Fatos mudam; pesos não |

- **Dados**: gere com modelos de licença permissiva (rodando localmente ou em nuvem própria) e filtre com verificadores automáticos (compila? testes passam?). **Cuidado com termos de uso** ao usar saídas de APIs fechadas para treinar.
- **Distribuição**: o LoRA de cada modelo base é um arquivo de dezenas de MB, baixado junto com o perfil.

---

## 10. Cascata, roteamento e verificação

### 10.1 Verificadores baratos são o maior multiplicador de qualidade

Se uma tentativa resolve a tarefa com probabilidade `p` e existe um verificador confiável (compilador, testes, linter, type-checker), com `n` tentativas independentes:

```
P(sucesso) = 1 − (1 − p)^n
```

Com `p = 0,4` e `n = 3`, isso dá 0,78. Em código, **o verificador é quase grátis** (`cargo check`, `tsc`, `pytest`). Logo:
- O loop do agente **sempre** roda verificação após editar, quando o projeto tem como fazer isso (detectar comandos de build/test na inicialização do projeto e confirmar com o usuário).
- **Repetir com o feedback do erro** é mais eficiente que tentativas independentes, porque a segunda tentativa já sabe o que falhou.

### 10.2 Cascata de modelos

Com custos `c_s < c_g` (modelo pequeno e grande) e taxa `q` de o pequeno resolver (verificado):

```
custo_esperado = c_s + (1 − q)·c_g
```

A cascata compensa sempre que `c_s < q·c_g`. Usos práticos:
- **Subtarefas mecânicas** (resumir saída de ferramenta, gerar mensagem de commit, nomear coisas, compactar contexto) → modelo pequeno (ex.: Qwen3.5-2B/4B) mesmo nos perfis grandes, se a memória permitir mantê-lo carregado.
- **Escalar** para um modelo maior, se configurado (outra máquina via API, ver `07-api-remota.md`), quando o verificador falha `k` vezes seguidas.

---

## 11. Escalonamento de recursos na máquina

- **Um modelo pesado por vez** em P0/P1. O scheduler descarrega o STT antes de carregar o LLM e vice-versa; com `mmap` e cache de página, recarregar leva poucos segundos.
- **Trabalho de fundo só com a máquina ociosa**: indexação BM25/embeddings, pré-cálculo do repo map. Pausa ao detectar uso de CPU pelo usuário ou bateria.
- **Threads**: na CPU, use o nº de núcleos **físicos** de performance (não lógicos). Hyper-threading e núcleos de eficiência costumam piorar a geração.
- **Prioridade**: inferência interativa > ferramentas do agente > indexação.

---

## 12. Resumo: ganhos esperados por técnica

> Os ganhos abaixo são **estimativas de ordem de grandeza** derivadas das fontes e da matemática deste documento, exceto onde há medição citada (ex.: ~2× do `--n-cpu-moe`). Os números reais saem do `yai-eval` na sua máquina.

| Técnica | Economiza | Ganho típico | Custo de implementação |
|---|---|---|---|
| Modelo MoE/híbrido certo para o perfil | memória e tempo | 2–4× velocidade, 4×+ contexto | baixo (escolha) |
| Quantização de pesos Q4/Q5 com imatrix | memória, tempo | ~3–4× menos memória que fp16 | baixo |
| KV q8_0 (ou q4 em contexto longo) | memória | 2–4× mais contexto | baixo (flag) |
| Calibração de `--n-cpu-moe` | tempo | até ~2× medido | médio |
| Cache de prefixo + prompt append-only | prefill | turnos 5–20× mais rápidos em contexto longo | médio (disciplina) |
| Repo map + busca lexical | prefill, qualidade | menos tokens, contexto mais relevante | médio |
| Compactação | qualidade, prefill | evita context rot | médio |
| Especulação (MTP / n-gram) | tempo | ~1,3–2,5× na geração, sem perda | baixo a médio |
| Gramática nas ferramentas | voltas perdidas | ~0 chamadas inválidas | baixo |
| Orçamento de raciocínio | tempo | evita respostas de dezenas de minutos | baixo |
| Verificador + retry com feedback | qualidade | grande (ver §10.1) | médio |
