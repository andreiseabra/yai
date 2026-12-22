<!-- Every base component, to look at and try. Sample texts, pt-BR only. -->
<script lang="ts">
  import { Popover } from "bits-ui";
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
</main>
