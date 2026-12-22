# Etapa 03b — modelos em camadas

## 03b.1 — camadas por perfil

Cada perfil declara o modelo de cada camada em `resources/profiles.toml`; o usuário sobrescreve com `[tiers]` (`fast`, `standard`, `deep`) no `config.toml`. `yai models tiers` mostra o resultado, `yai models list` mostra os nomes da Yai (`--real` acrescenta os ids) e `yai about --licenses` lista licenças e créditos.

**Ainda não:** as camadas são só configuração; quem carrega o modelo continua sendo o modelo do perfil. A troca (`/modelo rapido|padrao|profundo`, `/profundo`) entra com o escalonador (03b.2). O P3 usa o 27B como Padrão, como o perfil já fazia, e não o 35B da tabela do plano. `about --licenses` ainda não lista as licenças das crates.

## 03b.2 — residência (só a regra)

`Catalog::residency` diz se o Rápido ganha um servidor próprio (os dois cabem no orçamento; em memória unificada, na parte da GPU) ou se o trabalho de fundo usa o Padrão. Testado em P0–P3 com máquinas simuladas.

**Ainda não:** subir o segundo `llama-server`, *keep-alive*, prioridades e a troca de camada; ninguém chama a regra ainda. Para medir isso falta o Qwen3.5-4B (download de ~2,9 GiB, pedir ao Andrei). A regra não reserva memória para o navegador, que ainda não existe.
