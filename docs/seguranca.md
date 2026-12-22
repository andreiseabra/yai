# Segurança: o que a Yai isola hoje

Este documento cresce com a Etapa 04. O desenho completo está em `docs/plano/10-permissoes.md`.

## Regras que vêm no projeto

As regras `allow` de `.yai/settings.json` e `.yai/settings.local.json` só valem depois do seu OK, dado na abertura da interface. Regra nova pergunta de novo. As aprovações ficam em `~/.yai/trusted.json`. `deny` e `ask` do projeto valem sempre.

## Isolamento dos comandos do agente (só macOS)

Em todos os modos menos Acesso total, o comando roda no Seatbelt:

- escreve só no projeto, nas pastas temporárias e em caches de compilação;
- não muda `.git/hooks`, `.git/config`, `.git/commondir` nem as configurações da Yai;
- não lê chaves e credenciais (`~/.ssh`, `~/.aws`, `~/.npmrc`, `~/.kube` etc.);
- não fala com o Docker nem com o agente SSH, não abre apps nem envia AppleEvents;
- se o projeto contém a sua pasta pessoal, não escreve nele.

`YAI_SANDBOX=0` desliga. Os comandos que **você** digita com `!` rodam livres.

Consequências: `git init` e `git clone` por cima da raiz do projeto falham, e `git push` por SSH também.

## Limites conhecidos

- **A rede está aberta** (o proxy é a tarefa 04.5).
- **Linux e Windows ainda não têm isolamento** (04.2 e 04.4).
- Os caches de Cargo e Go são graváveis: um comando malicioso pode envenenar compilações futuras.
- Segredos guardados no Chaveiro podem ser pedidos ao serviço do sistema.
- `core.hooksPath` apontando para uma pasta do projeto (como `.husky/`) continua gravável.
- Ferramentas que usam o próprio sandbox do macOS não funcionam dentro dele.
