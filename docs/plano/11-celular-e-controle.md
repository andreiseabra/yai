# 11 — Acesso pelo celular e controle do computador

## 0. Resposta curta: é possível?

**Sim**, nos três sistemas desktop, com ressalvas de permissão do sistema operacional e de segurança. Existem três capacidades diferentes, e vale construir nesta ordem:

| # | Capacidade | Dificuldade | Valor |
|---|---|---|---|
| **A** | **Controlar o agente pelo celular**: conversar, aprovar permissões, ver diffs e o progresso de uma sessão que roda no PC | Média | **Altíssimo**, é o uso do dia a dia |
| **B** | **O agente controla o computador** (computer use): vê a tela, clica e digita em outros apps, disparado pelo PC ou pelo celular | Alta | Alto, com risco de segurança |
| **C** | **Você vê e controla a tela do PC pelo celular** (área de trabalho remota humana) | Alta | Médio; já existem ferramentas prontas para isso |

Precedente de mercado para **A**: o Remote Control do Claude Code conecta o app do Claude no iOS/Android a uma sessão que roda no computador do usuário. A execução e os arquivos continuam locais, e o celular é só uma janela para a sessão. É exatamente o desenho proposto aqui, mas **sem depender de nuvem de terceiros**.

---

## 1. Capacidade A: o celular como janela do agente

### 1.1 Arquitetura

```
 Celular (app Yai)                         PC (yai-core)
 ┌─────────────────┐   QUIC cifrado ponta   ┌──────────────────────────┐
 │ chat, aprovações│◄──── a ponta (iroh) ──►│ API de sessões (07 §3)   │
 │ diffs, logs     │   direto ou via relay  │ agente, ferramentas, LLM │
 │ notificações    │                        │ (nada muda no PC)        │
 └─────────────────┘                        └──────────────────────────┘
```

O celular usa **a mesma API** de `07-api-remota.md`, só que por um transporte que atravessa NAT.

### 1.2 Conectividade: como achar o PC de qualquer lugar

| Opção | Funciona fora de casa? | Configuração para o usuário | Decisão |
|---|---|---|---|
| Rede local + mDNS | Não | Nenhuma | Sempre ativo como caminho rápido |
| VPN (Tailscale/WireGuard) instalada pelo usuário | Sim | Média | Suportado, documentado |
| **iroh** (P2P em QUIC, embutido) | **Sim** | **Só escanear um QR code** | **Padrão** |

O **iroh** (Rust, MIT/Apache-2.0) conecta dois dispositivos **pela chave pública**. Ele tenta um caminho direto com *hole punching* e, se falhar, usa servidores de relay. Por ser QUIC, as conexões são cifradas ponta a ponta e mutuamente autenticadas, porque a chave pública de cada ponta é sua identidade TLS. O relay só repassa bytes cifrados e não lê conteúdo.

- O relay padrão é o público da n0. O código do **relay é aberto (`iroh-relay`) e pode ser auto-hospedado**, então o usuário pode rodar o próprio relay numa VPS barata para não depender de ninguém.
- **Pareamento**: o PC mostra um QR code com `{endpoint_id, segredo_de_uso_único, escopo}`. O celular escaneia, prova o segredo, e o PC registra a chave pública do celular com o escopo escolhido (`10-permissoes.md` §7). Revogar = apagar a chave.

### 1.3 O app do celular

| Opção | Prós | Contras |
|---|---|---|
| **PWA** servida pelo `yai-core` | Zero instalação; reaproveita a UI Svelte | Navegador não fala iroh: só funciona na rede local ou via VPN; notificações limitadas no iOS |
| **App nativo com Tauri 2 (iOS/Android)** | Mesmo código Svelte + Rust; iroh embutido; biometria; notificações | Lojas de apps, assinaturas; o suporte mobile do Tauri 2 é mais novo que o desktop |

O próprio time do Tauri disse, no RC da v2.0, que não queria vender a versão como "mobile de primeira classe": a base existe, mas nem todos os plugins do desktop foram portados para mobile. Para um app de "janela remota", que é UI + rede, isso basta.

