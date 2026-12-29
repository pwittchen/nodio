<div align="center">

<img src="logo.png" alt="nodio logo" width="160" height="160">

# nodio

the minimalistic note taking app for macOS

Your knowledge. Your files. Your rules.

[**wittchen.io/p/nodio**](https://wittchen.io/p/nodio/)

[![CI](https://github.com/pwittchen/nodio/actions/workflows/ci.yml/badge.svg)](https://github.com/pwittchen/nodio/actions/workflows/ci.yml)

</div>

nodio is a quiet place for notes — a simpler alternative to Notion and Obsidian. Every note is
a plain `.md` file in a folder you choose; folders are the only structure. On top of Markdown it
adds a live preview, clickable task lists and **tables that compute** — sums, averages and
formulas like in a spreadsheet, plus charts drawn from those tables — while the Markdown file
stays the source of truth and renders fine on GitHub. See [SPEC.md](SPEC.md) for the full product specification.

nodio is meant for working with Markdown notes and building simple knowledge databases, with
optional spreadsheet-like features and charts when you need them. If you're looking for just a
simple text editor, have a look at [kayet](https://wittchen.io/p/kayet/).

````markdown
<!-- nodio:table id=budget format="Amount: 0.00 €" -->
| Month | Amount         |
|-------|---------------:|
| Jan   | 1200           |
| Feb   | 980            |
| Total | =SUM([Amount]) |

```chart
type: bar
data: budget
x: Month
y: Amount
```
````

## Features

- Notes are plain Markdown files in a working directory; images live next to them in `.img/`.
- Editor / live preview split (`⌘⇧P`), read mode (`⌘E`), focus mode (`⌘⇧J`),
  zen mode (only the edited paragraph stands out).
- Note panel (`⌘⌥\`, hidden by default): outline, open tasks, links, git history and stats of the note.
- Clickable checkboxes in the preview that update the file.
- Computed tables: formulas (`=SUM([Amount])`, `=[@Price]*[@Qty]`, `COUNTIF`, `PROGRESS`, …),
  summary rows, column formats, sparklines — and charts (bar, line, area, pie, donut, scatter).
- Spreadsheet notes: **New Sheet** (or `view: spreadsheet` in the front matter) shows a note's
  table as a full-size grid to type and calculate in — still a plain Markdown table in the file.
- Presentations: **New Slides** (or `view: slides` in the front matter) makes a note
  that can be shown as full-window slides, divided by `---` lines.
- Command palette (`⌘K`), quick open (`⌘P`), full-text search (`⌘⇧F`).
- Links between notes as plain relative Markdown links: `[[` to insert one, backlinks under the
  preview, and links that follow notes when they are renamed or moved.
- Daily notes (`⌘⇧T`) and note templates with `{{date}}`, `{{time}}` and `{{title}}`.
- Home screen with recent notes, tasks, stats and an activity grid; a library of all notes.
- Light / dark mode and the themes shared with kayet and nox.
- Git awareness: branch, GitHub remote, uncommitted changes in the sidebar footer, and Git Sync
  (commit, pull and push the workspace after you confirm the message).
- Built-in MCP server (off by default) so AI agents like Claude Code can read your notes,
  tasks and computed tables — and, if you allow it, write notes.
- Meeting transcription (off by default): record the microphone and system audio (Zoom,
  Google Meet, …) and get a timed transcript as a new note. Whisper large-v3-turbo runs
  locally on MLX; the model (1.6 GB) is downloaded and removed in Settings.
- A `nodio` command line tool: list, read, search, create and append to notes, check tasks,
  print computed tables, evaluate formulas, and open notes in the app.

## Install

Requires macOS 14 Sonoma or newer on Apple Silicon.

```sh
brew install --cask pwittchen/tap/nodio
```

Or download `nodio-macos-aarch64.dmg` from the [latest release](https://github.com/pwittchen/nodio/releases/latest).

### Command line

The Homebrew cask links the `nodio` command. With the DMG, choose **nodio → Install Command Line
Tool…** (or the same command in the palette) to link it into `/usr/local/bin`.

```sh
nodio list --tag project            # notes with a tag
nodio search "quarterly report"     # full-text search
nodio tasks                         # open tasks across the workspace
nodio toggle work/Plan.md 12        # check the task on line 12
nodio table Budget --csv            # a table's computed values
nodio eval Budget "SUM(expenses![Amount])"
echo "- [ ] call Anna" | nodio append Inbox
nodio open Budget                   # show the note in the app
```

See [docs/cli.md](docs/cli.md) for every command, and
[docs/formulas-and-charts.md](docs/formulas-and-charts.md) for tables, formulas and charts.

## Development

Requirements: Rust (pinned in `rust-toolchain.toml`), Node.js 22, macOS on Apple Silicon.

```sh
npm ci                     # frontend dependencies
npx tauri dev              # run the app in development mode
npm run dev                # the UI alone in a browser, with an in-memory mock backend
scripts/test.sh            # everything CI checks: build, vitest, rustfmt, clippy, cargo test
npm run test:e2e           # Playwright end-to-end tests against the mock backend
npx tauri build --bundles app --target aarch64-apple-darwin
git tag v0.2.0 && git push origin v0.2.0   # release: CI commits the version bump to master
```

Layout (SPEC §11):

| Path | What |
|------|------|
| `crates/nodio-sheet` | Formula engine: parser, evaluator, dependency graph, formats |
| `crates/nodio-chart` | ` ```chart ` spec parser and SVG renderer |
| `crates/nodio-whisper` | Speech-to-text: Whisper on MLX (Metal) |
| `crates/nodio-core` | Note model, render pipeline, tables as text, tasks, images, workspace index |
| `app/` | Tauri app: commands, watcher, git, config, themes, export, MCP server, CLI, transcription |
| `ui/` | Svelte 5 + TypeScript frontend, CodeMirror 6 editor |
| `themes/` | Bundled themes (same format as kayet / nox) |

App state lives in `~/.nodio/` (config, per-workspace state, caches); nodio writes nothing into
your notes folder except notes, folders and `.img/` folders.

### MCP

Turn the server on in Settings → MCP, then use **Copy client config**, e.g. for
Claude Code:

```sh
claude mcp add --transport http nodio http://127.0.0.1:7339/mcp --header "Authorization: Bearer <token>"
```

Clients that only speak stdio can run `nodio mcp` (the Homebrew cask links the `nodio` command)
or `/Applications/nodio.app/Contents/MacOS/nodio mcp`.
