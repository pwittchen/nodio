<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Access, type Config, type HomeWidget, type Mode } from "../lib/api";
  import type { IconName } from "../lib/icons";
  import { app, type SettingsTab } from "../lib/stores.svelte";
  import { BUILTIN_THEME } from "../lib/theme";
  import { errorMessage, formatBytes, panelIn, tildePath } from "../lib/util";
  import Icon from "./Icon.svelte";

  const TABS: { id: SettingsTab; label: string; icon: IconName }[] = [
    { id: "general", label: "General", icon: "sliders" },
    { id: "appearance", label: "Appearance", icon: "palette" },
    { id: "editor", label: "Editor", icon: "pencil" },
    { id: "sheets", label: "Sheets", icon: "table" },
    { id: "integrations", label: "MCP", icon: "plug" },
    { id: "transcription", label: "Transcription", icon: "mic" },
    { id: "terminal", label: "Terminal", icon: "terminal" },
  ];

  const WIDGETS: { id: HomeWidget; label: string }[] = [
    { id: "today", label: "Today" },
    { id: "weather", label: "Weather" },
    { id: "recent", label: "Recent" },
    { id: "pinned", label: "Pinned" },
    { id: "tasks", label: "Tasks" },
    { id: "stats", label: "Stats" },
    { id: "activity", label: "Activity" },
    { id: "folders", label: "Folders" },
    { id: "git", label: "Git" },
  ];

  let panel: HTMLElement | undefined = $state();
  let body: HTMLElement | undefined = $state();
  let inner: HTMLElement | undefined = $state();
  let showToken = $state(false);
  let dragWidget = $state<HomeWidget | null>(null);
  const c = $derived(app.config);
  const themes = $derived([BUILTIN_THEME, ...app.themes.filter((t) => t !== BUILTIN_THEME)]);
  const fontChoice = $derived(c.editor.font_family === "mono" || c.editor.font_family === "system" ? c.editor.font_family : "custom");
  const widgetOrder = $derived([
    ...c.home.widgets,
    ...WIDGETS.map((w) => w.id).filter((id) => !c.home.widgets.includes(id)),
  ]);

  // Sized to its content, like zora's Settings: switching tabs (or a list growing) makes the
  // panel glide to its new height and stay centred instead of jumping. It scrolls only when the
  // content is taller than the window allows (max-height).
  let height = $state<number | null>(null);
  // No transition for the first placement, nor while the window is being resized.
  let animate = $state(false);

  function place() {
    if (!panel || !body || !inner) return;
    const chrome = panel.offsetHeight - body.clientHeight;
    height = chrome + inner.offsetHeight;
  }

  function onresize() {
    animate = false;
    place();
    requestAnimationFrame(() => (animate = true));
  }

  onMount(() => {
    panel?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
    if (app.themes.length === 0) api.listThemes().then((t) => (app.themes = t)).catch(() => {});
    if (app.config.mcp.enabled) app.refreshMcp();
    void app.loadCliStatus();
    void app.loadTranscriptionModel();
    void loadPermissions();
    place();
    const observer = new ResizeObserver(place);
    if (inner) observer.observe(inner);
    requestAnimationFrame(() => (animate = true));
    return () => observer.disconnect();
  });

  function changed(opts: { theme?: boolean } = {}) {
    app.configChanged(opts);
  }

  function set<S extends keyof Config, K extends keyof Config[S]>(section: S, key: K, value: Config[S][K], opts: { theme?: boolean } = {}) {
    (app.config[section] as Config[S])[key] = value;
    changed(opts);
  }

  function num(e: Event, min: number, max: number, fallback: number): number {
    const v = Number((e.currentTarget as HTMLInputElement).value);
    return Number.isFinite(v) ? Math.max(min, Math.min(max, v)) : fallback;
  }

  function toggleWidget(id: HomeWidget, on: boolean) {
    const list = c.home.widgets.filter((w) => w !== id);
    if (on) {
      const order = widgetOrder;
      const result = order.filter((w) => w === id || list.includes(w));
      app.config.home.widgets = result;
    } else app.config.home.widgets = list;
    changed();
    app.refreshHome();
  }

  /* Reordering uses pointer events, not HTML5 drag and drop: in the app's webview native
     drag handling (Tauri's file drops) and WebKit's rules for dragging from a label made
     the list undraggable. */
  let dragStart: { id: HomeWidget; x: number; y: number; moved: boolean } | null = null;

  function widgetPointerDown(e: PointerEvent, id: HomeWidget) {
    if (e.button !== 0 || !c.home.widgets.includes(id)) return;
    if ((e.target as HTMLElement).closest("input")) return;
    dragStart = { id, x: e.clientX, y: e.clientY, moved: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function widgetPointerMove(e: PointerEvent) {
    if (!dragStart) return;
    if (!dragStart.moved) {
      if (Math.hypot(e.clientX - dragStart.x, e.clientY - dragStart.y) < 4) return;
      dragStart.moved = true;
      dragWidget = dragStart.id;
    }
    e.preventDefault();
    const over = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-widget]");
    const target = over?.dataset.widget as HomeWidget | undefined;
    if (!target || target === dragStart.id || !c.home.widgets.includes(target)) return;
    const order = c.home.widgets.filter((w) => w !== dragStart!.id);
    const from = c.home.widgets.indexOf(dragStart.id);
    const to = c.home.widgets.indexOf(target);
    order.splice(order.indexOf(target) + (from < to ? 1 : 0), 0, dragStart.id);
    app.config.home.widgets = order;
  }

  function widgetPointerUp(e: PointerEvent) {
    if (!dragStart) return;
    const moved = dragStart.moved;
    dragStart = null;
    dragWidget = null;
    (e.currentTarget as HTMLElement).releasePointerCapture?.(e.pointerId);
    if (!moved) return;
    changed();
    // The pointerup's click would otherwise toggle the row's checkbox through its label.
    const swallow = (ev: MouseEvent) => ev.preventDefault();
    window.addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
  }

  function close() {
    app.settingsOpen = false;
  }

  function onKey(e: KeyboardEvent) {
    e.stopPropagation();
    const t = e.target as HTMLElement;
    const typing = t.tagName === "INPUT" && !["checkbox", "radio"].includes((t as HTMLInputElement).type) || t.tagName === "SELECT";
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    } else if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && !typing) {
      const i = TABS.findIndex((x) => x.id === app.settingsTab);
      const next = TABS[(i + (e.key === "ArrowRight" ? 1 : -1) + TABS.length) % TABS.length];
      app.settingsTab = next.id;
      e.preventDefault();
      queueMicrotask(() => panel?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus());
    } else if (e.metaKey && e.key === ",") {
      e.preventDefault();
      close();
    }
  }

  // ── integrations

  async function setAccess(access: "read" | "read_write") {
    app.config.mcp.access = access;
    try {
      app.config = await api.setConfig($state.snapshot(app.config) as Config);
      await app.refreshMcp();
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    }
  }

  async function setPort(port: number) {
    app.config.mcp.port = port;
    try {
      app.config = await api.setConfig($state.snapshot(app.config) as Config);
      await app.refreshMcp();
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    }
  }

  async function copy(text: string, what: string) {
    try {
      await navigator.clipboard.writeText(text);
      app.toast(`${what} copied`);
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    }
  }

  async function copyClientConfig(kind: "claude_code" | "claude_desktop" | "http", what: string) {
    try {
      await copy(await api.mcpClientConfig(kind), what);
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    }
  }

  async function regenerate() {
    const r = await app.ask({
      title: "Regenerate the MCP token?",
      message: "Connected clients are disconnected and need the new token.",
      buttons: [
        { id: "cancel", label: "Cancel" },
        { id: "ok", label: "Regenerate", primary: true },
      ],
    });
    if (r.button !== "ok") return;
    try {
      app.mcp = await api.mcpRegenerateToken();
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    }
  }

  const tilde = tildePath;

  /** The open workspace first, then the other recent ones. */
  const workspaces = $derived.by(() => {
    const others = app.config.workspace.recent.filter((p) => !app.isCurrentWorkspace(p));
    return app.workspace ? [app.workspace.path, ...others] : others;
  });

  // ── transcription

  /** Whisper's languages people are likeliest to pick; "" detects the language per window. */
  const LANGUAGES: [string, string][] = [
    ["", "Detect automatically"],
    ["en", "English"],
    ["pl", "Polish"],
    ["de", "German"],
    ["fr", "French"],
    ["es", "Spanish"],
    ["it", "Italian"],
    ["pt", "Portuguese"],
    ["nl", "Dutch"],
    ["sv", "Swedish"],
    ["cs", "Czech"],
    ["uk", "Ukrainian"],
    ["ru", "Russian"],
    ["tr", "Turkish"],
    ["ja", "Japanese"],
    ["ko", "Korean"],
    ["zh", "Chinese"],
  ];
  const model = $derived(app.transcriptionModel);
  const modelReady = $derived(model?.state === "ready");
  const progress = $derived(model && model.size > 0 ? Math.min(1, model.downloaded / model.size) : 0);

  /** Microphone access (null until read); refreshed when nodio comes back from System Settings. */
  let micAccess = $state<Access | null>(null);
  /** False when nodio runs as a bare binary (`tauri dev`): macOS can't grant it access. */
  let bundled = $state(true);
  /** The source whose macOS prompt is open. */
  let asking = $state<"microphone" | "system_audio" | null>(null);
  async function loadPermissions() {
    try {
      ({ microphone: micAccess, bundled } = await api.transcriptionPermissions());
    } catch {
      micAccess = null;
    }
  }
  async function askAccess(source: "microphone" | "system_audio") {
    asking = source;
    try {
      ({ microphone: micAccess, bundled } = await api.transcriptionRequestPermission(source));
      if (source === "microphone" && micAccess !== "granted")
        app.toast(
          bundled
            ? "Microphone access is off: allow nodio in System Settings"
            : "macOS didn't ask: nodio isn't running as an app (see Settings → Transcription)",
          { kind: "error" },
        );
    } catch (e) {
      app.toast(errorMessage(e), { kind: "error" });
    } finally {
      asking = null;
    }
  }

  const mask = (t: string) => t.slice(0, 6) + "•".repeat(Math.max(4, Math.min(24, t.length - 10))) + t.slice(-4);
