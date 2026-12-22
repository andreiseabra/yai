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
