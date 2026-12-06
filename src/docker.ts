import { mount } from "svelte";
import "./app.css";
import DockerView from "./components/DockerView.svelte";

// Standalone preview page (`docker.html`), kept out of the flyout, the widget and
// the full window bundles. P1 mounts the same component in the full window rail.
const target = document.getElementById("app");
if (target) {
  mount(DockerView, { target });
}
