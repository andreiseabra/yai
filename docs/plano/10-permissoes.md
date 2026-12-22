# 10 — Permissões e níveis de acesso

Modelo inspirado no **Claude Code** (modos + regras allow/ask/deny + sandbox) e no **Codex CLI** (perfis de sandbox). Este documento substitui e detalha o resumo de `01-arquitetura.md` §6.

## 1. As quatro camadas

```
1. Modo de permissão da sessão      → quanto o agente pode fazer sem perguntar
2. Regras (deny > ask > allow)      → exceções finas por ferramenta e por padrão
3. Sandbox do sistema operacional   → a fronteira REAL (arquivos + rede)
4. Ações que nenhum modo libera     → sempre pedem confirmação ou são proibidas
```

Um princípio importante, que a documentação do Claude Code deixa explícito: **regras sobre comandos de shell não são fronteira de segurança.** Uma regra que bloqueia `curl *` não pega `/usr/bin/curl ...` nem `sh -c 'curl ...'`. Por isso a camada 3 existe: regras melhoram a experiência, e o sandbox garante a segurança.

## 2. Modos de permissão

| Modo (nome na UI) | Equivalente no Claude Code | Leitura | Editar no workspace | Shell | Rede | Uso típico |
|---|---|---|---|---|---|---|
| **Planejar** | `plan` | sim | não (só `docs/plans/`) | só comandos de leitura | pergunta | Entender e planejar sem mudar nada |
| **Manual** (padrão) | `default` | sim | pergunta | pergunta (exceto leitura) | pergunta | Uso normal |
| **Aceitar edições** | `acceptEdits` | sim | automático | comandos de arquivo simples (`mkdir`, `mv`, `cp`) automáticos; o resto pergunta | pergunta | Sessão de implementação acompanhada |
| **Automático** | `auto` | sim | automático | automático **se o revisor aprovar** | automático se o revisor aprovar | Tarefas longas com o usuário por perto |
| **Não perguntar** | `dontAsk` | sim | só se pré-aprovado por regra | só se pré-aprovado | só se pré-aprovado | Sessões **remotas ou agendadas** sem ninguém para aprovar |
| **Acesso total** | `bypassPermissions` | sim | automático | automático | automático | **Só dentro de container/VM descartável** |

Detalhes:
- **Revisor do modo Automático**: antes de cada ação de risco (shell, rede, MCP com efeitos), um **classificador** (o próprio LLM ou um modelo pequeno, com um prompt fixo) verifica se a ação corresponde ao pedido do usuário e não é destrutiva. É o mesmo desenho do modo `auto` do Claude Code. Em P0/P1, onde uma chamada extra ao modelo é cara, o revisor usa primeiro **heurísticas determinísticas** (lista de comandos e caminhos perigosos) e só chama o modelo nos casos ambíguos.
- **Acesso total** pode ser **desativado por política** (como `disableBypassPermissionsMode` no Claude Code). A UI mostra uma faixa vermelha enquanto estiver ativo.
- **Modo inicial por pasta**: igual ao Codex, pastas sob controle de versão abrem em **Manual**; pastas sem git, em **Planejar** (só leitura), porque não há como desfazer pelo git.
- **Pasta não confiável**: na primeira abertura, um diálogo de confiança. Antes de aceitar, as regras `allow` do projeto e os hooks **não são carregados**, e apenas as regras `deny`/`ask` (que só restringem) valem.

## 3. Regras

### 3.1 Sintaxe

`Ferramenta` ou `Ferramenta(especificador)`, com curingas `*` (um nível) e `**` (vários níveis de diretório):

| Regra | Significado |
|---|---|
| `Read(./.env)` / `Read(**/*.pem)` | Leitura de arquivos específicos |
| `Edit(src/**)` | Edição dentro de `src/` |
| `Shell(npm run *)` | Comandos que começam com `npm run` |
| `Shell(git push *)` | Qualquer `git push` |
| `Fetch(domain:docs.rs)` | Acesso web a um domínio |
| `Mcp(github__*)` | Todas as ferramentas do servidor MCP `github` |
| `Task(agent:revisor-seguranca)` | Subagente específico |
| `Computer(app:firefox, tier:view)` | Nível de controle de um app (ver §6) |

### 3.2 Avaliação

