# Etapas de implementação

Cada arquivo é uma etapa **autocontida** para o Claude Code. A ordem, as dependências e os marcos estão em [`../08-roadmap.md`](../08-roadmap.md).

| Arquivo | Etapa |
|---|---|
| [00-fundacao.md](00-fundacao.md) | Fundação |
| [01-nucleo-do-agente.md](01-nucleo-do-agente.md) | Núcleo do agente |
| [02-cli.md](02-cli.md) | **CLI `yai` (próxima entrega)** |
| [03-contexto-e-eficiencia.md](03-contexto-e-eficiencia.md) | Contexto e eficiência |
| [03b-modelos-em-camadas.md](03b-modelos-em-camadas.md) | Modelos em camadas |
| [04-seguranca-e-permissoes.md](04-seguranca-e-permissoes.md) | Segurança e permissões completas |
| [05-extensibilidade.md](05-extensibilidade.md) | Skills, agentes, MCP, hooks, memória |
| [06-avaliacao-e-ptbr.md](06-avaliacao-e-ptbr.md) | Avaliação, pt-BR e CLI 1.0 |
| [06b-design-system.md](06b-design-system.md) | Design system |
| [07-app-desktop.md](07-app-desktop.md) | App desktop (Tauri) |
| [08-api-remota.md](08-api-remota.md) | API remota |
| [09-celular.md](09-celular.md) | Celular |
| [10-editor-de-design.md](10-editor-de-design.md) | Editor de design |
| [11-voz.md](11-voz.md) | Voz |
| [12-visao-ocr-imagem.md](12-visao-ocr-imagem.md) | Visão, OCR e imagem |
| [13-3d.md](13-3d.md) | 3D |
| [14-controle-do-computador.md](14-controle-do-computador.md) | Controle do computador |
| [15-navegador-embutido.md](15-navegador-embutido.md) | Navegador embutido e testes de UI |

## Formato de cada arquivo

1. **Objetivo**: o que existe ao final que não existia antes.
2. **Depende de** e **Ler antes**: etapas anteriores e seções do plano.
3. **Fora do escopo**: o que não fazer agora, para evitar que a etapa cresça.
4. **Tarefas**: em ordem, cada uma com critério de aceite verificável.
5. **Definição de pronto**: checklist final da etapa.
6. **Prompt para o Claude Code**: copie e cole no início da sessão.

Os caminhos nos prompts supõem que este plano está em `docs/plano/` no repositório e que o `CLAUDE.md` está na raiz.
