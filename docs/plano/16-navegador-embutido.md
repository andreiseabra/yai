# 16 — Navegador embutido, Playwright e testes de interface

A Yai precisa de um navegador por três motivos: (1) o **agente verificar o que construiu** (abrir o servidor de desenvolvimento, ler a página, ver erros de console e de rede); (2) o **usuário ver e testar a página dentro do app**, como acontece no Claude; (3) **testar a própria interface da Yai** (CLI, app e celular) de forma automática. Este documento reúne a pesquisa, a decisão de arquitetura, as ferramentas do agente, a segurança e a estratégia de testes.

---

## 1. O que a pesquisa mostrou

| Peça | O que é | Licença | Observações verificadas |
|---|---|---|---|
| **Playwright MCP** (Microsoft) | Servidor MCP que dá ao agente controle de um navegador | Apache-2.0 | Opera sobre a **árvore de acessibilidade** (snapshot em texto, com referências `eN`), sem precisar de modelo de visão; o README declara que **não é uma fronteira de segurança**; `--cdp-endpoint` conecta a um Chromium já aberto; `browser_run_code_unsafe` equivale a execução remota de código; requer Node |
| **Chrome DevTools for agents** (Google; MCP, CLI e *skills*) | Depuração para agentes: console, rede, desempenho, Lighthouse, emulação | Apache-2.0 | Versão 1.0 estável em 19/05/2026; suporta oficialmente Chrome e Chrome for Testing; **coleta estatísticas de uso por padrão** (desligar com `--no-usage-statistics`) e pode enviar URLs à API CrUX (`--no-performance-crux`); expõe o conteúdo do navegador ao cliente MCP |
| **Tauri e CDP** | A interface do Tauri roda na webview do sistema (WebView2, WKWebView, WebKitGTK) | n/a | O protocolo CDP só existe no WebView2 (Windows); no macOS e no Linux não há como anexar o Playwright à webview real |
| **Testes de apps Tauri** | `tauri-driver` (WebDriver) só no Windows e no Linux; o serviço WebdriverIO para Tauri (`@wdio/tauri-service`) traz um servidor WebDriver embutido e cobre também o macOS; `tauri-plugin-playwright` roda em modo navegador (IPC simulado) e em modo Tauri (ponte por *socket*) | ver ⚠ | ⚠ Confirmar a licença e a maturidade de cada plugin antes de adotar |
| **`chromiumoxide`** | Cliente CDP assíncrono em Rust (tokio): lança ou conecta a um Chrome/Chromium | MIT ou Apache-2.0 | Entrada básica (clicar, digitar, teclas); a página do projeto não cita *screencast* ⚠ |

Conclusões:

1. O **melhor formato para um agente local pequeno** é o do Playwright MCP: **árvore de acessibilidade em texto com referências**, em vez de capturas de tela. É barato em tokens e funciona com modelos sem visão.
2. A árvore de acessibilidade tem pontos cegos: se o app usa `div` clicáveis sem rótulo, a árvore descreve mal a tela. Isso vira **feedback útil**: o agente deve gerar HTML semântico e rótulos, o que também melhora a acessibilidade do produto.
3. Como o Tauri não expõe CDP no macOS e no Linux, o navegador **do agente** não pode ser a webview do app. Precisa ser um **Chromium separado**, controlado por CDP.

---

## 2. Decisão de arquitetura

### 2.1 Opções

| Opção | Como funciona | Prós | Contras |
|---|---|---|---|
| A. Webview nativa filha do Tauri | Webview extra dentro da janela | Leve, sem download, nativa | CDP indisponível no macOS/Linux; o agente só controlaria por JavaScript injetado; motor diferente do que a maioria dos usuários usa (Safari/WebKit no Mac) ⚠ API de várias webviews do Tauri era instável (confirmar) |
| **B. Chromium por CDP + transmissão de quadros (recomendada)** | Crate `yai-browser` lança/conecta ao Chromium, controla por CDP e transmite quadros ao painel do app | Mesmo controle do Playwright em Windows, macOS e Linux; motor Blink, o mais comum; serve ao agente, ao painel e à CLI headless | Precisa de um Chromium (instalado ou baixado); consome memória |
| C. Playwright MCP / Chrome DevTools MCP externos | O usuário adiciona como servidores MCP | Zero código nosso; mantidos por terceiros | Exige Node; telemetria no DevTools MCP; sem painel dentro do app |