**Decisão:** tarefa 09.1 = **PWA** (rede local/VPN), para validar a experiência rápido. tarefas 09.2–09.4 = **app Tauri mobile** com iroh, que funciona de qualquer lugar.

### 1.4 Notificações ("o agente precisa de você")

- **Android**: **UnifiedPush/ntfy** com servidor auto-hospedado, ou conexão mantida pelo app. Sem depender do Google.
- **iOS**: o sistema fecha conexões em segundo plano, e notificação push confiável **exige APNs**, o que por sua vez exige uma conta de desenvolvedor Apple e um pequeno serviço que envie as notificações. Opção sem servidor: o usuário recebe as notificações por um canal que ele já usa (ex.: ntfy, e-mail) até existir esse serviço.
- O conteúdo da notificação é mínimo ("Sessão X aguarda aprovação"), e o detalhe só aparece dentro do app autenticado.

### 1.5 Experiência no celular

- Lista de sessões, com estado: trabalhando / aguardando você / concluída / com erro.
- **Cartão de aprovação** com o comando, o diff ou o domínio, e botões Sim / Sim e não perguntar / Não com instrução. Biometria para aprovar ações de §5 do `10-permissoes.md`.
- Diffs com rolagem lateral; trechos de terminal; botão **Parar agora**.
- Ditado por voz (usa o STT do PC, `06` §1) para mandar instruções.

---

## 2. Capacidade B: o agente controla o computador

### 2.1 Escada de interfaces: da mais barata para a mais cara

Clicar em pixels é o **último recurso**. O agente sobe a escada só quando o degrau anterior não serve:

```
1. API/CLI/MCP do próprio app (git, gh, scripts, AppleScript/PowerShell)   ← exato, barato
2. Automação de navegador pela árvore de acessibilidade/DOM                ← semântico
3. Árvore de acessibilidade do SO (UI Automation / AX / AT-SPI)            ← estruturado
4. Captura de tela + localização visual (grounding) + mouse/teclado        ← universal, caro
```

Por que assim, segundo a literatura:
- O **OSWorld-Human** (2025) mediu que incluir a árvore de acessibilidade **aumenta muito a latência** por tarefa em vários apps, porque a árvore tokenizada entra em todo prompt e pode somar milhares de tokens por passo; em alguns apps (ex.: GIMP) ela ajuda a terminar mais rápido.
- Árvores de acessibilidade nativas costumam ser **incompletas**: o **Screen2AX** gera a árvore a partir da captura e relatou **2,2× de melhoria** sobre a representação nativa no macOS.
- Trabalhos sobre agentes de navegador mostram que a árvore de acessibilidade do navegador representa em poucas linhas o que em HTML ocupa mais de 100.
- **Compactar a árvore** (só elementos interativos e visíveis, com IDs curtos) melhora a taxa de sucesso e reduz tokens para agentes com modelos locais.

### 2.2 Observação eficiente (economia de tokens)

- **Set-of-Marks**: desenhar caixas numeradas sobre os elementos detectados (da árvore de acessibilidade ou do OCR) e deixar o modelo responder "clique no 17". Isso troca regressão de coordenadas, que é difícil para modelos pequenos, por escolha de rótulo, que é fácil.
- **Capturas só quando algo muda**: diferença entre quadros (`|I_t − I_{t−1}|` acima de um limiar) e **recorte da região alterada** em vez da tela inteira.
- **Resolução mínima útil** (ver `06` §2.1: tokens ∝ W·H). Ampliar só a região de interesse quando for preciso ler texto pequeno.
- **Árvore de acessibilidade filtrada** (interativos + visíveis) e enviada só quando o app tem uma árvore boa; senão, captura + OCR.

### 2.3 Modelos

