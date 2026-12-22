import { mount } from "svelte";
import "../../../packages/ui/src/fonts.css";
import "../../../packages/ui/src/tokens.css";
import "../../../packages/ui/src/app.css";
import App from "./App.svelte";

const target = document.getElementById("app");
if (target) mount(App, { target });