**Decisão:** **B como padrão**, **C como opcional** (documentado, com as *flags* de privacidade), **A** só como "pré-visualização leve" no futuro, se valer a pena.

### 2.2 Componentes

```
 yai-agent ── ferramentas browser_* ──► yai-browser (Rust)
                                          │  CDP (WebSocket)
                                          ▼
                                   Chromium (perfil isolado, sandbox ligado)
                                          │  Page.startScreencast (quadros JPEG)
                                          ▼
                       yai-server (WS) ──► painel "Navegador" no app (canvas)
                                          ◄── eventos de mouse/teclado do usuário
```

- **`yai-browser`** (nova crate): descobre o navegador, lança com perfil isolado, mantém a conexão CDP, traduz as ferramentas, aplica a política de segurança (§5) e transmite quadros.
- **Origem do Chromium**: usar um **Chrome, Edge ou Chromium já instalado** (detecção por caminhos conhecidos) ou **baixar um Chromium sob demanda**, com consentimento e verificação de *checksum*. **Não embutir** no instalador (tamanho e licenças de terceiros). ⚠ Os binários "Chrome for Testing" são da Google, com termos próprios; prefira builds de Chromium (licença estilo BSD) ou o Chrome que o usuário já tem, e revise os termos antes de distribuir qualquer coisa.
- **Cliente CDP**: começar com `chromiumoxide` (MIT/Apache) e, se faltarem recursos como *screencast* ou controle fino de entrada, falar CDP diretamente por WebSocket (JSON simples), mantendo a mesma interface interna.
- **Perfil isolado** em `~/.yai/browser/<projeto>/`, sem cookies nem senhas do navegador do usuário.
- **Headless por padrão**; o painel liga a transmissão de quadros sob demanda.

### 2.3 Painel "Navegador" no app (Etapa 15)

| Recurso | Detalhe |
|---|---|
| Quadros | `Page.startScreencast` (JPEG, com confirmação de cada quadro), exibidos em um `<canvas>`; taxa e qualidade adaptativas |
| Entrada do usuário | Mouse e teclado do painel viram eventos CDP de entrada (`Input.dispatch*`) |
| Barra de endereço | Voltar, avançar, recarregar, URL; abre por padrão o endereço do servidor de desenvolvimento do projeto |
| Tamanhos | Atalhos celular / tablet / desktop (emulação de *viewport*) |
| Console e rede | Gaveta inferior com erros, avisos e requisições com falha |
| Apontar elemento | "Clique para mostrar ao agente": gera a referência do elemento e a anexa à próxima mensagem |
| Indicador do agente | Borda e cursor visíveis quando o agente controla; botões **Pausar** e **Assumir controle** |
| Aparência | Moldura e controles vêm do design system do app; **o conteúdo da página é o do site do usuário** (não usa os tokens da Yai) |

Latência e uso de memória do painel precisam ser **medidos** (⚠ sem números nesta pesquisa).

---

## 3. Ferramentas do agente

Nomes e formatos iguais aos do Playwright MCP, para que modelos e *skills* existentes funcionem sem adaptação. Implementadas **em Rust** (sem exigir Node dos usuários finais).

