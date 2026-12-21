# 15 — Interação guiada: perguntas estruturadas e sugestões de resposta

Dois mecanismos que tornam a conversa com a Yai mais rápida e com menos digitação, no estilo do Claude:

1. **Perguntas estruturadas** (`ask_user`): o agente apresenta um cartão com opções numeradas, uma linha "Outro" para texto livre e um botão "Pular", e o usuário responde com uma tecla.
2. **Sugestões de próximo prompt**: depois de cada turno, um texto cinza ("fantasma") aparece na caixa de entrada vazia; **Tab** aceita a sugestão para dentro da caixa, onde o usuário pode editar e enviar.

Vale para CLI (TUI), app desktop e celular. A lógica fica no `yai-core`; as interfaces só desenham e devolvem a resposta.

---

## 1. Perguntas estruturadas

### 1.1 Aparência e teclado (a partir do print de referência)

O cartão aparece **acima da caixa de entrada**, no lugar dela enquanto a pergunta estiver aberta:

```
┌──────────────────────────────────────────────────────────────┐
│ Clima do jantar de hoje?                      ‹  2 de 3  ›  ✕ │
│                                                              │
│  [1]  Sopa/ensopado (aconchegante, uma panela)               │
│ ──────────────────────────────────────────────────────────── │
│  [2]  Bowl (componentes)                                     │
│ ──────────────────────────────────────────────────────────── │
│  [3]  Algo novo e empolgante                                 │
│ ──────────────────────────────────────────────────────────── │
│  [4]  Pouco esforço, estou cansado                           │
│ ┌──────────────────────────────────────────────────────────┐ │
│ │ ✎  Outro…                                       [ Pular ] │ │
│ └──────────────────────────────────────────────────────────┘ │
│   ↑↓ navegar     Enter selecionar     Esc pular              │
└──────────────────────────────────────────────────────────────┘
```

| Elemento | Comportamento |
|---|---|
| Título | A pergunta, com a fonte serifada de títulos (`14` §2); texto curto |
| Contador "2 de 3" e setas | Navega entre as perguntas do mesmo pedido; respostas já dadas ficam marcadas e podem ser alteradas |
| ✕ | Fecha o cartão (equivale a Pular em todas) |
| Opções 1–4 | Tecla numérica seleciona na hora; ↑/↓ move o foco, **Enter** seleciona. Cada opção tem rótulo curto e, opcionalmente, uma descrição de uma linha |
| **Outro** | Linha com campo de texto livre; ao focar, o usuário digita a própria resposta. Sempre presente (`allow_other`, padrão verdadeiro) |
| **Pular** | Devolve "o usuário não respondeu"; o agente segue com a melhor suposição e **registra a suposição** |
| Rodapé de atalhos | `↑↓ navegar · Enter selecionar · Esc pular`; esconde-se em telas estreitas |
| Seleção múltipla | Caixas de marcação no lugar do número; **Espaço** marca, **Enter** confirma |
| Revisão | Quando há várias perguntas, a última tela é um resumo editável antes de enviar (exigência do ACP, §4) |

Na **TUI**, o cartão é desenhado em modo inline com os mesmos atalhos. No **celular**, vira um *bottom sheet* com botões grandes (`13` §3.2). Todos os textos vêm do design system (tokens semânticos; nada de cor literal).

### 1.2 Esquema da ferramenta `ask_user`

Parâmetros e limites inspirados na `AskUserQuestion` do Claude Code (1 a 4 perguntas por chamada, 2 a 4 opções, rótulo curto de cabeçalho, seleção múltipla, "Outro" automático):

```json
{
  "questions": [
    {
      "id": "q1",
      "header": "Estilo",                  // até 12 caracteres, mostrado como etiqueta
      "question": "Qual abordagem de autenticação usar?",
      "kind": "choice",                    // "choice" (padrão) | "text"
      "multi_select": false,
      "options": [                         // 2 a 4; a recomendada vai primeiro, com "(Recomendado)"
        { "label": "Sessão com cookie (Recomendado)", "description": "Mais simples para app web" },
        { "label": "JWT", "description": "Útil para clientes móveis" }
      ],
      "allow_other": true,
      "suggested": null                    // para kind "text": texto fantasma aceito com Tab (§2)
    }
  ]
}
```

Resposta devolvida ao modelo:

```json
{ "answers": { "q1": { "selected": ["Sessão com cookie (Recomendado)"], "other_text": null, "skipped": false } } }
```

Regras de validação no `yai-core`: limites de quantidade, rótulos não vazios e distintos, tamanho máximo dos textos, schema estrito (gramática, `03` §8) para que modelos pequenos não gerem perguntas malformadas.

### 1.3 Quando o agente deve perguntar (política no prompt de sistema)

