# Lacunas do design system

O que o wireframe e `docs/plano/14` não definem. Até a definição, vale o provisório.

- **Glifos**: o teste de cobertura com `fonttools` (`14` §2.6) ainda não foi feito.
- **Componentes**: os da tela inicial e os base de `13` §3.2, com aparência provisória (não
  desenhada). Os de estrutura e do agente também existem, sem
  desenho (os de celular ficam para a etapa 09). O catálogo
  é o site estático que o job `ui` gera e anexa à execução; não está numa URL pública. A
  regressão visual compara só no Linux do CI.
- **Créditos dos ícones**: os avisos do Lucide (ISC) e do vscicons (MIT) estão ao lado dos
  arquivos; o app precisa levá-los no pacote e na tela de créditos (etapa 07).
- **Leitor de tela e alto contraste**: não testados com as ferramentas reais.
- **Telas não desenhadas**: conversa, diffs, aprovações, perguntas, painéis direito e de
  tarefas, configurações, Design, Imagens e 3D.
- **Estados não desenhados**: vazio, carregando, erro, desabilitado.
- **Tema claro**: o wireframe é só escuro; o claro segue o mapa de `14` §1.4, com
  `brand.800` e `green.800` para manter 4,5:1 sobre as superfícies.
- **Cores provisórias**: erro e sucesso; faltam as de modo do agente, diff e sintaxe. O editor
  realça o código com os tokens que já existem (destaque, sucesso, apagado), até haver os de sintaxe.
- **Sair pelo Dock, encerrar sessão ou desligar (macOS)**: não perguntam pelas alterações não salvas:
  o Tauri não entrega esse pedido ao app. O Cmd+Q e o item Sair do menu perguntam.
- **Editor**: a busca na pasta, a tela sem pasta aberta e as perguntas de alterações não salvas
  não foram desenhadas.
- **Movimento, sombras**: sem tokens ainda.
- **Janela estreita**: abaixo de ~700 px falta decidir se a barra lateral recolhe sozinha.
- **Terminal**: faltam os tokens das 16 cores ANSI. Vermelho, verde e amarelo usam os de erro,
  sucesso e destaque; azul, magenta e ciano são os padrões do xterm.js, com contraste mínimo 4,5:1.
  O aviso de fim do processo e a tela sem pasta aberta não foram desenhados. O terminal do painel
  inferior do editor continua desabilitado no app. Créditos do xterm.js (MIT) entram com os demais.
- **Conversa no app (07.5)**: não desenhada. Texto do modelo sem Markdown; lista de tarefas,
  aprovação e pergunta ficam presas acima da caixa; o aviso de Acesso total é só texto na cor de
  erro (falta a faixa vermelha desenhada, `10` §2).
- **Configurações: modelos e auditoria (07.6)**: não desenhadas. Entram pela engrenagem da barra
  lateral de ícones ou pelo nome do modelo na caixa de mensagem; são abas com cartões. O modelo
  escolhido é lembrado. Faltam: apagar e importar modelo (só na CLI) e a tela de
  licenças e créditos. Para ver com dados de exemplo: `pnpm -C packages/ui dev` e `/?ajustes`.
- **Configurações: skills, agentes, MCP e hooks (07.7)**: não desenhadas. Abas na mesma tela, com
  cartões; a revisão de uma skill ocupa a aba até instalar ou cancelar; o aceite de hook ou
  servidor do projeto e a remoção usam o diálogo. Não há botão de ligar/desligar: a Yai não tem
  isso. Só na CLI: criar skill, agente ou servidor MCP, adicionar servidor MCP, instalar de um
  endereço git, e aceitar servidor com variáveis, cabeçalhos ou chaves no endereço. Dados de
  exemplo em `/?ajustes`.
- **Primeiros passos (07.8)**: não desenhados. Quatro passos na área central (boas-vindas com a
  logo e o idioma, máquina e modelo, downloads, passeio em texto), com os componentes existentes.
  O tamanho da logo é provisório (três vezes `--space-8`). Abrem sozinhos até serem concluídos ou
  pulados (`[app] onboarded` no `config.toml` do usuário) e voltam por Configurações. Dados de
  exemplo em `/?guia`. A meta de 10 minutos até o primeiro resultado não foi cronometrada com uma
  pessoa nova.
- **Textos sem tradução**: as mensagens de erro que vêm do núcleo e do servidor (falha ao carregar
  o modelo ou ao baixar, detalhe do selo de estado) continuam em inglês. O item Sair do menu do
  macOS só troca de idioma ao reabrir o app.
