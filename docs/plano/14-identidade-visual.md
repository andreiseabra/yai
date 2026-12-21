# 14 — Identidade visual da Yai: paleta e tipografia

Este documento fixa a **paleta de cores** e a **tipografia padrão** da interface da Yai (CLI, app desktop e celular). Ele é a **base inicial** do design system (`13-design-system.md`): serve de fonte para os tokens provisórios da Etapa 02 e da 06b. Se a sua entrega própria em `design-system/` traz valores diferentes, **os seus valores vencem**; este arquivo só preenche o que faltar.

> Escopo: só a interface do app. O editor de design e o agente de design usam os tokens dos projetos dos usuários (`05-design-editor.md`).

---

## 1. Paleta de cores

### 1.1 Princípio

A cor principal vem do pelo da onça-pintada: o **dourado `#F3B84F`**. Os neutros foram gerados em **OKLCH com matiz fixo de 75°** (o mesmo do dourado) e saturação baixa (0,008 a 0,019). O resultado é um branco "marfim" e um preto "marrom-café" que combinam com a marca sem parecerem coloridos. Valores em OKLCH são a fonte da verdade; o hex é derivado.

### 1.2 Cores de marca

| Token | Hex | OKLCH (L, C, h) | Uso |
|---|---|---|---|
| `color.brand.300` | `#FBDD8E` | 0,905 · 0,104 · 89,4 | Hover claro, realces; texto de destaque no tema escuro |
| **`color.brand.500`** | **`#F3B84F`** | 0,818 · 0,138 · 79,0 | Cor principal: botões, foco, ícone |
| `color.brand.600` | `#D98A2B` | 0,7 · 0,141 · 65,6 | Hover/pressed, ilustrações |
| `color.brand.700` | `#8A5F1B` | 0,519 · 0,098 · 74,0 | Texto e links de destaque no tema claro |
| `color.brand.ink` | `#2B1E10` | 0,247 · 0,031 · 67,6 | Texto sobre o dourado; ícone monocromático |
| `color.accent.terra` | `#A8603A` | 0,564 · 0,107 · 47,4 | Secundária decorativa (nariz da onça) |
| `color.accent.forest` | `#347D15` | 0,523 · 0,152 · 138,6 | Opcional: sucesso |

### 1.3 Escala neutra (matiz 75°)

| Token | Hex | Token | Hex |
|---|---|---|---|
| `neutral.0` | `#FDF9F4` | `neutral.600` | `#61594F` |
| `neutral.50` | `#F8F3EC` | `neutral.700` | `#453F35` |
| `neutral.100` | `#F0EAE2` | `neutral.800` | `#2B251E` |
| `neutral.200` | `#E4DDD3` | `neutral.850` | `#1E1A13` |
| `neutral.300` | `#D1C9BF` | `neutral.900` | `#15110C` |
| `neutral.400` | `#ABA398` | `neutral.950` | `#0D0A06` |
| `neutral.500` | `#81796E` | `neutral.1000` | `#060503` |

Branco puxado para o dourado: `neutral.0`. Preto puxado: `neutral.950`.

### 1.4 Mapeamento semântico

| Papel | Tema claro | Tema escuro |
|---|---|---|
| `bg.base` | `neutral.0` `#FDF9F4` | `neutral.950` `#0D0A06` |
| `bg.surface` (painéis) | `neutral.50` `#F8F3EC` | `neutral.900` `#15110C` |
| `bg.raised` (cards, menus) | `neutral.100` `#F0EAE2` | `neutral.850` `#1E1A13` |
| `bg.hover` | `neutral.200` `#E4DDD3` | `neutral.800` `#2B251E` |
| `border.subtle` | `neutral.200` `#E4DDD3` | `neutral.800` `#2B251E` |
| `border.strong` | `neutral.300` `#D1C9BF` | `neutral.700` `#453F35` |
| `text.default` | `neutral.900` `#15110C` | `neutral.100` `#F0EAE2` |
| `text.muted` | `neutral.600` `#61594F` | `neutral.300` `#D1C9BF` |
| `text.subtle` | `neutral.500` `#81796E` | `neutral.400` `#ABA398` |
| `accent.default` | `brand.500` `#F3B84F` | `brand.500` `#F3B84F` |
| `accent.hover` | `brand.600` `#D98A2B` | `brand.300` `#FBDD8E` |
| `text.on-accent` | `brand.ink` `#2B1E10` | `brand.ink` `#2B1E10` |
| `accent.text` / `text.link` | `brand.700` `#8A5F1B` | `brand.300` `#FBDD8E` |

