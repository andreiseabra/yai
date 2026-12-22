# Estender a Yai: skills, agentes, MCP e hooks

Os exemplos citados estão em [`examples/`](../examples/).

| Quero | Use | Fica em |
|---|---|---|
| Ensinar um procedimento | Skill | `.yai/skills/<nome>/SKILL.md` |
| Delegar um trabalho com menos ferramentas | Agente | `.yai/agents/<nome>.md` |
| Ligar outro programa ou serviço | Servidor MCP | `.yai/mcp.json` |
| Rodar um comando meu em certos momentos | Hook | `hooks` em `.yai/settings.json` |

Trocando `.yai/` do projeto por `~/.yai/`, vale para todos os projetos.

O que vem de um projeto baixado é tratado como não confiável: as regras que liberam ações, os hooks e os servidores MCP dele só valem depois que você os aceita, e qualquer mudança pede novo aceite.

## Skills

Uma pasta com um `SKILL.md`: cabeçalho com `name` (igual ao da pasta) e `description`, depois as instruções. A descrição é o que o modelo lê para decidir usar, então diga **o que faz** e **quando usar**. Outros arquivos da pasta são lidos só quando a skill pede.

Exemplo: [`examples/skills/notas-de-versao`](../examples/skills/notas-de-versao/SKILL.md).

```bash
yai skills add examples/skills/notas-de-versao
```

```bash
yai skills list
```

Modelos pequenos podem não escolher uma skill sozinhos: cite o nome no pedido.

## Agentes

Um arquivo Markdown: cabeçalho com `name`, `description` e, se quiser, `tools` (uma lista, como `[read_file, grep]`) e `permissions` (só `deny` ou `ask`). O texto são as instruções dele. Um agente só tira ferramentas e permissões, nunca acrescenta.

Exemplo: [`examples/agents/tradutor.md`](../examples/agents/tradutor.md). Copie para `.yai/agents/`, ou comece um novo:

```bash
yai agents new tradutor
```

## Servidores MCP

Criar um, em Python, TypeScript ou Rust, já registrado no `.yai/mcp.json` do projeto:

```bash
yai mcp new exemplo --language python
```

O comando diz como preparar (instalar o SDK ou compilar). Depois, teste: ele lista as ferramentas e chama cada uma com um exemplo.

```bash
yai mcp test exemplo
```

Para ligar um servidor que já existe, use `yai mcp add` (`yai mcp add --help`). Um servidor pode pedir dados ou que você abra uma página: a Yai mostra o pedido num cartão, que diz quem pede.

Exemplo: [`examples/mcp`](../examples/mcp/). Copie `server.py` para `mcp/exemplo/` e `mcp.json` para `.yai/` (no Windows, troque `python3` por `python`).

## Hooks

Comandos seus, por evento: `session_start`, `pre_tool`, `post_tool`, `stop`. Cada um recebe JSON na entrada e pode responder JSON:

| Evento | Recebe | Pode responder |
|---|---|---|
| `session_start` | `event` | `{"context": "texto"}` para as instruções |
| `pre_tool` | `tool`, `arguments` | `{"decision": "ask"}` ou `{"decision": "deny", "reason": "…"}` |
| `post_tool` | `tool`, `arguments`, `result` | `{"context": "texto"}` para o modelo |
| `stop` | `answer` | `{"continue": "o que falta"}` para o agente seguir |

Sair com código 2 recusa (`pre_tool`) ou devolve o erro ao agente (`post_tool`, `stop`). `match` escolhe ferramentas pelo nome, separadas por `|`. Um hook nunca libera o que as regras recusam.

Exemplo: [`examples/hooks/settings.json`](../examples/hooks/settings.json), que formata o código depois de cada edição. Junte-o ao seu `.yai/settings.json`.

Antes de usar hooks num projeto, leia os limites em [seguranca.md](seguranca.md#hooks).
