# Saída do `yai exec`

`--output-format json` imprime um objeto; `stream-json` imprime um objeto por linha.

| Campo | Tipo | Conteúdo |
|---|---|---|
| `session_id` | texto | Use em `--resume` |
| `result` | texto | Resposta final |
| `is_error` | booleano | `true` quando o código de saída não é 0 |
| `error` | texto | Só em caso de erro |
| `structured_output` | JSON | Só com `--json-schema` |
| `usage` | `{input, output, reasoning}` | Tokens somados |
| `duration_ms` | inteiro | |
| `tool_calls` | inteiro | Quantas chamadas de ferramenta |
| `permission_denials` | lista de `{id, name, arguments}` | Chamadas negadas |
| `question` | `{question_id, questions}` | Só quando ficou uma pergunta sem resposta (código 4) |

Em `stream-json`, a primeira linha é `{"type":"init","session_id":...}`, seguem os eventos do
`yai-protocol` (campo `type`: `token`, `tool_call`, `tool_result`, `approval_needed`,
`permission_denied`, `question_requested`...) e cada turno termina com os campos acima e
`"type":"result"`.

Entrada com `--input-format stream-json`: uma mensagem por linha,
`{"type":"user","text":"..."}`; cada uma é um turno. Responder perguntas pela entrada ainda não
é possível: use `--on-question first` ou `skip`.

Códigos de saída: 0 sucesso, 1 falha da tarefa, 2 uso inválido, 3 modelo indisponível,
4 pergunta sem resposta, 130 SIGINT, 143 SIGTERM.
