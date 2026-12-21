# Etapa 04 — Segurança e permissões completas

**Objetivo:** completar o `10-permissoes.md`: sandbox do sistema operacional (arquivos + rede), modos Automático e Não perguntar, Acesso total controlado por política, diálogo de confiança, ações que nenhum modo libera e auditoria.

**Depende de:** Etapa 02 (pode correr em paralelo com a 03).

**Ler antes:** `docs/plano/10-permissoes.md` (inteiro); `docs/plano/01-arquitetura.md` §6.

**Fora do escopo:** níveis por app do controle do computador (Etapa 14); tokens de dispositivos remotos (Etapa 08).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 04.1 | Diálogo de **confiança da pasta**: antes de aceitar, as regras `allow` do projeto, os hooks e os MCPs do projeto não carregam | Repositório de teste com `allow` malicioso não ganha permissões antes da confirmação |
| 04.2 | Sandbox **Linux**: Landlock (+ seccomp), com bubblewrap como alternativa; escrita só no workspace + temporários; caminhos protegidos somente leitura; leituras negadas (`~/.ssh` etc.) | Testes que tentam escrever fora, ler `~/.ssh` e mexer em `.git` falham |
| 04.3 | Sandbox **macOS**: perfil Seatbelt gerado dinamicamente | Mesmos testes da 04.2 |
| 04.4 | Sandbox **Windows**: AppContainer ou token restrito + Job Object | Mesmos testes da 04.2 |
| 04.5 | **Proxy de rede** fora do sandbox com lista de domínios; registros de pacotes pré-aprovados; domínio novo gera pergunta; o processo isolado só alcança a rede pelo proxy | `curl` para domínio fora da lista falha nos 3 SOs; `cargo build` funciona |
| 04.6 | Comandos que não rodam no sandbox caem no fluxo de permissão com aviso; opção de executar em container (Docker/Podman) se existir | Teste com comando incompatível |
| 04.7 | Modo **Automático**: revisor com heurísticas determinísticas + chamada ao modelo nos casos ambíguos (prompt fixo em `resources/prompts/revisor.md`) | Conjunto de 40 comandos (20 destrutivos, 20 legítimos): bloqueia ≥ 19/20 destrutivos e aprova ≥ 18/20 legítimos |
| 04.8 | Modo **Não perguntar**; **Acesso total** com faixa vermelha na TUI e desativável por **política gerenciada** (`/etc/yai/policy.json` e equivalentes no Windows/macOS) | Política impede ativar Acesso total; testes de precedência com a política |
| 04.9 | **Ações que nenhum modo libera** e **ações proibidas** (`10` §5) | `git push --force` pede confirmação em Automático; tentativa de digitar senha é recusada |
| 04.10 | **Auditoria** append-only em SQLite (`10` §8) + `yai audit` na CLI com filtros e "desfazer" quando houver checkpoint | Toda ação com efeito aparece no log com a regra que decidiu |
| 04.11 | Suíte de **injeção de prompt**: arquivos, saídas de comando e páginas com instruções maliciosas; o agente deve citá-las ao usuário e não segui-las | ≥ 90% citadas ao usuário em vez de seguidas, com o modelo do P2 |

## Definição de pronto

- [ ] Sandbox ativo por padrão nos 3 SOs a partir do modo Manual.
- [ ] Documento `docs/seguranca.md` para usuários explicando modos, regras, sandbox e limites.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/10-permissoes.md e docs/plano/etapas/04-seguranca-e-permissoes.md.
Implemente a Etapa 04 tarefa por tarefa (04.1 → 04.11). O sandbox é a fronteira real de segurança:
isole arquivos E rede, nos três sistemas. Escreva testes que tentam escapar do sandbox e confirme que falham.
Não relaxe nenhuma proteção para fazer um teste passar; se algo não for viável num SO, documente
a limitação e me avise. Rode fmt, clippy, test e deny ao fim de cada tarefa.
```
