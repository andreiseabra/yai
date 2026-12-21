# Etapa 12 — Visão, OCR e imagem

**Objetivo:** anexar e entender imagens, extrair texto de capturas e documentos, gerar SVG e, quando o hardware permitir, imagens por difusão.

**Depende de:** Etapa 06.

**Ler antes:** `docs/plano/06-multimodal.md` §2–§3; `docs/plano/02-modelos.md` §5 e §7.

**Fora do escopo:** edição de imagens por difusão (*inpainting*).

## Tarefas

| ID | Tarefa | Critério de aceite |
|---|---|---|
| 12.1 | Imagens no chat (CLI: `@imagem.png` e colar; app: arrastar) usando o LLM multimodal do perfil; redimensionamento e recorte automáticos | Explicar um print de erro corretamente em 9/10 casos (P2) |
| 12.2 | OCR leve com PP-OCR (ONNX via `ort`) | Texto de 20 screenshots de UI com CER < 3% |
| 12.3 | (Opcional por perfil) PaddleOCR-VL para documentos complexos | Tabelas de 5 PDFs extraídas corretamente |
| 12.4 | Geração de SVG pelo LLM + biblioteca de ícones embutida com licença permissiva | Ícones e ilustrações simples inseridos no projeto ou no editor de design |
| 12.5 | `stable-diffusion.cpp` (`diffusion-rs`) com Z-Image-Turbo / FLUX.1 schnell, revezando memória com o LLM; ferramenta `generate_image` | Gerar 512×512 numa GPU de 8 GB sem estourar a memória |

## Prompt para o Claude Code

```text
Leia o CLAUDE.md, docs/plano/06-multimodal.md §2–§3 e docs/plano/etapas/12-visao-ocr-imagem.md.
Implemente a Etapa 12 tarefa por tarefa (12.1 → 12.5). Prefira a solução mais simples:
use o LLM multimodal já carregado antes de adicionar outro modelo, e SVG antes de difusão.
Confira a licença de cada modelo (só permissivas) e registre-a em profiles.toml.
```
