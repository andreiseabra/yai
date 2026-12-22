import { mount } from "svelte";
import "../src/fonts.css";
import "../src/tokens.css";
import "../src/app.css";
import Catalog from "./Catalog.svelte";
import Home from "./Home.svelte";

const target = document.getElementById("app");
// `?catalogo` shows the components; `?tema=light` switches the theme.
const query = new URLSearchParams(location.search);
if (query.get("tema") === "light") document.documentElement.dataset.theme = "light";
if (target) mount(query.has("catalogo") ? Catalog : Home, { target });