</script>

<svelte:window {onresize} onfocus={loadPermissions} />

<div class="scrim centered" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close()}>
  <div class="panel settings" role="dialog" aria-labelledby="settings-title" tabindex="-1" bind:this={panel} onkeydown={onKey} in:panelIn
    class:animate
    style:height={height === null ? null : `${height}px`}
  >
    <header class="head" data-tauri-drag-region>
      <h2 id="settings-title" data-tauri-drag-region>Settings</h2>
      <button class="icon-btn" aria-label="Close Settings" title="Close (Esc)" onclick={close}><Icon name="close" size={14} /></button>
    </header>
    <div class="tabs" role="tablist">
      {#each TABS as t (t.id)}
        <button
          class="tab"
          role="tab"
          aria-selected={app.settingsTab === t.id}
          tabindex={app.settingsTab === t.id ? 0 : -1}
          onclick={() => (app.settingsTab = t.id)}
        >
          <Icon name={t.icon} size={20} />
          <span>{t.label}</span>
        </button>
      {/each}
    </div>

    <div class="body" role="tabpanel" bind:this={body}>
      <div class="inner" bind:this={inner}>
      <div class="file">
        <span title={app.configPath}>Saved to {tilde(app.configPath)}</span>
        <button class="link-btn" onclick={() => app.openConfigFile()}>Edit as Text File</button>
      </div>
      {#if app.settingsTab === "general"}
        <div class="row">
          <span>Workspace</span>
          <span class="value folder">
            <span class="path" title={app.workspace?.path}>{app.workspace ? tilde(app.workspace.path) : "—"}</span>
            <button class="link-btn" onclick={() => app.chooseWorkspace()}>Change…</button>
            {#if app.defaultWorkspace && app.workspace && app.workspace.path !== app.defaultWorkspace}
              <button class="link-btn" title={tilde(app.defaultWorkspace)} onclick={() => app.createDefaultWorkspace()}>Reset to Default</button>
            {/if}
          </span>
        </div>
        {#if workspaces.length > 1}
          <div class="row column">
            <span>Recent workspaces</span>
            <ul class="workspaces" aria-label="Recent workspaces">
              {#each workspaces as p (p)}
                {@const current = app.isCurrentWorkspace(p)}
                <li class:current>
                  <span class="ws-name">{app.workspaceName(p)}</span>
                  <span class="ws-path" title={p}>{tilde(p)}</span>
                  {#if current}
                    <span class="ws-tag">Current</span>
                  {:else}
                    <button class="link-btn ws-open" onclick={() => app.openWorkspace(p)}>Open</button>
                    <button
                      class="icon-btn small ws-remove"
                      title="Remove from nodio — the folder and its notes stay on disk"
                      aria-label={`Remove workspace ${app.workspaceName(p)}`}
                      onclick={() => app.removeWorkspace(p)}
                    >
                      <Icon name="close" size={12} />
                    </button>
                  {/if}
                </li>
              {/each}
            </ul>
          </div>
        {/if}
        <div class="row">
          <label for="home-screen">Home screen</label>
          <select id="home-screen" class="field" value={c.home.screen} onchange={(e) => set("home", "screen", (e.currentTarget as HTMLSelectElement).value as Config["home"]["screen"])}>
            <option value="summary">Summary</option>
            <option value="last_note">Last note</option>
            <option value="library">Library</option>
            <option value="note">A chosen note</option>
          </select>
        </div>
        {#if c.home.screen === "note"}
          <div class="row">
            <label for="home-note">Note</label>
            <select id="home-note" class="field wide" value={c.home.note} onchange={(e) => set("home", "note", (e.currentTarget as HTMLSelectElement).value)}>
              <option value="">Choose a note…</option>
              {#each app.notes as n (n.path)}<option value={n.path}>{n.title} — {n.path}</option>{/each}
            </select>
          </div>
        {/if}
        <div class="row column">
          <span>Summary widgets <span class="muted small">— drag to reorder</span></span>
          <ul class="widgets">
            {#each widgetOrder as id (id)}
              {@const on = c.home.widgets.includes(id)}
              <li
                data-widget={id}
                class:on
                class:dragging={dragWidget === id}
                onpointerdown={(e) => widgetPointerDown(e, id)}
                onpointermove={widgetPointerMove}
                onpointerup={widgetPointerUp}
                onpointercancel={widgetPointerUp}
              >
                <span class="grip" aria-hidden="true">⋮⋮</span>
                <label><input type="checkbox" checked={on} onchange={(e) => toggleWidget(id, (e.currentTarget as HTMLInputElement).checked)} />{WIDGETS.find((w) => w.id === id)?.label}</label>
              </li>
            {/each}
          </ul>
        </div>
        <div class="row">
          <label for="rename-title">Name new notes from their first heading</label>
          <input id="rename-title" type="checkbox" class="switch" checked={c.notes.rename_from_title} onchange={(e) => set("notes", "rename_from_title", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="autosave">Autosave</label>
          <input id="autosave" type="checkbox" class="switch" checked={c.notes.autosave} onchange={(e) => set("notes", "autosave", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="update-links">Update links when notes are renamed or moved</label>
          <input id="update-links" type="checkbox" class="switch" checked={c.notes.update_links} onchange={(e) => set("notes", "update_links", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="daily-folder">Daily notes folder</label>
          <input id="daily-folder" class="field" type="text" placeholder="Workspace root" spellcheck="false" value={c.notes.daily_folder} onchange={(e) => set("notes", "daily_folder", (e.currentTarget as HTMLInputElement).value.trim().replace(/^\/+|\/+$/g, ""))} />
        </div>
        <div class="row">
          <label for="templates-folder">Templates folder</label>
          <input id="templates-folder" class="field" type="text" placeholder="None" spellcheck="false" value={c.notes.templates_folder} onchange={(e) => set("notes", "templates_folder", (e.currentTarget as HTMLInputElement).value.trim().replace(/^\/+|\/+$/g, ""))} />
        </div>
        <div class="row">
          <label for="auto-upd">Check for updates automatically</label>
          <span class="value">
            <button class="btn small" onclick={() => app.checkForUpdates()}>Check Now…</button>
            <input id="auto-upd" type="checkbox" class="switch" checked={c.updates.check_automatically} onchange={(e) => set("updates", "check_automatically", (e.currentTarget as HTMLInputElement).checked)} />
          </span>
        </div>
      {:else if app.settingsTab === "appearance"}
        <div class="row">
          <label for="theme">Theme</label>
          <select id="theme" class="field" value={c.ui.theme} onchange={(e) => set("ui", "theme", (e.currentTarget as HTMLSelectElement).value, { theme: true })}>
            {#each themes as t (t)}<option value={t}>{t}</option>{/each}
            {#if !themes.includes(c.ui.theme)}<option value={c.ui.theme}>{c.ui.theme}</option>{/if}
          </select>
        </div>
        <div class="row">
          <span>Appearance</span>
          <div class="seg" role="radiogroup" aria-label="Appearance">
            {#each ["system", "light", "dark"] as const as m (m)}
              <button role="radio" aria-checked={c.ui.mode === m} class:on={c.ui.mode === m} disabled={app.singleVariant} onclick={() => app.setMode(m as Mode)}>{m[0].toUpperCase() + m.slice(1)}</button>
            {/each}
          </div>
        </div>
        {#if app.singleVariant}<p class="note muted">This theme has a single {app.variant} variant.</p>{/if}
        <div class="row">
          <label for="transparency">Transparent sidebar and title bar</label>
          <input id="transparency" type="checkbox" class="switch" checked={c.ui.transparency} onchange={(e) => set("ui", "transparency", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="ui-size">Interface text size</label>
          <input id="ui-size" class="field num" type="number" min="11" max="16" value={c.ui.ui_font_size} onchange={(e) => set("ui", "ui_font_size", num(e, 11, 16, 13))} />
        </div>
        <div class="row">
          <label for="font">Editor font</label>
          <span class="value">
            <select id="font" class="field" value={fontChoice} onchange={(e) => {
              const v = (e.currentTarget as HTMLSelectElement).value;
              set("editor", "font_family", v === "custom" ? "Menlo" : v);
            }}>
              <option value="mono">Monospace (SF Mono)</option>
              <option value="system">System (SF Pro)</option>
              <option value="custom">Custom…</option>
            </select>
            {#if fontChoice === "custom"}
              <input class="field" type="text" aria-label="Font name" value={c.editor.font_family} onchange={(e) => set("editor", "font_family", (e.currentTarget as HTMLInputElement).value.trim() || "mono")} />
            {/if}
          </span>
        </div>
        <div class="row">
          <label for="font-size">Editor font size</label>
          <input id="font-size" class="field num" type="number" min="10" max="28" value={c.editor.font_size} onchange={(e) => set("editor", "font_size", num(e, 10, 28, 15))} />
        </div>
        <div class="row">
          <label for="line-height">Line height</label>
          <input id="line-height" class="field num" type="number" min="1" max="2.4" step="0.1" value={c.editor.line_height} onchange={(e) => set("editor", "line_height", num(e, 1, 2.4, 1.6))} />
        </div>
        <div class="row">
          <label for="width">Readable line width <span class="muted small">(characters)</span></label>
          <input id="width" class="field num" type="number" min="40" max="200" value={c.editor.max_line_width} onchange={(e) => set("editor", "max_line_width", num(e, 40, 200, 72))} />
        </div>
        <div class="row">
          <label for="editor-full">Editor at full width</label>
          <input id="editor-full" type="checkbox" class="switch" checked={c.ui.editor_full_width} onchange={(e) => set("ui", "editor_full_width", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="preview-full">Preview at full width</label>
          <input id="preview-full" type="checkbox" class="switch" checked={c.ui.preview_full_width} onchange={(e) => set("ui", "preview_full_width", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="strike">Strike through done tasks</label>
          <input id="strike" type="checkbox" class="switch" checked={c.ui.strike_done_tasks} onchange={(e) => set("ui", "strike_done_tasks", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="clickable-links">Clickable links in the preview</label>
          <input id="clickable-links" type="checkbox" class="switch" checked={c.ui.clickable_links} onchange={(e) => set("ui", "clickable_links", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="presentation">Presentation mode <span class="muted small">— slides divided by ---</span></label>
          <input id="presentation" type="checkbox" class="switch" checked={c.ui.presentation} onchange={(e) => set("ui", "presentation", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        {#if c.ui.presentation}
          <div class="row">
            <label for="presentation-steps">Reveal slides step by step</label>
            <input id="presentation-steps" type="checkbox" class="switch" checked={c.ui.presentation_steps} onchange={(e) => set("ui", "presentation_steps", (e.currentTarget as HTMLInputElement).checked)} />
          </div>
        {/if}
      {:else if app.settingsTab === "editor"}
        <div class="row">
          <label for="side-by-side">Editor and preview side by side <span class="muted small">— off: one at a time</span></label>
          <input id="side-by-side" type="checkbox" class="switch" checked={c.ui.side_by_side} onchange={(e) => {
            set("ui", "side_by_side", (e.currentTarget as HTMLInputElement).checked);
            if (app.previewShown) app.renderNow();
          }} />
        </div>
        <div class="row">
          <label for="edit-in-preview">Edit in the preview <span class="muted small">— click text, a table cell or a chart to edit it</span></label>
          <input id="edit-in-preview" type="checkbox" class="switch" checked={c.ui.preview_editing} onchange={(e) => set("ui", "preview_editing", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        {#each [["spell_check", "Check spelling"], ["smart_markdown", "Smart Markdown (lists, quotes, pairs)"], ["table_autoformat", "Align tables automatically"], ["line_numbers", "Line numbers"], ["line_wrapping", "Wrap lines"], ["vim", "Vim keys"]] as const as [key, label] (key)}
          <div class="row">
            <label for="ed-{key}">{label}</label>
            <input id="ed-{key}" type="checkbox" class="switch" checked={c.editor[key]} onchange={(e) => set("editor", key, (e.currentTarget as HTMLInputElement).checked)} />
          </div>
        {/each}
      {:else if app.settingsTab === "sheets"}
        <div class="row">
          <label for="dec">Decimal separator</label>
          <select id="dec" class="field" value={c.sheets.decimal_separator} onchange={(e) => set("sheets", "decimal_separator", (e.currentTarget as HTMLSelectElement).value)}>
            <option value=".">Period (1.5)</option>
            <option value=",">Comma (1,5)</option>
          </select>
        </div>
        <div class="row">
          <label for="thou">Thousands separator</label>
          <select id="thou" class="field" value={c.sheets.thousands_separator} onchange={(e) => set("sheets", "thousands_separator", (e.currentTarget as HTMLSelectElement).value)}>
            <option value=",">Comma (1,000)</option>
            <option value=".">Period (1.000)</option>
            <option value=" ">Space (1 000)</option>
            <option value="'">Apostrophe (1'000)</option>
            <option value="">None (1000)</option>
          </select>
        </div>
        <div class="row">
          <label for="cur">Default currency</label>
          <input id="cur" class="field short" type="text" placeholder="e.g. €" value={c.sheets.currency} onchange={(e) => set("sheets", "currency", (e.currentTarget as HTMLInputElement).value.trim())} />
        </div>
        <div class="row">
          <label for="datef">Date format</label>
          <select id="datef" class="field" value={c.sheets.date_format} onchange={(e) => set("sheets", "date_format", (e.currentTarget as HTMLSelectElement).value)}>
            {#each ["YYYY-MM-DD", "D MMM YYYY", "DD.MM.YYYY", "MM/DD/YYYY", "DD/MM/YYYY"] as f (f)}<option value={f}>{f}</option>{/each}
            {#if !["YYYY-MM-DD", "D MMM YYYY", "DD.MM.YYYY", "MM/DD/YYYY", "DD/MM/YYYY"].includes(c.sheets.date_format)}<option value={c.sheets.date_format}>{c.sheets.date_format}</option>{/if}
          </select>
        </div>
        <div class="row">
          <label for="inline">Inline formulas in text (<code>`=SUM(…)`</code>)</label>
          <input id="inline" type="checkbox" class="switch" checked={c.sheets.inline_formulas} onchange={(e) => set("sheets", "inline_formulas", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
      {:else if app.settingsTab === "integrations"}
        <div class="row">
          <label for="mcp">MCP server <span class="muted small">— lets AI agents read your notes</span></label>
          <input id="mcp" type="checkbox" class="switch" data-testid="mcp-switch" checked={c.mcp.enabled} onchange={(e) => app.setMcpEnabled((e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="access">Access</label>
          <select id="access" class="field" value={c.mcp.access} onchange={(e) => setAccess((e.currentTarget as HTMLSelectElement).value as "read" | "read_write")}>
            <option value="read">Read only</option>
            <option value="read_write">Read &amp; write</option>
          </select>
        </div>
        <div class="row">
          <label for="port">Port</label>
          <input id="port" class="field num" type="number" min="1024" max="65535" value={c.mcp.port} onchange={(e) => setPort(num(e, 1024, 65535, 7339))} />
        </div>
        <div class="row">
          <span>Status</span>
          <span class="value status" data-testid="mcp-status">
            {#if app.mcp?.running}
              <span class="dot on"></span>Running at {app.mcp.url} · {app.mcp.clients} {app.mcp.clients === 1 ? "client" : "clients"}
            {:else if app.mcp?.error}
              <span class="dot err"></span>{app.mcp.error}
            {:else}
              <span class="dot"></span>Off
            {/if}
          </span>
        </div>
        {#if c.mcp.enabled && app.mcp?.token}
          <div class="row">
            <span>Token</span>
            <span class="value">
              <code class="token">{showToken ? app.mcp.token : mask(app.mcp.token)}</code>
              <button class="btn small" onclick={() => (showToken = !showToken)}>{showToken ? "Hide" : "Show"}</button>
              <button class="btn small" onclick={() => copy(app.mcp!.token!, "Token")}>Copy</button>
              <button class="btn small" onclick={regenerate}>Regenerate</button>
            </span>
          </div>
          <div class="row">
            <span>Copy client config</span>
            <span class="value">
              <button class="btn small" onclick={() => copyClientConfig("claude_code", "Claude Code command")}>Claude Code</button>
              <button class="btn small" onclick={() => copyClientConfig("claude_desktop", "Claude Desktop config")}>Claude Desktop</button>
              <button class="btn small" onclick={() => copyClientConfig("http", "HTTP config")}>HTTP</button>
            </span>
          </div>
        {/if}
      {:else if app.settingsTab === "transcription"}
        <div class="row">
          <label for="transcription">Transcription <span class="muted small">— turn recordings into notes, on this Mac</span></label>
          <input
            id="transcription"
            type="checkbox"
            class="switch"
            data-testid="transcription-switch"
            disabled={!modelReady || app.recording}
            checked={c.transcription.enabled && modelReady}
            onchange={(e) => app.setTranscriptionEnabled((e.currentTarget as HTMLInputElement).checked)}
          />
        </div>
        <div class="row">
          <span>Speech model <span class="muted small">— {model?.name ?? "Whisper large-v3-turbo"} on MLX</span></span>
          <span class="value status" data-testid="model-status">
            {#if !model}
              <span class="dot"></span>…
            {:else if model.state === "ready"}
              <span class="dot on"></span>Downloaded · {formatBytes(model.size)}
              <button class="btn small" disabled={app.recording} onclick={() => app.removeTranscriptionModel()}>Remove…</button>
            {:else if model.state === "downloading"}
              <progress class="download" max="1" value={progress} aria-label="Download progress"></progress>
              {Math.floor(progress * 100)}% of {formatBytes(model.size)}
              <button class="btn small" onclick={() => app.cancelTranscriptionDownload()}>Cancel</button>
            {:else}
              {#if model.error}<span class="dot err"></span><span class="error" title={model.error}>Download failed</span>{/if}
              <button class="btn small" data-testid="download-model" onclick={() => app.downloadTranscriptionModel()}>Download · {formatBytes(model.size)}</button>
            {/if}
          </span>
        </div>
        {#if !modelReady}
          <p class="note muted">Download the speech model to turn transcription on. It is saved in {model ? tilde(model.path) : "~/.nodio/models"}.</p>
        {/if}
        <div class="row">
          <label for="tr-mic">Record the microphone</label>
          <input id="tr-mic" type="checkbox" class="switch" disabled={app.recording} checked={c.transcription.microphone} onchange={(e) => set("transcription", "microphone", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        <div class="row">
          <label for="tr-system">Record system audio <span class="muted small">— Zoom, Google Meet and other apps</span></label>
          <input id="tr-system" type="checkbox" class="switch" disabled={app.recording} checked={c.transcription.system_audio} onchange={(e) => set("transcription", "system_audio", (e.currentTarget as HTMLInputElement).checked)} />
        </div>
        {#if !bundled}
          <p class="note warn" data-testid="not-bundled">
            nodio is running as a bare binary (a development build started from a terminal), so macOS asks the app
            that started it for access — and refuses without a prompt when that app may not record. Open the built
            <code>nodio.app</code> to grant access.
          </p>
        {/if}
        <div class="row">
          <span>Microphone access</span>
          <span class="value status perms" data-testid="mic-access">
            {#if asking === "microphone"}
              <span class="dot"></span>Waiting for macOS…
            {:else if micAccess === "granted"}
              <span class="dot on"></span>Allowed
            {:else if micAccess === "denied"}
              <span class="dot err"></span>Not allowed
              <button class="btn small" data-testid="privacy-microphone" onclick={() => api.openPrivacySettings("microphone")}>Open System Settings…</button>
            {:else if micAccess === "undetermined"}
              <span class="dot"></span>Not asked yet
              <button class="btn small" data-testid="allow-microphone" disabled={app.recording} onclick={() => askAccess("microphone")}>Allow…</button>
            {/if}
          </span>
        </div>
        <div class="row">
          <span>System audio access <span class="muted small">— macOS asks when nodio first records it</span></span>
          <span class="value perms">
            <button class="btn small" data-testid="allow-system-audio" disabled={app.recording || asking !== null} onclick={() => askAccess("system_audio")}>{asking === "system_audio" ? "Asking…" : "Ask Now…"}</button>
            <button class="btn small" data-testid="privacy-system-audio" onclick={() => api.openPrivacySettings("system_audio")}>System Settings…</button>
          </span>
        </div>
        <div class="row">
          <label for="tr-lang">Language</label>
          <select id="tr-lang" class="field" value={c.transcription.language} onchange={(e) => set("transcription", "language", (e.currentTarget as HTMLSelectElement).value)}>
            {#each LANGUAGES as [code, label] (code)}<option value={code}>{label}</option>{/each}
            {#if !LANGUAGES.some(([code]) => code === c.transcription.language)}<option value={c.transcription.language}>{c.transcription.language}</option>{/if}
          </select>
        </div>
        <div class="row">
          <label for="tr-folder">Transcripts folder</label>
          <input id="tr-folder" class="field" type="text" placeholder="Workspace root" spellcheck="false" value={c.transcription.folder} onchange={(e) => set("transcription", "folder", (e.currentTarget as HTMLInputElement).value.trim().replace(/^\/+|\/+$/g, ""))} />
        </div>
        <p class="hint tr-hint">
          Start a recording with the microphone button in the title bar or <code>Start Transcription</code> in the palette.
          Each recording becomes a new note. Audio never leaves this Mac and isn't kept. macOS asks once for access to the
          microphone and to system audio (Allow… / Ask Now… above ask before the first recording); if you declined,
          allow nodio in System Settings — system audio is under Screen &amp; System Audio Recording.
        </p>
      {:else if app.settingsTab === "terminal"}
        <div class="cli">
          <span class="cli-label">Command line</span>
          <div class="cli-control">
            <div class="cli-buttons">
              {#if app.cliInstalled}
                <span class="status" data-testid="cli-status"><span class="dot on"></span>Installed in /usr/local/bin</span>
                <button class="btn" onclick={() => app.uninstallCli()}>Uninstall Command Line Tool…</button>
              {:else}
                <button class="btn" onclick={() => app.installCli()}>Install Command Line Tool…</button>
              {/if}
            </div>
            <p class="hint">
              The <code>nodio</code> command opens notes and workspaces in nodio, and lists, searches, reads and
              edits notes from Terminal — run <code>nodio help</code>. It works on your notes directly, so the MCP
              access level doesn't apply to it, also for AI agents that run Terminal commands. Install it only if
              you're comfortable with that. MCP clients that start a command instead of connecting over HTTP can
              use <code>nodio mcp</code>.
            </p>
          </div>
        </div>
      {/if}
      </div>
    </div>
  </div>
</div>

<style>
  .settings {
    width: min(640px, 100%);
    /* Tall enough for the General tab without scrolling; it scrolls only in a short window. */
    max-height: min(800px, calc(100vh - 32px));
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .settings.animate {
    transition: height 240ms var(--ease-out);
  }

  @media (prefers-reduced-motion: reduce) {
    .settings.animate {
      transition: none;
    }
  }

  /* The title is centred: the left padding balances the close button on the right. */
  .head {
    flex: none;
    display: flex;
    align-items: center;
    height: 40px;
    padding: 0 6px 0 34px;
    border-bottom: 1px solid var(--border);
  }

  .head h2 {
    flex: 1;
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    text-align: center;
  }

  .tabs {
    flex: none;
    display: flex;
    gap: 4px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
  }

  .tab {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    min-width: 74px;
    padding: 6px 8px 5px;
    font: 500 11px var(--font-ui);
    color: var(--text-muted);
    border-radius: var(--radius);
  }

  .tab:hover {
    color: var(--text);
  }

  .tab[aria-selected="true"] {
    color: var(--text);
    background: var(--hover);
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }

  /* Measured for the panel's height: the padding lives here, not on the scroller. */
  .inner {
    /* Short tabs keep some height, so switching moves the panel less. */
    min-height: calc(6 * 38px);
    padding: 14px 28px 18px;
  }

  .file {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 6px;
    padding: 8px 12px;
    font-size: 12px;
    color: var(--text-muted);
    background: var(--bg-sidebar);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .file span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .file .link-btn {
    flex: none;
    font-weight: 500;
  }

  .folder {
    gap: 10px;
  }

  .workspaces {
    margin: 0 -8px;
    padding: 0;
    list-style: none;
  }

  .workspaces li {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 30px;
    padding: 0 4px 0 8px;
    border-radius: var(--radius);
    transition: background-color var(--fade);
  }

  .workspaces li:hover {
    background: var(--hover);
  }

  .ws-name {
    flex: none;
    font-weight: 500;
  }

  .ws-path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--text-muted);
  }

  .ws-tag {
    padding-right: 6px;
    font-size: 12px;
    color: var(--text-muted);
  }

  /* Like the sidebar's row actions: shown on hover (and to the keyboard). */
  .ws-open,
  .ws-remove {
    opacity: 0;
    transition: opacity var(--fade);
  }

  .workspaces li:hover :is(.ws-open, .ws-remove),
  .workspaces li:focus-within :is(.ws-open, .ws-remove) {
    opacity: 1;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 38px;
    padding: 5px 0;
    border-bottom: 1px solid var(--border);
  }

  .row:last-child {
    border-bottom: none;
  }

  .row.column {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
    padding: 9px 0;
  }

  .value {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .path {
    min-width: 0;
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
  }

  .field.num {
    width: 76px;
    text-align: right;
  }

  .field.short {
    width: 90px;
  }

  .field.wide {
    max-width: 280px;
  }

  .small {
    font-size: 12px;
  }

  .note {
    margin: 4px 0 0;
    font-size: 12px;
  }

  .note.warn {
    margin: 8px 0;
    padding: 8px 10px;
    border: 1px solid var(--warning);
    border-radius: 6px;
    color: var(--text);
    line-height: 1.45;
  }

  .seg {
    display: flex;
    gap: 2px;
    padding: 2px;
    border-radius: 7px;
    background: var(--pill);
  }

  .seg button {
    padding: 2px 10px;
    font-size: 12px;
    border-radius: 5px;
    color: var(--text-muted);
  }

  .seg button.on {
    color: var(--text);
    background: var(--bg-elevated);
    box-shadow: 0 1px 2px rgb(0 0 0 / 10%);
  }

  .seg button:disabled {
    opacity: 0.45;
  }

  .widgets {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .widgets li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 6px;
    border-radius: var(--radius);
  }

  .widgets li:hover {
    background: var(--hover);
  }

  .widgets li.on {
    cursor: grab;
    touch-action: none;
  }

  .widgets li.dragging {
    opacity: 0.5;
    cursor: grabbing;
  }

  .widgets label {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .grip {
    color: var(--text-muted);
    font-size: 10px;
    letter-spacing: -2px;
  }

  .perms {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .status {
    font-size: 12px;
    color: var(--text-muted);
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--pill-strong);
  }

  .dot.on {
    background: var(--positive);
  }

  .dot.err {
    background: var(--negative);
  }

  /* Terminal: zora's layout — the label on the left, the action and its explanation beside it. */
  .cli {
    display: grid;
    grid-template-columns: 1fr 2fr;
    gap: 12px;
    padding: 14px 0 4px;
  }

  .cli-label {
    align-self: start;
    padding-top: 4px;
    text-align: right;
  }

  .cli-control {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .cli-buttons {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
  }

  .cli .status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  progress.download {
    width: 96px;
    height: 4px;
    appearance: none;
    border: 0;
    border-radius: 2px;
    background: var(--pill-strong);
    overflow: hidden;
  }

  progress.download::-webkit-progress-bar {
    background: var(--pill-strong);
  }

  progress.download::-webkit-progress-value {
    background: var(--accent);
    transition: width var(--fade);
  }

  .error {
    color: var(--negative);
  }

  .tr-hint {
    margin-top: 12px;
  }

  .hint {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .hint code {
    font: 11.5px var(--font-mono);
  }

  .token {
    font: 12px var(--font-mono);
    color: var(--text-muted);
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    -webkit-user-select: text;
    user-select: text;
  }
</style>