### 1.5 Contraste verificado (WCAG 2.x; AA = 4,5:1 para texto normal)

| Par | Razão | AA |
|---|---|---|
| `text.default` / `bg.base`, claro | 17,9:1 | passa |
| `text.muted` / `bg.base`, claro | 6,6:1 | passa |
| `text.subtle` / `bg.base`, claro | 4,1:1 | **falha** (só texto grande ≥ 18 px, ou troque por `neutral.600`) |
| `text.default` / `bg.base`, escuro | 16,5:1 | passa |
| `text.subtle` / `bg.surface`, escuro | 7,5:1 | passa |
| `text.on-accent` / `accent.default` (botão) | 9,1:1 | passa |
| `brand.700` / `bg.base`, claro | 5,4:1 | passa |
| `brand.500` / `bg.base`, escuro | 11,1:1 | passa |
| `brand.500` / `bg.base`, claro | 1,7:1 | **falha como texto** |

Regras que decorrem da tabela:

1. **Nunca** usar `#F3B84F` como texto ou ícone fino no tema claro. Ali ele é só fundo, com `brand.ink` por cima. Links e destaques em texto usam `brand.700`.
2. `text.subtle` no tema claro não vale para texto pequeno.
3. `brand.600` e `accent.terra` são decorativos (ilustração), não para texto sobre fundo claro.
4. No tema escuro o dourado funciona como texto (10 a 11:1).
5. A tarefa 06b.4 repete estes testes no CI para **todos** os pares declarados.

### 1.6 Tokens DTCG (2025.10) prontos

`design-system/tokens/primitivos/cor.tokens.json` (os valores OKLCH foram calculados a partir dos hex; o hex acompanha como valor de reserva):

```json
{
  "color": {
    "brand": {
      "300": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.905,
            0.104,
            89.4
          ],
          "hex": "#fbdd8e"
        }
      },
      "500": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.818,
            0.138,
            79.0
          ],
          "hex": "#f3b84f"
        }
      },
      "600": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.7,
            0.141,
            65.6
          ],
          "hex": "#d98a2b"
        }
      },
      "700": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.519,
            0.098,
            74.0
          ],
          "hex": "#8a5f1b"
        }
      },
      "ink": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.247,
            0.031,
            67.6
          ],
          "hex": "#2b1e10"
        }
      }
    },
    "accent": {
      "terra": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.564,
            0.107,
            47.4
          ],
          "hex": "#a8603a"
        }
      },
      "forest": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.523,
            0.152,
            138.6
          ],
          "hex": "#347d15"
        }
      }
    },
    "neutral": {
      "0": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.984,
            0.008,
            73.7
          ],
          "hex": "#fdf9f4"
        }
      },
      "50": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.966,
            0.011,
            76.6
          ],
          "hex": "#f8f3ec"
        }
      },
      "100": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.94,
            0.013,
            75.4
          ],
          "hex": "#f0eae2"
        }
      },
      "200": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.9,
            0.016,
            77.1
          ],
          "hex": "#e4ddd3"
        }
      },
      "300": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.84,
            0.016,
            73.7
          ],
          "hex": "#d1c9bf"
        }
      },
      "400": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.719,
            0.018,
            76.1
          ],
          "hex": "#aba398"
        }
      },
      "500": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.58,
            0.019,
            76.0
          ],
          "hex": "#81796e"
        }
      },
      "600": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.469,
            0.019,
            73.5
          ],
          "hex": "#61594f"
        }
      },
      "700": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.371,
            0.018,
            80.6
          ],
          "hex": "#453f35"
        }
      },
      "800": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.269,
            0.015,
            71.4
          ],
          "hex": "#2b251e"
        }
      },
      "850": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.22,
            0.014,
            81.6
          ],
          "hex": "#1e1a13"
        }
      },
      "900": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.181,
            0.012,
            73.1
          ],
          "hex": "#15110c"
        }
      },
      "950": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.147,
            0.011,
            78.4
          ],
          "hex": "#0d0a06"
        }
      },
      "1000": {
        "$type": "color",
        "$value": {
          "colorSpace": "oklch",
          "components": [
            0.115,
            0.008,
            88.3
          ],
          "hex": "#060503"
        }
      }
    }
  }
}
```

`design-system/tokens/semantico/claro.tokens.json`:

