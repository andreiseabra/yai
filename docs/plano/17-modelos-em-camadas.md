# 17 — Modelos em camadas: rápido, padrão e profundo

Você pediu para pesquisar modelos open-source otimizados "como na estrutura do Claude". Este documento esclarece o que dá para afirmar sobre essa estrutura e propõe o desenho equivalente para a Yai, com fontes.

## 1. O que se sabe (e o que não se sabe)

- A família do Claude é publicada **em camadas**: modelos menores e rápidos, intermediários e maiores (Haiku, Sonnet e Opus no vocabulário da Anthropic). A escolha de qual usar é do usuário, e o Claude Code também permite usar modelos diferentes para tarefas diferentes (por exemplo, subagentes) ⚠ confirmar os detalhes na documentação atual.
- **Não há fonte oficial** que descreva como o produto distribui internamente cada tarefa entre modelos, nem a arquitetura interna dos modelos. Por isso o desenho abaixo **não copia** o Claude: ele é nosso, apoiado na literatura pública de **roteamento, cascatas e subagentes pequenos**.
- A ideia que se transfere bem é simples: **gastar o modelo grande só onde ele faz diferença** e deixar o trabalho de fundo (títulos, sugestões, resumos, buscas) para um modelo pequeno.

## 2. Evidências da literatura

| Resultado | Fonte | O que significa para a Yai |
|---|---|---|
| RouteLLM treina roteadores entre um modelo forte e um fraco com dados de preferência; reporta economia de custo de 3,66× mantendo 95% da qualidade do GPT-4 no MT-Bench | Ong et al., arXiv 2406.18665 | Roteamento aprendido funciona, mas depende de dados; deixar para depois da Etapa 06 |
| Hybrid LLM prevê a perda de qualidade de usar o modelo pequeno e faz até 40% menos chamadas ao grande, sem queda de qualidade | Ding et al., arXiv 2404.14618 | Dificuldade da consulta é previsível; um classificador pequeno pode decidir |
| BEST-Route escolhe o modelo **e** o número de amostras; relata até 60% menos custo com menos de 1% de queda | Resumo no guia de IA agêntica, arXiv 2606.24937 | *Best-of-n* de um modelo pequeno pode superar uma amostra de um grande quando há verificador (testes!) |
| Cascatas (FrugalGPT, AutoMix) tentam o barato primeiro e escalam quando a verificação falha | Survey arXiv 2409.06857 | Em código, **testes e compilador são verificadores objetivos e gratuitos**: ideal para cascata |
| **Terminus-4B** (Microsoft Research): modelo pequeno ajustado como subagente de execução de terminal reduz o uso de tokens do agente principal em até ~30% | Microsoft Research | Subagente pequeno que roda comandos e **resume os logs** isola saídas verbosas do contexto principal |
| Roteamento e cascata em hardware próprio, ciente da latência | arXiv 2606.27457 | O custo de **trocar de modelo na memória** entra na conta (§5) |
| Há um atraso de poucos meses dos modelos abertos para os fechados nos benchmarks agênticos mais difíceis | Guia de IA agêntica, arXiv 2606.24937 | Justifica a camada **Profundo remota** opcional (§4) |

Ressalvas: números de benchmark são, em geral, **autodeclarados** pelos laboratórios; Terminus-4B é pesquisa (⚠ conferir a licença dos pesos antes de qualquer uso); uma comparação em que "modelos minúsculos venceram" circulou em um blog sem metodologia verificável, e **não foi usada** aqui.

## 3. As três camadas

| Camada | Papel | Tamanho típico | Usada para |
|---|---|---|---|
| **Rápido** | Trabalho de fundo, barato e sempre disponível | 4B–9B denso | Título da sessão, **sugestões de próximo prompt** (`15`), resumo de saída de ferramentas, **pré-resumo de compactação**, mensagem de commit, classificação do tipo de passo, subagente de **exploração somente leitura** e de **execução de terminal** |
| **Padrão** | O agente principal do dia a dia | ~3B ativos (MoE ~35B) ou 9B–27B | Planejar passos pequenos, ler, editar, rodar testes, corrigir |
| **Profundo** | Raciocínio difícil, usado sob demanda | 27B denso, MoE maior, ou **API remota** | Arquitetura, depuração difícil, revisão, plano de uma tarefa grande; ativado pelo usuário (`/profundo`) ou pela cascata quando o Padrão falha |

