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
