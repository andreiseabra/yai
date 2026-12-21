# Etapa 03b — Modelos em camadas (Rápido, Padrão, Profundo)

**Objetivo:** usar o modelo grande só onde ele faz diferença: trabalho de fundo e subagentes no modelo pequeno, agente principal no Padrão, raciocínio difícil no Profundo, com cascata e verificação objetiva (testes e compilador). Ao final, o custo por tarefa cai **sem piorar a taxa de sucesso**, comprovado no `yai-eval`.

**Depende de:** Etapa 03.

**Ler antes:** `docs/plano/17-modelos-em-camadas.md` (inteiro); `docs/plano/18-nomes-dos-modelos.md`; `docs/plano/02-modelos.md` §2; `docs/plano/03-eficiencia.md` §2, §9 e §10; `docs/plano/15-interacao-guiada.md` §2.3.

**Fora do escopo:** roteador aprendido (só depois da Etapa 06, tarefa 03b.9, opcional); ajuste fino (LoRA) do modelo Rápido (Etapa 06).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 03b.1 | Configuração de **camadas** por perfil em `profiles.toml` (`fast`, `standard`, `deep`, cada uma com modelo local ou remoto); `yai models tiers`; `/modelo rapido\|padrao\|profundo` e `/profundo`; **`display_name` por modelo** (`18`), `yai models list --real`, tela e comando `yai about --licenses` | Camadas resolvidas por perfil; sobrescrita do usuário respeitada; teste com `FakeBackend` |
| 03b.2 | **Escalonador de residência** no `yai-runtime`: política do `17` §5 e §6 (cabe tudo? um modelo só? troca sob demanda? Rápido remoto?), *keep-alive*, prioridades (turno do usuário > fundo), slots paralelos | Simulador de memória decide corretamente em P0–P3; troca de modelo não bloqueia o turno principal |
| 03b.3 | Mover para o **Rápido**: título da sessão, **sugestões de próximo prompt** (`15` §2.3), resumo de saídas longas de ferramentas, pré-resumo de compactação, mensagem de commit; todas **canceláveis** | Latência do turno principal inalterada (medir); sugestões cancelam ao digitar |
| 03b.4 | Subagentes **`explore`** (somente leitura) e **`terminal`** (roda comandos e devolve resumo do log, ideia do Terminus-4B) na camada Rápido, com formato de saída fixo | Em 20 tarefas, tokens do agente principal reduzidos, com a mesma taxa de sucesso |
| 03b.5 | **Roteamento por regras** (`17` §4.1) e cabeçalho `model:` em agentes/skills (`fast\|standard\|deep\|inherit`) | Tabela de regras testada; `inherit` herda a camada do chamador |
| 03b.6 | **Cascata com verificador**: tentar a camada barata, verificar (compila, testes, JSON válido, diff no escopo, `diagnostics`), escalar com o motivo da falha; teto de tentativas e de orçamento | Em tarefas com teste, a cascata resolve ≥ o Padrão sozinho; log de cada escalada |
| 03b.7 | Decodificação especulativa com o Rápido como **rascunho** do Padrão quando o tokenizador for compatível (liga à `03.7`) | tok/s maior com saída idêntica a temperatura 0; desliga sozinho se a aceitação for baixa |
| 03b.8 | **Avaliação comparativa** no `yai-eval`: (1) um modelo só, (2) camadas por regra, (3) cascata; métricas: sucesso, tokens, tempo, memória | `docs/resultados/etapa-03b.md`; a cascata só vira padrão se não piorar o sucesso e reduzir o custo medido |
| 03b.9 | **Opcional, após a Etapa 06:** roteador aprendido (classificador pequeno treinado com logs locais do eval) | Só entra se superar as regras na medição |

## Definição de pronto

- [ ] `yai models tiers` mostra a configuração correta nos perfis P0 a P3 (e remoto).
- [ ] Trabalho de fundo não aumenta a latência do turno principal.
- [ ] Relatório antes/depois em `docs/resultados/etapa-03b.md`.
- [ ] Em P0/P1 sem memória sobrando, o sistema degrada para um modelo só, sem erro.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/17-modelos-em-camadas.md e docs/plano/etapas/03b-modelos-em-camadas.md.
Implemente a Etapa 03b tarefa por tarefa (03b.1 → 03b.8; a 03b.9 só se eu pedir). Meça ANTES de ligar
qualquer coisa por padrão: a cascata e as camadas só viram padrão se o yai-eval mostrar que a taxa de
sucesso não piora e o custo cai. Trabalho de fundo nunca bloqueia o turno do usuário e é sempre cancelável.
Não presuma números de acerto: calcule-os no eval. Rode fmt, clippy, test e deny ao fim de cada tarefa.
```
