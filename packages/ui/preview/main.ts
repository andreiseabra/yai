import { mount } from "svelte";
import "../src/fonts.css";
import "../src/tokens.css";
import "../src/app.css";
import Catalog from "./Catalog.svelte";
import Home from "./Home.svelte";
import { sampleExtensions, sampleModels } from "./settingsSample";

const target = document.getElementById("app");
// `?catalogo` shows the components; `?ajustes` gives the settings gear sample data;
// `?tema=light` switches the theme.
const query = new URLSearchParams(location.search);
if (query.get("tema") === "light") document.documentElement.dataset.theme = "light";
if (target && query.has("catalogo")) mount(Catalog, { target });
else if (target)
  mount(Home, {
    target,
    props: query.has("ajustes") ? { models: sampleModels(), extensions: sampleExtensions() } : {},
  });
