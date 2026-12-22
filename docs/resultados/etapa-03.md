# Etapa 03 — medições

O relatório final pede 10 tarefas reais nos perfis P1 e P2. Abaixo, o que já foi medido em cada tarefa.

## 03.1 — cache do prompt

Máquina Apple Silicon, `llama-server` b13368, Qwen3.5-0.8B Q4_K_M. Tokens que o servidor precisou processar (`prompt eval`, no log):

| Situação | Tokens processados | Tempo |
|---|---|---|
| Primeiro turno da sessão (`yai exec`) | 1.771 | 614 ms |
| Sessão reaberta (`-c`), com o slot salvo | **21** | 36 ms |
| Sessão reaberta, sem o arquivo do slot | 1.805 | 512 ms |
| Turno seguinte no mesmo processo (medido direto no servidor) | 30 de 2.405 | — |

Custo: o arquivo de um turno teve 93 MB, e cresce com a conversa (cerca de 150 MB com 2.400 tokens), por causa dos checkpoints que o modelo híbrido exige. O total é limitado por `prompt_cache_mb` em `resources/profiles.toml` (2 GB; 512 MB no P0).

O servidor passa a ter um único slot (`-np 1`): duas sessões abertas no editor geram uma de cada vez.

Não medido: modelos P1 ou maiores, Windows e Linux.

## 03.2 — mapa do repositório

30 consultas rotuladas por um agente que não viu a implementação ([repomap-consultas.json](repomap-consultas.json)), 10 em cada base: os crates da Yai (Rust), o `pip` 24 (Python) e o `lib/` do `npm` (JavaScript). Acerto: algum dos arquivos relevantes entre os 10 primeiros.

| Peso do grafo (`d`) | Consultas pares (ajuste) | Ímpares | Total |
|---|---|---|---|
| 0,85 (sugerido no plano) | 5/15 | 10/15 | 15/30 |
| 0,50 | 9/15 | 14/15 | 23/30 |
| **0,35 (adotado)** | 11/15 | 15/15 | **26/30 (87%)** |

Com `d` alto, os arquivos muito referenciados passam à frente dos que o pedido descreve. Ressalvas: as ímpares não são um teste totalmente cego (a tabela acima foi vista inteira ao escolher `d`); três bases e três linguagens; as outras nove gramáticas só têm teste de extração.

Para repetir:

```bash
cargo run --release -p yai-context --example repomap_eval -- docs/resultados/repomap-consultas.json A=. B=<pasta do pip> C=<npm>/lib
```

O mapa vai junto do primeiro pedido da sessão (2.048 tokens; 1.024 no P0) e `YAI_REPO_MAP=0` o desliga.

## 03.3 — ferramenta `search`

Índice BM25 (`tantivy`) em memória por trechos de 60 linhas, com nomes quebrados (camelCase/snake_case) e radicais, fundido com a ordem do mapa do repositório (RRF, `k = 60`). Mesmas 30 consultas da 03.2: **26/30 (87%)** entre os 10 primeiros arquivos.

| Base | Linhas | Primeira busca (indexa) | Buscas seguintes |
|---|---|---|---|
| Crates da Yai | 39 mil | 0,18 s | 8 ms |
| `pip` | 140 mil | 0,47 s | 23 ms |
| `npm/lib` | 17 mil | 0,07 s | 4 ms |

Desvio do plano: não há indexação em segundo plano com a máquina ociosa. O índice é montado na primeira busca, na thread da ferramenta (a tela não trava), e leva menos de meio segundo para 140 mil linhas; fica para quando um repositório real mostrar que precisa. Medido só num Mac Apple Silicon.

```bash
cargo run --release -p yai-tools --example search_eval -- docs/resultados/repomap-consultas.json A=. B=<pasta do pip> C=<npm>/lib
```

## 03.5 — compactação

Perto de 60% da janela (`compact_at` no perfil; `YAI_COMPACT_AT` em tokens para forçar), o que está atrás do pedido atual vira um resumo de formato fixo, também no meio de um turno longo; as últimas chamadas e seus resultados ficam. `/compactar` faz na hora e `/contexto` mostra a ocupação. Saídas de ferramentas já eram truncadas na origem; os "recibos" existem só no texto que é resumido, porque reescrever o histórico antes disso invalidaria o cache.

Testado com o modelo de 0,8B forçando o limite: 3.268 → 2.647 tokens estimados e a tarefa continuou, mas o resumo saiu pobre (preencheu os títulos trocando o conteúdo).

**Não feito:** o critério de aceite (sessão de 2 h e checagem manual das decisões preservadas em 5 sessões) precisa de um modelo melhor e de uso real.

