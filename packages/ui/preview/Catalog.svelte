<!-- Every base component, to look at and try. Sample texts, pt-BR only. -->
<script lang="ts">
  import { Popover } from "bits-ui";
  import ApprovalCard from "../src/components/ApprovalCard.svelte";
  import BrowserPanel from "../src/components/BrowserPanel.svelte";
  import ChatMessage from "../src/components/ChatMessage.svelte";
  import CodeBlock from "../src/components/CodeBlock.svelte";
  import CommandPalette from "../src/components/CommandPalette.svelte";
  import Composer from "../src/components/Composer.svelte";
  import ModeSelector from "../src/components/ModeSelector.svelte";
  import ModelMenu from "../src/components/ModelMenu.svelte";
  import { sampleModels } from "./settingsSample";
  import QuestionCard from "../src/components/QuestionCard.svelte";
  import SplitPane from "../src/components/SplitPane.svelte";
  import StatusBar from "../src/components/StatusBar.svelte";
  import TabBar from "../src/components/TabBar.svelte";
  import TerminalPanel from "../src/components/TerminalPanel.svelte";
  import TodoList from "../src/components/TodoList.svelte";
  import ToolCallCard from "../src/components/ToolCallCard.svelte";
  import TreeView from "../src/components/TreeView.svelte";
  import DiffView from "../src/components/DiffView.svelte";
  import Avatar from "../src/components/Avatar.svelte";
  import Badge from "../src/components/Badge.svelte";
  import Button from "../src/components/Button.svelte";
  import Checkbox from "../src/components/Checkbox.svelte";
  import Dialog from "../src/components/Dialog.svelte";
  import EmptyState from "../src/components/EmptyState.svelte";
  import Field from "../src/components/Field.svelte";
  import Kbd from "../src/components/Kbd.svelte";
  import Menu from "../src/components/Menu.svelte";
  import Progress from "../src/components/Progress.svelte";
  import RadioGroup from "../src/components/RadioGroup.svelte";
  import Select from "../src/components/Select.svelte";
  import Skeleton from "../src/components/Skeleton.svelte";
  import Slider from "../src/components/Slider.svelte";
  import Spinner from "../src/components/Spinner.svelte";
  import Switch from "../src/components/Switch.svelte";
  import Tabs from "../src/components/Tabs.svelte";
  import Toast from "../src/components/Toast.svelte";
  import Tooltip from "../src/components/Tooltip.svelte";

  const options = [
    { value: "a", label: "Automático" },
    { value: "m", label: "Manual" },
  ];

  const diff = "@@ -1,3 +1,3 @@\n fn soma(a: u32) -> u32 {\n-    a\n+    a + 1\n }\n";
  const call = { id: "c", name: "edit_file", arguments: { path: "src/soma.rs" } };
  let palette = $state(false);
  let split = $state(false);
  let last = $state("");
</script>

