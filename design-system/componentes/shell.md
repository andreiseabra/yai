---
nome: Shell
status: rascunho
---
## Anatomia
Barra de título (voltar/avançar, título, opções, tarefas, painel direito), trilho de
áreas, barra lateral, área principal.

## Tokens
`size.titlebar`, `size.rail`, `size.sidebar`; `color.bg.surface` (título e trilho),
`color.bg.raised` (lateral), `color.bg.base` (principal), `color.border.strong`.

## Comportamento
Cada botão só com ícone tem nome acessível; a área ativa leva `aria-current="page"`.

## Comportamento da barra lateral
O fundo marca onde o usuário está (sessão aberta ou "Nova sessão"), com `aria-current`; não é o
preenchimento de um botão.
