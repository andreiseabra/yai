import { mount } from "svelte";
import "../src/fonts.css";
import "../src/tokens.css";
import "../src/app.css";
import Home from "./Home.svelte";

const target = document.getElementById("app");
if (target) mount(Home, { target });
