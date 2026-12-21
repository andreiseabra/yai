# Etapa 08 — API remota

**Objetivo:** usar a Yai (ou só o modelo) de outra máquina, com segurança: TLS, tokens com escopo, pareamento, fila justa e modo servidor.

**Depende de:** Etapa 06 (e 07.1 para o `yai-server`; se a 07 ainda não tiver sido feita, implemente a 07.1 aqui).

**Ler antes:** `docs/plano/07-api-remota.md` (inteiro); `docs/plano/10-permissoes.md` §7.

**Fora do escopo:** celular (Etapa 09), conexão P2P via iroh (Etapa 09).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 08.1 | Escuta configurável (`--listen`), TLS com `rustls` e certificado autoassinado; fingerprint mostrado no pareamento e fixado pelo cliente | Cliente rejeita servidor com fingerprint diferente |
| 08.2 | Tokens com escopo (`inference`, `mcp`, `full`, e os de dispositivo `observer`/`operator`/`admin` de `10` §7), com hash, revogáveis; `yai token create/list/revoke` | Token `inference` não acessa `/api/sessions` |
| 08.3 | Pareamento por código curto/QR (`yai pair`) | Notebook pareia sem digitar token |
| 08.4 | Proxy `/v1` compatível com OpenAI com fila justa por cliente e **afinidade de slot** por sessão | Dois clientes simultâneos sem perder o cache de prefixo |
| 08.5 | **Modo A**: a CLI e o app usam um modelo remoto (`OpenAiCompatBackend`) mantendo ferramentas e arquivos locais | Notebook fraco usa a GPU do PC com ferramentas locais |
| 08.6 | Modo servidor: `yai serve`, `yai service install` (systemd/launchd/Serviço do Windows), mDNS opcional | Servidor volta sozinho após reiniciar a máquina |
| 08.7 | (Opcional) **Modo B**: workspace remoto (arquivos e terminal no servidor) | Editar e rodar comandos num projeto do servidor pela CLI do notebook |
| 08.8 | Alertas de segurança: interface pública detectada, limites de taxa, auditoria das chamadas remotas | Aviso aparece ao escutar em IP público |
| 08.9 | Eventos `question.*` na API HTTP/WS (`15` §1.4): primeira resposta vence, retransmissão ao reconectar | Duas conexões simultâneas: a primeira resposta vale e a outra recebe `question.cancelled` |

## Definição de pronto

- [ ] Documentação "Usar a Yai de outra máquina" com o caminho recomendado (VPN) e os riscos.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/07-api-remota.md, docs/plano/10-permissoes.md §7 e
docs/plano/etapas/08-api-remota.md. Implemente a Etapa 08 tarefa por tarefa (08.1 → 08.9).
Padrão fechado: só 127.0.0.1 sem configuração explícita. Escopos de token mínimos.
Escreva testes que tentam usar um token além do seu escopo e confirme que falham.
```
