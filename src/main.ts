import { mount, type Component } from "svelte";
import "./app.css";
import { appearance } from "./lib/appearance";
import { installGlobalErrorNet } from "./lib/global-errors";
import { typography } from "./lib/typography";
import App from "./App.svelte";
import WidgetApp from "./components/WidgetApp.svelte";

const params = new URLSearchParams(window.location.search);
const view = params.get("view");
const target = document.getElementById("app")!;

// Installed first, in every window: unhandled rejections and exceptions are logged once.
installGlobalErrorNet();

// Applied before the first render, in every window.
appearance();
typography();

function start(root: Component) {
  mount(root, { target });
}

if (view === "full") {
  // The full window pulls in xterm.js; keep it out of the flyout and widget bundles.
  void import("./components/FullApp.svelte").then((m) => start(m.default));
} else {
  start(view === "widget" ? WidgetApp : App);
}
