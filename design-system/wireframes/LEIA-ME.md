# Wireframes

| Tela | Superfície | Arquivo |
|---|---|---|
| Início (sessão nova) | desktop | [`Home.svelte`](../../packages/ui/preview/Home.svelte) |

A estrutura vem do wireframe do autor no Figma; a aparência, dos tokens. A página é uma
referência com dados de exemplo (nada nela age). Para ver:

```bash
pnpm -C packages/ui install
pnpm -C packages/ui dev
```

e abrir http://127.0.0.1:4173.

## Medidas

O wireframe está em 2x. As medidas foram divididas por 2 e ajustadas à grade de 4 px.

| Item | Wireframe (1x) | Design system |
|---|---|---|
| Barra de título | 37 | 40 |
| Trilho de ícones | 37 | 48 (botões de 32, ícones de 20) |
| Barra lateral | 230 | 240 |
| Itens da barra | 16 px | 13 px, altura mínima 32 |
| Rótulos (Fixados, Recentes) | 14 px | 12 px, cor secundária |
| Nome "Yai" | 24 px | 22 px semibold |
| Saudação | Newsreader 32 | Newsreader 32 (`font.size.display`) |
| Caixa de mensagem | 370 de largura | até 640, texto de 16 px |
| Modelo, modo | 10 px | 13 px |
