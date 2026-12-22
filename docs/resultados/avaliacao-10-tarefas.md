# Avaliação: Qwen3.5-9B

Resolvidas: **10 de 10** (100%).

| Tarefa | Categoria | Idioma | Resolvida | Tempo (s) | Tokens (entrada / saída / raciocínio) | Chamadas (com erro, negadas) | Problema |
|---|---|---|---|---|---|---|---|
| js-agrupar | feature | en | sim | 24 | 5220 / 292 / 0 | 1 (0, 0) |  |
| js-total | bugfix | pt-BR | sim | 23 | 8304 / 269 / 0 | 2 (0, 0) |  |
| py-escrever-testes | teste | pt-BR | sim | 107 | 19139 / 1148 / 0 | 5 (1, 1) |  |
| py-explicar | explicacao | pt-BR | sim | 68 | 8778 / 579 / 0 | 2 (0, 0) |  |
| py-renomear | refatoracao | en | sim | 79 | 22915 / 674 / 0 | 7 (0, 0) |  |
| py-slug | feature | pt-BR | sim | 66 | 8525 / 505 / 0 | 2 (0, 0) |  |
| py-soma-pares | bugfix | pt-BR | sim | 40 | 8297 / 267 / 0 | 2 (0, 0) |  |
| rs-media | bugfix | en | sim | 67 | 11338 / 504 / 0 | 3 (0, 0) |  |
| rs-pilha | feature | pt-BR | sim | 71 | 11876 / 504 / 0 | 3 (0, 0) |  |
| sh-config | outro | en | sim | 41 | 7859 / 278 / 0 | 2 (0, 0) |  |

## Como ler

Uma execução por tarefa, num Mac, com `yai eval run --model Qwen3.5-9B` (commit 46edeac). As 10 tarefas são curtas e fáceis: o resultado mostra que o fluxo funciona de ponta a ponta, não compara modelos. A primeira chamada de cada tarefa inclui a carga do modelo no tempo. Memória de pico, laços e mistura de idiomas ainda não são medidos.