1. **deny → ask → allow**, nessa ordem. O primeiro tipo que casar decide, e a especificidade não muda a ordem. Uma regra `deny` ampla vence uma `allow` mais específica; uma `ask` faz perguntar mesmo que uma `allow` também case.
2. `deny` com o **nome puro** da ferramenta (ex.: `Shell`) **remove a ferramenta do prompt**: o modelo nem a vê, o que economiza tokens e evita tentativas.
3. Sem regra que case, quem decide é o **modo** (§2).
4. **Hooks `pre_tool` não furam regras**: um `deny` ou `ask` continua valendo mesmo que o hook responda "permitir".

### 3.3 Escopos (do mais forte para o mais fraco)

```
política gerenciada (/etc/yai/policy.json, MDM)   ← não pode ser sobrescrita
argumentos de linha de comando
projeto local      (.yai/settings.local.json, fora do git)
projeto compartilhado (.yai/settings.json, no git)
usuário            (~/.yai/settings.json)
```

Um `deny` em **qualquer** escopo não pode ser liberado por outro.

### 3.4 Diálogo de aprovação

```
┌ Shell ─────────────────────────────────────────────────┐
│ Rodar a suíte de testes                                │
│   npm test                                             │
│ [Sim]  [Sim, e não perguntar de novo: npm test *]      │
│ [Não, e dizer o que fazer em vez disso]                │
└────────────────────────────────────────────────────────┘
```

- "Não perguntar de novo" grava a regra em `.yai/settings.local.json` e mostra **exatamente** o padrão que será liberado. Se o padrão não puder ser mostrado com precisão (ex.: comando dentro de `watch` ou `find -exec`), a opção não aparece: só aprovação única.
- Aprovações de **edição** valem até o fim da sessão; aprovações de **shell e domínio** podem ser permanentes por projeto.
- "Não" volta para o modelo como resultado da ferramenta, junto com a orientação do usuário.

## 4. Sandbox do sistema operacional (a fronteira real)

Precisa ser **arquivos E rede**. Sem isolamento de rede, um agente comprometido pode exfiltrar arquivos como chaves SSH; sem isolamento de arquivos, pode alterar o sistema e escapar. Os dois juntos são o que a Anthropic adotou no Claude Code.

| SO | Arquivos | Rede |
|---|---|---|
| Linux | **Landlock** (kernel ≥ 5.13) + seccomp; ou **bubblewrap** | Proxy local fora do sandbox; o processo só alcança a rede via socket do proxy |
| macOS | **Seatbelt** (perfil gerado dinamicamente) | Idem, via regras do perfil + proxy |
| Windows | **AppContainer** ou token restrito + Job Object | Firewall do AppContainer + proxy |
| Qualquer | Opção de rodar comandos num **container** (Docker/Podman), se instalado | Rede do container |

Política padrão do sandbox (modo Manual em diante):
- **Escrita**: só no workspace + diretórios temporários.
- **Caminhos protegidos, sempre somente leitura**: `.git/` (o agente usa a ferramenta git, que pergunta), `.yai/settings*.json`, hooks.
- **Leitura negada**: `~/.ssh`, cofres de senha, perfis de navegador, `~/.yai/credentials`.
- **Rede**: bloqueada, exceto domínios na lista (registros de pacotes como `crates.io`, `registry.npmjs.org`, `pypi.org` vêm pré-aprovados). Um domínio novo gera pergunta.
- Comandos que **não funcionam** no sandbox (ex.: precisam de Docker) caem no fluxo normal de permissão, e a UI avisa.

Etapas: modos e regras básicos + confinamento de caminho na Etapa 01 (tarefas 01.4–01.5); sandbox de SO, modos Automático/Não perguntar, política e auditoria na Etapa 04.

### 4.1 O token do `yai-server`

Quem tem o token de `yai serve` conduz o agente, **inclusive aprovando os próprios pedidos**. **O isolamento do token depende do sandbox**: não há outra barreira entre um programa que roda como o usuário e o arquivo.

| Proteção | Onde vale |
|---|---|
| Ferramentas de arquivo e busca não abrem `<yai>/server-auth/` | todos os SOs |
| Ferramentas MCP com argumento que leve a essa pasta, ou a uma pasta que a contenha, são negadas antes de qualquer regra `allow` | todos os SOs |
| Comandos isolados não leem a pasta, mesmo movendo uma pasta acima dela | macOS e Linux com bubblewrap |
| Comandos isolados não conectam às portas com token, mesmo que o tenham obtido por outro caminho | **só macOS** |
| O cliente só envia o token depois de o servidor provar que o conhece (HMAC de um nonce) | todos os SOs |

