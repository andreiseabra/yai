import { mount } from "svelte";
import "../src/fonts.css";
import "../src/tokens.css";
import "../src/app.css";
import Catalog from "./Catalog.svelte";
import Home from "./Home.svelte";
import { Agent, type AgentIO } from "../src/agent/controller.svelte";
import QuestionCard from "../src/components/QuestionCard.svelte";
import { sampleExtensions, sampleModels, sampleOnboarding } from "./settingsSample";
import { demo } from "./demo";

const target = document.getElementById("app");
// `?catalogo` shows the components; `?ajustes` gives the settings gear sample data;
// `?guia` shows the first-run guide; `?demo` the app with made-up sessions, folders and models;
// `?pergunta` a question card as it appears in the app, and `?resposta` the whole screen
// with one, for the interaction tests; `?tema=light` switches the theme.
const query = new URLSearchParams(location.search);
if (query.get("tema") === "light") document.documentElement.dataset.theme = "light";
if (target && query.has("catalogo")) mount(Catalog, { target });
else if (target && query.has("pergunta")) {
  const options = [{ label: "Sopa" }, { label: "Bowl" }];
  const question = { id: "q", header: "Jantar", question: "O que jantar?", kind: "choice" as const, multi_select: false, allow_other: true, options };
  mount(QuestionCard, {
    target,
    props: { autofocus: true, questions: [question], onanswer: (answers) => (document.title = JSON.stringify(answers)) },
  });
} else if (target && query.has("resposta")) {
  // Answering is all this one is asked to do; a suggestion follows.
  const agent: Agent = new Agent({ answer: async () => void (agent.suggestion = "Adicione testes") } as Partial<AgentIO> as AgentIO);
  agent.current = "s";
  agent.chat.question = {
    question_id: "q",
    questions: [{ id: "a", header: "Jantar", question: "O que jantar?", kind: "choice", multi_select: false, allow_other: true, options: [{ label: "Sopa" }, { label: "Bowl" }] }],
  };
  mount(Home, { target, props: { live: true, ready: true, agent } });
} else if (target && query.has("demo")) {
  mount(Home, { target, props: demo() });
} else if (target && query.has("guia")) {
  const onboarding = sampleOnboarding();
  void onboarding.start();
  mount(Home, { target, props: { onboarding, models: onboarding.models } });
} else if (target)
  mount(Home, {
    target,
    props: query.has("ajustes") ? { models: sampleModels(), extensions: sampleExtensions() } : {},
  });