- Perguntar **só** quando a resposta muda o trabalho de forma relevante e **não dá para descobrir lendo o código, a documentação local ou rodando algo**.
- Reunir tudo em **uma chamada** (até 4 perguntas), em vez de várias idas e vindas.
- Oferecer uma opção recomendada, com a razão em uma linha na descrição.
- No modo **Planejar**, perguntar antes de fechar o plano; no modo **Automático/Não perguntar** e em headless, **não** perguntar (§1.5).
- Nunca usar para pedir segredos (senhas, chaves, tokens): isso nunca passa pelo cartão nem pelo modelo (`10-permissoes.md` §5).
- Se o usuário **pular**, seguir com a suposição mais segura e dizer qual foi.

### 1.4 Protocolo (`yai-protocol`)

Eventos, iguais no processo local, na API remota (`07-api-remota.md`) e no celular:

| Evento | Direção | Conteúdo |
|---|---|---|
| `question.requested` | core → clientes | `question_id`, `session_id`, origem (agente, subagente ou servidor MCP), perguntas |
| `question.answered` | cliente → core | `question_id`, respostas; **a primeira resposta válida vence** se vários clientes estiverem conectados |
| `question.cancelled` | core → clientes | interrompido, expirado ou respondido em outro cliente |

- O pedido é **gravado na transcrição da sessão**: ao reconectar (por exemplo, abrir o celular depois), a pergunta pendente aparece de novo.
- Sem tempo limite por padrão em sessões interativas; o agente fica aguardando. Notificação no celular quando há pergunta pendente (`11-celular-e-controle.md`).
- A resposta vira o resultado da ferramenta e entra no contexto como texto simples (append-only, `03` §6.1).
- **Subagentes**: só os que rodam em primeiro plano podem perguntar; um subagente em segundo plano devolve a dúvida ao agente principal, que decide se pergunta.
- Auditoria: pergunta e resposta ficam no log da sessão.

### 1.5 Headless (`yai exec`)

Sem ninguém no teclado, a pergunta não pode ficar travada:

| Flag | Comportamento |
|---|---|
| `--on-question fail` (padrão) | Encerra com código de saída próprio (novo código `4`, "pergunta sem resposta"), imprimindo a pergunta no JSON |
| `--on-question first` | Escolhe a primeira opção (a recomendada) e registra no resultado |
| `--on-question skip` | Responde "pulou" e deixa o agente seguir com suposições |

Em `--output-format stream-json`, o evento `question.requested` sai no fluxo e um *wrapper* pode responder com uma mensagem de entrada `question.answered` (`--input-format stream-json`), permitindo scripts interativos.

### 1.6 Perguntas vindas de MCP e de editores (ACP)

- **Servidor MCP pede entrada** (`elicitation/create`): a Yai, como cliente MCP, mostra o **mesmo cartão**. O modo **formulário** converte o JSON Schema em campos (enumeração → opções, texto → "Outro/texto", booleano → duas opções, número → campo). O modo **URL** mostra o endereço **completo**, pede consentimento e abre no **navegador do sistema**, nunca no navegador embutido que o agente enxerga (`16`). Dados sensíveis (senhas, chaves, pagamentos) **nunca** vão pelo modo formulário.
- **Yai como agente ACP** (`yai acp`, em editores como o Zed): quando o cliente declarar a capacidade de elicitação, a Yai a usa; caso contrário, cai para uma pergunta em texto numerada ("responda 1, 2 ou 3"). A Yai não pede um modo que o cliente não anunciou.
- Exigências da especificação para o cliente (que a Yai cumpre ao desenhar o cartão): identificar claramente **quem** está perguntando, deixar o usuário **revisar e editar** antes de enviar, e oferecer **recusar e cancelar**.

### 1.7 Acessibilidade e internacionalização

Foco inicial na primeira opção; teclado completo; rótulos para leitor de tela ("pergunta 2 de 3, opção 1 de 4"); contraste AA (`14` §1.5); textos do cartão em pt-BR e en, no idioma do prompt.

---

## 2. Sugestões de próximo prompt (Tab)

### 2.1 Comportamento

Baseado no que o Claude Code documenta e nas discussões públicas sobre o recurso:

- Depois que o agente termina um turno, **uma** sugestão aparece em cinza na caixa de entrada **vazia**: é o que o usuário provavelmente digitaria (por exemplo, "Adicione testes para `validar_email`").
- **Tab** (ou a seta → ) aceita a sugestão **para dentro da caixa**, onde dá para editar; **Enter** depois envia. Começar a digitar apaga a sugestão.
- **Decisão da Yai: aceitar e enviar são ações separadas.** No Claude Code, aceitar e executar chegou a ser uma só tecla, e houve relatos de risco (sugestão como `rm -rf target && cargo build` executada por engano ao voltar ao terminal); a versão mais recente passou a exigir Tab ou seta antes. A Yai nasce assim: **Enter numa caixa vazia nunca envia a sugestão**. Há a opção `suggestions.accept = "tab_enter"` para quem preferir o atalho (desligada por padrão).
- O Codex adotou o mesmo padrão (Tab no desktop e na web; Espaço no celular). No celular da Yai: **toque no chip** da sugestão.