```json
{
  "color": {
    "bg": {
      "base": {
        "$type": "color",
        "$value": "{color.neutral.0}"
      },
      "surface": {
        "$type": "color",
        "$value": "{color.neutral.50}"
      },
      "raised": {
        "$type": "color",
        "$value": "{color.neutral.100}"
      },
      "hover": {
        "$type": "color",
        "$value": "{color.neutral.200}"
      }
    },
    "border": {
      "subtle": {
        "$type": "color",
        "$value": "{color.neutral.200}"
      },
      "strong": {
        "$type": "color",
        "$value": "{color.neutral.300}"
      }
    },
    "text": {
      "default": {
        "$type": "color",
        "$value": "{color.neutral.900}"
      },
      "muted": {
        "$type": "color",
        "$value": "{color.neutral.600}"
      },
      "subtle": {
        "$type": "color",
        "$value": "{color.neutral.500}"
      },
      "link": {
        "$type": "color",
        "$value": "{color.brand.700}"
      },
      "on-accent": {
        "$type": "color",
        "$value": "{color.brand.ink}"
      }
    },
    "accent": {
      "default": {
        "$type": "color",
        "$value": "{color.brand.500}"
      },
      "hover": {
        "$type": "color",
        "$value": "{color.brand.600}"
      },
      "text": {
        "$type": "color",
        "$value": "{color.brand.700}"
      }
    }
  }
}
```

`design-system/tokens/semantico/escuro.tokens.json`:

```json
{
  "color": {
    "bg": {
      "base": {
        "$type": "color",
        "$value": "{color.neutral.950}"
      },
      "surface": {
        "$type": "color",
        "$value": "{color.neutral.900}"
      },
      "raised": {
        "$type": "color",
        "$value": "{color.neutral.850}"
      },
      "hover": {
        "$type": "color",
        "$value": "{color.neutral.800}"
      }
    },
    "border": {
      "subtle": {
        "$type": "color",
        "$value": "{color.neutral.800}"
      },
      "strong": {
        "$type": "color",
        "$value": "{color.neutral.700}"
      }
    },
    "text": {
      "default": {
        "$type": "color",
        "$value": "{color.neutral.100}"
      },
      "muted": {
        "$type": "color",
        "$value": "{color.neutral.300}"
      },
      "subtle": {
        "$type": "color",
        "$value": "{color.neutral.400}"
      },
      "link": {
        "$type": "color",
        "$value": "{color.brand.300}"
      },
      "on-accent": {
        "$type": "color",
        "$value": "{color.brand.ink}"
      }
    },
    "accent": {
      "default": {
        "$type": "color",
        "$value": "{color.brand.500}"
      },
      "hover": {
        "$type": "color",
        "$value": "{color.brand.300}"
      },
      "text": {
        "$type": "color",
        "$value": "{color.brand.300}"
      }
    }
  }
}
```

Os tokens de estado (`success`, `warning`, `danger`, `info`), de agente (`mode.*`, `agent.*`), de diff e de sintaxe (`13` §3.1) **não** estão definidos aqui: use os seus, e na falta deles o Claude Code gera provisórios derivados desta paleta, mantendo o contraste AA e registrando em `LACUNAS.md`. `mode.full-access` deve continuar chamativo (`10-permissoes.md` §2).

---

## 2. Tipografia

### 2.1 O que Claude, Codex e Grok usam

| App | Tipografia da interface | Licença / acesso | Observação |
|---|---|---|---|
| **Claude** (Desktop e web) | **Anthropic Sans** (interface e corpo) e **Anthropic Serif** (títulos e saudações); mono própria | Famílias **sob medida, proprietárias**, não disponíveis para uso | Até 2025 a marca usava Styrene (Commercial Type) e Tiempos (Klim), ambas pagas. O CSS atual do claude.ai e do anthropic.com declara `anthropicSans` e `anthropicSerif` |
| **Codex** (OpenAI) | **OpenAI Sans**, fonte própria criada com a ABC Dinamo; código em monoespaçada | **Proprietária**, sem download nem licença pública | Antes dela, a marca usava Söhne e Signifier (Klim). ⚠ Não encontrei fonte primária que confirme a fonte exata dentro do app Codex Desktop; assumi a da marca OpenAI |
| **Grok** (xAI) | **Universal Sans** (variáveis `--font-universal-sans`), pesos 400, 500 e 550, espaçamento entre letras levemente negativo | **Proprietária** | ⚠ Fonte secundária: análises de terceiros de design systems, não documentação oficial da xAI. Essas análises sugerem Inter como substituta; o logotipo inicial usou Josefin Sans |

