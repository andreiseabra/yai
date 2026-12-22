---
name: arquitetura-de-software
description: Desenha ou revisa a arquitetura de um sistema, com diagramas C4, decisões em ADR e trade-offs. Use ao decidir estrutura, tecnologias ou limites entre módulos.
---

# Arquitetura de software

1. Leia o que já existe (README, manifestos, pastas principais) antes de propor.
2. Anote requisitos e restrições. O que não der para descobrir e mudar a resposta, pergunte com `ask_user`.
3. Escreva o documento (padrão: `docs/arquitetura.md`) com:
   - **Contexto**: o problema e quem usa.
   - **Componentes** (C4, níveis de contexto e contêiner), em texto ou Mermaid.
   - **Decisões** no formato ADR: título, contexto, decisão, alternativas descartadas, consequências.
   - **Riscos** e como verificar cada um.
4. Prefira a solução mais simples que atende. Não invente requisitos.
