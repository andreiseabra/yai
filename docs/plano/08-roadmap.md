# 08 — Roadmap de implementação

O desenvolvimento está dividido em **18 etapas independentes**, uma por arquivo em [`etapas/`](etapas/). Cada arquivo é autocontido: objetivo, dependências, o que ler, o que fica de fora, tarefas com critério de aceite, definição de pronto e **um prompt pronto para colar no Claude Code**.

## Ordem

| # | Etapa | Entrega principal | Depende de |
|---|---|---|---|
| 00 | [Fundação](etapas/00-fundacao.md) | Workspace, protocolo, núcleo como biblioteca, runtime de hardware, modelos, `llama-server` | — |
| 01 | [Núcleo do agente](etapas/01-nucleo-do-agente.md) | Ferramentas, edição, loop, permissões básicas, checkpoints | 00 |
| **02** | [**CLI `yai`**](etapas/02-cli.md) | **TUI + modo headless + ACP: primeiro produto utilizável** | 01 |
| 03 | [Contexto e eficiência](etapas/03-contexto-e-eficiencia.md) | Cache de prefixo, repo map, busca, compactação, especulação, calibração | 02 |
| 03b | [Modelos em camadas](etapas/03b-modelos-em-camadas.md) | Rápido/Padrão/Profundo, escalonador, subagentes pequenos, cascata com verificador, sugestões em segundo plano | 03 |
| 04 | [Segurança e permissões completas](etapas/04-seguranca-e-permissoes.md) | Sandbox do SO, modos Automático/Não perguntar, auditoria, política | 02 |
| 05 | [Extensibilidade](etapas/05-extensibilidade.md) | Skills, agentes, subagentes, MCP cliente/servidor, criar MCPs, hooks, memória | 03, 03b, 04 |
| 06 | [Avaliação e pt-BR](etapas/06-avaliacao-e-ptbr.md) | Harness de eval, tarefas, escolha de modelos por dados, **CLI 1.0** | 05 |
| 06b | [Design system](etapas/06b-design-system.md) | Tokens DTCG → CSS/TS/TUI, `packages/ui`, catálogo, contraste e regressão visual | 02 (e a sua entrega em `design-system/`) |
| 07 | [App desktop](etapas/07-app-desktop.md) | Tauri: editor, árvore, terminal, painel do agente, instaladores | 06, 06b |
| 08 | [API remota](etapas/08-api-remota.md) | `yai-server` com TLS, tokens, pareamento, modo headless de servidor | 06 |
| 09 | [Celular](etapas/09-celular.md) | PWA → iroh → app Tauri mobile | 08, 06b |
| 10 | [Editor de design](etapas/10-editor-de-design.md) | Canvas, componentes, design ↔ código | 07 |
| 11 | [Voz](etapas/11-voz.md) | VAD, STT, TTS pt-BR, modo conversa | 06 |
| 12 | [Visão, OCR e imagem](etapas/12-visao-ocr-imagem.md) | Imagens no chat, OCR, SVG, difusão | 06 |
| 13 | [3D](etapas/13-3d.md) | Sculta via MCP, visualizador, motor permissivo opcional | 05 |
| 14 | [Controle do computador](etapas/14-controle-do-computador.md) | Captura, entrada, acessibilidade, computer use, área de trabalho remota | 04, 09, 12 |
| 15 | [Navegador embutido](etapas/15-navegador-embutido.md) | `yai-browser` (Chromium por CDP), ferramentas `browser_*`, `verify-ui`, painel no app, testes de UI nos 3 SOs | 04, 05 (painel: 07) |

```
00 → 01 → 02 ─┬─ 03 → 03b ┐
              ├─ 04 ────────┴─ 05 → 06 ─┬─ 07 → 10 → (15 painel)
              └─ 06b ────────────┘ (06b antes da 07)
                                 ├─ 08 → 09 ─┐
                                 ├─ 11       ├─ 14
                                 └─ 12 ──────┘
                          05 → 13
        04 + 05 → 15 (núcleo e CLI; o painel depende da 07)
```

**Marcos:**
- **M1, primeira versão usável** = Etapas 00–02 (CLI com agente local).
- **M2, CLI 1.0** = Etapas 00–06 (eficiente, segura, extensível, avaliada).
- **M3, app completo** = + Etapa 06b (design system) + Etapa 07 (desktop) e Etapas 08–09 (remoto e celular).
- **Design system**: você pode desenhá-lo desde já, em paralelo; a implementação é a Etapa 06b (`13-design-system.md`).
- **Interação guiada** (perguntas estruturadas e sugestões com Tab, `15-interacao-guiada.md`) entra nas Etapas 01, 02, 05, 07, 08 e 09, sem etapa própria.
- O resto (10–15) entra por prioridade. As etapas 11, 12 e 13 podem ser feitas em paralelo.

## Como trabalhar com o Claude Code

1. Uma **etapa por sessão** (ou mais de uma sessão por etapa, se for grande). Comece colando o prompt do fim do arquivo da etapa.
2. Dentro da etapa, **uma tarefa por vez**, na ordem da tabela. Peça para o Claude Code parar e mostrar o resultado ao fim de cada tarefa, se quiser acompanhar de perto.
3. Antes de passar para a próxima etapa, confira a **Definição de pronto** e faça um commit/tag (`etapa-02-concluida`).
4. Se o código divergir do plano (por exemplo, uma crate mudou), peça ao Claude Code para **atualizar o documento do plano** na mesma tarefa. O plano é vivo.

## Convenções que valem para todas as etapas

- Ao terminar cada tarefa: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check licenses` (e os testes do frontend a partir da Etapa 07).
- CI com matriz Windows/Linux/macOS desde a Etapa 00.
- Testes sem LLM usam o **backend falso** (Etapa 01); testes com LLM real ficam atrás da feature `llm-tests`.

## Riscos e mitigação

| Risco | Mitigação |
|---|---|
| Modelos pequenos falham em tarefas longas | Passos pequenos e verificáveis; verificadores; cascata para modelo remoto (`03` §10) |
| llama.cpp muda flags e comportamento com frequência | Fixar a versão do binário por release; testes de integração no CI |
| Diferenças entre webviews (Etapa 07+) | Testes de UI nos 3 SOs; evitar APIs web de ponta sem fallback |
| Licenças de modelos e crates mudam | `cargo deny`; registro de licença por modelo em `profiles.toml` com data de verificação |
| Escopo grande demais | Marcos M1/M2/M3; nada das etapas 10–15 antes do M2 |
| Injeção de prompt via conteúdo externo ou tela | `10-permissoes.md` + suíte de testes de injeção (Etapas 04 e 14) |
| Push no iOS exige APNs | Começar por Android/ntfy; decidir sobre o serviço de push depois |
