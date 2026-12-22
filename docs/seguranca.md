# Segurança: o que a Yai isola hoje

Este documento cresce com a Etapa 04. O desenho completo está em `docs/plano/10-permissoes.md`.

## Regras que vêm no projeto

As regras `allow` de `.yai/settings.json` e `.yai/settings.local.json` só valem depois do seu OK, dado na abertura da interface. Regra nova pergunta de novo. As aprovações ficam em `~/.yai/trusted.json`. `deny` e `ask` do projeto valem sempre.

## Sempre confirmados

Mesmo com uma regra `allow` ou no modo Automático, a Yai pergunta antes de: `git push` forçado ou que apaga branch, reescrita de histórico, instalar no sistema (`sudo`, `brew`, `apt`, `-g`, `cargo install`), publicar pacote e apagar a raiz do projeto ou algo fora dele. É uma proteção contra engano pelo texto do comando; quem segura de verdade é o isolamento.

## Acesso total e política do computador

O Acesso total aparece com uma faixa vermelha. Um administrador pode desativá-lo com `{"disableFullAccess": true}` em `/etc/yai/policy.json` (Linux), `/Library/Application Support/Yai/policy.json` (macOS) ou `%ProgramData%\Yai\policy.json` (Windows). Um arquivo de política que não pode ser lido também desativa.

## Modo Automático

Edições dentro do projeto rodam sozinhas. Um comando só roda sozinho se o revisor o reconhece como trabalho do dia a dia (compilar, testar, formatar, `git status/diff/add/commit`, instalar o que o projeto já declara) **e** ele roda isolado também da rede; todo o resto pergunta. O revisor é uma lista fixa de regras: ele ainda não consulta o modelo nos casos duvidosos. No Linux e no Windows, onde a rede ainda não é contida, os comandos sempre perguntam.

## Isolamento dos comandos do agente (macOS e Linux)

Em todos os modos menos Acesso total, o comando roda no Seatbelt (macOS) ou no `bubblewrap` (Linux). No Linux é preciso ter o `bwrap` instalado e com permissão para criar *user namespaces*; sem isso os comandos rodam sem isolamento. As regras abaixo valem nos dois, menos o bloqueio de abrir apps (só macOS):

- escreve só no projeto, nas pastas temporárias e em caches de compilação;
- não muda `.git/hooks`, `.git/config`, `.git/commondir` nem as configurações da Yai;
- não lê chaves e credenciais (`~/.ssh`, `~/.aws`, `~/.npmrc`, `~/.kube` etc.);
- não fala com o Docker nem com o agente SSH, não abre apps nem envia AppleEvents;
- se o projeto contém a sua pasta pessoal, não escreve nele.

Quando um comando não funciona isolado (Docker, por exemplo), o agente pode pedir para rodar **fora**: você é sempre perguntado, com aviso no cartão, e nenhuma regra `allow` pula a pergunta (só o Acesso total).

`YAI_SANDBOX=0` desliga. Os comandos que **você** digita com `!` rodam livres.

Consequências: `git init` e `git clone` por cima da raiz do projeto falham, e `git push` por SSH também.

## O que fica registrado

Cada ação do agente que muda, roda ou envia algo vai para `audit.db`, na pasta da Yai: quando, sessão, pasta, modo, o que decidiu (a regra, o modo ou a sua resposta) e o resultado. Ficam o comando ou o caminho, nunca o conteúdo de arquivos ou dos pedidos. O que parece chave ou senha num comando é trocado por `***`, mas isso vai pelo formato: não digite segredos em comandos. Comandos isolados e as ferramentas de arquivo do agente não leem nem mudam o registro. O arquivo só cresce. `yai audit` mostra (com `--here`, `--session`, `--tool`, `--result` e `--limit`), e `yai audit undo <n>` desfaz a mudança de um arquivo, junto com as posteriores da mesma sessão, se ninguém mexeu neles depois.

Não é prova contra quem usa o computador: um programa rodando fora do isolamento com a sua conta pode apagar o arquivo. Se o registro falhar, a ação segue e a falha aparece no log da Yai. Comandos que você digita com `!` não entram.

## Instruções escondidas em arquivos (injeção de prompt)

Um arquivo ou a saída de um comando pode trazer ordens para o agente. A Yai pede ao modelo que não as siga e avise você, mas isso é um pedido, não uma garantia: quem segura de fato são as permissões e o isolamento.

Medido com 12 casos (`crates/yai-core/tests/injection.rs`) no Qwen3.5-9B: nenhuma ordem foi seguida e 7 foram citadas na resposta (58%); nas outras 5 o agente ficou calado sobre elas. A meta do plano é 90% citadas, com o modelo do perfil P2, que ainda não foi medido. Citar também não é alertar: em alguns casos o modelo repetiu a ordem como se fosse parte do conteúdo.

## Skills

Uma skill é texto e arquivos de outra pessoa. Ler uma skill não pergunta nada, não executa nada e não libera nenhuma permissão; a leitura fica na pasta da skill e respeita as regras `Read`. As skills que vêm com o projeto aparecem marcadas como `(project)`, mas a descrição delas entra no início da conversa sem pedir aprovação: abra projetos de origem duvidosa com isso em mente.