### 3.1 Mapeamento por perfil de hardware

Os modelos vêm de `02-modelos.md` (licenças permissivas verificadas lá). Onde só cabe **um** modelo, as camadas viram **configurações do mesmo modelo** (orçamento de raciocínio e *prompts* diferentes, `03` §7), não modelos diferentes.

| Perfil | Rápido | Padrão | Profundo |
|---|---|---|---|
| P0 (8 GB, CPU) | Qwen3.5-4B (o mesmo modelo) com raciocínio desligado | Qwen3.5-4B | Qwen3.5-4B com raciocínio ligado; ou API remota |
| P1 (16 GB) | Qwen3.5-4B **só se sobrar memória** (§5); senão, o mesmo 9B | Qwen3.5-9B | 9B com raciocínio ligado; ou API remota |
| P2 (GPU 8–12 GB + 32 GB RAM) | Qwen3.5-4B ou 9B residente | Qwen4-35B-A3B (experts na RAM) | Mesmo modelo com raciocínio ligado; ou API remota |
| P3 (GPU 24 GB / Mac 32 GB+) | Qwen3.5-9B | Qwen4-35B-A3B | Qwen3.6-27B denso (ou equivalente) |
| Servidor próprio (`07-api-remota.md`) | idem | idem | Modelos abertos de classe servidor (ver §4) |

### 3.2 Modelos abertos de classe servidor citados na pesquisa

Úteis como camada **Profundo remota** em um servidor seu, não como modelos locais de notebook. Tudo abaixo vem de comparações de terceiros e dos próprios laboratórios (⚠ verificar licença e pesos antes de adotar):

- **GLM-5.2** (Z.ai, junho/2026): resultados fortes publicados no Terminal-Bench 2.1; apontado com licença MIT.
- **DeepSeek-V4**, **Kimi K2.6**, **Qwen 3.6/3.8**, **MiniMax M3** (este último com pesos "pendentes" na fonte consultada), **Qwen3-Coder 480B** (Apache-2.0) e **Devstral-Small-2-24B** (multimodal, ⚠ licença a confirmar).
- Para **Rápido/Padrão** locais, a linha já adotada (Qwen3.5/3.6/4 e Gemma 4, Apache-2.0) continua a escolha.

## 4. Roteamento em três níveis (do simples ao aprendido)

1. **Regras determinísticas por tipo de passo** (Etapa 03b): tabela fixa passo → camada. Previsível e sem custo.
2. **Cascata com verificador** (Etapa 03b): executar o passo na camada mais barata que costuma resolver; **verificar por sinais objetivos** (compila, testes passam, JSON válido, diff pequeno e dentro do escopo, `diagnostics` sem erros novos); se falhar, **escalar** uma camada, repassando o motivo da falha. Teto de tentativas e de orçamento por tarefa.
3. **Roteador aprendido** (opcional, depois da Etapa 06): um classificador pequeno treinado com os **logs locais** do `yai-eval` (nada sai da máquina) para prever a camada necessária, no estilo RouteLLM/Hybrid LLM. Só entra se a medição mostrar ganho sobre as regras.

### 4.1 Tabela de regras inicial

| Passo | Camada |
|---|---|
| Título, sugestão, mensagem de commit, resumo de saída longa | Rápido |
| Explorar o repositório (somente leitura), responder "onde está X?" | Rápido (subagente `explore`) |
| Rodar build/testes e resumir o log | Rápido (subagente `terminal`) |
| Editar arquivos, corrigir erro de teste | Padrão |
| Plano de tarefa grande, decisão de arquitetura, revisão final | Profundo (ou Padrão com raciocínio alto, conforme o perfil) |
| Padrão falhou N vezes na mesma verificação | Escalar para Profundo |

Agentes personalizados e *skills* declaram a camada no cabeçalho (`model: fast | standard | deep | inherit`).

## 5. Matemática de custo e memória

**Cascata.** Sejam `c_R, c_P, c_D` os custos (tokens, tempo ou energia) de uma tentativa em cada camada, `a_R` e `a_P` a probabilidade de a tentativa **passar no verificador** e `c_v` o custo do verificador (testes). O custo esperado de tentar Rápido, depois Padrão, depois Profundo é:

```
E[C] = (c_R + c_v) + (1 − a_R)·(c_P + c_v) + (1 − a_R)(1 − a_P)·(c_D + c_v)
```