**Conclusão:** os três usam fontes **próprias e fechadas**. Todos seguem o mesmo desenho: uma sans de proporções neutras e calorosas para a interface, e só a Claude acrescenta uma **serifada** para dar tom editorial. Por isso a Yai monta o equivalente com fontes livres.

### 2.2 Escolha da Yai (todas sob SIL OFL 1.1)

| Papel | Fonte principal | Por quê | Alternativas livres |
|---|---|---|---|
| **Interface e corpo** (sans) | **Geist Sans** (variável) | Neutra, geométrica e nítida em tamanhos pequenos, muito próxima do espírito da Universal Sans (Grok) e boa para interface técnica; mesma família da Geist Mono | **Inter** (a substituta mais citada para Universal Sans e Anthropic Sans); Figtree (⚠), Instrument Sans (⚠) e Plus Jakarta Sans (⚠) se quiser um tom mais arredondado, parecido com a OpenAI Sans |
| **Títulos e saudações** (serifada) | **Newsreader** (variável) | Serifada de leitura, tom editorial caloroso, parecido com o papel da Anthropic Serif | Source Serif 4 (⚠), Literata (⚠), Fraunces (⚠, mais expressiva) |
| **Código e terminal** (mono) | **JetBrains Mono** (variável) | Feita para ler código, alturas generosas, ligaduras opcionais | **Geist Mono**; IBM Plex Mono (⚠) |

Licenças que **verifiquei nesta sessão** nos repositórios oficiais: Geist Sans e Geist Mono (OFL 1.1), Inter (OFL 1.1; declara *Reserved Font Name* "Inter"), Newsreader (OFL 1.1; variável) e JetBrains Mono (OFL 1.1; variável). As marcadas com ⚠ eu conheço como OFL, mas **não conferi o arquivo de licença**: confirme antes de adotar.

**Combinação recomendada para a Yai:** Geist Sans + Newsreader + JetBrains Mono. A serifada fica restrita a títulos grandes, tela de boas-vindas e vazios; o corpo do chat e os controles usam Geist Sans, e todo código usa JetBrains Mono. Variante com menos peças: Geist Sans + Geist Mono (mesma família), trocando só o mono.

### 2.3 Cuidados com a licença OFL

- Pode **embarcar, usar comercialmente e redistribuir** junto do app. Não pode vender a fonte isolada. Inclua o `OFL.txt` de cada família em `design-system/fontes/`.
- Fontes podem ter *Reserved Font Name* (a Inter declara um; a página da Geist não menciona nenhum, ⚠ confirme no `OFL.txt`): se você **modificar** o arquivo (inclusive fazer *subsetting* ou converter com ferramenta que altera glifos), o nome reservado não pode ser mantido. Solução simples: **use os arquivos `.woff2` oficiais sem alterar**.
- Embarque os arquivos **dentro do app** (`@font-face` apontando para recursos locais). **Não** use Google Fonts nem outro CDN: o app é local-first e sem telemetria (`CLAUDE.md`).
- Não baixe pacotes "OpenAI Sans / Anthropic Sans / Universal Sans" de sites de fontes: são cópias não autorizadas e quebram a regra de licenças permissivas.

### 2.4 Escala tipográfica (tokens)

Base de 14 px para a interface densa de ferramenta de desenvolvimento; 16 px para leitura longa no chat.

| Token | Tamanho | Altura de linha | Uso |
|---|---|---|---|
| `font.size.xs` | 12 px | 16 px | Legendas, selos, metadados |
| `font.size.sm` | 13 px | 18 px | Rótulos, itens de lista, texto secundário |
| `font.size.base` | 14 px | 20 px | Interface padrão, tabelas, código |
| `font.size.md` | 16 px | 24 px | Corpo das mensagens do chat |
| `font.size.lg` | 18 px | 26 px | Subtítulos |
| `font.size.xl` | 22 px | 28 px | Títulos de painel (serifada opcional) |
| `font.size.2xl` | 28 px | 34 px | Títulos de tela (serifada) |
| `font.size.3xl` | 36 px | 42 px | Boas-vindas e estados vazios (serifada) |

Pesos: 400 (texto), 500 (rótulos e botões), 600 (ênfase e títulos pequenos). Serifada: 400, com 330 a 400 no título grande se a fonte variável permitir. Espaçamento entre letras: 0 no corpo; −0,01 em (−1%) a partir de 22 px; nunca negativo em mono.

Tokens DTCG (`design-system/tokens/primitivos/tipografia.tokens.json`):