## 03.6 — raciocínio por tipo de passo

Depois de um passo que só leu (ler, listar, buscar) e deu certo, o próximo pedido vai com o raciocínio desligado; o primeiro pedido, e o que vem depois de uma falha ou de uma escrita, podem pensar até o `reasoning_budget` do perfil. `YAI_THINKING=all` volta ao comportamento antigo. Conferido no `llama-server`: com `enable_thinking: false` o Qwen3.5 não emite raciocínio.

Medição com o Qwen3.5-0.8B em 10 tarefas de leitura e busca, 3 rodadas (temperatura padrão, variação grande entre rodadas):

| | respostas certas | tokens de saída |
|---|---|---|
| pensando sempre | 20/30 | 6.938 |
| por tipo de passo | 26/30 | 8.379 |

O sucesso não caiu; a economia de tokens **não** apareceu com este modelo. **Não feito:** as 20 tarefas com um modelo P1/P2, que é onde o raciocínio longo pesa, e a escolha por família de modelo (preservar ou descartar o raciocínio antigo: hoje ele nunca volta ao histórico).

## 03.7 — especulação

O `n-gram` (`ngram-mod`) já vinha ligado, com rascunho de 8 tokens; passou a 64 em todos os perfis. Medido no M com 16 GB, temperatura 0, média de 3 pedidos (reescrever um arquivo de 70 linhas trocando um nome):

| tok/s | sem | rascunho 8 | rascunho 64 |
|---|---|---|---|
| Qwen3.5-0.8B | 157 | 264 | 395 |
| Qwen3.5-9B | 21,4 | 53,2 | 113,3 |

A saída foi idêntica nos três casos. Em texto livre (9B) nada é rascunhado e a velocidade fica em 17–20 tok/s nos três.

**Não feito:** MTP (nenhum modelo do catálogo instalado traz as cabeças) e o `γ` adaptativo, que o `llama-server` não expõe por pedido; sem repetição no contexto o `ngram-mod` já não rascunha.

## 03.8 — calibração

`yai models bench` agora mede os valores do próprio `llama-server` e algumas alternativas (threads; e `--n-cpu-moe` em modelos de especialistas com placa de vídeo separada), guarda em `calibration.json` o que for pelo menos 5% mais rápido e usa nas próximas partidas. Para de testar após 100 s.

No M com 16 GB: 10 s com o 0.8B e 54 s com o 9B; o padrão venceu nos dois (157 e 22 tok/s), então nada mudou.

**Não feito:** o tipo de cache KV não entra (muda a qualidade, não só a velocidade); o cache de especialistas não existe no `llama-server` b13368; o caminho de `--n-cpu-moe` não foi exercitado por falta de placa separada.

## 03.10 — métricas por turno

O uso de cada turno traz agora `cached` (tokens reaproveitados), `prompt_ms` e `output_ms`, no JSON do `exec` e no `/uso` (com tok/s de leitura e escrita). Conferido com o log do `llama-server` num turno de 3 pedidos: entrada 6.042, do cache 3.997, e os 2.045 restantes em 739 ms, igual à soma do log (1.956 + 54 + 35 tokens; 649 + 48 + 44 ms).

**Não feito:** o Qwen3.5 no `llama-server` b13368 não informa a contagem de tokens de raciocínio; `reasoning` fica 0.

## Antes e depois da etapa (10 tarefas, perfil P1)

Qwen3.5-9B num M com 16 GB; perguntas de leitura e busca sobre este repositório; "antes" é o binário do commit `193406b`. As variantes rodaram intercaladas, tarefa a tarefa, porque rodadas separadas variaram mais com o calor da máquina do que entre si.

| variante | certas | segundos | tokens de entrada | chamadas de ferramenta |
|---|---|---|---|---|
| antes da etapa | 10/10 | 396 | 79.532 | 22 |
| atual | 10/10 | 445 | 152.073 | 18 |
| atual, `YAI_REPO_MAP=0` | 10/10 | 342 | 82.540 | 21 |

- A qualidade não mudou.
- **O tempo piorou 12% nessas tarefas**, e a causa é o mapa do repositório: sem ele a etapa fica 14% mais rápida que antes. O mapa poupa chamadas (18 contra 21), mas é lido no primeiro pedido e relido no seguinte, porque o `llama-server` volta o cache até o começo da mensagem do usuário, onde o mapa está. Mudar o `--checkpoint-min-step` (0 e 256) não resolveu.
- Caminho provável, ainda não testado: levar o mapa para antes da mensagem do usuário.
- Memória não foi medida. O perfil P2 não foi testado (falta o modelo).
