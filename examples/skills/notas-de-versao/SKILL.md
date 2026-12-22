---
name: notas-de-versao
description: Escreve as notas de versão a partir dos commits desde a última tag. Use ao preparar um lançamento.
---

# Notas de versão

1. Ache a última tag com `git describe --tags --abbrev=0`; sem tag, use todo o histórico.
2. Liste os commits com `git log --oneline <tag>..HEAD`.
3. Agrupe em Novidades, Correções e Outros, em frases para quem usa o programa. Omita o que não muda o uso.
4. Não invente mudanças que os commits não mostram.