| Perfil | Opção | Notas |
|---|---|---|
| P1/P2 | **O LLM principal multimodal** (ex.: Qwen3.5-9B relatou 41,8 no OSWorld-Verified e 65,2 no ScreenSpot Pro) | Sem modelo extra |
| P3+ | **EvoCUA-32B** (Apache-2.0), 56,7% no OSWorld, 1º entre modelos abertos em jan/2026 | Especializado em uso de computador |
| Alternativas | UI-TARS-1.5-7B, OpenCUA, GUI-Owl-1.5 | ⚠ verificar licença dos **pesos** de cada um |

Expectativa honesta: os melhores modelos abertos completam **cerca de metade** das tarefas de benchmarks como o OSWorld. Supervisão humana continua necessária, e por isso as aprovações pelo celular (capacidade A) importam tanto.

### 2.4 Peças técnicas por sistema (licenças permissivas)

| Função | Windows | macOS | Linux X11 | Linux Wayland |
|---|---|---|---|---|
| Captura de tela | DXGI / Windows Graphics Capture | ScreenCaptureKit | XGetImage/XShm | Portal XDG **ScreenCast** + PipeWire |
| Mouse/teclado | `SendInput` | `CGEvent` | XTest | Portal XDG **RemoteDesktop** (libei) |
| Acessibilidade | UI Automation | AX API | AT-SPI | AT-SPI |
| Permissão do SO | Nenhuma extra (mas **não controla janelas elevadas/UAC**, por causa do UIPI) | **Gravação de Tela** + **Acessibilidade** (TCC), concedidas pelo usuário em Ajustes | Nenhuma | **Diálogo de consentimento** do portal; token de restauração evita repetir |

Crates candidatas:
- Captura: **`xcap`** (Apache-2.0; Windows, macOS, X11 e Wayland) ou **`pinray`** (MIT; backends nativos: portal + PipeWire, ScreenCaptureKit, DXGI/WGC).
- Entrada: **`enigo`** (⚠ confirmar licença MIT; no Wayland ainda é parcial) + portal RemoteDesktop no Wayland (ex.: `lamco-portal`, ⚠ verificar licença).
- Acessibilidade: crates `uiautomation` (Windows), bindings AX via `objc2` (macOS) e `atspi` (Linux). ⚠ verificar licenças.

O que **não** dá para fazer, por design dos sistemas (e isso é bom): operar a **tela de bloqueio**, o **UAC/área de trabalho segura** do Windows e diálogos de senha do sistema. Nesses pontos, o agente pede que o usuário aja.

### 2.5 Ferramentas do agente

```
computer_screenshot(region?, scale?)       → imagem (+ marcas SoM opcionais)
computer_a11y_tree(app?, interactive_only) → árvore compacta com IDs
computer_click(target: id | {x,y}, button?, double?)
computer_type(text)                         → bloqueado em campos de senha
computer_key(combo)                         → lista negra de atalhos de sistema
computer_scroll(target, dx, dy)
computer_open_app(name) / computer_focus(app)
```

Todas passam pelo sistema de permissões (`10-permissoes.md` §6): nível por app (`view`/`click`/`full`/`blocked`) e confirmação para ações irreversíveis (enviar, apagar, comprar).

### 2.6 Segurança: o maior risco do projeto

Agentes que veem a tela leem **instruções maliciosas embutidas** em páginas, e-mails e documentos (*injeção de prompt indireta*):
- O **RedTeamCUA** (ICLR 2026) mediu taxa de sucesso de ataque de **42,9%** contra o Claude 3.7 Sonnet como agente de computador, e agentes **tentando** executar a tarefa adversária em até **92,5%** dos casos (falhando, muitas vezes, só por limitação de capacidade).
- O **VPI-Bench** (ICLR 2026) mostra o mesmo para injeções **visuais**, renderizadas na própria interface.

