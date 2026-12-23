import { visible } from "../approval";
import { type Lang, messages } from "../i18n";
import type { Summary } from "../summary";

type State = "running" | "done" | "failed";

// Running, done, and what was tried.
const verbs: Record<Lang, Record<string, [string, string, string]>> = {
  "pt-BR": {
    read_file: ["Lendo", "Leu", "Ler"],
    list_dir: ["Listando", "Listou", "Listar"],
    glob: ["Procurando arquivos", "Procurou arquivos", "Procurar arquivos"],
    grep: ["Buscando", "Buscou", "Buscar"],
    write_file: ["Gravando", "Gravou", "Gravar"],
    edit_file: ["Editando", "Editou", "Editar"],
    run_command: ["Executando", "Executou", "Executar"],
    todo_write: ["Atualizando as tarefas", "Atualizou as tarefas", "Atualizar as tarefas"],
    ask_user: ["Perguntando", "Perguntou", "Perguntar"],
  },
  en: {
    read_file: ["Reading", "Read", "Read"],
    list_dir: ["Listing", "Listed", "List"],
    glob: ["Finding files", "Found files", "Find files"],
    grep: ["Searching", "Searched", "Search"],
    write_file: ["Writing", "Wrote", "Write"],
    edit_file: ["Editing", "Edited", "Edit"],
    run_command: ["Running", "Ran", "Run"],
    todo_write: ["Updating the tasks", "Updated the tasks", "Update the tasks"],
    ask_user: ["Asking", "Asked", "Ask"],
  },
};

/** The line of a step: what it does, on what. */
export function step(lang: Lang, name: string, { command, target }: Summary, state: State): string {
  const at = { running: 0, done: 1, failed: 2 }[state];
  const known = Object.hasOwn(verbs[lang], name) ? verbs[lang][name] : undefined;
  const verb = known?.[at] ?? `${messages[lang].usingTool} ${visible(name)}`;
  const on = command?.split("\n", 1)[0] ?? target;
  return on && name !== "todo_write" ? `${verb} ${on}` : verb;
}