### 2.2 Precedência da tecla Tab

| Situação | Tab faz |
|---|---|
| Menu de `@arquivo` ou `/comando` aberto | Seleciona o item do menu |
| Campo de resposta de pergunta com texto fantasma (`suggested`) | Aceita o texto fantasma |
| Caixa de entrada vazia com sugestão de próximo prompt | Aceita a sugestão |
| Nenhuma das anteriores | Nada (não insere tabulação; o foco da UI não é roubado na TUI) |

`Shift+Tab` continua alternando os modos de permissão (`etapas/02-cli.md`, tarefa 02.5).

### 2.3 Como a sugestão é gerada

1. Disparo: ao fim do turno, **em segundo plano**, só se não houver pergunta pendente, nem erro que exija ação do usuário, nem o turno terminar em pergunta ao usuário.
2. Quem gera: a camada **Rápido** (`17-modelos-em-camadas.md`). No início (Etapa 02) usa o modelo principal quando ocioso; a Etapa 03b move a tarefa para o modelo pequeno.
3. Entrada: o **mesmo prefixo** do prompt do agente (append-only, então o cache de prefixo é reaproveitado, `03` §6.1) mais uma instrução curta no final: "escreva em uma linha o que o usuário provavelmente pediria agora, na voz dele, ou responda `NENHUMA`".
4. Orçamento: no máximo ~24 tokens, temperatura baixa, tempo limite de ~1,5 s ⚠ (calibrar). Roda com **prioridade menor** que o próximo turno e é **cancelada** no instante em que o usuário digita ou envia outra coisa.
5. Filtros: descartar se vazia, se repetir o último prompt, se tiver mais de ~120 caracteres, ou se for um comando destrutivo (`rm`, `--force`, `drop`, `reset --hard`…); sugestão é **só texto**, nunca é executada.
6. Perfis: **desligada por padrão no P0** (8 GB, só CPU), porque custa processamento; ligada no P1 em diante. Configurável.

### 2.4 Configuração

```toml
[ui.suggestions]
enabled     = true          # desliga com false ou YAI_SUGGESTIONS=0
accept      = "tab"         # "tab" (padrão) | "tab_enter"
model_tier  = "fast"        # camada que gera (17)
max_tokens  = 24
```

### 2.5 Texto fantasma em outros campos

O mesmo componente (`SuggestionGhost`) serve para respostas de texto livre em perguntas (`suggested`), mensagem de commit proposta e nomes sugeridos. Na TUI o texto fantasma usa o token `text.subtle` com uma etiqueta "Tab"; em terminais sem suporte a esmaecido, usa itálico entre colchetes; com `NO_COLOR`, só a etiqueta.

### 2.5b Medição (sem telemetria externa)

Contadores **locais**: sugestões mostradas, aceitas, editadas, descartadas. Servem para ajustar o prompt de geração e para o relatório do `/uso`. Nada sai da máquina.

---

## 3. Onde isso entra nas etapas

| Etapa | Tarefa |
|---|---|
| 01 | `01.10`: ferramenta `ask_user`, eventos `question.*`, persistência e política headless |
| 02 | `02.11`: cartão de perguntas na TUI; `02.12`: sugestões Tab na TUI; `02.13`: mapeamento ACP (elicitação ou texto numerado) |
| 03b | `03b.3`: geração das sugestões pelo modelo Rápido |
| 05 | `05.11`: elicitação de servidores MCP (formulário e URL) |
| 06b | Componentes `QuestionCard` e `SuggestionGhost` na especificação e no `packages/ui` |
| 07 | `07.10`: cartão e sugestões no app desktop |
| 08 | `08.9`: eventos `question.*` na API remota |
| 09 | `09.7`: *bottom sheet*, chips e notificação de pergunta pendente |

## 4. Fontes

- Claude Code, sugestões de prompt (Tab, Enter, mudança de comportamento): https://claudeissues.com/issue/57449-docs-prompt-suggestions-docs-still-say-enter-accepts-and-submits-suggestions · https://claudeissues.com/issue/25787-feature-decouple-prompt-suggestion-acceptance-from-execution-require-tab-arrow-b · https://dev.to/rajeshroyal/prompt-suggestions-when-your-ai-knows-what-you-need-before-you-do-49jf
- Codex (Tab/Espaço): https://www.neowin.net/news/openai-finally-brings-a-useful-claude-code-feature-to-chatgpt-and-codex/
- `AskUserQuestion` (Agent SDK, limites e uso): https://code.claude.com/docs/en/agent-sdk/user-input · https://github.com/anthropics/claude-code/issues/20275
- Elicitação no ACP e no MCP: https://agentclientprotocol.com/protocol/v1/elicitation · https://modelcontextprotocol.io/specification/draft/client/elicitation
- A tela de referência (cartão com opções numeradas, "Outro", "Pular", contador) é o print que você enviou do app do Claude; a Yai reproduz o **padrão de interação**, com visual próprio do seu design system.