Limitações conhecidas:
- Comandos sem sandbox (Windows, Linux sem bubblewrap, `unsandboxed` aprovado, Acesso total), hooks e servidores MCP rodam como o usuário e podem ler o arquivo.
- No Linux o sandbox compartilha a rede: um comando que obtenha o token alcança o servidor.
- As portas são lidas quando o comando começa: um servidor iniciado depois não é bloqueado para ele.
- O sandbox esconde só a pasta do próprio `YAI_HOME` e `~/.yai`. O token de um servidor com outro `YAI_HOME` fica legível.
- A negação por argumento MCP olha caminhos escritos nos argumentos; não vê o que o servidor MCP faz por conta própria.
- No Windows o arquivo depende das permissões do perfil do usuário, então `yai serve` não inicia com `YAI_HOME` fora dele.

## 5. Ações que nenhum modo aprova sozinho

Mesmo em **Automático**, estas ações pedem confirmação explícita (e em **Acesso total**, ainda são registradas com destaque):

- Apagar arquivos **fora do workspace** ou apagar o workspace inteiro.
- `git push --force`, reescrever histórico publicado, apagar branches remotas.
- Instalar software no sistema (`sudo`, `apt`, `brew install`, instaladores `.msi`/`.pkg`).
- Alterar a configuração de permissões, hooks, sandbox ou a própria Yai.
- Enviar dados para fora (e-mail, mensagens, publicar pacotes, `deploy`).

**Proibidas sempre** (o agente pede que o usuário faça):
- Digitar senhas, códigos de 2FA ou números de cartão (inclusive via controle do computador).
- Transações financeiras.
- Desativar proteções de segurança do sistema (antivírus, firewall, Gatekeeper/SIP).

## 6. Níveis para controle do computador (ver `11-celular-e-controle.md`)

Quando o agente opera aplicativos pela tela, cada app tem um **nível**:

| Nível | O agente pode | Padrão para |
|---|---|---|
| `view` | Ver a tela do app (capturas) | Navegadores (use a ferramenta de navegador), apps de mensagem, e-mail |
| `click` | Ver + clicar e rolar, **sem digitar** | Terminais e IDEs de terceiros (evita digitar comandos por fora do sandbox) |
| `full` | Ver + clicar + digitar + atalhos | Demais apps, após o usuário conceder |
| `blocked` | Nada; a janela fica oculta nas capturas | Gerenciadores de senha, bancos, cofres, configurações de segurança do SO |

- A concessão é **por app e por sessão**, pedida antes de usar o app pela primeira vez.
- Atalhos de sistema perigosos (fechar sessão, `Ctrl+Alt+Del`, desligar) ficam sempre bloqueados.

## 6b. Navegador embutido (ver `16-navegador-embutido.md`)

A página web é conteúdo não confiável. As ferramentas `browser_*` têm níveis próprios, **por origem** e por sessão:

| Nível | O agente pode | Padrão |
|---|---|---|
| `view` | Snapshot, console, rede | Origens não listadas (com aprovação) |
| `interact` | Navegar, clicar, digitar (nunca em campos de senha) | `localhost` e a porta do servidor de desenvolvimento do projeto |
| `full` | `browser_evaluate`, downloads, *uploads* | **Sempre pede aprovação** |

Bloqueados sempre: `file://`, redes privadas e endereços de metadados de nuvem (exceto o `localhost` declarado), perfil com cookies do usuário. O Playwright MCP e o Chrome DevTools MCP, quando usados, passam pelas mesmas regras e **não** são uma fronteira de segurança (a fronteira é a da Yai).

## 7. Permissões de dispositivos remotos

Cada dispositivo pareado (celular, notebook) recebe um token com **teto de modo**:

| Escopo do token | Pode | Teto de modo |
|---|---|---|
| `observer` | Ver sessões, diffs, logs; receber notificações | — |
| `operator` | + conversar com o agente, **aprovar/negar** pedidos | Aceitar edições |
| `admin` | + iniciar sessões em pastas liberadas, controle do computador | Automático (Acesso total só no próprio PC) |

Regra extra: **trocar de modo para um mais permissivo pelo celular exige reconfirmar com biometria** (Face ID / impressão digital, via plugin de biometria do Tauri mobile).

## 8. Auditoria

Toda ação com efeito (edição, shell, rede, MCP, clique/tecla no controle do computador) vai para um log local append-only em SQLite: quando, sessão, dispositivo de origem, modo, regra que decidiu, resultado. A UI tem uma tela "O que o agente fez" com filtros, e cada item tem um botão para desfazer, quando há checkpoint.
