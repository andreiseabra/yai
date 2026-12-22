---
name: criar-skill
description: Cria uma skill nova no padrão Agent Skills (pasta com SKILL.md). Use quando pedirem para ensinar um procedimento reutilizável ao agente.
---

# Criar skill

1. Descubra, se não foi dito: o que a skill faz, quando usar e os passos.
2. Crie a pasta `skills/<nome>/` no projeto, a menos que peçam outro lugar. O nome tem só letras minúsculas, números e hífens, igual ao da pasta.
3. Grave `skills/<nome>/SKILL.md` exatamente assim:

```
---
name: <nome>
description: <o que faz e quando usar, em uma linha>
---

# <nome>

<passos curtos e verificáveis>
```

4. Mantenha abaixo de 500 linhas. Detalhes longos vão em `references/`.
5. Diga ao usuário como instalar: `yai skills add skills/<nome>`.
