# CLAUDE.md

nodio is a minimalistic Markdown note app for macOS (Apple Silicon) built with Rust + Tauri 2,
a Svelte 5 frontend and a CodeMirror 6 editor. `SPEC.md` is the source of truth for product
behaviour and design — read it before changing features.

## Layout

- `crates/nodio-sheet` — formula engine (no I/O): `Workbook::new(tables).evaluate()`, formats, criteria.
- `crates/nodio-chart` — ` ```chart ` spec parser + SVG renderer (classes `c1..c8` + `fill`/`stroke`, no inline colors).
- `crates/nodio-whisper` — Whisper large-v3-turbo on MLX (`mlx-rs`, `metal-jit`): log-mel, model, tokenizer,
  decoding; `Session` transcribes 16 kHz audio window by window. Needs the Metal Toolchain
  (`xcodebuild -downloadComponent MetalToolchain`); the metallib is built into `target/mlx/` and bundled.
  Real-model test: `NODIO_WHISPER_MODEL` / `NODIO_WHISPER_AUDIO` (see `tests/model.rs`).
  Recording under `npx tauri dev` gets no microphone / system-audio access (macOS attributes it to
  the terminal); test it with the built `nodio.app` (`npx tauri build --bundles app`).
- `crates/nodio-core` — note model (`notes.rs`), render pipeline (`markdown.rs`: own pulldown-cmark
  HTML writer with `data-line`, tables/charts substituted, `ammonia` in `sanitize.rs`), tables as
  text + table actions (`tables.rs`), problems report for agents (`check.rs`), tasks, images, workspace index + search (`index.rs`),
  links between notes — find / rewrite on rename and move / backlinks (`links.rs`), template placeholders + daily notes (`templates.rs`).
  Edits from the preview are line-based `Patch`es (`patch.rs`) applied by the UI as undoable
  CodeMirror transactions.
- `app/` — Tauri app: `commands.rs` (all commands; contract = `ui/lib/api.ts`), `workspace.rs`
  (index, watcher, tree), `fs_ops.rs` (path validation, atomic writes, moves with images, trash),
  `git.rs` (gix, read-only), `git_files.rs` (tree colors via `git status --porcelain`), `git_history.rs` (a note's commits and older versions, read-only), `git_sync.rs` (Git Sync and Discard: the only
  git writes — commit, pull (fast-forward / rebase, aborted on conflicts) + push of the workspace, after the user confirms the message; `git reset --hard` after a confirmation), `config.rs` (`~/.nodio/`, `NODIO_HOME` overrides it), `mcp.rs`
  (MCP server + `nodio mcp` stdio bridge; agent syntax guide in `mcp/syntax.md`), `cli.rs`
  (`nodio <command>`: the app binary doubles as a CLI over the MCP tools' code), `control.rs`
  (app control socket for `nodio open`, Install Command Line Tool), `export.rs`, `chrome.rs` (traffic lights in zen mode), `menu.rs`, `themes.rs`, `update.rs`,
  `transcribe/` (SPEC §4.9: `capture.rs` microphone + system audio via cpal, `model.rs` pinned download /
  removal, `mod.rs` recording worker, transcript note, floating `recorder` window).
- `ui/` — `lib/api.ts` (typed commands/events — keep in sync with `commands.rs`),
  `lib/editor/` (CodeMirror: smart Markdown, tables, slash menu, formulas; contract in
  `lib/editor/types.ts`), `lib/preview.ts` (preview interactions), `lib/presentation.ts` (presentation mode of notes with `view: slides`: slides divided by `---`), `lib/sheet.ts` + `components/Sheet.svelte` (spreadsheet view of notes with `view: spreadsheet`), `lib/commands.ts` (palette
  command registry; native menu items emit these ids), `lib/mock.ts` (in-memory backend used in
  a plain browser and by Playwright), `components/` (Svelte), `styles/`.

## Commands

```sh
npm ci
npm run build              # svelte-check + vite build into dist/ (needed before cargo build of the app)
npm test                   # vitest
npm run test:e2e           # playwright against the mock backend
cargo test --workspace
cargo lint                 # clippy --workspace --all-targets, pedantic (Cargo.toml [workspace.lints]), -D warnings
cargo audit                # RustSec advisories; documented ignores in .cargo/audit.toml
cargo fmt --all --check
scripts/test.sh            # all of the above except e2e and audit
npx tauri dev              # run the app
```

## Conventions

- Keep dependencies minimal; favour instant startup and a small binary.
- Design language per SPEC §1/§5.1: quiet, native, hairlines, CSS variables only (no hardcoded colors).
- The `.md` files are the only source of truth; nodio writes nothing into the workspace except
  notes, folders and `.img/` folders. Preview-originated edits must change only the affected lines.
- Every path from the UI or MCP goes through `fs_ops::resolve`.
