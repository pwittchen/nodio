import { mount } from "svelte";
import "./styles/theme.css";
import "./styles/editor.css";
import "./styles/markdown-body.css";
import { createApp } from "./lib/stores.svelte";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

async function start() {
  const isTauri = typeof window.__TAURI_INTERNALS__ !== "undefined";
  if (!isTauri) {
    // Plain browser (npm run dev, playwright): an in-memory fake backend.
    const { installMock } = await import("./lib/mock");
    installMock();
    document.documentElement.classList.add("no-vibrancy");
  }
  const app = createApp(isTauri);
  const { default: App } = await import("./App.svelte");
  mount(App, { target: document.getElementById("app")! });
  await app.init();
}

start().catch((e) => {
  console.error(e);
  document.body.textContent = `nodio failed to start: ${e instanceof Error ? e.message : String(e)}`;
});
