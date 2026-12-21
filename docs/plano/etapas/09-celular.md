# Etapa 09 — Celular

**Objetivo:** acompanhar, conversar e **aprovar ações do agente pelo celular**, de qualquer lugar, com a sessão rodando no PC.

**Depende de:** Etapa 08.

**Ler antes:** `docs/plano/11-celular-e-controle.md` §1 e §4; `docs/plano/13-design-system.md` §3.2 (componentes de celular); `docs/plano/10-permissoes.md` §7.

**Fora do escopo:** controle do computador e área de trabalho remota (Etapa 14).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 09.1 | **PWA** responsiva servida pelo `yai-server` (rede local/VPN): lista de sessões, chat, cartões de aprovação, diffs, botão Parar, instalável na tela inicial | Aprovar uma ação de shell pelo celular na mesma Wi-Fi |
| 09.2 | **iroh** embutido no `yai-server`: endpoint por chave pública, relay configurável (público ou auto-hospedado com `iroh-relay`) | Conexão do celular no 4G ao PC atrás de NAT; teste com relay próprio |
| 09.3 | Pareamento por **QR** (`yai pair` / `/celular`) com segredo de uso único e escopo do dispositivo; revogação | Revogar o aparelho corta o acesso na hora |
| 09.4 | **App Tauri 2 (iOS/Android)** reaproveitando os componentes Svelte, com iroh, biometria para ações sensíveis e troca de modo | App instalado no Android e no iOS (TestFlight) conversa com o PC |
| 09.5 | Notificações: Android via UnifiedPush/ntfy; iOS via APNs (decidir o serviço de envio) ou fallback documentado | Notificação de "aguardando aprovação" chega com o app fechado no Android |
| 09.6 | Ditado por voz no celular usando o STT do PC (se a Etapa 11 existir) | Instrução falada vira texto correto em pt-BR |
| 09.7 | *Bottom sheet* de perguntas com botões grandes, chips de sugestão (toque aceita; sem Tab) e **notificação** de pergunta pendente | Responder do celular libera o agente no PC; notificação chega com o app em segundo plano |

## Definição de pronto

- [ ] Fluxo completo: iniciar tarefa no PC, sair de casa, aprovar pelo celular, ver o resultado.
- [ ] **Marco M3 (parte 2)**.

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/11-celular-e-controle.md (§1 e §4) e docs/plano/etapas/09-celular.md.
Implemente a Etapa 09 tarefa por tarefa (09.1 → 09.7), começando pela PWA para validar a experiência.
O celular é só uma janela: a execução continua no PC e as permissões seguem docs/plano/10-permissoes.md §7.
Use iroh (MIT/Apache-2.0) para conectividade de qualquer lugar.
```