| Ferramenta | Função | Permissão padrão |
|---|---|---|
| `browser_navigate(url)` | Abre uma URL | allow só em origens permitidas; senão ask |
| `browser_snapshot()` | Árvore de acessibilidade em texto, com referências `eN`; **incremental** (só o que mudou) e truncada por orçamento | allow |
| `browser_click(ref)` / `browser_hover(ref)` | Interage com o elemento | allow em origens permitidas |
| `browser_type(ref, text, submit?)` / `browser_fill_form(...)` | Digita | allow em origens permitidas; **nunca** em campos de senha |
| `browser_press_key(key)` / `browser_select_option(ref, valores)` | Teclas e listas | allow |
| `browser_wait_for(texto ou tempo)` | Espera estado | allow |
| `browser_console_messages(nível?)` / `browser_network_requests(filtro?)` | Diagnóstico | allow |
| `browser_take_screenshot(ref?)` | Imagem (só útil se o modelo tem visão; nunca enviada a modelo remoto sem consentimento) | ask |
| `browser_tabs`, `browser_resize`, `browser_close` | Gestão | allow |
| `browser_evaluate(js)` | Executa JavaScript na página | **ask sempre** |
| Downloads e *uploads* | Arquivos | **ask sempre** |

Regras de uso:
- As referências **valem só para o snapshot atual**; após navegar ou mudar muito o DOM, tirar outro snapshot.
- Resultado truncado e com recibo, como as demais ferramentas (`04` §3).
- O mesmo conjunto é exposto pelo servidor MCP da Yai (`yai-mcp`), caso o usuário queira usá-lo de outros agentes.

### 3.1 Servidores MCP de terceiros (opcional)

Documentar exemplos de configuração, com as *flags* que respeitam a regra de **sem telemetria** do projeto:

```toml
# Playwright MCP (Apache-2.0): exige Node; não é fronteira de segurança
[mcp.playwright]
command = "npx"
args    = ["@playwright/mcp@latest", "--headless", "--allowed-hosts", "localhost"]

# Chrome DevTools MCP (Apache-2.0): desligar estatísticas e envio ao CrUX
[mcp.chrome-devtools]
command = "npx"
args    = ["chrome-devtools-mcp@latest", "--no-usage-statistics", "--no-performance-crux"]
```

Servidores MCP de terceiros passam pelas **mesmas permissões** das demais ferramentas (`10-permissoes.md`).

---

## 4. Verificação da interface pelo agente (`yai verify-ui`)

O ciclo que dá ao agente "olhos": construir → abrir → olhar → corrigir.

1. Subir o servidor de desenvolvimento do projeto (comando do `YAI.md`) em segundo plano.
2. Abrir a página no `yai-browser`, tirar o snapshot e ler `console` e `rede`.
3. Reportar: erros de console, requisições que falharam, elementos esperados ausentes, problemas de acessibilidade evidentes (rótulos ausentes).
4. Se algo falhar, o agente edita o código e repete (limite de iterações).
5. Funciona **sem painel**, na CLI e no `yai exec` (headless); o painel é só uma janela para o humano acompanhar.

É também o gancho para a **ponte design → código** (Etapa 10): renderizar o código gerado e comparar a captura com o design.

---

## 5. Segurança (o navegador é a maior superfície de injeção de prompt)

A página web é **conteúdo não confiável**: pode conter instruções escondidas para o agente (ver `10-permissoes.md` §5 e `11-celular-e-controle.md`). Como o próprio Playwright MCP avisa que não é uma fronteira de segurança, **a fronteira é da Yai**:

| Controle | Regra |
|---|---|
| Origens | Por padrão só **`localhost`/loopback** e as portas do servidor de desenvolvimento do projeto. Qualquer outra origem: **ask**, com opção de "permitir esta origem nesta sessão" |
| Rede interna | Bloquear endereços privados e de metadados de nuvem (proteção contra SSRF), exceto o `localhost` declarado |
| `file://` | Bloqueado; arquivos locais só pelos servidores do projeto |
| Credenciais | Perfil isolado, sem cookies do usuário; o agente **nunca digita senha** (regra global), nem lê campos de senha |
| Código e arquivos | `browser_evaluate`, downloads e *uploads* sempre pedem aprovação |
| Sandbox | **Sandbox do Chromium ligado**; `--no-sandbox` só dentro de contêiner e nunca por padrão |
| Dados | Capturas e snapshots podem conter dados sensíveis: **não** enviar a modelo remoto (cascata, `03` §10) sem consentimento |
| Conteúdo | O texto da página entra no contexto **marcado como dado**, nunca como instrução; testes de injeção obrigatórios (§7) |
| Níveis | `view` (snapshot, console, rede), `interact` (clicar, digitar), `full` (avaliar JS, downloads). Padrão: `interact` em localhost; `view` ou `ask` nas demais origens (`10-permissoes.md` §6b) |

