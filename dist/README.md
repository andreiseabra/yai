# Distribuição

`.github/workflows/release.yml` gera os binários (Linux x64/ARM64, macOS ARM64, Windows x64/ARM64), testa os instaladores em máquinas limpas do CI e, numa tag `v*`, cria um **rascunho** de release assinado.

## Uma vez: a chave de assinatura

Feito por quem mantém o projeto; a chave privada nunca entra no repositório.

```bash
minisign -G -p resources/release.pub -s ~/yai-release.key
```

Depois:

1. Commit de `resources/release.pub` (é a parte pública).
2. No GitHub, em *Settings → Environments*, crie o ambiente `release`, restrito a tags `v*` e com aprovação obrigatória. Segredos **desse ambiente**: `MINISIGN_SECRET_KEY` (o conteúdo de `~/yai-release.key`) e `MINISIGN_PASSWORD`.
3. Guarde a chave fora do computador também. Se ela se perder, as cópias instaladas não aceitam mais atualizações.

## A cada versão

1. Ajuste `version` em `Cargo.toml`, rode `cargo check` e faça o commit.
2. `git tag v0.2.0` e `git push origin v0.2.0`.
3. Revise o rascunho no GitHub e publique.
4. Gerenciadores de pacotes, com os manifestos anexados ao release:
   - Homebrew: `yai.rb` num repositório `homebrew-tap`;
   - Scoop: `yai.json` num *bucket*;
   - winget: os três `AndreiSeabra.Yai*.yaml` num pull request em `microsoft/winget-pkgs`.

`yai update` confere a assinatura (minisign). Os scripts de instalação conferem o SHA-256 baixado por HTTPS.

## App desktop

```bash
(cd packages/ui && pnpm install --frozen-lockfile)
(cd apps/desktop && pnpm install --frozen-lockfile && pnpm tauri build)
```

Precisa de Python 3 (gera os avisos de terceiros). Os pacotes saem em `target/release/bundle/`:

| SO | Pacotes |
|---|---|
| macOS | `.app` e `.dmg`, assinatura ad-hoc (`signingIdentity: "-"`), sem notarização |
| Windows | instalador NSIS (`.exe`, por usuário), sem assinatura |
| Linux | `.deb` e `.rpm`; AppImage só com `pnpm tauri build --bundles appimage` |

O `yai-server` vai ao lado do executável do app e `THIRD-PARTY-LICENSES.txt` vai junto como recurso. O `llama-server` e os modelos **não** vão no pacote: o app os baixa quando o usuário pede. As configurações de empacotamento ficam em `apps/desktop/src-tauri/tauri.bundle.conf.json`, aplicadas por `apps/desktop/scripts/tauri.mjs`.

O workflow `installers.yml` (manual, ou em tag `v*`) gera os pacotes nos três SOs, instala, roda `dist/smoke_desktop.py` e guarda os arquivos como artefatos da execução. Não publica release.

### Abrir um pacote sem assinatura

- macOS: se o `.dmg` veio da internet, o Gatekeeper bloqueia. Em *Ajustes do Sistema → Privacidade e Segurança*, use *Abrir Mesmo Assim*. Um build feito na própria máquina abre direto.
- Windows: o SmartScreen avisa; *Mais informações → Executar assim mesmo*.

### Licenças do que os pacotes levam

- **AppImage**: copia para dentro do arquivo as bibliotecas do sistema (WebKitGTK, GTK e outras, **LGPL**), contra a regra 1 do `CLAUDE.md`. Por isso fica fora do build padrão; não publique sem decidir isso. `.deb` e `.rpm` só declaram dependências.
- **Windows**: o WebView2 não é baixado nem embutido (`webviewInstallMode: skip`); Windows 11 e o 10 atualizado já o têm. O NSIS é zlib; o `.msi` fica de fora porque o WiX (MS-RL) põe código próprio no instalador, fora da regra de licenças.
- **Ferramentas baixadas pelo Tauri na hora do build** (nunca na instalação): NSIS e seus plugins, linuxdeploy e o runtime do AppImage. O `.dmg` usa `hdiutil` do sistema.

### Assinatura (quem mantém o projeto)

Nada disso está configurado; nenhuma chave foi criada.

- macOS: conta Apple Developer, certificado *Developer ID Application*, segredos `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` e os de notarização (`APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`), num ambiente protegido do GitHub.
- Windows: certificado de assinatura de código e `bundle.windows.signCommand`.

### Atualização automática

Desligada: o `tauri-plugin-updater` só aceita atualização assinada, e não há chave. Para ligar:

1. `pnpm tauri signer generate -w ~/yai-updater.key` e guardar a chave privada fora do repositório.
2. Adicionar `tauri-plugin-updater` (conferir as licenças com `cargo deny`), `plugins.updater` com a chave **pública** e o endereço do `latest.json`, e `bundle.createUpdaterArtifacts`.
3. Segredos `TAURI_SIGNING_PRIVATE_KEY` e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` no ambiente protegido; publicar o `latest.json` junto do release.
4. A busca por versão nova tem de ser um botão: nada sai da máquina sem o usuário pedir (regra 6).
