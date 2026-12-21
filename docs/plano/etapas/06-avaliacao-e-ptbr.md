# Etapa 06 — Avaliação, pt-BR e CLI 1.0

**Objetivo:** medir a qualidade com dados, escolher modelos, quantizações e configurações por perfil a partir desses dados, corrigir falhas de pt-BR (com LoRA, só se preciso) e lançar a **CLI 1.0**.

**Depende de:** Etapa 05.

**Ler antes:** `docs/plano/04-agente.md` §12; `docs/plano/02-modelos.md` §9; `docs/plano/03-eficiencia.md` §2, §9, §10.

**Fora do escopo:** app desktop.

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 06.1 | `yai-eval`: formato de tarefa (`task.toml`, `repo/`, `verify.sh`), executor isolado (cópia temporária + sandbox), métricas de `04` §12.2, relatório HTML/Markdown; `yai eval run` usando o modo `exec` | Rodar 10 tarefas de exemplo e gerar relatório |
| 06.2 | Conjunto de **~50 tarefas** (≥ 50% em pt-BR): bug fix, feature, teste, refatoração, explicação (rubrica), em Rust, TS, Python e outras | Tarefas revisadas; cada `verify.sh` falha antes e passa com uma solução de referência |
| 06.3 | Subconjunto de regressão (~15 tarefas rápidas) no CI com o modelo do P0 | CI roda em < 30 min |
| 06.4 | **Matriz** modelo × quantização × perfil × configuração (repo map, especulação, orçamento de raciocínio); fixar os padrões de `profiles.toml` com base nos resultados | Tabela publicada em `docs/resultados/modelos.md` |
| 06.5 | Avaliação de idioma: subconjunto do PoETa v2 + detector de mistura de idiomas nas respostas | Taxa de mistura de idiomas medida por perfil |
| 06.6 | (Condicional) **LoRA/QLoRA** para pt-BR ou formato, se a 06.4/06.5 mostrar falha sistemática: pipeline de dados filtrados por verificadores, treino, conversão GGUF, carregamento por perfil | Melhora clara no eval sem regressão em inglês; senão, registrar que não foi necessário |
| 06.7 | **CLI 1.0**: changelog, documentação de usuário completa (pt-BR e en), página de instalação, versionamento semântico | Tag `v1.0.0` com binários nos 3 SOs |

## Definição de pronto

- [ ] Perfis P0–P4 com modelo, quantização e flags escolhidos por dados.
- [ ] **Marco M2 atingido: CLI 1.0 publicada.**

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/04-agente.md §12 e docs/plano/etapas/06-avaliacao-e-ptbr.md.
Implemente a Etapa 06 tarefa por tarefa (06.1 → 06.7). O objetivo é decidir modelos e configurações
com dados, não com palpites. Para as tarefas de avaliação, crie verificadores automáticos que falham
antes e passam com uma solução de referência. A tarefa 06.6 (LoRA) só deve ser feita se os resultados
mostrarem falha sistemática; caso contrário, registre a decisão. Ao final, publique os resultados em docs/resultados/.
```