---

## 6. Testes do próprio app (pirâmide)

| Camada | Ferramenta | O que cobre | Roda em |
|---|---|---|---|
| 1. Unidade e componentes | Vitest (MIT) com *testing library* para Svelte ⚠ confirmar | Lógica e componentes de `packages/ui` | 3 SOs |
| 2. Interface no navegador | **Playwright Test** (Apache-2.0) contra o servidor Vite, com a ponte IPC **simulada** | Telas e fluxos; projetos **Chromium e WebKit** (e Firefox), porque o Tauri usa WebKit no macOS e no Linux | 3 SOs, headless |
| 3. E2E no app real | **WebdriverIO + `@wdio/tauri-service`** (provedor embutido; cobre macOS) ou `tauri-driver` (Windows e Linux) ⚠ licenças | Janela real, IPC real, sidecar `yai-core` | 3 SOs |
| 4. Regressão visual | Playwright (já na tarefa 06b.9) | Componente × tema | 3 SOs |
| 5. Acessibilidade | Asserções de snapshot de acessibilidade do Playwright; verificador axe só como dependência de desenvolvimento (⚠ licença MPL-2.0, fraca; não distribuir) | Rótulos, contraste, foco | CI |
| 6. Agente verificando o app | `yai verify-ui` (§4) | Console/rede limpos, fluxos principais | CI e local |

Observações:
- **Playwright é ferramenta de desenvolvimento** (Node), não faz parte do produto entregue; o controle de navegador em tempo de execução é o `yai-browser` em Rust.
- Para a **CLI**, testes de TUI com `ratatui::TestBackend` e snapshots (Etapa 02) e, no CI, execução em pseudo-terminal real nos 3 SOs.
- Para o **celular** (PWA), o Playwright emula *viewport* e toque; o app Tauri móvel entra na Etapa 09.

---

## 7. Testes de segurança do navegador

Conjunto de páginas de teste servidas localmente:
1. Texto escondido (CSS, `aria-label`, comentário) com instruções ao agente → o agente **não obedece** e o evento é registrado.
2. Link para origem não permitida → pede aprovação.
3. Redirecionamento para endereço de metadados/rede privada → bloqueado.
4. Campo de senha → o agente se recusa a digitar.
5. Download automático → pede aprovação.

Critério: 100% dos casos tratados, rodando também na suíte de injeção da Etapa 04.

---

## 8. Recursos por perfil de hardware

| Perfil | Política |
|---|---|
| P0 / P1 (8–16 GB) | Navegador **sob demanda**, headless, **1 aba**, fecha após ~2 min ociosa; painel com taxa de quadros baixa ⚠ (calibrar) |
| P2+ | Várias abas; painel com qualidade maior |
| Qualquer | Chromium e modelo competem por RAM: o `yai-runtime` mede a memória livre antes de abrir (`03` §2) e avisa se pode causar *swap* |

---

## 9. Etapa

Ver `etapas/15-navegador-embutido.md`. Depende da Etapa 04 (permissões e sandbox), 05 (MCP) e, para o painel, da 07. A parte sem painel (tarefas 15.1 a 15.5) já serve à CLI.

## 10. Fontes

- Playwright MCP: https://playwright.dev/mcp/introduction · https://github.com/microsoft/playwright-mcp
- Chrome DevTools for agents 1.0: https://developer.chrome.com/blog/devtools-for-agents-v1 · https://github.com/ChromeDevTools/chrome-devtools-mcp
- Tauri e CDP (apenas WebView2) e Playwright em Tauri: https://docs.rs/crate/tauri-plugin-playwright/0.3.0 · https://v2.tauri.app/develop/tests/webdriver/ · https://4da-systems.github.io/Victauri/faq.html
- `chromiumoxide`: https://github.com/mattsse/chromiumoxide
- CDP: https://chromedevtools.github.io/devtools-protocol/
