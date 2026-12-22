# Tokens provisórios

Base mínima em DTCG (2025.10) a partir de `docs/plano/14-identidade-visual.md`. Os valores da
entrega de design, quando chegarem, vencem estes. Depois de mudar um token:

```bash
cargo xtask tokens
```

Isso regenera `crates/yai-cli/src/tui/palette.rs` e `packages/ui/src/tokens.css`; o teste de
`yai-tokens` falha se um deles divergir ou se um par de texto perder o contraste (4,5:1).
