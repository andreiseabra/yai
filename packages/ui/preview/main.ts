import { mount } from "svelte";
import "../src/fonts.css";
import "../src/tokens.css";
import "../src/app.css";
import Catalog from "./Catalog.svelte";
import Editor from "./Editor.svelte";
import Home from "./Home.svelte";

const target = document.getElementById("app");
// `?catalogo` shows the components, `?editor` the code editor; `?tema=light` switches the theme.
const query = new URLSearchParams(location.search);
if (query.get("tema") === "light") document.documentElement.dataset.theme = "light";
if (target) mount(query.has("catalogo") ? Catalog : query.has("editor") ? Editor : Home, { target });