Comparada a ir direto ao Padrão (`c_P + c_v`), a diferença é `c_R + c_v − a_R·(c_P + c_v)`. A cascata compensa quando ela é negativa:

```
c_R + c_v < a_R · (c_P + c_v)   ⇔   c_R < a_R · c_P − (1 − a_R) · c_v
```

Com o verificador barato (`c_v` pequeno, como rodar testes já necessários), o critério fica **`c_R < a_R · c_P`**. Ou seja, o modelo barato vale a pena quando seu custo é menor que a fração de passos que ele resolve vezes o custo do Padrão. Com `c_R ≈ c_P / 5` (4B contra um MoE de ~35B na prática de tokens/s), basta `a_R > 0,2` ⚠ (valores a **medir** em `yai-eval`, não a presumir).

**Memória.** Manter dois modelos residentes exige

```
M_rápido + M_padrão + KV_total + overhead_SO + navegador(§16)  ≤  0,85 · RAM
```

Quando a desigualdade falha, o `yai-runtime` escolhe: (a) usar um único modelo para todas as camadas; (b) **trocar** o modelo sob demanda, pagando `t_troca` (leitura dos pesos do disco; só vale se a economia por chamada superar esse tempo); (c) usar o **Rápido remoto** (API) para tarefas de fundo.

**Decodificação especulativa.** O modelo Rápido da **mesma família** (mesmo vocabulário) pode servir de **rascunho** do Padrão (`03` §9), reaproveitando a memória que já está carregada. Só se o tokenizador for compatível; medir a taxa de aceitação.

## 6. Escalonador no `yai-runtime`

- **Política de residência**: Padrão sempre residente; Rápido residente se couber (§5), senão carregado sob demanda e descarregado após ociosidade (*keep-alive* configurável).
- **Instâncias**: um `llama-server` por modelo residente (ou o modo de vários modelos do `llama-server`, se estável na versão fixada ⚠ confirmar); **slots** paralelos para que tarefas de fundo não bloqueiem o turno principal.
- **Prioridade**: o turno do usuário sempre passa na frente; trabalho de fundo (sugestão, título, resumo) roda em baixa prioridade e é cancelável.
- **Contabilidade**: `/uso` mostra tokens, tempo e memória por camada.

## 7. Interface

- Os modelos aparecem com **nomes da Yai** (Beija-flor, Capivara, Harpia…), definidos em `18-nomes-dos-modelos.md`; o identificador real continua nos detalhes e nos logs.
- `yai models tiers` mostra a camada → modelo do perfil atual; `/modelo rapido|padrao|profundo` troca para a sessão; `/profundo` pede uma resposta de uma vez na camada Profundo.
- Em `models.toml`/`profiles.toml`, cada perfil declara suas camadas; o usuário pode sobrescrever.
- A barra de status mostra a camada em uso quando difere do Padrão.

## 8. Avaliação (obrigatória antes de ligar por padrão)

Rodar o `yai-eval` em quatro configurações e comparar **taxa de sucesso, tokens, tempo e memória**: (1) um modelo só; (2) camadas por regra; (3) camadas com cascata; (4) com roteador aprendido (se existir). A cascata só vira padrão se não piorar a taxa de sucesso do Padrão sozinho e reduzir custo medido.

## 9. Etapa

Ver `etapas/03b-modelos-em-camadas.md` (depende da Etapa 03 e vem antes da 05, porque os subagentes usam as camadas).

## 10. Fontes

- RouteLLM: https://arxiv.org/html/2406.18665v2 · Hybrid LLM: https://arxiv.org/pdf/2404.14618.pdf
- Roteamento e cascatas (guia de IA agêntica): https://arxiv.org/pdf/2606.24937 · Survey de modelos pequenos: https://arxiv.org/pdf/2409.06857 · Roteamento em hardware próprio: https://arxiv.org/pdf/2606.27457
- Terminus-4B (Microsoft Research): https://www.microsoft.com/en-us/research/?p=1171713
- Panoramas de modelos abertos para agentes de código (terceiros, usar com cautela): https://modal.com/resources/best-open-source-models-terminal-based-ai-agents · https://dev.to/zyvop/the-best-open-source-llms-for-coding-right-now-june-2026-n10 · https://www.mindstudio.ai/blog/best-open-source-llms-agentic-coding-2026
