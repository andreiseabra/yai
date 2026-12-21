# 18 — Nomes dos modelos na Yai (fauna brasileira)

Cada modelo ganha um **nome de exibição** da Yai, tirado da fauna brasileira, combinando com o mascote. O **identificador real** (por exemplo, `Qwen3.5-4B`) continua existindo internamente e na tela de detalhes. Este documento define os nomes, a regra de exibição e os cuidados de licença.

## 1. Catálogo de nomes

**Agente de código** (a lógica dos nomes: bicho pequeno e ágil para o modelo pequeno, bicho forte e de visão longa para o modelo de raciocínio):

| Nome na Yai | Modelo real (`id` interno) | Camada / perfil | Licença (verificar) |
|---|---|---|---|
| **Beija-flor** | Qwen3.5-4B | Rápido; Padrão no P0 | Apache-2.0 |
| **Quati** | Gemma 4 E4B | Alternativa no P0 | Apache-2.0 |
| **Tucano** | Qwen3.5-9B | Padrão no P1; Rápido no P2+ | Apache-2.0 |
| **Arara** | Gemma 4 12B | Alternativa no P1 | Apache-2.0 |
| **Capivara** | Qwen4-35B-A3B | Padrão no P2 e P3 | Apache-2.0 |
| **Capivara (geração anterior)** | Qwen3.6-35B-A3B | Alternativa no P2 | ⚠ confirmar |
| **Harpia** | Qwen3.6-27B (ou Qwen3.8-27B) | Profundo no P3 | ⚠ / Apache-2.0 |
| **Gavião** | Gemma 4 31B | Alternativa no P3 | Apache-2.0 |
| **Sucuri** | Qwen3-Coder-Next 80B-A3B | Profundo com muita RAM ⚠ | ⚠ confirmar |
| **Harpia (remoto)** | API remota ou servidor próprio (GLM, DeepSeek, Kimi etc.) | Profundo remoto | conforme o modelo |

**Demais funções:**

| Nome na Yai | Modelo real | Função |
|---|---|---|
| **Formiga** | Qwen3-Embedding-0.6B | Busca semântica (opcional) |
| **Abelha** | Qwen3-Reranker-0.6B | Reordenar resultados da busca (P2+) |
| **Coruja** | Whisper (whisper.cpp), Qwen3-ASR ou Parakeet | Reconhecimento de voz; **Coruja Leve** = Whisper small/base |
| **Sabiá** | Kokoro-82M ou Qwen3-TTS | Síntese de voz |
| **Borboleta** | Z-Image-Turbo | Geração de imagem rápida |
| **Vaga-lume** | FLUX.1 schnell | Geração de imagem (alternativa) |
| **Jabuti** | Qwen-Image | Geração de imagem de maior qualidade (P3+) |
| **Pica-pau** | PP-OCR (ONNX) | OCR leve |
| **Pica-pau Visão** | PaddleOCR-VL | OCR com layout |
| **Mão-pelada** | EvoCUA-32B | Controle do computador (Etapa 14) |

O mascote é a onça (Yai); os modelos são os "bichos" do mesmo território.

## 2. Regras de exibição

1. **Interface comum** (barra de status, seletor `/modelo`, mensagens): só o nome da Yai (ex.: "Capivara").
2. **Tela de detalhes ("Sobre este modelo")**: nome da Yai, **modelo base real**, versão, quantização, tamanho em disco, memória, **licença** e link do repositório de origem.
3. **`yai models list`** mostra o nome da Yai; `yai models list --real` mostra os identificadores reais. Os arquivos de configuração e os logs usam o **`id` real**, para depuração e reprodutibilidade.
4. **Nunca** apresentar o modelo como treinado pela Yai ou pelo autor do projeto. O texto padrão da tela de detalhes é "baseado em <modelo>, licença <licença>".
5. **Avisos de licença** (arquivos `LICENSE` e `NOTICE`, créditos) ficam numa tela **Licenças e créditos** acessível no app e em `yai about --licenses`, e vão junto de qualquer distribuição.
6. **Respostas do agente**: se o usuário perguntar "que modelo é você?", a Yai responde com o nome da Yai e o modelo base real, sem inventar origem.

## 3. Configuração

```toml
# profiles.toml (trecho)
[[models]]
id           = "Qwen3.5-4B"          # identificador real, nunca muda
display_name = "Beija-flor"          # nome da Yai
base_model   = "Qwen3.5-4B"
license      = "Apache-2.0"
license_checked = "2026-12-21"
repo         = "Qwen/Qwen3.5-4B-GGUF" # verificar o repositório oficial
tiers        = ["fast", "standard"]

[[models]]
id           = "Qwen4-35B-A3B"
display_name = "Capivara"
base_model   = "Qwen4-35B-A3B"
license      = "Apache-2.0"
tiers        = ["standard"]
```

Os nomes ficam no `profiles.toml`; trocar um nome não exige recompilar. O `/modelo` aceita tanto o nome da Yai quanto a camada (`rapido`, `padrao`, `profundo`).

## 4. Cuidados jurídicos (não sou advogado)

- A licença **Apache-2.0** permite redistribuir e usar comercialmente com outro nome de exibição, desde que você **mantenha a licença e os avisos** e não afirme que o autor original endossa o seu produto. Outras licenças (⚠ as marcadas acima) podem ter condições próprias: leia o texto de cada uma.
- Nomes como "Qwen" e "Gemma" são marcas dos seus titulares: use-os só para **atribuição factual** (no "baseado em…"), nunca como se fossem o nome do seu produto.
- Os nomes da fauna são palavras comuns; antes de lançar, **busque** conflitos com marcas no INPI (e, se for distribuir fora do Brasil, no USPTO/EUIPO) para os que forem virar nomes de produto.
- Pesos de modelo podem ter regras específicas de uso; o `cargo deny` cobre as crates, **não** os pesos: o registro de licença por modelo (`license`, `license_checked`) é a sua proteção.