<main class="catalog">
  <section class="specimen">
    <h2>Button</h2>
    <Button variant="primary">Primário</Button>
    <Button>Secundário</Button>
    <Button variant="ghost">Discreto</Button>
    <Button variant="danger">Apagar</Button>
    <Button disabled>Desabilitado</Button>
  </section>
  <section class="specimen">
    <h2>Input e Textarea</h2>
    <Field label="Nome" placeholder="Nome do projeto" />
    <Field label="Pasta" error="Escolha uma pasta" />
    <Field label="Instruções" multiline />
  </section>
  <section class="specimen">
    <h2>Checkbox, Radio e Switch</h2>
    <Checkbox label="Lembrar" checked />
    <RadioGroup label="Modo" {options} value="a" />
    <Switch label="Sugestões" checked />
  </section>
  <section class="specimen">
    <h2>Slider e Progress</h2>
    <Slider label="Temperatura" value={40} />
    <Progress label="Baixando" value={60} />
  </section>
  <section class="specimen">
    <h2>Select e Menu</h2>
    <Select label="Modo" {options} value="a" />
    <Menu label="Opções" items={[{ value: "r", label: "Renomear" }, { value: "x", label: "Exportar (em breve)", disabled: true }]} />
  </section>
  <section class="specimen">
    <h2>Tabs</h2>
    <div>
      <Tabs label="Exibição" tabs={[{ value: "u", label: "Unificado" }, { value: "l", label: "Lado a lado" }]}>
        {#snippet panel(value)}<p class="muted">{value === "u" ? "Uma coluna" : "Duas colunas"}</p>{/snippet}
      </Tabs>
    </div>
  </section>
  <section class="specimen">
    <h2>Tooltip, Popover e Dialog</h2>
    <Tooltip label="Passe o mouse" tip="Uma dica curta" />
    <Popover.Root>
      <Popover.Trigger class="button button-secondary">Detalhes</Popover.Trigger>
      <Popover.Portal>
        <Popover.Content class="popover" sideOffset={8}>Conteúdo livre.</Popover.Content>
      </Popover.Portal>
    </Popover.Root>
    <Dialog trigger="Abrir diálogo" title="Apagar sessão?" description="Não dá para desfazer." close="Cancelar" />
  </section>
  <section class="specimen">
    <h2>Toast, Badge e Avatar</h2>
    <Toast message="Salvo" tone="success" />
    <Toast message="Falhou ao salvar" tone="danger" />
    <Badge label="local" />
    <Badge label="pronto" tone="success" />
    <Avatar name="Andrei Seabra" />
  </section>
  <section class="specimen">
    <h2>Spinner, Skeleton e Kbd</h2>
    <Spinner label="Carregando" />
    <Skeleton />
    <Skeleton />
    <Kbd keys="Shift+Tab" />
  </section>
  <section class="specimen">
    <h2>EmptyState</h2>
    <div><EmptyState title="Nenhuma sessão" text="As conversas aparecem aqui." /></div>
  </section>
  <section class="specimen wide">
    <h2>ApprovalCard</h2>
    <ApprovalCard
      request={{ id: "1", call: { id: "s", name: "shell", arguments: { command: "npm test" } }, summary: "Rodar a suíte de testes", allow_always_pattern: "npm test *" }}
      ondecide={(decision) => (last = JSON.stringify(decision))}
    />
    <p class="muted">{last}</p>
  </section>
  <section class="specimen wide">
    <h2>QuestionCard</h2>
    <QuestionCard
      questions={[
        { id: "q1", header: "Jantar", question: "Clima do jantar de hoje?", kind: "choice", multi_select: false, allow_other: true, options: [{ label: "Sopa", description: "aconchegante" }, { label: "Bowl" }] },
        { id: "q2", header: "Extras", question: "O que mais?", kind: "choice", multi_select: true, allow_other: true, options: [{ label: "Pão" }, { label: "Salada" }] },
      ]}
      onanswer={(answers) => (last = JSON.stringify(answers))}
    />
  </section>
  <section class="specimen wide">
    <h2>ToolCallCard e DiffView</h2>
    <ToolCallCard {call} result={{ call_id: "c", content: "ok", is_error: false, diff }} />
    <Switch label="Lado a lado" bind:checked={split} />
    <div><DiffView {diff} {split} /></div>
  </section>
  <section class="specimen wide">
    <h2>ChatMessage, TodoList, ModeSelector e ModelMenu</h2>
    <ChatMessage from="user">Some um ao resultado.</ChatMessage>
    <ChatMessage from="agent">Pronto, alterei src/soma.rs.</ChatMessage>
    <TodoList items={[{ text: "Ler o arquivo", status: "done" }, { text: "Editar", status: "running" }, { text: "Testar", status: "pending" }]} />
    <ModeSelector />
    <ModelMenu name="Tucano" models={sampleModels()} />
  </section>
  <section class="specimen wide">
    <h2>CodeBlock, TerminalPanel e SuggestionGhost</h2>
    <CodeBlock language="rust" code={"fn main() {}"} />
    <TerminalPanel output={"$ cargo test\ntest result: ok"} />
    <div><Composer suggestion="Adicione testes para soma" /></div>
  </section>
  <section class="specimen wide">
    <h2>SplitPane, TreeView, TabBar e StatusBar</h2>
    <TabBar tabs={[{ id: "a", name: "soma.rs", unsaved: true }, { id: "b", name: "main.rs" }]} current="a" />
    <div>
      <SplitPane>
        {#snippet first()}<TreeView nodes={[{ id: "src", name: "src", children: [{ id: "a", name: "soma.rs" }, { id: "b", name: "main.rs" }] }]} open={["src"]} current="a" />{/snippet}
        {#snippet second()}<p class="muted">Editor</p>{/snippet}
      </SplitPane>
    </div>
    <div><StatusBar items={["main", "Rust", "UTF-8"]} /></div>
  </section>
  <section class="specimen wide">
    <h2>BrowserPanel e CommandPalette</h2>
    <div><BrowserPanel url="http://localhost:5173" log={["[erro] falha ao carregar /api"]} /></div>
    <Button onclick={() => (palette = true)}>Abrir paleta</Button>
    <CommandPalette bind:open={palette} commands={[{ id: "new", label: "Nova sessão" }, { id: "theme", label: "Trocar tema" }]} />
  </section>
</main>