```json
{
  "font": {
    "family": {
      "sans":  { "$type": "fontFamily", "$value": ["Geist", "system-ui", "Segoe UI", "Roboto", "Helvetica", "Arial", "sans-serif"] },
      "serif": { "$type": "fontFamily", "$value": ["Newsreader", "Georgia", "Times New Roman", "serif"] },
      "mono":  { "$type": "fontFamily", "$value": ["JetBrains Mono", "ui-monospace", "SF Mono", "Cascadia Code", "Menlo", "Consolas", "monospace"] }
    },
    "weight": {
      "regular":  { "$type": "fontWeight", "$value": 400 },
      "medium":   { "$type": "fontWeight", "$value": 500 },
      "semibold": { "$type": "fontWeight", "$value": 600 }
    },
    "size": {
      "xs":   { "$type": "dimension", "$value": { "value": 12, "unit": "px" } },
      "sm":   { "$type": "dimension", "$value": { "value": 13, "unit": "px" } },
      "base": { "$type": "dimension", "$value": { "value": 14, "unit": "px" } },
      "md":   { "$type": "dimension", "$value": { "value": 16, "unit": "px" } },
      "lg":   { "$type": "dimension", "$value": { "value": 18, "unit": "px" } },
      "xl":   { "$type": "dimension", "$value": { "value": 22, "unit": "px" } },
      "2xl":  { "$type": "dimension", "$value": { "value": 28, "unit": "px" } },
      "3xl":  { "$type": "dimension", "$value": { "value": 36, "unit": "px" } }
    }
  }
}
```

### 2.5 Onde cada tipografia vale

| Superfície | Regra |
|---|---|
| **App desktop e celular** | Geist Sans na interface; Newsreader só em títulos grandes e boas-vindas; JetBrains Mono em código, caminhos, comandos e diffs. Fontes embarcadas, com *fallback* para as fontes do sistema (cadeias em §2.4) enquanto carregam (`font-display: swap`) |
| **CLI / TUI** | A CLI **não escolhe fonte**: o terminal do usuário decide. A identidade ali vem de **cor e símbolos** (`13` §5.2). Recomende JetBrains Mono ou Geist Mono na documentação, mas nada depende disso |
| **Ícone e logotipo** | O mascote é SVG sem texto. O nome "Yai" em texto usa Geist Sans 600 (ou Newsreader 500, se preferir um logotipo serifado); não distribua como arquivo de fonte |

### 2.6 Português do Brasil

As fontes precisam cobrir `áàâãéêíóôõúüç`, as maiúsculas correspondentes, `ª º`, aspas curvas `“ ” ‘ ’`, travessão `—`, reticências `…` e símbolos de código. A tarefa 06b.1 inclui um **teste automático de cobertura de glifos** (com `fonttools`, ver `etapas/06b-design-system.md`) que falha se faltar algum caractere. Teste também a acentuação em maiúsculas com `line-height` apertado, para que os acentos não sejam cortados.

---

## 3. Entrega e ordem de trabalho

| Quando | O quê |
|---|---|
| Agora | Você mantém ou ajusta esta paleta e tipografia no seu design system e envia os **wireframes** (`13` §3.3) junto do prompt |
| Etapa 02 | Tema provisório da TUI usa só a paleta deste documento (sem fonte, o terminal decide) |
| Etapa 06b | `yai-tokens` lê os tokens de §1.6 e §2.4, gera CSS (`@font-face` incluído), TypeScript e tema da TUI; testes de contraste e de glifos |
| Etapa 07 | App desktop e celular só consomem os tokens gerados |

## 4. Fontes desta pesquisa

- Claude: troca de Styrene/Tiempos para fontes próprias, CSS do claude.ai e do anthropic.com: https://fontalternatives.com/inspiration/anthropic-styrene/ · https://type.today/en/journal/anthropic
- OpenAI Sans (ABC Dinamo), sem download público; antes, Söhne: https://www.designgurus.io/answers/detail/what-font-does-openai-use · https://www.wallpaper.com/tech/openai-has-undergone-its-first-ever-rebrand-giving-fresh-life-to-chatgpt-interactions
- Grok / Universal Sans (fonte secundária, ⚠): https://styles.refero.design/style/bbb993bc-1452-4a22-8cc9-a44b91d79723 · https://kombai.com/gallery/design-systems/grok-kombai/
- Licenças: https://github.com/rsms/inter · https://github.com/vercel/geist-font · https://github.com/productiontype/Newsreader · https://github.com/JetBrains/JetBrainsMono
