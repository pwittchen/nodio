# nodio — Architecture

This document describes how nodio is put together: the processes, the crates and modules, and
how data flows between them. `SPEC.md` is the source of truth for product behaviour; this file
explains the *shape* of the code that implements it. Section references (§) point into `SPEC.md`.

---

## 1. Big picture

nodio is a single macOS binary that does three jobs:

1. **The desktop app**: a Tauri 2 shell around a Svelte 5 + CodeMirror 6 web view.
2. **An MCP server**: an optional local server for AI agents, running inside the app process.
3. **A CLI** (`nodio <command>`): the same binary started with arguments.

The Markdown files on disk are the only source of truth. Everything else (index, per-workspace
state, config) lives in `~/.nodio/`.

```
                          ┌──────────────────────────────────────────────┐
                          │                 nodio.app                    │
                          │                                              │
  ┌──────────┐   IPC      │  ┌────────────────┐     ┌─────────────────┐  │
  │  User    │◀──────────▶│  │  Web view (UI) │◀───▶│  Rust (Tauri)   │  │
  └──────────┘  (window)  │  │  Svelte 5      │ cmd │  app/ crate     │  │
                          │  │  CodeMirror 6  │ evt │                 │  │
                          │  └────────────────┘     │  ┌───────────┐  │  │
                          │                         │  │ MCP server│◀─┼──┼── AI agents (HTTP,
                          │                         │  │ axum+rmcp │  │  │   127.0.0.1:7339/mcp)
                          │                         │  └───────────┘  │  │
                          │                         │  ┌───────────┐  │  │
                          │                         │  │ control   │◀─┼──┼── `nodio open`
                          │                         │  │ socket    │  │  │   (~/.nodio/app.sock)
                          │                         │  └───────────┘  │  │
                          │                         └────────┬────────┘  │
                          └──────────────────────────────────┼───────────┘
                                                             │
                   ┌─────────────────────────────────────────┼──────────────────┐
                   │                                         ▼                  │
                   │   workspace folder: *.md, folders, .img/      ~/.nodio/    │
                   │   (+ .git, read-only)                         config.toml  │
                   │                                               cache/, state│
                   └────────────────────────────────────────────────────────────┘
                                                             ▲
  ┌──────────┐   argv     ┌──────────────────────────┐       │
  │ Terminal │──────────▶ │  nodio <command>  (CLI)  │───────┘ reads / writes the same files,
  └──────────┘            │  same binary, no window  │         through the same code as MCP
                          └──────────────────────────┘
```

**Division of responsibility (§11.1)**

| Side | Owns |
|------|------|
| Rust | Everything touching the disk, git, parsing, formulas, charts, rendering, sanitizing, MCP, CLI, updates |
| UI   | Editing (the CodeMirror buffer is the live source while a note is open), layout, interaction |

The web view has no file-system or shell access: it renders what Rust returns and sends edits back.

---

## 2. Crate map

A Cargo workspace with four library crates and one binary. Dependencies point downwards only;
the libraries do no I/O beyond what `nodio-core` needs to walk a workspace and `nodio-whisper` to load a model. `nodio-whisper`
stands apart: only `app` uses it.

```
                        ┌───────────────────────────────────┐
                        │  app  (bin "nodio")               │
                        │  Tauri, MCP, CLI, watcher, git,   │
                        │  config, updates, export          │
                        └───────────────┬───────────────────┘
                                        │
                        ┌───────────────▼───────────────────┐
                        │  nodio-core                       │
                        │  note model, render pipeline,     │
                        │  tables-as-text, tasks, images,   │
                        │  index + search, check, patches   │
                        └───────┬──────────────────┬────────┘
                                │                  │
                ┌───────────────▼──────┐   ┌───────▼──────────────┐
                │  nodio-chart         │   │                      │
                │  ```chart parser,    │──▶│  nodio-sheet         │
                │  SVG renderer        │   │  formula engine      │
                └──────────────────────┘   │  (no I/O)            │
                                           └──────────────────────┘