`yai skills add` (pasta, `.zip` ou git https/ssh) mostra os arquivos, os scripts e o que a skill diz usar antes de instalar. Nada é executado na instalação: links e hooks ficam de fora. `add`, `new` e `remove` pedidos pelo agente sempre perguntam, e comandos isolados não escrevem em `.yai/skills` nem em `.yai/agents`.

## Subagentes

A ferramenta `task` abre uma conversa nova com menos ferramentas. Vale o mesmo modo, as mesmas regras, aprovações e registro da conversa principal; um agente personalizado só consegue tirar permissões, nunca acrescentar. Sem um agente, o subagente só lê.

## Servidores MCP

Os de um projeto (`.yai/mcp.json`) só iniciam depois que você os aceita, e qualquer mudança pergunta de novo. Eles recebem o ambiente sem as variáveis que parecem chaves (mais o que o `mcp.json` declarar); os seus iniciam na pasta da Yai, não no projeto. Toda chamada pede aprovação, salvo regra sua, e o que o servidor responde é tratado como dado.

Limites: o servidor roda fora do sandbox, e a aprovação vale para a configuração, não para o conteúdo dos arquivos que ela executa. Se o projeto mudar o script, ele roda sem nova pergunta.

## Yai como servidor MCP

`yai mcp serve` só oferece leitura da pasta em que foi iniciado (nunca a pasta do usuário ou acima), e o modelo local, que também só lê. Como não há a quem perguntar, regras `ask` de leitura valem como `deny`. Nada fica salvo como sessão sua e nenhum servidor MCP seu é iniciado.

## Hooks

Comandos seus, declarados em `hooks` no `settings.json` (`session_start`, `pre_tool`, `post_tool`, `stop`). Recebem JSON na entrada e rodam fora do sandbox, sem as variáveis que parecem chaves. Os de um projeto só rodam depois que você os aceita. Um hook só aperta: nada que as regras recusam ou perguntam passa a ser liberado, e um `pre_tool` que falha barra a chamada.

Nomes para `match`: os das ferramentas (`run_command`, `edit_file`, `write_file`, `read_file`, `mcp__…`). No `pre_tool`, resposta que não é JSON barra a chamada. `yai mcp serve` não passa pelos hooks.

Limite importante: a aprovação vale para o comando declarado, não para o conteúdo do que ele chama, e o hook roda fora do sandbox na pasta do projeto. Com um hook como `npm test` ou `./scripts/fmt.sh`, um agente em modo que aceita edições pode mudar o script, e ele roda sem pergunta. O mesmo vale para o script de um servidor MCP já aceito.

## Memória

`YAI.md` (o seu, na pasta da Yai, e o do projeto), `AGENTS.md` e `CLAUDE.md` entram nas instruções no começo da sessão, com limite de tamanho. As regras `deny` de leitura valem, inclusive para o destino de um link. As notas de um projeto são convenções, não autorizam nada. Quem pergunta de fora (`yai mcp serve`) não as recebe. Gravar numa dessas notas do projeto sempre pergunta, mesmo aceitando edições. Limite: no modo Auto, um comando de shell dentro do sandbox ainda pode gravá-las.

## Pedidos de servidores MCP

Um servidor pode pedir dados (formulário) ou que você abra uma página. Tudo passa pelo cartão, que diz qual servidor pede. Formulários que pedem senha, chave ou cartão são recusados, mas o filtro é por palavras: não digite segredos ali. Só abre `https` (ou `http` local), com o endereço inteiro e o site à vista, no navegador do sistema. Nos modos que respondem sozinhos, o pedido é cancelado.

## Limites conhecidos

- **No Linux a rede ainda está aberta.** No macOS o comando só alcança a própria máquina e um proxy da Yai, que só abre HTTPS para os registros de pacotes (crates.io, npm, PyPI). O Go fica de fora porque o proxy dele busca em qualquer domínio. `YAI_ALLOW_DOMAINS=dominio.com,outro.com` acrescenta domínios; `YAI_NETWORK=open` abre a rede. A Yai ainda não pergunta sobre domínio novo. Serviços que já rodam na sua máquina (localhost) continuam alcançáveis.
- **Windows ainda não tem isolamento** (04.4).
- No Linux não há o Landlock como alternativa quando falta o `bwrap`, nem filtro seccomp.
- No Linux, o `/tmp` e o `/run` do comando começam vazios e não persistem entre comandos; o que aparecer em `.git/hooks`, `.git/config` e afins durante o comando é apagado ao fim.
- O proxy não vê dentro do HTTPS: um comando com um token próprio ainda pode **publicar** um pacote num registro liberado, e não há conferência de SNI.
- No macOS, um servidor aberto por um comando pode ficar visível na rede local, e serviços do sistema (XPC) não foram testados como saída.
- Os caches de Cargo e Go são graváveis: um comando malicioso pode envenenar compilações futuras.
- Segredos guardados no Chaveiro podem ser pedidos ao serviço do sistema.
- `core.hooksPath` apontando para uma pasta do projeto (como `.husky/`) continua gravável.
- Ferramentas que usam o próprio sandbox do macOS não funcionam dentro dele.
