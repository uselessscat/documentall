import { mount } from "svelte";
import App from "./App.svelte";
import "@xyflow/svelte/dist/base.css";
import "./app.css";
import { app } from "./lib/app.svelte";

window.addEventListener("hashchange", () => app.syncRoute());

const target = document.getElementById("app");
if (target) mount(App, { target });
void app.start();
