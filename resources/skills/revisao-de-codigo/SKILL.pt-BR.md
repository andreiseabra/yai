---
name: revisao-de-codigo
description: Revisa código ou um diff procurando erros, falhas de segurança e casos esquecidos. Use quando pedirem revisão ou antes de considerar uma mudança pronta.
---

# Revisão de código

1. Leia o código inteiro em questão e quem o chama. Não edite nada.
2. Procure, nesta ordem: resultado errado; casos de borda (vazio, zero, limites, erro); segurança (entrada não confiável, segredos, caminhos); falta de teste.
3. Para cada achado: `arquivo:linha`, o cenário que falha e a correção sugerida. Do mais grave ao menos grave.
4. Só relate o que você consegue demonstrar pelo código. Se não houver problema, diga.