Defesas (em camadas, nenhuma suficiente sozinha):
1. **Instruções só vêm do usuário.** Texto na tela é dado. O prompt deixa isso explícito, e o agente **cita** ao usuário qualquer instrução que encontrar na tela em vez de segui-la.
2. **Níveis por app** e **apps bloqueados** (senhas, bancos) ocultos das capturas.
3. **Confirmação** para enviar, publicar, apagar, comprar ou baixar arquivos.
4. **Proibido** digitar senhas e dados financeiros (§5 do `10-permissoes.md`).
5. **Interruptor de emergência**: atalho global no PC (ex.: `Ctrl+Alt+Esc` segurado) e botão **Parar** no celular. Ambos cancelam tudo e devolvem o mouse e o teclado ao usuário.
6. **Indicador visível**: borda colorida na tela e ícone na bandeja enquanto o agente controla o computador.
7. **Isolamento opcional**: rodar o controle numa **conta de usuário separada** ou numa **VM**, para quem quer autonomia maior.
8. **Gravação da sessão** (capturas + ações) no log de auditoria, para revisar depois.

---

## 3. Capacidade C: ver e controlar a tela pelo celular (área de trabalho remota)

### 3.1 Primeiro, a solução mais simples

Para controle humano da tela, **ferramentas maduras já existem**. Recomende-as em vez de reconstruir: o RDP do Windows, o Compartilhamento de Tela do macOS, o VNC no Linux, ou soluções completas. Atenção: o **RustDesk é AGPL**, então pode servir de referência de usuário, mas não de código para copiar.

### 3.2 Se for embutir na Yai (tarefa 14.8, opcional)

- **Transporte**: WebRTC com **`webrtc-rs`** (MIT/Apache-2.0, implementação pura em Rust) ou **`str0m`** (sans-I/O). Canal de dados para eventos de entrada. Sinalização pela conexão iroh já existente.
- **Codificação de vídeo**: encoders de hardware do próprio sistema (Media Foundation no Windows, VideoToolbox no macOS, VA-API no Linux) ou **OpenH264** (BSD). **Evite embutir ffmpeg**, que é LGPL/GPL conforme a compilação.
- **Orçamento**: 720p a 30 fps em H.264 fica em ~1–3 Mbit/s. Meta de latência < 100 ms na rede local e < 250 ms via relay.
- **Economia**: com a tela parada, nada é enviado (só as regiões alteradas).
- **Modo híbrido útil**: o celular assiste ao **agente** trabalhando (capacidade B) em tempo real e pode **tomar o controle** ou **parar** com um toque.

---

## 4. Ordem de implementação

| Fase | Entrega | Critério de aceite |
|---|---|---|
| **10a** | PWA responsiva servida pelo `yai-core` (LAN/VPN): sessões, chat, aprovações, diffs, botão Parar | Aprovar uma ação de shell pelo celular na mesma Wi-Fi |
| **10b** | iroh embutido + pareamento por QR + tokens com escopo (`10` §7) | Celular no 4G conversa com o PC atrás de NAT; relay auto-hospedado testado |
| **10c** | App Tauri 2 (iOS/Android) com biometria e notificações (UnifiedPush/ntfy; APNs depois) | Notificação de "aguardando aprovação" chega com o app fechado (Android) |
| **11a** | Captura + entrada + níveis por app + interruptor de emergência + indicador visível | Agente abre um app e clica num botão; o atalho de emergência interrompe em < 200 ms |
| **11b** | Árvore de acessibilidade compacta + Set-of-Marks + capturas por diferença | Menos tokens por passo que só captura, com sucesso igual ou melhor (medir no eval) |
| **11c** | Ferramentas `computer_*` no agente + eval de tarefas de desktop + suíte de injeção de prompt | ≥ 90% das injeções do conjunto de teste são citadas ao usuário em vez de seguidas |
| **11d** | (Opcional) Área de trabalho remota por WebRTC no celular | 720p30 com < 100 ms na LAN |

Essas sub-fases foram detalhadas como tarefas em `etapas/09-celular.md` (10a–10c) e `etapas/14-controle-do-computador.md` (11a–11d). A Etapa 09 depende da Etapa 08 (API remota). A Etapa 14 depende das Etapas 04 (permissões completas, incluindo o sandbox), 09 e 12 (modelo multimodal).