```

| Crate | Key external deps | Public entry points |
|-------|-------------------|---------------------|
| `nodio-sheet` | `chrono` | `Workbook::new(tables, locale).evaluate()`, `eval_formula`, `format_value`, `functions()`, `matches_criterion` |
| `nodio-chart` | — | `parse_spec(src)`, `render(...)`, `sparkline(values)` |
| `nodio-core`  | `pulldown-cmark`, `ammonia` | `render(text, opts) -> Rendered`, `Patch`, `tables::*`, `check`, `index::Index`, `links`, `templates` |
| `nodio-whisper` | `mlx-rs` (`metal-jit`, `accelerate`), `base64`, `flate2` | `Whisper::load(dir)`, `Session::new(language).push/ready/step`, `audio::Resampler` |
| `app`         | `tauri`, `notify`, `gix`, `rmcp`, `axum`, `tokio`, `trash`, `ureq`, `security-framework`, `cpal`, `sha2` | `main.rs` |

`nodio-sheet` and `nodio-chart` each declare a **public contract** at the top of their `lib.rs`.
Downstream crates are written against those items, so they may be extended but not renamed.

---

## 3. The `app` crate

```
app/src/
├── main.rs        bootstrap: CLI-or-app switch, Tauri builder, nodio-img:// protocol,
│                  window events, command registration
├── state.rs       AppState: config, open Workspace, MCP handle, trash undo
├── commands.rs    every #[tauri::command]   ◀── contract: ui/lib/api.ts
├── workspace.rs   Workspace: root, Index, state, file watcher, tree, git refresh
├── fs_ops.rs      resolve() path validation, atomic writes, create/rename/move/trash,
│                  image import (moves carry .img/ along)
├── config.rs      ~/.nodio/config.toml, per-workspace state, cache dir (NODIO_HOME overrides)
├── git.rs         gix, read-only: repo, branch, remote, ahead/behind, activity
├── git_files.rs   sidebar colors via `git status --porcelain`
├── git_history.rs  commits of one note and its older versions (`git log --follow`)
├── themes.rs      bundled (themes/*.toml) + user themes
├── export.rs      HTML / PDF / CSV export
├── chrome.rs      showing / hiding the traffic lights (zen mode)
├── menu.rs        native menu bar (items emit palette command ids)
├── control.rs     ~/.nodio/app.sock for `nodio open`; Install Command Line Tool
├── update.rs      GitHub Releases check, in-place .dmg install with signature check
├── cli.rs         `nodio <command>`
├── transcribe/    SPEC §4.9: recording worker + transcript note + floating `recorder`
│                  window (mod.rs), microphone / system-audio capture via cpal (capture.rs),
│                  pinned model download and removal (model.rs)
├── mcp.rs         Mcp: start/stop, status events, Backend impl, stdio bridge entry
└── mcp/
    ├── server.rs  axum guard (Host/Origin/Bearer) + rmcp Streamable HTTP, own tokio runtime
    ├── tools.rs   tool definitions + implementations (shared with the CLI)
    ├── token.rs   Keychain token, ~/.nodio/mcp.json endpoint file
    ├── bridge.rs  `nodio mcp`: stdio ⇄ HTTP proxy
    └── syntax.md  agent syntax guide (include_str!)
```

### 3.1 Process startup

```
 main()
   │
   ├── cli::wanted(args)? ──yes──▶ cli::main(args) ──▶ exit(code)     (no window, no Tauri)
   │
   no
   ▼
 tauri::Builder
   ├── plugins: dialog, opener
   ├── manage(AppState::new())         ── loads ~/.nodio/config.toml
   ├── menu(menu::build)               ── menu click ──▶ emit("menu", id)
   ├── uri scheme "nodio-img"          ── serve_image(): workspace images only, SVG under CSP
   ├── setup:
   │     ├── open last workspace       ── Workspace::open + watch
   │     ├── mcp.start_if_enabled
   │     ├── control::serve            ── listen on ~/.nodio/app.sock
   │     ├── update::start_background_checks
   │     └── restore window geometry, show
   ├── on_window_event:
   │     ├── Moved/Resized  ── remember geometry
   │     ├── Focused        ── refresh git (debounced)
   │     └── Destroyed      ── save config, index, state; stop MCP
   └── invoke_handler(commands::*)
```

### 3.2 Shared state

```
 AppState (Tauri managed, process-wide)
 ├── config:            Mutex<Config>
 ├── workspace:         RwLock<Option<Arc<Workspace>>>  ◀── shared with the MCP server
 ├── missing_workspace: Mutex<Option<String>>
 ├── last_trash:        Mutex<Vec<PathBuf>>             ── "Moved to Trash — Undo"
 └── mcp:               Mcp

 Workspace (one per open folder, behind Arc)
 ├── root, name
 ├── index:       RwLock<nodio_core::index::Index>
 ├── state:       Mutex<WorkspaceState>        ── pinned, last note, view state…
 ├── own_writes:  Mutex<HashMap<path, hash>>   ── suppresses the watcher echo of UI saves
 ├── watcher:     Mutex<Option<Debouncer>>
 └── git_pending: Mutex<bool>                  ── 2 s git refresh debounce
```

Switching workspaces (`AppState::open_workspace`) stops the old watcher, saves its index and
state, swaps in the new `Arc<Workspace>`, starts watching, records it in the config and tells the
MCP server (`notifications/resources/list_changed`).

---

## 4. The render pipeline

Rendering is pure: `nodio_core::render(text, &RenderOptions) -> Rendered`. The UI calls it via
`render_note` on every (debounced) buffer change; export and MCP use the same function.

```
  Markdown text
       │
       ├── len > LARGE_NOTE (5 MiB) ───────────────▶ <pre data-line="0">…</pre>  (no sheets)
       │
       ▼
  Sheets::analyze(text, locale)          nodio-core/tables.rs
   ├── find GFM tables + <!-- nodio:table … --> directives
   └── nodio-sheet::Workbook::new(tables).evaluate()
         lexer ─▶ parser ─▶ dependency graph (cycle detection) ─▶ eval ─▶ format
       │
       ▼
  Writer::run()                          nodio-core/markdown.rs
   ├── pulldown-cmark events → own HTML writer
   ├── every block carries data-line / data-end (source line map)
   ├── tables  → computed cells (+ Σ rows, formats, optional group-by view)
   ├── ```chart → nodio-chart::parse_spec + render → SVG kept aside,
   │              an empty <span class="nodio-slot" data-slot="k"> left in the HTML
   ├── inline `=…` formulas → values
   └── images  → nodio-img://localhost/<path>
       │
       ▼
  sanitize::clean(html)                  ammonia policy (no scripts, no inline handlers)
       │
       ▼
  substitute trusted SVG into slots      chart SVG never passes through ammonia,
       │                                 so it is generated with all text XML-escaped
       ▼
  Rendered { html, title, headings, tables: [TableInfo…], words, large }
```

Charts carry **no inline colors**: series use classes `c1…c8` with `fill` / `stroke`, and the
app's CSS maps them to `var(--chart-<n>)`, so themes recolor charts for free.

---

## 5. Editing and patches

The open note's CodeMirror buffer is authoritative. Anything that edits the note from somewhere
other than the editor is expressed as a **line patch** so that the edit is undoable and only the
affected lines change.

```
 Patch { from_line, to_line, lines }     replace [from_line, to_line) — 0-based, as CodeMirror counts
```

```
   Preview click (checkbox, Σ row, sort, format, insert chart, block edit…)
        │
        ▼
   UI ── toggle_task / table_action(text, table, action) ──▶ Rust (nodio-core::tables / tasks)
        │                                                        │
        │◀────────────────────── Patch ──────────────────────────┘
        ▼
   CodeMirror transaction (undoable)
        │
        ▼
   onChange ──▶ render_note (preview refresh)
        │
        └────▶ write_note (autosave, on blur, ⌘S)
```

Block edits made directly in the preview (§8.9) are the same line patches, built in the UI from
the block's `data-line` / `data-end`. For notes that are **not** open (Home → Tasks widget, MCP,
CLI) Rust applies the patch itself with `patch::apply` and writes the file atomically.

---

## 6. File system, watcher and events

All paths from the UI, MCP or CLI go through `fs_ops::resolve(root, rel)`, which rejects
anything outside the workspace. Writes are atomic (temp file + rename).

```
          UI save                      external editor / git / MCP / CLI
             │                                   │
             ▼                                   │
   Workspace::write_note                         │
    ├── fs_ops::write_atomic ─────────┐          │
    └── own_writes[path] = hash       │          │
                                      ▼          ▼
                              ┌────────────────────────┐
                              │   workspace on disk    │
                              └───────────┬────────────┘
                                          │ notify (FSEvents)
                                          ▼
                              debouncer (150 ms)
                                          │
                                          ▼
                           Workspace::handle_events
             ┌──────────────┬─────────────┼───────────────┬──────────────────┐
             ▼              ▼             ▼               ▼                  ▼
        .git/* →       .tmp files →   note changed →   dir / .img /     own write (hash
        git refresh    ignored        index.update     other file →     matches)? → not
        (2 s debounce)                                 rescan           reported as external
                                          │
                                          ▼
          emit("fs://changed", {paths, structure})   ── UI: reload tree / "Changed on disk" banner
          emit("index://updated")                    ── UI: refresh home, library, titles
          emit("git://changed", GitInfo)             ── UI: branch / dirty indicator
          mcp.notes_changed(paths, structure)        ── MCP: resources/updated, list_changed
          save_index_later (5 s)                     ── ~/.nodio/cache/<hash>/index.json
```

**Rust → UI events (§11.4)**

| Event | Payload | Emitted by |
|-------|---------|------------|
| `fs://changed` | `{ paths, structure }` | watcher |
| `index://updated` | — | watcher |
| `git://changed` | `GitInfo \| null` | git refresh |
| `notice` | toast | commands, startup |
| `mcp://status` | `McpStatus` | MCP start/stop/clients |
| `mcp://write` | `{ client, path, title, previous }` | MCP write tools (toast with Undo) |
| `menu` | command id | native menu bar |
| `update://checked` | release info | background update check |
| `cli://open` | — | control socket (`nodio open`) |

---

## 7. Workspace index

```
  Workspace::open(root)
     │
     ├── load ~/.nodio/cache/<path-hash>/index.json  (versioned)
     ├── validate entries against file mtimes
     └── walk for new / changed notes (hidden dirs skipped, .img/ tracked for images)

  Index { notes: Map<rel path, NoteEntry> }
     NoteEntry: title, tags, headings, mtime/ctime, words, tasks + lines,
                table / chart / image counts, image refs, lowercased full text

  Consumers ──▶ sidebar titles · quick open · search · library · home widgets
               · MCP list_notes / search / list_tasks · CLI
```

---

## 8. MCP server and the CLI

The MCP server runs **inside the app process** on its own thread and tokio runtime. It only
listens on `127.0.0.1`, and only while the app runs and the setting is on. The server code does
not depend on Tauri: the app plugs in through a small `Backend` trait.

```
  AI client ──HTTP──▶ 127.0.0.1:<port>/mcp
                        │
                        ▼
              axum guard: Host ✓  Origin ✓ (no browsers)  Bearer token ✓ (constant-time)
                        │
                        ▼
              rmcp StreamableHttpService  (sessions, tools, resources, subscriptions)
                        │
                        ▼
              mcp::tools::call(ctx, name, args)  ── access: read | read_write
                        │                           (write tools not even listed in read mode)
                        ▼
              Backend (impl in mcp.rs)
               ├── workspace() ──▶ AppState.workspace (current Arc<Workspace>)
               ├── locale()
               ├── on_write()   ──▶ emit("mcp://write") ── toast "Claude updated X — Undo"
               └── on_clients() ──▶ emit("mcp://status")
```

**stdio bridge** for clients that only speak stdio:

```
  AI client ──stdio──▶ `nodio mcp` ──reads──▶ ~/.nodio/mcp.json (port, pid; 0600)
                            │                  + token from the macOS Keychain
                            └──HTTP──▶ running app's /mcp
```

**CLI** — note commands don't need the app to be running. They call the same functions as the
MCP tools on the workspace files; if the app is running its watcher picks up the changes.

```
  nodio list | read | search | tasks | toggle | new | append | write | move
        | check | table | eval | info | guide
        │
        ▼
  cli.rs ──▶ mcp::tools::*  ──▶ nodio-core + fs_ops  ──▶ workspace files

  nodio open [note|folder]
        │
        ▼
  control.rs ──▶ ~/.nodio/app.sock  {workspace, note}
        │          ├── app running: Pending ◀── emit("cli://open") ◀── UI fetches cli_pending()
        │          └── no answer:   `open` the bundle, retry for up to 20 s
        ▼
  ok / error: …

  nodio mcp ──▶ mcp::bridge (above)
```

Neither MCP nor the CLI offers delete. Write tools run `check` on the note they wrote and report
formula / chart problems back to the agent.

---

## 9. The UI (`ui/`)

```
 ui/main.ts
   ├── window.__TAURI_INTERNALS__ ?  ── no ──▶ installMock()  (lib/mock.ts: in-memory backend
   │                                            for `npm run dev` and Playwright)
   ├── createApp(isTauri)            ── lib/stores.svelte.ts: App class, Svelte 5 runes state
   ├── mount(App.svelte)
   └── app.init()                    ── startup command, event listeners

 App.svelte
 ├── TitleBar ── GitIndicator, tabs
 ├── Sidebar ── tree, McpIndicator
 ├── main area
 │    ├── home/Home (summary widgets, ActivityGrid)  │  Library
 │    └── NoteView
 │         ├── editor   ── lib/editor/*   (CodeMirror 6)
 │         └── preview  ── lib/preview.ts (injected HTML + interactions)
 ├── NotePanel ── outline, tasks, links, history, info of the open note (SPEC §5.14)
 ├── Palette  ── lib/commands.ts registry (also targets of native menu ids)
 ├── Presentation ── lib/presentation.ts (slides divided by ---) + a read-only preview
 ├── Settings, About, Dialog, Toasts, QuickLook, ImageCleanup, TaskList, Welcome
 └── Menu (context menus)
```

| Module | Role |
|--------|------|
| `lib/api.ts` | Typed `invoke` / `listen` wrappers. **Contract** with `app/src/commands.rs` (snake_case fields, workspace-relative `/` paths, 0-based lines). Also documents the preview DOM contract. |
| `lib/stores.svelte.ts` | The `App` object: config, open notes, tabs, home/library data, save logic, event handling |
| `lib/editor/` | CodeMirror setup: smart Markdown, table editing and auto-format, slash menu, formula completion / ghost values, find, spellcheck. Contract with the shell in `lib/editor/types.ts` (`EditorHost`, `EditorCommand`) |
| `lib/preview.ts` | Preview interactions: checkboxes, table sort / filter / group / Σ, chart tooltips, block editing, scroll sync |
| `lib/presentation.ts` | Presentation mode (SPEC §8.10) of notes with `view: slides`: splits a note into slides at `---` lines, cuts the whole-note render into them by `data-line`, reveal steps |
| `lib/commands.ts` | Command palette registry; native menu items emit these ids |
| `lib/theme.ts`, `lib/palettes.ts` | Theme → CSS variables (the only source of colors) |
| `lib/mock.ts` | In-memory backend mirroring the command set |

```
   ┌─────────── EditorHost (types.ts) ───────────┐
   │                                             │
 Shell (stores / NoteView)  ◀── onChange, onCursor, onScroll, onBlur
   │                        ──▶ EditorCommand (bold, insert table, …)
   │                        ──▶ evalFormula, formatTables, functions, importImage
   ▼
 api.ts  ── invoke ──▶ commands.rs
         ◀── listen ── events
```

---

## 10. Security boundaries

```
 ┌──────────────────────────── web view ────────────────────────────┐
 │ CSP: script-src 'self'; object/frame 'none'; connect ipc only    │
 │ freezePrototype; no FS / shell capabilities                      │
 │ preview HTML = ammonia-sanitized + trusted chart SVG only        │
 └───────────────┬──────────────────────────────────────────────────┘
                 │ commands only
 ┌───────────────▼──────────────────────────────────────────────────┐
 │ commands.rs ──▶ fs_ops::resolve: path must be inside workspace   │
 │                 (or ~/.nodio/ for the settings file)             │
 │ nodio-img://  ──▶ image extensions only, inside workspace,       │
 │                   SVG served with a script-forbidding CSP        │
 └───────────────┬──────────────────────────────────────────────────┘
                 │
 ┌───────────────▼──────────────────────────────────────────────────┐
 │ MCP: 127.0.0.1 only · Bearer token in Keychain · Origin/Host     │
 │      check (DNS rebinding) · same resolve() · no delete · no     │
 │      image writes · read-only unless access = read_write         │
 │ control socket: owner-only permissions                           │
 │ network: update check + remote images on request only           │
 │ updates: .dmg signature must match the running app's team ID     │
 │ git: read-only (gix; `git status --no-optional-locks`)           │
 └──────────────────────────────────────────────────────────────────┘
```

---

## 11. On-disk layout

```
 <workspace>/                       the user's folder: the only source of truth
 ├── *.md / *.markdown              notes
 ├── <folder>/…                     folders
 └── <note dir>/.img/               images imported for notes in that folder

 ~/.nodio/                          (NODIO_HOME overrides)
 ├── config.toml                    settings (§12)
 ├── cache/<workspace-hash>/
 │   └── index.json                 persisted workspace index
 ├── workspaces/<workspace-hash>.toml   per-workspace state: pinned, last note, view state
 ├── mcp.json                       port + pid of the running MCP server (0600)
 └── app.sock                       control socket for `nodio open`

 macOS Keychain                     MCP bearer token
```

nodio writes nothing into the workspace except notes, folders and `.img/` folders.

---

## 12. Build, test and release

```
  npm ci ─▶ npm run build (svelte-check + vite) ─▶ dist/ ─▶ cargo build -p nodio
                                                         (tauri.conf.json: frontendDist ../dist)

  Tests
  ├── cargo test --workspace         unit + crates/*/tests (pipeline, chart render/spec),
  │                                  app/src/mcp/tests.rs, app/src/cli/tests.rs
  ├── npm test                       vitest: editor, preview, commands, theme, util
  ├── npm run test:e2e               Playwright against lib/mock.ts
  ├── cargo lint                     clippy pedantic, -D warnings
  ├── cargo fmt --all --check
  └── cargo audit                    RustSec (.cargo/audit.toml)
       scripts/test.sh runs everything except e2e and audit

  CI (.github/workflows/ci.yml)       macOS runner (Apple Silicon), on push / PR
  Release (.github/workflows/release.yml)
     tag vX.Y.Z ─▶ bump version ─▶ build aarch64-apple-darwin ─▶ sign ─▶ notarize
                ─▶ nodio-macos-aarch64.dmg on GitHub Releases ─▶ update Homebrew cask
                                    │
                                    ▼
                    running apps: update::check ─▶ Update / Skip / Later
                                  update::install ─▶ download .dmg ─▶ hdiutil attach
                                  ─▶ codesign verify (same team) ─▶ swap bundle ─▶ restart
```

Release profile: `opt-level = "s"`, LTO, one codegen unit, `panic = "abort"`, stripped, for a
small binary and fast startup.
