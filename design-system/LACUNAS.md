# Lacunas do design system

O que o wireframe e `docs/plano/14` não definem. Até a definição, vale o provisório.

- **Glifos**: o teste de cobertura com `fonttools` (`14` §2.6) ainda não foi feito.
- **Componentes**: os da tela inicial e os base de `13` §3.2, com aparência provisória (não
  desenhada). Os de estrutura e do agente também existem, sem
  desenho (os de celular ficam para a etapa 09). Faltam o catálogo publicado (06b.8; hoje há uma
  página em `/?catalogo`) e a regressão visual (06b.9).
- **Créditos dos ícones**: os avisos do Lucide (ISC) e do vscicons (MIT) estão ao lado dos
  arquivos; o app precisa levá-los no pacote e na tela de créditos (etapa 07).
- **Leitor de tela e alto contraste**: não testados com as ferramentas reais.
- **Telas não desenhadas**: conversa, diffs, aprovações, perguntas, painéis direito e de
  tarefas, configurações, Design, Imagens e 3D.
- **Estados não desenhados**: vazio, carregando, erro, desabilitado.
- **Tema claro**: o wireframe é só escuro; o claro segue o mapa de `14` §1.4, com
  `brand.800` e `green.800` para manter 4,5:1 sobre as superfícies.
- **Cores provisórias**: erro e sucesso; faltam as de modo do agente, diff e sintaxe.
- **Movimento, sombras**: sem tokens ainda.
- **Janela estreita**: abaixo de ~700 px falta decidir se a barra lateral recolhe sozinha.
