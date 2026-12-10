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

/** The floating recorder window (SPEC §4.9): only the recording indicator, in nodio's theme. */
async function startRecorder() {
  const [{ api }, theme] = await Promise.all([import("./lib/api"), import("./lib/theme")]);
  try {
    const cfg = await api.getConfig();
    const t = cfg.ui.theme === theme.BUILTIN_THEME ? theme.builtinTheme() : await api.getTheme(cfg.ui.theme).catch(() => theme.builtinTheme());
    const variant = theme.resolveVariant(t, cfg.ui.mode, theme.systemPrefersDark());
    theme.applyColors(theme.resolveColors(t, variant), variant);
  } catch {
    /* the built-in colors */
  }
  const { default: Recorder } = await import("./components/Recorder.svelte");
  mount(Recorder, { target: document.getElementById("app")! });
}

async function start() {
  const isTauri = typeof window.__TAURI_INTERNALS__ !== "undefined";
  if (isTauri) {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    if (getCurrentWindow().label === "recorder") return startRecorder();
  }
  if (!isTauri && new URLSearchParams(location.search).has("recorder")) {
    // The floating recorder alone, against the mock backend (e2e, design checks).
    const { installMock } = await import("./lib/mock");
    installMock();
    return startRecorder();
  }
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
