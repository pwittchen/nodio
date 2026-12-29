# nodio — Specification

> Your knowledge. Your files. Your rules.
> A minimalistic, Markdown-first note-taking app for macOS — a simpler alternative to Notion,
> built with Rust and Tauri.

## 1. Vision

nodio is a quiet place for notes. Every note is a plain `.md` file in a folder you choose;
folders are the only structure. There is no database, no proprietary format, no lock-in: the
notes stay readable in any editor, diffable in git and renderable on GitHub.

On top of plain Markdown, nodio adds a small set of things that make notes useful day to day:
a live preview, clickable task lists, and **tables that compute** — column sums, averages and
formulas like in a spreadsheet, plus charts drawn from those tables. It is a very simple
Excel/Notion alternative where the Markdown file is always the source of truth.

Design language: the same as its siblings **kayet**, **nox** and **zora** — macOS-native +
Linear: generous whitespace, soft neutral palette, thin 1px hairline borders, subtle
translucency, crisp system typography, restrained motion, monochrome line icons, no unnecessary
labels or decorations. Where details differ, zora's `docs/design.md` "App Direction" wins.

## 2. Goals & Non-Goals

### Goals
- Notes are plain Markdown files in a user-chosen working directory, organized in folders.
- Images live next to the notes that use them, in a `.img/` folder.
- Split editor / live preview, the preview shown or hidden with one keystroke.
- Clickable checkboxes in the preview that update the Markdown file.
- Tables with formulas and aggregates (sum / avg / min / max / count…), and charts generated
  from tables — all stored as plain, GitHub-friendly Markdown.
- Command palette, quick open, full-text search.
- Hideable sidebar, configurable home screen (summary / last note / library / a chosen note).
- Light and dark mode (follows the system by default), bundled themes shared with kayet / nox.
- Git awareness: when the working directory is a git repository (and especially a GitHub one),
  it is shown in the app.
- Built-in **MCP server** exposing notes, tasks and computed tables to AI agents (Claude Code,
  Claude Desktop, …), turned on / off in Settings (off by default).
- Instant startup, small footprint, no account, no network required.

### Non-Goals (v1)
- Cloud sync, collaboration, sharing, accounts (git or any folder-sync tool covers this).
- Databases / relational properties / board / calendar views à la Notion.
- WYSIWYG / block editing — the source is always Markdown text, rendered side by side.
- A full spreadsheet: no cell styling, no merged cells, no pivot tables, no macros.
- Branching, merging or any git workflow beyond Git Sync (commit, pull by fast-forward or
  rebase, push, 4.5) and Discard (`git reset --hard`, 4.5).
- Plugins, scripting, JavaScript in notes.
- Multiple windows (the floating recorder of 4.9 aside).
- Intel Macs, Linux, Windows, iOS.

## 3. Tech Stack

| Layer              | Choice                                                                       |
|--------------------|------------------------------------------------------------------------------|
| Language (core)    | Rust (edition 2024), pinned via `rust-toolchain.toml`                        |
| App shell          | Tauri 2.x                                                                    |
| Frontend           | TypeScript + Svelte 5 (as in zora), Vite                                     |
| Editor component   | CodeMirror 6 (Markdown mode, as in kayet)                                    |
| Markdown parsing   | `pulldown-cmark` (CommonMark + GFM tables, task lists, strikethrough, footnotes; `==highlight==` added by nodio) with source offsets |
| HTML sanitizing    | `ammonia` — everything rendered from a note is sanitized before it reaches the web view |
| Formula engine     | Own small crate (`nodio-sheet`): parser (hand-written / `chumsky`), evaluator |
| Charts             | Own SVG renderer in Rust (`nodio-chart`), colored via CSS variables          |
| Front matter       | `serde_yaml` (only to read `title` / `tags`; never required)                 |
| File watching      | `notify` (+ `notify-debouncer-full`)                                         |
| Git                | `gix` (read-only: repo detection, branch, remotes, status)                   |
| Trash              | `trash` crate (macOS Trash)                                                  |
| Config             | `serde` + TOML in `~/.nodio/config.toml`                                     |
| MCP server         | `rmcp` (official Rust MCP SDK), Streamable HTTP via `axum` on 127.0.0.1      |
| Transcription      | Own crate (`nodio-whisper`): Whisper large-v3-turbo on MLX (`mlx-rs`, Metal); audio via `cpal` (microphone + Core Audio system-audio tap) |
| Build / CI         | `cargo`, `tauri-cli`, GitHub Actions; `cargo test`, `vitest`, `playwright`   |

**Platform: macOS on Apple Silicon only** (`aarch64-apple-darwin`), macOS 14 Sonoma or newer.
One signed and notarized `.dmg` (`nodio-macos-aarch64.dmg`), plus a Homebrew cask
(`brew install --cask pwittchen/tap/nodio`). No universal binary, no Intel build.

## 4. Core Concepts

### 4.1 Working directory (workspace)
- The working directory is the root folder of the user's notes. Everything nodio shows lives
  under it.
- **First launch:** a small welcome sheet offers **Choose Folder…** (native folder picker) or
  **Create `~/.nodio/workspace`** (created with a `Welcome.md` note that demonstrates
  checkboxes, computed tables with summary rows, sparklines and cross-table formulas, inline
  formulas and every chart type). The choice is persisted.
- The working directory can be changed at any time: Settings → Workspace, `File → Open
  Workspace…` (`⌘⇧O`), the command palette (`Open Workspace…`) or the workspace name in the
  sidebar footer (which also lists the last 5 workspaces and **Manage Workspaces…**).
- Settings → General lists the recent workspaces; any but the open one can be **removed**
  (× on hover): nodio forgets it — out of the list, its state and cache in `~/.nodio/`
  deleted — while the folder and its notes stay on disk.
- If the persisted directory no longer exists, the welcome sheet is shown again with a muted
  note saying which folder went missing.
- **nodio writes nothing into the workspace except the notes, their folders and `.img/`
  folders.** App state (expanded folders, pinned notes, last note, caches) lives in
  `~/.nodio/`, keyed by the workspace path (see 11), so a workspace that is a git repository
  never gets app noise committed.

### 4.2 Notes
- A note is a `.md` file (also `.markdown` on read). Encoding UTF-8, line endings preserved.
- **Title** — first match of: front matter `title:`, the first `# ` heading, the file name
  without extension (underscores shown as spaces). The title is what the sidebar, palette,
  library and home screen show; the sidebar follows the open note's title as it is typed.
- **New note** (`⌘N`, sidebar `+`, palette): creates `Untitled.md` (`Untitled 2.md`, … if
  taken) in the folder selected in the sidebar (or the folder of the open note, or the root)
  and opens it with the cursor after a prefilled `# `.
  While a note still has its default `Untitled…` name, or its file name is the slug of its
  previous title, the file is renamed after its title once typing pauses (with autosave off: on
  `⌘S`). Slug rules: keep letters/digits/`-`; spaces and separators become one `_` (file names
  carry no spaces), max 80 chars, unique within the folder (`_2`, `_3`, …). Off with
  `[notes] rename_from_title = false`. A note that was ever
  renamed by the user is never renamed automatically again, nor is a note named as a date
  (`2026-12-08.md`, a daily note, 4.8).
- **Autosave**: on by default — 600ms after typing pauses, on switching notes, on losing focus
  and on quit. Writes are atomic (temp file + rename). `[notes] autosave = false` brings back
  `⌘S` with an unsaved-changes dialog.
- **External changes** (another editor, `git pull`): a clean buffer reloads silently; a buffer
  with unsaved edits shows a slim banner "Changed on disk — Reload / Keep mine".
- **Rename** inline in the sidebar (double click or `Enter` on a selected item) or via the
  palette; **move** by drag and drop in the sidebar; **delete** moves to the macOS Trash
  (asking first, see 5.9).
- Links: clicking a link in the preview follows it — relative links to other `.md` files open
  them in nodio, `http(s)` / `mailto:` links open in the default browser, `#` links scroll to the
  heading or footnote. Bare URLs (`https://…`, `www.…`) are links too (8.1). On by default; off
  (`[ui] clickable_links = false`, Settings → Appearance "Clickable links in the preview") links
  show as normal text — the text color, no underline or pointer cursor on hover — and clicking
  them does nothing (with editing in the preview on, a click edits the block).
- Front matter (`---` YAML block at the top) is optional, preserved untouched, hidden from the
  preview, and only `title`, `tags` (shown in the library, searchable) and `view` (`view:
  spreadsheet` shows the note as a sheet, 8.11; `view: slides` makes it a presentation,
  8.10) are read.
- **Links between notes** are plain relative Markdown links (`[Budget](../work/Budget.md#q1)`),
  so they work on GitHub and in any editor; nodio adds no link syntax of its own.
  - **Inserting:** typing `[[` in the editor lists the workspace's notes (fuzzy by title, then
    path; the open note left out; part of smart Markdown). Accepting inserts `[Title](path)`
    relative to the open note: spaces and parentheses percent-encoded, brackets in the title
    escaped; a `]]` right after the cursor is replaced too. Never in code.
  - **Backlinks:** the preview ends with **Linked from N notes**, every note linking to the open
    one (sorted by title) with the first line that does, as plain text. A click opens that note.
    It is computed from the index (each note's resolved links to `.md` files, inline links and
    reference definitions alike), is part of the preview only (never written, never exported)
    and stays clickable with `clickable_links = false`.
  - **Renames and moves keep links working** (`[notes] update_links`, on by default, Settings →
    General): renaming or moving a note or folder, from the sidebar, the palette, the title
    rename or over MCP / the CLI, rewrites every link to what moved in the other notes, and the
    moved notes' own relative links to notes that didn't move. Only link destinations change:
    `#fragment`s, `<…>` brackets and percent-encoding are kept; the rest of each line is
    untouched. A toast says how many notes changed ("Updated links in 3 notes"; not for the
    automatic rename from the title). Notes open with unsaved edits get the "Changed on disk"
    banner, as for any external change. Paths are compared case-insensitively (macOS disks).

### 4.3 Folders
- Folders are plain directories. Create (sidebar `+` menu, context menu, palette), rename, move
  (drag and drop), delete (to Trash, with the number of notes inside in the confirmation).
- The sidebar lists folders and `.md` files only. Always hidden: dot-folders and dot-files
  (`.git`, `.img`, `.obsidian`, …), `node_modules`. Other files (PDFs, CSVs…) are hidden by
  default; `[sidebar] show_other_files = true` shows them muted (they open in their default
  macOS app).

### 4.4 Images
- Images belonging to a note are stored in a `.img/` folder **in the same directory as the
  note** (`notes/trips/.img/` for `notes/trips/Lisbon.md`). The folder is created on demand.
- Adding an image — paste (`⌘V`), drag and drop from Finder or a browser, or
  `Insert → Image…` / the image icon in the title bar (native file picker; leaves read mode):
  - the image is copied to `.img/<note-slug>-<yyyymmdd-hhmmss>[-n].<ext>` (never
    overwriting); pasted bitmaps are saved as PNG,
  - `![](.img/<file>)` is inserted at the cursor (alt text left empty, cursor placed in it).
- Supported: PNG, JPEG, GIF, WebP, SVG (SVG is sanitized before display), HEIC (converted to
  JPEG on import via the system's `sips`).
- **Moving a note** to another folder moves the images it references from its `.img/` to the
  `.img/` of the destination (images also referenced by other notes in the old folder are
  copied instead of moved) and rewrites the image paths in the note. Renaming a note renames
  nothing else.
- **Deleting a note** asks whether to also trash the images only it references (default: yes).
- `Clean Up Unused Images…` (palette) lists images in all `.img/` folders that no note
  references, with a preview thumbnail each, and moves the selected ones to Trash.
- Images are served to the web view through a custom `nodio-img://` protocol restricted to the
  workspace; remote `http(s)` images are shown as-is (they are never downloaded into `.img/`
  unless the user runs `Download Remote Images` from the palette).

### 4.5 Git awareness
- On opening a workspace (and when `.git` changes), nodio checks whether the working directory
  is inside a git repository (`gix::discover`).
- If it is, the **sidebar footer** shows, next to the workspace name:
  - a branch icon and the current branch name (or short commit hash when detached),
  - the **GitHub mark** instead of the branch icon when the `origin` remote points to
    `github.com` (other hosts: plain git branch icon),
  - a small dot when there are uncommitted changes, with the count in the tooltip,
  - `↑n ↓m` when the branch is ahead / behind its upstream (from local refs — nodio fetches
    only during a Git Sync).
- Clicking the indicator opens a small popover: repository root, remote URL, branch, changed
  files count, last commit (subject, relative time), **Open on GitHub** (opens the
  repo / branch page in the browser; only for GitHub remotes), **Reveal in Finder**, **Discard…**
  and **Sync** — left-aligned buttons, each with an icon (GitHub mark, folder, trash, sync
  arrows), wrapping when the row is full.
- **Git Sync** (popover **Sync**, palette `Git: Sync (Commit, Pull & Push)…`) commits the
  workspace's changes, pulls the upstream's new commits and pushes:
  - the open note is saved first; nodio lists the changes below the workspace
    (`git status --porcelain --untracked-files=all`) and proposes a short commit message: one
    change is a subject (`Update ideas.md`); up to three are named by kind (`Add b.md, update
    a.md and c.md`) while that fits in 72 characters, else counted (`Sync 12 files: 9 updated,
    3 added`); with more than one change a body lists each (`- Update: work/a.md`);
  - a confirmation dialog shows what happens (`Commit 3 changed files on main and pull from and
    push to origin/main.`; without an upstream `… and push to origin/main.`) with the message in
    an editable field (⌘↩ confirms; **Commit & Sync**); Cancel does nothing;
  - on confirm: `git add --all -- <workspace>`, `git commit -m <message> -- <workspace>` (only
    the workspace's paths, never other staged files of the repo);
  - then, when the branch has an upstream, **pull**: `git fetch`; when the upstream has new
    commits, a fast-forward (`git merge --ff-only @{u}`) if the branch has none of its own, else
    `git rebase --autostash @{u}` (the local, unpushed commits replayed on top; changes outside
    the workspace stashed meanwhile). A rebase that stops on a conflict is aborted
    (`git rebase --abort`): the branch is left as it was, nothing is pushed, and the dialog says
    the same lines changed on both sides — resolve it in a git tool, then sync again. Two Macs
    syncing one repository each pick up the other's notes; changed notes reload (4.2);
  - then `git push` when there is something to push — with `--set-upstream origin <branch>`
    when the branch has no upstream (nothing is pulled then);
  - afterwards a dialog reports the result: the short hash and branch, how many commits were
    pulled, where it was pushed and the commit message; if the pull or the push fails (auth,
    offline, conflict) the commit is kept and the dialog says so with git's error. A sync that
    found nothing to do toasts `Already up to date with origin/main`;
  - with nothing to commit, Sync only pulls and pushes (`Pull from and push 2 commits to
    origin/main.` / `Pull from origin/main.`); with nothing to commit and no upstream a toast
    says there is nothing to sync. Conflicts or a detached HEAD refuse the sync; git never
    prompts (`GIT_TERMINAL_PROMPT=0`): credentials come from the keychain / SSH agent;
  - the popover button reads `Syncing…` while it runs and is disabled only when the repo is
    clean, not ahead and has no upstream to pull from.
- **Discard** (popover **Discard…**, red; palette `Git: Discard All Changes…`; disabled with no
  changes) throws away every uncommitted change: `git reset --hard` in the repository — tracked
  files go back to the last commit, staged changes are dropped (a staged new file too), files
  never added to git stay. A confirmation dialog comes first (`Discard all changes?`: how many
  files go back to which commit, that unsaved edits in the open note go too, that untracked
  files are kept, that it can't be undone; when the workspace is a subfolder, that it applies
  to the whole repository). **Discard Changes** (destructive, left) and **Cancel** (default,
  focused, right); `Esc` cancels. Afterwards the open note reloads from disk, a toast says
  `Changes discarded`, and a failure shows git's error in a dialog. Dialog buttons wrap inside
  the sheet instead of leaving it.
- **Tree colors** (as in kayet, in the manner of Zed): file and folder names in the sidebar
  tree are colored by their `git status` — added or untracked green (`git-added`), modified
  blue (`git-modified`: staged or unstaged, renamed and deleted included), conflicted red
  (`git-conflict`); ignored entries muted (`text-muted`). A folder takes the most significant
  status below it (conflict, then modified — a deleted file counts as modified — then added;
  ignored files don't color it); an untracked or ignored folder colors its whole contents.
  Read with `git --no-optional-locks status --porcelain -z --ignored` limited to the workspace
  (never writing the index), after the tree is shown and with every git refresh. Without a
  usable `git` (`/usr/bin/git` is used only when the Command Line Tools are installed, so it
  never asks to install them) the tree has no colors.
- **History** of the open note, in the note panel (5.14): `git log --follow` (its latest 50
  commits, renames followed, deletions left out) and `git cat-file` for an older version, with
  the same `git` as the tree colors. A note renamed since the last commit shows its history
  again once the rename is committed.
- Status is refreshed on file changes (debounced 2s), on window focus and after a sync. Apart
  from Git Sync and Discard, which the user confirms, nodio never runs git commands that modify
  anything (or fetch).
- A non-repository workspace shows nothing extra.

### 4.6 MCP server
nodio ships a built-in [Model Context Protocol](https://modelcontextprotocol.io) server so AI
agents can read and work with the notes of the open workspace.

- **Off by default.** Turned on / off in Settings → MCP (`[mcp] enabled`), or with
  `Toggle MCP Server` in the palette. The change applies immediately — turning it off stops the
  server and closes connected sessions. The state is persisted.
- **Transport:** Streamable HTTP on `127.0.0.1` only (never other interfaces), default port
  `7339` (`[mcp] port`; the next free port is used if taken, shown in Settings), endpoint
  `/mcp`. Every request must carry `Authorization: Bearer <token>`; the token is generated on
  first enable, stored in the macOS Keychain, and can be regenerated in Settings (which
  disconnects existing clients).
- **stdio bridge** for clients that only speak stdio: `nodio mcp` (the app binary,
  `/Applications/nodio.app/Contents/MacOS/nodio mcp`, also linked as `nodio` by the Homebrew
  cask) proxies stdio ↔ the running app's HTTP endpoint, reading the port and token itself.
  If nodio isn't running or the server is off, it fails with a clear error message.
- Runs only while the app runs and only serves the **current workspace**; switching workspaces
  switches what the server sees (clients get a `notifications/resources/list_changed`).
- **Access level** (`[mcp] access`): `"read"` (default) or `"read_write"`. Write tools are not
  even listed in read mode.
- **Tools** (indicative):

  | Tool | Access | Description |
  |------|--------|-------------|
  | `syntax_guide()` | read | nodio's syntax for computed tables, formulas, formats, inline formulas and charts, with examples (works without an open workspace) |
  | `check_note(path \| content)` | read | Checks a saved note or a draft as the preview evaluates it: tables, charts and every problem with its line — formula errors with their cell, inline formula errors, unknown columns in a `format`, duplicate table ids, charts that don't render |
  | `list_notes(folder?, tag?)` | read | Notes with path, title, tags, modified date, word count |
  | `read_note(path)` | read | Raw Markdown of a note |
  | `read_note_rendered(path)` | read | The note with formulas replaced by computed values (Markdown) |
  | `search(query, limit?)` | read | Full-text search, same engine as 5.6 |
  | `list_tasks(status?, folder?)` | read | Checkboxes across the workspace with note and line |
  | `get_table(path, table)` | read | A table's computed values as JSON (headers, rows, summary rows) |
  | `eval_formula(path, formula)` | read | Evaluate a formula in the scope of a note's tables |
  | `workspace_info()` | read | Workspace name, note / folder counts, git branch |
  | `create_note(folder, title, content)` | write | New `.md` file (slug rules as in 4.2) |
  | `update_note(path, content \| patch)` | write | Replace the whole note or apply a text patch |
  | `append_to_note(path, content)` | write | Append Markdown at the end of a note |
  | `toggle_task(path, line, expected_text)` | write | Same safe toggle as 8.2 |
  | `move_note(path, dest_folder)` | write | Move with images (4.4); links follow (4.2, `[notes] update_links`) |

  Notes are also exposed as **resources** (`nodio://note/<relative path>`), with
  subscriptions driven by the file watcher, and the syntax guide as `nodio://guide/syntax`.
- **Teaching agents the notation:** the server's `initialize` instructions carry a short cheat
  sheet (formula cells and references, the table directive, inline formulas, chart blocks) and
  point to `syntax_guide`. The guide is generated from the formula engine's own function list
  and its examples are tested to evaluate without errors. Write tools (`create_note`,
  `update_note`, `append_to_note`, `toggle_task`) check the note they wrote and report what
  to fix — e.g. `line 6: budget!B4 (column "Amount", summary row 4) — #REF! unknown column
  "Amout"` — so an agent can correct its own tables and charts.
- **Safety:** every path is validated to be inside the workspace; deleting is not offered over
  MCP (no `trash` tool); writes are atomic and go through the same code as the UI — a note open
  in the editor with unsaved edits gets the "Changed on disk" banner (4.2) rather than being
  overwritten silently. Images are never written over MCP in v1.
- **Visibility:** while the server is on, a small MCP icon shows in the sidebar footer (tooltip:
  URL and number of connected clients; click opens Settings → MCP). Each write made
  by an agent shows a toast ("Claude updated Budget — Undo" when the note is open, using the
  client name from the MCP `initialize` handshake).

### 4.7 Command line
The app binary doubles as the `nodio` command (`nodio.app/Contents/MacOS/nodio`). The Homebrew
cask links it; for the DMG, `nodio → Install Command Line Tool…` (menu, palette and Settings →
Terminal) links `/usr/local/bin/nodio` to it, asking for an administrator password when that
folder isn't writable. While that link leads to this app, the menu, the palette and Settings
offer **Uninstall Command Line Tool…** instead, which removes it (only when it's nodio's own
link). The menu follows changes made in a terminal when the window gets focus.

- **App or CLI:** any argument means the CLI, except the ones macOS passes to apps (`-psn_…`,
  `-NS…`, `-Apple…`). Without arguments, the binary is the CLI (prints help) when started
  through a link or `$PATH`, and the app when started by its own path (Finder, `open`).
- **Note commands** work on the files of the workspace — the one the app has open
  (`[workspace] path`), or `-w / --workspace <folder>` — through the same code as the MCP
  tools (4.6). They work whether the app runs or not; the app's watcher picks up the changes (an
  open note with unsaved edits gets the "Changed on disk" banner). The CLI is the user, so it
  can always write (the MCP access level doesn't apply). No delete command.

  | Command | Does |
  |---------|------|
  | `list [--folder F] [--tag T]` (`ls`) | Notes: path, title, tags |
  | `read <note> [--rendered]` (`cat`) | Raw Markdown, or with formulas replaced by values |
  | `search <query> [--limit N]` | Full-text search (5.6) with matching lines |
  | `tasks [--done \| --all] [--folder F]` | Checkboxes across the workspace, `path:line` |
  | `toggle <note> <line>` | The safe toggle of 8.2 |
  | `new <title> [--folder F] [--open]` | New note (4.2 naming); content from stdin when piped |
  | `append <note> [text]`, `write <note>` | Append text or stdin; replace with stdin |
  | `move <note> <folder>` | Move with images (4.4); links follow (4.2) |
  | `check <note \| ->` | Problems as in `check_note`; exit code 1 when there are any |
  | `table <note> [table] [--csv]` | A table's computed values (aligned text, CSV or JSON) |
  | `eval <note> <formula>` | A formula in the scope of the note's tables (`=` optional) |
  | `info`, `guide` | Workspace summary; the syntax guide of 4.6 |
  | `open [note \| folder]` | Brings the app to the front, opening a note or a folder as workspace |
  | `mcp` | The stdio bridge of 4.6 |

  A `<note>` is a workspace path (`.md` optional), a file path inside the workspace, or a note
  title (case-insensitive; ambiguous titles are an error listing the matches). Lines are
  1-based. `--json` gives machine-readable output everywhere. Errors go to stderr with exit
  code 1 (2 for usage errors).
- **`nodio open`** talks to the running app over a control socket, `~/.nodio/app.sock`
  (owner-only; one JSON request `{workspace, note}` per connection, answered `ok` /
  `error: …`). When nothing answers, it starts the app (`open` on the bundle) and retries for up
  to 20s. The app keeps the request until the UI picks it up (also at startup), switches
  workspace when needed and opens the note.

### 4.8 Daily notes & templates
- **Templates** are ordinary notes in the templates folder (`[notes] templates_folder`, default
  `Templates`, Settings → General; `""` turns templates off). They show in the sidebar like any
  note, but their checkboxes are not tasks (home Tasks widget, task list).
- **Placeholders**, filled in when a note is made from a template: `{{date}}` (`YYYY-MM-DD`),
  `{{time}}` (`HH:MM`, 24-hour) and `{{title}}` — case-insensitive, spaces inside the braces
  allowed; other `{{…}}` stay as written. Date and time come from the Mac's clock.
- **New Note from Template…** (palette, File menu) lists the templates (by title, or by file
  name when the title is a placeholder such as `# {{title}}`) and creates a note in the folder
  of 4.2's New note (never inside the templates folder itself; the root then), with
  `{{title}}` empty: a template starting with `# {{title}}` opens with the cursor in that empty
  heading, as a new note, and is named from it (4.2). A template with a fixed heading names the
  note after it (slug rules, `_2` when taken).
- **Open Today's Note** (`⌘⇧T`, File menu, palette) opens `<daily folder>/<YYYY-MM-DD>.md`
  (`[notes] daily_folder`, default `Daily`; `""` = the root), creating it (and its folder) on
  first use from the `Daily.md` template of the templates folder (matched case-insensitively;
  `{{title}}` = the date), else with a `# YYYY-MM-DD` heading. A new daily note opens with the
  cursor at its end; an existing one is only opened, never rewritten. A note whose file name
  is a date (`YYYY-MM-DD.md`) is never renamed from its title (4.2), so editing the daily
  note's heading keeps it findable.

### 4.9 Transcription
- **Off by default.** Settings → Transcription (5.10) turns it on — only once the speech model
  is downloaded; removing the model turns it off again. While it is off nothing records and
  the title bar shows no microphone button.
- **Model:** Whisper large-v3-turbo (the `mlx-community` conversion, fp16, about 1.6 GB),
  running locally on the GPU through MLX. Downloaded on request from pinned URLs into
  `~/.nodio/models/whisper-large-v3-turbo/` (each file streamed to `.part`, checked against
  its SHA-256, then renamed; the download can be cancelled and shows its progress). **Remove…**
  deletes the folder after a confirmation. Audio never leaves the Mac.
- **Sources:** the microphone (default input) and/or system audio (default output, captured
  with a Core Audio process tap: Zoom, Google Meet in a browser, any app; macOS 14.4+), each
  resampled to 16 kHz mono and mixed. macOS asks once for each permission
  (`NSMicrophoneUsageDescription`, `NSAudioCaptureUsageDescription`). At least one source
  must be on.
- **Access:** macOS lists an app under Privacy & Security only after it has asked, so Settings
  → Transcription asks up front. The microphone shows its status (Allowed / Not allowed / Not
  asked yet); **Allow…** shows the macOS prompt (`AVAudioApplication`), **Open System
  Settings…** appears once access was declined. System audio has no readable status: **Ask
  Now…** records it for 1.5 s (discarded), which makes macOS ask, and **System Settings…** opens
  Screen & System Audio Recording. The status is read again when nodio regains focus. The first
  recording also asks, for anything not asked yet. A bare binary (`tauri dev`, started from a
  terminal) can't be granted access — macOS asks for the app that started it and refuses
  silently when that app may not record — so Settings says so and points to `nodio.app`.
- **Start / stop:** the microphone button in the title bar (5.2) or **Start Transcription** /
  **Stop Transcription** in the palette. While recording, the title bar shows a pulsing red
  dot, the elapsed time (`m:ss`, `h:mm:ss` past an hour) and a stop button.
- **Floating recorder:** while recording and the main window isn't the active one (minimized,
  hidden, behind the meeting app), a small always-on-top pill (148×36; the pill is the whole
  window, without a border, under the native window shadow; top-right corner, on every Space)
  shows the same dot, time and stop button; clicking the time brings nodio back.
  It hides when the main window is focused and closes when the transcript is saved.
- **Transcribing:** every complete 30 s window is transcribed while recording (temperature
  fallback, no-speech and silence detection, the previous text as context), so stopping only
  finishes the tail — the indicator then shows "Transcribing…". Language: detected per window,
  or fixed in Settings.
- **Result:** a new note `Recording YYYY-MM-DD HH:MM` in the transcripts folder
  (`[transcription] folder`, default `Recordings`, created on first use; `""` = the root), named
  like any new note (4.2), then opened, with a toast. The note: the title, a muted line
  `Recorded HH:MM–HH:MM · N min · microphone + system audio`, then paragraphs starting with
  their offset in bold (`**12:04** …`), split at pauses over 2 s or every minute of speech.
  No speech → `_No speech was recognized._`. The audio itself is never written anywhere.

## 5. Window & Layout

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ ● ● ●  [▤]   trips / Lisbon                          [⌘] [◐] [👁] [⚙]        │ ← title bar
├───────────────┬──────────────────────────────┬───────────────────────────────┤
│ ⌂ Home        │ # Lisbon                     │  Lisbon                       │
│ ⌕ Search      │                              │                               │
│               │ - [x] book flights           │  ☑ book flights               │
│ PINNED        │ - [ ] hotel                  │  ☐ hotel                      │
│  Budget       │                              │                               │
│               │ | Day | Cost |               │  Day   Cost                   │
│ NOTES         │ |-----|------|               │  Mon   120                    │
│ ▾ trips       │ | Mon | 120  |               │  Tue    80                    │
│    Lisbon     │ | Tue | 80   |               │  Total 200                    │
│    Oslo       │ | Total | =SUM(B) |          │                               │
│ ▸ work        │                              │  ▇▇▇▇▇▇ ▇▇▇▇                   │
│   Ideas       │ ```chart ...                 │                               │
├───────────────┤                              │                               │
│ notes  ⎇ main●│                              │                               │
└───────────────┴──────────────────────────────┴───────────────────────────────┘
   sidebar           editor                          preview (toggle)
```

Three regions, left to right:
1. **Sidebar** — shown by default, hideable (`⌘\`).
2. **Main area** — the home screen (see 7) or the open note's editor.
3. **Preview** — for the open note, shown by default, hideable (`⌘⇧P`).

The **note panel** (5.14), hidden by default (`⌘⌥\`), adds a fourth region at the right edge.

### 5.1 Look
- Native Apple feel: system font (SF Pro) for chrome, standard traffic lights with an overlay
  title bar (`titleBarStyle: "Overlay"`, `hiddenTitle: true`), sidebar with vibrancy
  (sidebar material), native context menus, standard macOS shortcuts and menu bar.
- Transparency (Settings → Appearance, `[ui] transparency`, off by default): the sidebar and
  the title bar let the blurred desktop show through the window material (45% of the theme's
  sidebar color over it, so text stays legible); the main area (home, editor, preview) stays
  opaque. Off: the sidebar and the title bar are the opaque sidebar color.
- Respect Reduce Motion, Reduce Transparency (forces transparency off) and Increase Contrast.
- Regions separated by whitespace and 1px hairlines (`border`), not boxes or shadows. Like
  zora, the sidebar and the title bar share one material and the main area is a pane set into
  the window below the title bar: hairline top and left edges, a 12px top-left corner (square
  when the sidebar is hidden; edge to edge in focus and zen mode).
- Icons: 1.5px-stroke monochrome line icons, 16px, `text-muted`, `text` on hover with a subtle
  neutral fill. The accent color only marks small signals: focus ring, selection, links,
  checked boxes, the active sidebar item's text.
- Corners: 6px on interactive elements, 12px on floating panels, dialogs and the main pane.
- Motion: 120–150ms ease-out fades; panels slide down 8px while fading in; closing is instant;
  hover states fade in 140ms. No bounce. Off under Reduce Motion.
- No hardcoded colors in components — CSS custom properties from the active theme (see 10).

### 5.2 Title bar
- 52px tall, always visible, draggable (`data-tauri-drag-region`). The traffic lights sit at
  (19, 29) (`trafficLightPosition`, as in zora) and every control of the bar is centred on
  their line.
- **Left:** traffic lights, then the sidebar toggle icon (`⌘\`), then back / forward arrows
  (note history, `⌘[` / `⌘]`).
- **Center-left:** breadcrumb of the open note — folder segments (muted, clickable: reveal in
  sidebar) and the note title. On the home screen: "Home". A muted `· edited` suffix
  appears only when autosave is off and there are unsaved changes.
- **Right:** icon-only controls:

  | Icon | Action | Shortcut |
  |------|--------|----------|
  | ⌘ (command) | Command palette (see 5.5) | `⌘K` |
  | Pin | Pin / unpin the open note (only with a note open) | `⌘⇧D` |
  | Theme | Appearance: System / Light / Dark list | `⌘⇧L` |
  | Image | Insert an image at the cursor (native file picker; see 7) | — |
  | Open circle with a dot | Zen mode (see below), highlighted while it is on; only while a note's editor shows | — |
  | Wrapped line (before the arrows) | Wrap / unwrap the editor's long lines (soft wrap ↔ sideways scrolling; `[editor] line_wrapping`, also Settings → Editor, the View menu and `Toggle Line Wrapping` in the palette); highlighted while lines wrap; only while the editor shows | — |
  | Arrows (before the pencil) | Expand the editor to the full width / narrow it back to the readable column — the same editor, nothing else changes (only while the editor shows; `[ui] editor_full_width`) | — |
  | Pencil | Show / hide the editor (only with a note open; grayed out while the preview is hidden) | `⌘E` |
  | Arrows (before the eye) | Expand the preview to the full width / narrow it back to the readable column (only while the preview shows; `[ui] preview_full_width`); on the home summary the same icon widens / narrows the summary (`[ui] home_full_width`) | — |
  | Eye | Show / hide the preview (only with a note open; grayed out in read mode) | `⌘⇧P` |
  | Screen (after the eye) | Present the note as slides (see 8.10); only while the open note is a presentation (`view: slides`) and presentation mode is on (`[ui] presentation`) | — |
  | Microphone | Start a transcription (only while transcription is on, 4.9); while recording it gives way to the red dot, elapsed time and a stop button | — |
  | Window with a right column | Show / hide the note panel (see 5.14); only with a note open | `⌘⌥\` |
  | Sliders | Settings (see 5.10), always last — the same icon as kayet's | `⌘,` |

- **Focus mode** (`⌘⇧J`, palette): hides the sidebar, the note panel and the title bar (title bar reveals on
  hover of the top 52px, as in kayet); `Esc` or `⌘⇧J` leaves it.
- **Zen mode** (title bar icon, `View → Zen Mode`, palette): for writing. Only while a note's editor
  shows — not on the home screen, in read mode, in the spreadsheet view or for `config.toml`;
  going there ends it. Hides the sidebar, the note panel, the preview, the title bar and the
  traffic lights, centers the text in the readable column with equal margins (whatever the editor
  width setting; the Markdown of a spreadsheet stays wide), hides line numbers, and dims everything but the paragraph being edited (a run of non-blank lines;
  every paragraph a selection touches). The pointer in the top 52px brings the title bar and the
  traffic lights back, until it has been away for 800ms or typing goes on (as in kayet). The icon
  again, the palette or `Esc` (not with vim mode on) leaves it. Not remembered between launches.

### 5.3 Sidebar
- Default width 248px, resizable by dragging its edge (min 200, max 420), persisted. The edge
  draws no line of its own, only a small grip (4 × 32 px, `--border`, `--text-muted` on hover
  and while dragging) in its vertical middle; the whole edge height is draggable.
  Hidden / shown with `⌘\`, the title bar icon, `View → Sidebar` or the palette; state persisted.
- Top items (icon + label): **Home** (`⌘⇧H`), **Library** (`⌘⇧Y`), **Search** (`⌘⇧F`), **New Note** (`⌘N`),
  **New Folder** (`⌘⇧N`).
- **Where new notes and folders go** (top items, the Notes header's icons, `⌘N` / `⌘⇧N`,
  `File` menu, palette): inside the selected folder; next to the selected note (a top-level
  note: the top level); with nothing selected, the top level. Opening a note selects it; a click
  on the tree's empty space clears the selection. A new folder is selected and renamed inline.
- **Pinned** section (only when something is pinned): pinned notes in the user's order
  (drag to reorder), stored per workspace in `~/.nodio/`.
- **New Sheet** (8.11) and **New Slides** (8.10, while presentation mode is on) sit below
  New Note, in the context menu, File menu and palette too.
- **Notes** section: the folder tree. Its header shows **New Note** and **New Folder** icons
  on hover (same rule as above).
  - Folders first, then notes, alphabetical (case-insensitive, natural number order); folders
    can be sorted by name or by last modified (`[sidebar] sort = "name" | "modified"`).
  - Notes are shown by **title** (falls back to file name), folders by name. A note whose
    title differs from its file name shows the file name in the tooltip.
  - Expand / collapse with click, `→` / `←`; open with click or `Enter`; full keyboard
    navigation with `↑` / `↓` when the sidebar has focus (`⌘1` focuses it, `⌘2` the editor).
  - Active note highlighted with a subtle background pill.
  - Hover on a folder shows a `+` (new note in this folder); hover on a note (also in Pinned)
    shows **Pin / Unpin** and **Move to Trash** icons at the row's right end (trash asks first
    and can be undone, like the context menu's).
  - Context menu (native): New Note, New Folder, Rename, Duplicate, Pin / Unpin, Reveal in
    Finder, Open in kayet (notes only, also in the palette; shown while the kayet text editor is
    installed — found by its bundle id, checked at startup and when the window gets focus; unsaved
    changes are saved first), Copy Path, Move to Trash. On the daily notes folder (4.8) it also offers **New Daily
    Note** (Open Today's Note), on the transcripts folder (4.9) **Start Transcription** (while
    transcription is on and nothing is recording); when that folder is the root, the menu of the
    tree's empty space does.
  - Drag and drop moves notes and folders (images follow, see 4.4): drop on a folder, on a note
    (its folder) or on empty space (the top level); the target folder is tinted, a collapsed
    folder opens after hovering it briefly, the tree scrolls near its edges, `Esc` cancels.
    Pointer events, not HTML5 drag and drop (the webview's native file drops swallow those).
    Dropping files from Finder
    copies `.md` files in and imports images into the target folder's `.img/` (with a new note
    linking them when no note is open).
  - Expanded folders persisted per workspace; live updates from the file watcher.
- **Footer** (32px, hairline above): the workspace with an up chevron: its whole path
  (`~/…`) when it fits beside the other indicators, otherwise its folder name; the tooltip has
  the full path (click: recent workspaces menu + `Open Workspace…`), the git indicator (see 4.5), the MCP indicator when the server is on
  (see 4.6).

### 5.4 Editor & preview split
- **One at a time (default):** with a note open, the main area shows either the editor or the
  preview, never both. Showing the preview (eye icon, `⌘⇧P`, `View → Preview`, palette) hides
  the editor; showing the editor (pencil icon, `⌘E`) hides the preview — both shortcuts swap the
  two. The editor shows when a note opens; which one shows is per note for the session (it is
  read mode, below). The shown pane picks up the scroll position of the hidden one.
  The width arrows (§5.2) stay in one place, before the pencil, and act on the pane that shows.
- **Side by side** (`[ui] side_by_side = true`, Settings → Editor): the main area shows the
  editor; the preview takes the right part when shown. Split 50/50 by default, resizable via the
  1px divider (min 30% each), persisted. The rest of this section describes this layout.
- **Preview is shown by default** (side by side); its visibility is a global, persisted toggle
  (`⌘⇧P`, eye icon, `View → Preview`, palette). When the window is narrower than 900px the
  preview overlays instead of splitting.
- `⌘E` (or the pencil icon in the title bar, `View → Toggle Editor`) toggles **Read mode**: the
  editor is hidden and the preview takes the full width — handy for dashboards; `⌘E` again
  returns to the previous layout. Read mode is per note for the session.
- One of the two always shows: the editor can be hidden only while the preview is shown, and
  the preview only while the editor is (not in read mode). The toggle that can't act is
  grayed out and its shortcut does nothing.
- Scroll sync between editor and preview (by source line mapping); clicking a block in the
  preview with `⌥` held moves the editor cursor to its source line.

### 5.5 Command palette
- Spotlight-like floating panel near the top of the window, `⌘K` (or the title bar icon), in
  the same style as kayet / nox: search field, list of commands with their shortcuts
  right-aligned, fuzzy filtering (substring + in-order), `↑` / `↓`, `↵` runs, `Esc` / `⌘K` /
  click outside closes, a muted footer with key hints (`↑↓ navigate · ↵ select · esc close`).
- Lists every command (see 13), context-only ones only when they apply (e.g. table commands
  when the cursor is in a table). Recently used commands come first when the query is empty.
- Below the matching commands, an "Open note" section lists notes whose titles match the
  query, so the palette doubles as quick open.
- Same panel component, different sources:
  - **Quick open** (`⌘P`): all notes by title, folder muted beside it; matches in titles rank
    above matches in paths. `↵` opens, `⌘↵` opens and closes the sidebar. When nothing
    matches, the last entry offers **Create note "…"**.
  - **Search** (`⌘⇧F`): full-text search over all notes (see 5.6).
  - **Go to heading** (`⌘⇧R`): headings of the open note, indented by level.
  - **Switch Theme…** / **Switch Appearance…**: live preview while moving, `Esc` restores.
  - **Move Note To…**: folder list, `↵` moves the open note (with its images).

### 5.6 Search
- Full-text, case-insensitive (smart case: an uppercase letter makes it case-sensitive),
  literal by default, run 150ms after typing pauses, over the notes as saved plus the open
  note's buffer. Titles, tags (`#tag` or `tag:name` filters) and body are searched.
- Results grouped by note (title + folder), each with up to 3 matching lines with the match
  highlighted; `↵` opens the note and selects the match, centered.
- Backed by an in-memory index (see 11.2), so a search over ~10,000 notes stays under 50ms.

### 5.7 Tabs
- No tabs in v1. One note at a time, with back / forward history (`⌘[` / `⌘]`, last 50
  notes) and quick open (`⌘P`) as the way to jump around. (Tabs are a post-v1 idea.)

### 5.8 Toasts & notices
- Non-blocking toasts bottom-right, 4s: "Moved to Trash — Undo", config errors, a missing
  theme, a failed image import, git errors.

### 5.9 Dialogs
- In-app sheets as in kayet (bold title, muted message, right-aligned buttons, default button
  filled and focused, destructive button on the left, `Esc` cancels, `Tab` cycles): delete
  note / folder, unsaved changes (only with autosave off), workspace missing, image cleanup.
- File / folder pickers stay native.

### 5.10 Settings
- `⌘,`, the title bar's settings icon or `Settings…` in the palette open the **Settings panel**: a
  centered floating panel over the dimmed window (like kayet), with tabs in a toolbar
  (icon above name, `←` / `→` switch) under a title bar ("Settings", centred, with a close
  button × on the right — like kayet and zora); `Esc`, `⌘,` or a click outside close it too.
  Above the settings of each tab: "Saved to ~/.nodio/config.toml" with **Edit as Text File**:
  - **General** — workspace (`Change…`; `Reset to Default` — shown only when another folder is
    open — switches back to `~/.nodio/workspace`, creating it if needed), home screen (see 7) and its widgets, new-note naming,
    autosave, automatic update checks with a **Check Now…** button (see 5.12).
  - **Appearance** — theme, appearance mode, UI font size, editor font (mono / system / custom)
    and size, line height, readable line width, clickable links in the preview (on),
    presentation mode (on, see 8.10) and, while it's on, revealing slides step by step (on).
  - **Editor** — editor and preview side by side (off), edit in the preview (on, see 8.9),
    spell check, smart Markdown, table auto-format, vim keys (off).
  - **Sheets** — number locale (decimal / thousands separators), default currency, date
    format, inline formulas on/off (see 8.6).
  - **MCP** — **MCP server** on/off switch (see 4.6), access level (read only /
    read & write), port, status line (running at `http://127.0.0.1:7339/mcp` · n clients),
    token (masked, Copy / Regenerate), and **Copy client config** buttons that put a ready
    snippet on the clipboard for Claude Code (`claude mcp add …`), Claude Desktop (stdio bridge
    JSON) and a generic HTTP client.
  - **Transcription** — **Transcription** on/off switch (grayed out until the model is
    downloaded, 4.9), the speech model row (**Download · 1.6 GB** / progress bar with
    **Cancel** / "Downloaded · 1.6 GB" with **Remove…**; Remove is grayed out while recording),
    record the microphone, record system audio, microphone access (status with
    **Allow…** / **Open System Settings…**), system audio access (**Ask Now…**, **System
    Settings…**; 4.9), language (Detect automatically or a fixed one)
    and the transcripts folder.
  - **Terminal** — the `nodio` command (see 4.7): **Install Command Line Tool…**, or, once
    installed, "Installed in /usr/local/bin" with a green dot and **Uninstall Command Line
    Tool…**, above a note that the command works on the notes directly (MCP limits don't apply).
- The panel is 640px wide and sized to the open tab: switching tabs glides it to the new height
  (it stays centred; no motion with Reduce Motion).
- Every change applies and is saved immediately. `Edit as Text File` opens
  `~/.nodio/config.toml` in nodio's editor (as a note outside the workspace); saving applies it.

### 5.11 About
- `nodio → About nodio` (or `About nodio` in the palette) shows a floating panel centred over the
  dimmed window, like kayet's (not the native About box): a title bar ("About", centred, close
  button × on the right), the app icon, name, version, a **Check for Updates…** action, the description
  "The minimalistic note taking app for macOS", a link to the project website
  ([wittchen.io/p/nodio](https://wittchen.io/p/nodio/)), a link to the source code on GitHub
  (`pwittchen/nodio`) and the author, Piotr Wittchen
  ([wittchen.io](https://wittchen.io)).
- It closes with `Esc`, its close button or a click outside and never touches the open note;
  links open in the default browser. Update check results appear over the panel.

### 5.12 App updates
- nodio looks for a newer release on GitHub (the latest non-draft, non-prerelease release of
  `pwittchen/nodio`) ~10s after launch and once a day while running, unless
  `[updates] check_automatically = false`. Development builds never check on their own.
- `nodio → Check for Updates…` (or the palette, About or Settings → General) checks right away and also
  reports when nodio is up to date (toast) or the check failed.
- A newer version is offered in a dialog (5.9): **Update**, **Skip This Version** (stored as
  `[updates] skipped_version`; automatic checks don't offer it again, a manual check still
  does) or **Later**. An automatic offer never replaces a dialog that is already open.
- **Update** downloads the release's `nodio-macos-<arch>.dmg`, verifies that the app inside has
  a valid signature from the same Developer ID team as the running app and replaces the running
  `nodio.app` with it (asking for an administrator password if its folder isn't writable; the
  old app is restored if that fails). nodio then saves the open note (or asks, with autosave
  off) and restarts; if that is cancelled, the new version starts next time. The restart is
  in place: nodio quits first and the new version opens once it has exited, so only one nodio
  runs and the Dock shows a single icon.
- When nodio can't update itself (unsigned build, run from a disk image or a translocated copy,
  no `.dmg` for its architecture) the release page opens in the browser instead; when the
  install fails, a dialog offers the release page.
- The `hdiutil`, `codesign`, `ditto` and `osascript` system tools do the disk-image, signature
  and privileged work; downloads use the app's existing HTTP client.

### 5.13 Closing the window

- Like a native macOS app (e.g. zora), the window's close button (and `Window → Close Window`)
  hides the window; nodio keeps running in the Dock with the open note, the MCP server and
  the watcher. A full-screen window leaves full screen first. With autosave on, the open note
  is saved; with it off, unsaved edits simply stay in the editor.
- Clicking the Dock icon, choosing a menu command or `nodio open` shows the window again where
  it was. `⌘Q` (`nodio → Quit`) quits.

### 5.14 Note panel
- A panel at the window's right edge about the open note, hidden by default. Shown / hidden with
  `⌘⌥\`, the title bar icon, `View → Note Panel` or `Toggle Note Panel` in the palette; state
  and width persisted (`[ui] note_panel_visible`, `note_panel_width`: default 240px, min 200,
  max 420, resized by its edge like the sidebar). Only with a note open; never on the home
  screen, for `config.toml`, in focus or zen mode or while presenting.
- It shares the sidebar's material. When less than 480px would be left for the note, it lies
  over the note's right edge instead of squeezing it.
- Sections, top to bottom; a section with nothing to show is left out:
  - **Outline** — the headings, indented by level. A click goes to the heading in the visible
    pane (read mode stays on). The current section is highlighted: the cursor's, in read mode
    the one at the top of the preview.
  - **Tasks** — done / all in the header (`3/7`), then the open tasks. The checkbox completes
    a task (an undoable edit of its line, as in the preview); its text goes to the line.
  - **Linked from** / **Links to** — the backlinks (4.2) and the existing notes this one links
    to, by title. A click opens the note.
  - **History** — in a git repository (4.5): the commits that changed the note, newest first,
    with their relative time (author and date in the tooltip); 8, then **Show n more**. A click
    shows the note as of that commit in a read-only Quick Look panel.
- **Info** stays at the bottom in small muted text: words, reading time (200 words a minute),
  modified and created (relative; the exact time in the tooltip).
- Apart from completing tasks the panel only shows: no properties to edit, no settings.

## 6. Editor

- CodeMirror 6, Markdown mode, no gutter / line numbers by default (`[editor] line_numbers`).
- Soft wrap by default (`[editor] line_wrapping`, Settings → Editor or the title bar's wrap icon; off: long lines scroll
  horizontally), readable max line width (~72ch, configurable) centered in the editor pane.
- Font: monospace (SF Mono) by default, optional system font; 15px, line height 1.6.
- Subtle Markdown highlighting (weights and opacity; accent only for links, inline code muted).
- **Editor width** (the arrows icon before the pencil, `View → Editor Full Width`, palette,
  Settings → Appearance; `[ui] editor_full_width`, persisted): the readable column, or the text
  spanning the whole editor pane. Nothing else changes — same font, highlighting and gutter.
- **Smart Markdown** (as in kayet): `Enter` continues lists, numbered lists (renumbered),
  task lists (`- [ ] `) and quotes; empty item ends the list; `⌘B` / `⌘I` / `⌘⇧X` (strike) /
  `⌘⇧M` (`==highlight==`) / `⌘⇧C` (inline code) toggle; pasting a URL over a selection makes a link; `⌘L` toggles a
  task checkbox on the current line(s) (`- ` → `- [ ] ` → `- [x] `).
- **Slash menu**: typing `/` at the start of an empty line opens a small inline menu (same
  look as the palette) to insert blocks: Heading 1–3, Bullet list, Numbered list, Task list,
  Quote, Code block, Divider, **Table**, **Chart**, Image…, Callout (`> [!NOTE]`), Emoji…. `Esc`
  or a space dismisses it and leaves the `/`.
- **Emoji**: typing `:` plus a shortcode (GitHub / Slack names, e.g. `:tada`, `:+1`) opens the same
  inline list, filtered by shortcode, tag and description (`:party` finds 🎉); accepting inserts
  the Unicode character, so the note stays plain text that renders anywhere. Typing a whole known
  `:name:` converts it too (`⌘Z` brings the text back). It opens only after a space, line start or
  opening punctuation, with two or more characters not starting with a digit (`12:30`, `http://`,
  `:)`, `:D` stay as typed), and never in code, URLs or HTML. `Insert → Emoji…` (palette, slash menu
  Emoji…) opens the full list at the cursor. Data: gemoji (MIT), loaded on first use. Part of smart
  Markdown (off with it). The macOS Character Viewer (`⌃⌘Space`) works as in any text field.
- **Table editing** (cursor inside a GFM table):
  - `Tab` / `⇧Tab` move to the next / previous cell (`Tab` in the last cell adds a row),
    `Enter` inserts a row below (on an empty last row it leaves the table), `⌥↑` / `⌥↓` move the row, `⌥⇧←` / `⌥⇧→`
    move the column.
  - The table is re-aligned (pipes padded so columns line up; wide CJK/emoji aware) when the
    cursor leaves it or on save. Off with `[editor] table_autoformat = false`. Alignment colons
    in the delimiter row are preserved.
  - Palette commands: Insert Row Above / Below, Insert Column Left / Right, Delete Row /
    Column, Sort Table by Column (rewrites the rows — undoable), Format Table.
  - **Formula assistance**: in a cell starting with `=`, an autocomplete list offers function
    names (with signature and one-line help), column headers (`[Name]`), and table ids
    (`expenses!`). A muted ghost value at the end of the line shows the formula's current result.
- Find / replace in the note: `⌘F` / `⌘⌥F` (bottom bar, as in kayet: case, regex, whole word).
- Spell check (macOS, via the web view) on by default for prose, off inside code and tables.
- Undo history per note for the session (kept when switching between notes).
- Standard shortcuts: `⌘Z` / `⌘⇧Z`, `⌘A`, `⌘+` / `⌘-` / `⌘0` zoom.
- Large notes (over ~5MB) open without preview, sheets and smart editing, with a toast saying so.

## 7. Home Screen

The home screen fills the main area when no note is open: at launch, after closing the open
note (`⌘W`), via **Home** in the sidebar, `⌘⇧H` or the palette. Its content is configurable
(`[home] screen`, Settings → General):

| `screen`      | Shows                                                                     |
|---------------|---------------------------------------------------------------------------|
| `"summary"`   | **Default.** The summary dashboard (7.1).                                 |
| `"last_note"` | Reopens the last open note at launch (falls back to summary). `⌘⇧H` / Home still shows the summary. |
| `"library"`   | The library of all notes (7.2).                                           |
| `"note"`      | A chosen note (`[home] note = "Dashboard.md"`, relative to the workspace) in read mode — build your own dashboard out of tables, formulas and charts. Falls back to summary if missing. |

The summary and library can always be reached from the palette (`Show Summary`,
`Show Library`, `⌘⇧Y`) whatever the setting.

### 7.1 Summary
A single scrollable column (max 880px wide, centered), a header greeting by the time of day —
"Good morning" (5:00–11:59), "Good afternoon" (12:00–17:59), "Good evening" (18:00–4:59;
checked each minute) — over a muted line with the workspace name and its size
("nodio · 214 notes · 38 folders · 52,310 words"),
then **widgets**, each a borderless section with a small uppercase muted heading. Which widgets
show is set in Settings (checkboxes, `[home] widgets`); they are arranged on the home screen
itself in rows of columns, each column a stack of widgets. Hovering a widget shows a drag
handle (grip icon) left of its heading and a remove button (`×`) right of it. Dragging a widget
by its handle:
- onto another widget's left or right quarter puts it in a column of its own beside that
  widget's column, in the same row (`[home] beside`);
- onto the rest of a widget puts it above or below that widget — in its column when the row has
  several columns (`[home] below`), else in a row of its own;
- onto the free space under a shorter column (e.g. beside a tall Recent) stacks it at the
  bottom of that column, so several widgets can sit beside one;
- onto the space between rows (or after the last one) puts it in a row of its own.

An accent line shows where it will land; `Esc` cancels. Columns in one row share its width and
wrap below each other when the column is too narrow (under ~240px each); a column left alone in
its row becomes one row per widget. The remove button asks every time ("Remove “Tasks” from
the home screen?", Remove / Cancel) before hiding the widget; Settings shows it again. A widget
turned on in Settings starts a row of its own at the end.

- **Today** — today's date (weekday, day, month, year) in the system's locale and the current
  time on a 24-hour clock (`HH:MM`, ticking each minute). Off by default.
- **Weather** — the current conditions: a line icon, the temperature, a short label, today's
  high / low and the city. The location is approximate, from the public IP address
  (ipwho.is); the conditions come from Open-Meteo (no account, no key; refreshed every 20
  minutes). In °C by default; **Settings → General → Temperature unit** (shown while the
  widget is on) switches it to °F. Offline, it says "Weather unavailable" (or
  keeps the last reading). Off by default.
- **Daily Note** — today's daily note (4.8): its title (click opens it) with its open / done
  task counts, then up to 8 of its tasks — open first, then done — each checkbox clickable as
  in Tasks (`N more` opens the note); a note without tasks shows its first lines instead.
  Without a note for today: "No note for today yet." and **Create Today’s Note** (as
  `⌘⇧T`). Below, **Previous:** the latest earlier daily note, with its open task count. Daily
  notes are the `YYYY-MM-DD.md` files of the daily folder; at midnight the widget moves on to
  the new day. Off by default.
- **Recent** — the 8 most recently modified notes: title, folder, relative time, first line
  excerpt. Click opens.
- **Pinned** — pinned notes as compact cards.
- **Tasks** — open checkboxes across the workspace: total open / done with a thin progress
  bar, then up to 10 open tasks (newest notes first) with their note's title; each checkbox is
  clickable and updates its file (as in the preview, see 8.2). **Filter by note** opens a menu
  of the notes with tasks (most open first, with their open count; `All Notes` on top): the
  widget then shows only that note's tasks — open first, then done — with its own open / done
  counts and each task's line, and the filter shows as a chip (the note's title; click to pick
  another note, `×` to clear). The filter follows the note when it is renamed or moved and is
  reset when the workspace switches; it isn't persisted. `Show all` opens a full task list
  (grouped by note, filter open / done / all).
- **Stats** — tiles: notes, folders, words, images, tables, charts; reading time total.
- **Activity** — a 16-week grid (GitHub-style squares, one per day) of notes modified per day,
  from file modification times (and, in git repos, commit dates of `.md` files from the last
  16 weeks of local history). Month labels mark the column where each month begins (the
  first column's month is left out when the next one begins right after it). Hover shows the
  day and count; click lists those notes.
- **Folders** — horizontal bar chart of note count per top-level folder.
- **Git** (only in repositories) — branch, remote, uncommitted changes, last commit.

Default widgets: `["recent", "tasks", "stats", "activity"]`.

### 7.2 Library
- All notes of the workspace as a list (default) or grid of cards (toggle top-right,
  persisted). Each item: title, folder path (muted), excerpt (first ~140 chars of body text),
  tags, modified date, word count. Grid cards are taller (min 220px, excerpt up to 8 lines),
  show the first image as a thumbnail on top (nothing when the note has no image) and leave
  out the folder path.
- Toolbar: filter field (title, tags, folder), folder filter (dropdown with the tree), tag
  filter, sort by Modified / Created / Title / Words (asc / desc). Settings persisted.
- Keyboard: `↑` / `↓` / arrows in grid, `↵` opens, `Space` quick-looks the rendered note in a
  floating panel, `⌘⌫` moves to Trash (with dialog).

## 8. Preview

### 8.1 Rendering
- Live, debounced ~120ms after typing. Pipeline: frontend sends the note text →
  Rust `render_note(text, path)` → `pulldown-cmark` events → tables evaluated by the sheet
  engine (8.3–8.6), chart blocks rendered to SVG (8.7) → HTML → `ammonia` sanitize → injected
  into the preview container. Every block carries `data-line` (source line) for checkbox
  toggling, scroll sync and `⌥`-click.
- Supported: CommonMark, GFM tables, task lists, strikethrough, `==highlight==` (`<mark>`; the
  `==` pair must hug its text, as `**` does: `a == b` stays as written), autolinks (also bare `http(s)://`
  and `www.` URLs, as on GitHub: trailing punctuation and an unbalanced `)` are left out; not in
  code or inside links), footnotes, fenced
  code (lightweight highlighting), GitHub-style callouts (`> [!NOTE]`, `TIP`, `WARNING`…),
  relative images (via `nodio-img://`), front matter hidden, `$…$` math is shown as written
  (rendering math is post-v1).
- Typography mirrors the theme, GitHub-like but more restrained; readable max width ~72ch.
- No scripts from notes ever run. Interactivity (checkboxes, table menus, chart tooltips) is
  the app's own code attached to sanitized output by `data-*` attributes.

### 8.2 Clickable checkboxes
- Task list items (`- [ ]`, `* [x]`, `1. [ ]`, `[X]` too) render as real, enabled checkboxes.
- Clicking one toggles `[ ]` ↔ `[x]` at its source line: applied to the editor buffer as a
  normal edit (one undo step, `⌘Z` in the editor reverts it) and saved immediately (also with
  autosave off — a checkbox click is a deliberate save), so the file on disk is updated.
- Checked items render with muted, struck-through text (`[ui] strike_done_tasks = true`).
- Before writing, the source line is verified to still be the same task item (text matches);
  if the buffer changed in between the toggle is re-resolved by text, or ignored with a toast.
- Checkboxes inside table cells (`[ ]` / `[x]` as a cell's whole content) are clickable too and
  count as booleans for formulas (8.4).
- The same toggle mechanism serves the Tasks widget on the home screen for notes that aren't
  open (read–modify–write with a check that the line is unchanged since indexing).

### 8.3 Computed tables — principles
Tables are ordinary GFM tables. nodio adds spreadsheet behaviour **without leaving Markdown**:
- A cell whose content starts with `=` is a **formula**. The source keeps the formula; the
  preview shows its **value** (hover shows the formula in a tooltip). On GitHub or in any other
  viewer the table is still a valid table, just with the formula text visible.
- Optional per-table **metadata** lives in an HTML comment directly above the table (blank
  lines allowed between). HTML comments are invisible on GitHub and in other renderers:

  ```markdown
  <!-- nodio:table id=expenses format="Amount: 0.00 €; Share: 0%" -->
  | Month | Category | Amount | Share              |
  |-------|----------|-------:|-------------------:|
  | Jan   | Rent     | 1200   | =[@Amount]/SUM([Amount]) |
  | Jan   | Food     | 430.5  | =[@Amount]/SUM([Amount]) |
  | Total |          | =SUM([Amount]) |            |
  ```

- The app **generates metadata only when needed** and only in this form: e.g. naming a table
  when a chart or a formula in another table needs to refer to it, or storing a column format
  picked from the UI. nodio never creates sidecar files for sheet features.
- Directive attributes (`key=value`, value quoted when it has spaces):
  - `id` — table name: letters, digits, `_`, `-`; unique within the note. Without an `id`,
    tables can be referenced as `table1`, `table2`, … by their order in the note.
  - `format` — per-column display formats, `Column: pattern` pairs separated by `;`
    (see 8.5). Formats affect display only; the stored values are untouched.
  - `options` — **dropdown columns** (Notion's select): `Column: option, option, …` pairs
    separated by `;`, e.g. `options="Status: Todo, Doing, Done; Priority: Low, High"`. A
    column may have no options yet (`Tags:`). An option may name its color with `=`:
    `Status: Todo, Paid=green, Cancelled=gray` — `gray`, `brown`, `orange`, `yellow`, `green`,
    `blue`, `purple`, `pink`, `red` (case-insensitive; anything else after `=` is part of the
    name). Options can't contain `,` `;` `=` `"` `|` `<` `>` (removed when written from the UI). Cells keep the option as plain text, so formulas,
    filters, grouping and GitHub all see the value; a value that isn't an option is allowed.
  - `chart` — reserved for a future inline chart shortcut.
  - Unknown attributes are preserved and ignored.

### 8.4 Formula language
Deliberately small and Excel-like. Function names are case-insensitive.

**Values**: number, text, boolean, date, blank, error. Cell values are parsed from Markdown:
- inline formatting stripped (`**12**` → 12, `` `x` `` → "x", links → their text);
- numbers: optional sign, digits with thousands separators and decimal mark per the locale
  setting (default: `,` thousands / `.` decimal; space and `'` thousands always accepted),
  currency symbols / codes before or after (`€`, `$`, `zł`, `PLN`…) and a trailing `%`
  (÷100) are accepted;
- booleans: `[x]` / `[X]` / `true` / `yes` / `✓` → TRUE, `[ ]` / `false` / `no` → FALSE;
- dates: ISO `YYYY-MM-DD` (and `YYYY-MM-DD HH:MM`); anything else is text; empty is blank.

**Operators**: `+ - * / ^`, unary `-`, `%` postfix, `&` (text concat), comparisons
`= <> < <= > >=`, parentheses. Date − date = days; date ± number = date.

**References** (data rows are numbered from 1, the header row is not a data row; columns are
lettered A, B, C… from the left):

| Form                  | Meaning                                                      |
|-----------------------|--------------------------------------------------------------|
| `B2`                  | Column B, data row 2                                          |
| `B2:D5`               | A rectangular range                                           |
| `B` or `B:B`          | Whole column B (see summary rows below)                       |
| `$B$2`, `$B2`, `B$2`  | The same cell; `$` keeps that part fixed when the formula is copied (8.11) |
| `[Amount]`            | Whole column by header name (case-insensitive, trimmed)       |
| `[@Amount]`, `@B`     | The cell of that column in the formula's own row              |
| `expenses!B2`, `expenses![Amount]`, `table2!B:B` | The same, in another table of the note (by `id` or `tableN`) |

**Summary rows.** Whole-column references (`B`, `[Amount]`) cover every data row of the table
**except summary rows**: the trailing rows of the table in which every non-empty cell other
than the first is a formula, and at least one formula aggregates a whole column. This lets you
write several footer rows (`Total`, `Average`, `Max`…) that don't count each other. Explicit
ranges (`B1:B10`) always mean exactly what they say.

**Functions (v1)**:
- Aggregates: `SUM`, `AVG` (alias `AVERAGE`), `MIN`, `MAX`, `COUNT` (numbers), `COUNTA`
  (non-blank), `COUNTBLANK`, `MEDIAN`, `PRODUCT`, `STDEV`, `COUNTIF(range, criterion)`,
  `SUMIF(range, criterion[, sum_range])`, `AVGIF(range, criterion[, avg_range])`.
  Criteria as in Excel: `">100"`, `"Food"`, `TRUE`.
- Tasks: `CHECKED(range)` (count of TRUE), `PROGRESS(range)` (checked ÷ non-blank, a percent).
- Math: `ROUND(x[, digits])`, `FLOOR`, `CEIL`, `ABS`, `SQRT`, `POW`, `MOD`.
- Logic: `IF(cond, a[, b])`, `AND`, `OR`, `NOT`, `ISBLANK`, `IFERROR(x, fallback)`.
- Text: `CONCAT`, `LEN`, `UPPER`, `LOWER`, `TRIM`, `LEFT`, `RIGHT`.
- Date: `TODAY()`, `NOW()`, `DATE(y, m, d)`, `DAYS(end, start)`, `YEAR`, `MONTH`, `DAY`,
  `WEEKDAY`.
- Lookup: `LOOKUP(value, search_range, result_range)` (first exact match).

Aggregates skip blanks and text; arithmetic treats blank as 0.

**Errors** render as a muted red badge with a tooltip explaining them: `#REF!` (unknown cell,
column, header or table), `#NAME?` (unknown function), `#VALUE!` (wrong type), `#DIV/0!`,
`#CYCLE!` (circular reference), `#PARSE!` (syntax error, with position).

**Evaluation**: in Rust, per note, on every render; a dependency graph across all tables of the
note with cycle detection; deterministic (`TODAY()` uses the local date at render time).
Limits: 10,000 cells per table, 50,000 per note; evaluation time is capped at 50ms per render
(cells not reached yet show a muted `…` and evaluation finishes in the background, then the
preview refreshes). Cross-note references are post-v1.

### 8.5 Display formats
Set in the directive's `format` (or from the preview column menu, 8.6):
- `0`, `0.0`, `0.00`, … — fixed decimals (with the locale's separators and thousands
  grouping); `#` alone = automatic.
- `0%`, `0.0%` — percent.
- Prefix / suffix text around the pattern for currencies and units: `0.00 €`, `$0`, `0 km`.
- `date:YYYY-MM-DD`, `date:D MMM YYYY`.
- `bar` — a number between 0 and 1 (or a percent) shown as a thin progress bar + percent.
Formula results without a format: integers as-is, other numbers up to 4 significant decimals
trimmed; percent if the formula is `PROGRESS(…)`.

### 8.6 Table interactions in the preview
Hovering a table shows a small, muted toolbar at its top-right corner:
- **Add row** (plus) — inserts an empty row after the last data row (before summary rows), or
  the first row of an empty table.
- **Σ Summary row** — adds a `Total` row at the bottom of the source with an aggregate in each
  numeric column (default `SUM`), or removes it when present.
- **Chart** — inserts a ` ```chart ` block below the table with defaults (x = first text
  column, y = numeric columns, type = bar) and gives the table an `id` if it has none.
- **Copy as CSV** (computed values) and **Copy as Markdown** (computed values baked in).
- **Full width / Narrow table** (arrows out / in): the table leaves the readable column and
  spans the preview pane (less its side padding, centered; columns share the width and text
  wraps in cells), or goes back. View state only, never written to the Markdown: remembered per
  note and table (`wide_tables` in the workspace state, see 12), follows the note when it is
  renamed or moved; grouped tables widen as a whole. Export renders tables in the column.

Clicking a column header opens a small menu:
- **Calculate** → None / Sum / Average / Min / Max / Count / Count non-empty / Median /
  Checked / Progress — writes or replaces that column's cell in the summary row (creating the
  row when needed). This is the Notion-style footer calculation, stored as a plain formula.
- **Format** → Automatic / Number (0, 0.00) / Percent / Currency… / Date / Progress bar —
  stored in the table directive.
- **Turn into dropdown** — makes the column a dropdown column (8.3 `options`), its options
  seeded from the column's distinct values in order of appearance (formulas and checkboxes
  left out). On a dropdown column the item is **Dropdown** → **Edit options…** (a comma-separated
  list in a small field, `name=color` included; emptying it, or **Remove dropdown**, makes the
  column plain again), then each option as its tag → **Default** (by position) or one of the nine
  colors with a swatch, the current one checked. Submenus go back one level at a time.
  Only the directive changes, never the cells.
- **Sort ascending / descending** — view-only sort of the preview (not written to the file;
  cleared when the note is reopened). `Sort Table by Column` in the palette rewrites the file.
- **Filter…** — view-only filter by a value / condition, shown as a small chip above the table.
- **Group by <column>** / **Ungroup** — like Notion's grouping: the table shows as one table
  per distinct value of the column (e.g. one per year), each under a small heading with the
  value and its row count. Groups are ordered by value (numbers and dates ascending, text in
  natural order, blank cells last as "No value"; checkboxes as Checked / Unchecked). Data rows
  keep their computed values; each group gets its **own summary rows**, re-evaluated over that
  group's rows (a `Total` row shows the year's total). A "Grouped by <column>" chip above the
  groups ungroups with its `×`. Sort and filter apply inside every group (a group left with no
  rows is hidden). Charts and formulas elsewhere still see the whole table.
  Grouping is **preview-only and never changes the Markdown**; it is remembered per note and
  table (`table_groups` in the workspace state, see 12), follows the note when it is renamed or
  moved, and is ignored when the table or column no longer exists or a column has more than
  100 distinct values. Export renders tables ungrouped. The welcome note ships with one grouped
  table (by Year) next to ungrouped ones.

**Dropdown cells.** Data cells of a dropdown column render their value as a small tag tinted
by the option's color (theme token `tag-<color>`), else by its position (`chart-1…chart-8`,
cycling; a value that isn't an option is an
outlined, muted tag; summary rows and formula cells render as usual). Clicking one — whether
with editing in the preview on (8.9) — opens a picker under it: a field to find or add an option,
the options as tags with a check on the current one, and **Clear** when the cell has a value.
Typing filters; `Enter` picks the exact or only match, otherwise adds the typed text: it is
written to the cell **and** appended to the column's options. Picking changes only the cell's
row line (kept aligned like a cell edit, 8.9); adding an option also rewrites the directive line.

All edits made from the preview go through the editor buffer (undoable) and are saved
immediately, like checkboxes.

**Inline formulas** in prose: inline code starting with `=` — `` `=SUM(expenses![Amount])` `` —
is evaluated and shown as its value (formatted like a number in the table's column format when
it refers to a single column — for `SUMIF` / `AVGIF` the summed column, for `LOOKUP` the result
column; counts such as `COUNT`, `COUNTIF` and `CHECKED` stay plain numbers). Tables of the same note are in scope. Can be turned off
(`[sheets] inline_formulas = false`), then such code renders as code.

### 8.7 Charts
A fenced code block with the info string `chart` renders as a chart. The body is a tiny
`key: value` format (a YAML subset), readable as plain text on GitHub:

````markdown
```chart
type: bar            # bar | hbar | line | area | pie | donut | scatter
data: expenses       # table id / tableN in this note; default: the nearest table above
x: Month             # column for categories / x axis
y: Amount, Budget    # one or more numeric columns (series)
group: sum           # how rows with the same x are combined: sum | avg | min | max | count | none
title: Monthly spending
stacked: false
height: 240          # px, 120–600
legend: auto         # auto | top | bottom | none
```
````

- **Types**: `bar` (vertical, grouped or `stacked`), `hbar`, `line`, `area` (stackable),
  `pie` / `donut` (one series; `x` = labels), `scatter` (`x` numeric).
- Data comes from **computed** values, so formula columns can be charted; summary rows are
  excluded. `x` may be a date column (sorted chronologically, time axis).
- Optional `filter: Category = Food` (same criteria as `COUNTIF`), `sort: x | y | none`,
  `limit: N`, `colors: 1, 3` (palette indices).
- Inline data without a table is allowed for quick charts: `values: 3, 5, 2` with
  `labels: A, B, C`.
- Rendered in Rust to SVG: clean axes with hairline gridlines, `text-muted` labels, no 3D, no
  gradients, no chart junk; series colors from the theme's `chart-1…chart-8` tokens so charts
  follow light / dark instantly. Hover tooltips show exact values (app code over `data-*`
  attributes). Values are labelled with the column format.
- Invalid specs render as a small muted error box naming the problem (unknown column, no
  numeric data…), never break the rest of the preview.
- Each chart has a hover menu: **Copy as PNG**, **Save as PNG…** (rasterised in the web view),
  **Copy SVG**, and **Full width / Narrow chart** (arrows out / in): like a table (8.6) the
  chart leaves the readable column and spans the preview pane (less its side padding,
  centered), scaling up with it, or goes back. View state only: remembered per note and chart
  position (`wide_charts` in the workspace state, `chartN` = the Nth chart block of the note),
  follows the note when it is renamed or moved. Export renders charts in the column.
- Sparklines inline in tables: the formula `=SPARK(B2:B13)` (or `SPARK([@Jan]:[@Dec])` across
  a row) renders a tiny line chart in the cell.

### 8.8 Export
- `File → Export as HTML…` / `Export as PDF…` (palette too): the rendered note with computed
  values and charts (SVG embedded, images as `data:` URIs), no app chrome; PDF through the web
  view's print operation (light theme, 0.75in margins), as in kayet.
- `Export Table as CSV…` for the table under the cursor (computed values).

### 8.9 Editing in the preview
- **On by default**; Settings → Editor "Edit in the preview" (`[ui] preview_editing`) turns it
  off, and the preview is then read-only apart from checkboxes (8.2), the table toolbars and
  column menus (8.6) and links. The key replaces the earlier `edit_in_preview` (off by default,
  text only), which is dropped from the config.
- Everything the preview shows can be edited. Clicking a block — paragraph, heading, list item,
  quote, callout, code block, footnote, horizontal rule, chart (rendered or its error box),
  HTML block (its first element: the block's lines) — replaces it in place with a text box
  holding **its Markdown source lines** (as written, markers and fences included). Every such
  block carries `data-end` (its exclusive end line, trailing blank lines excluded) next to
  `data-line`. Images, inline formulas, math and inline HTML edit with the block they are in.
- A table edits **cell by cell** (below) or **as a whole**: the pencil in its toolbar (**Edit as
  Markdown**) opens the table's lines, its `<!-- nodio:table … -->` directive included — for
  renaming headers, adding or removing columns and rows, alignment, the directive.
- **Rows** are added and removed from the row itself: hovering a data row shows a small pill at
  its right end with **Insert row below** (plus) and **Delete row** (trash; no confirmation —
  `⌘Z` brings it back). Not on header or summary rows. Like Add row (8.6) the change is the one
  line inserted (an empty row shaped like its neighbour, pipes and widths kept) or removed.
- Below the content, a click adds **new text at the end of the note** (a muted "Click to add
  text" shows on hover, always in an empty note): it is written as a block of its own (a blank
  line before it when the note's last line isn't blank), before the final newline; an empty
  box writes nothing.
- `⌘Enter` or clicking elsewhere applies the change, `Esc` cancels; emptying the box removes
  the block. Unchanged text writes nothing.
- The change replaces only that block's lines: applied to the editor buffer as one undoable
  edit and saved immediately, like checkboxes (8.2). Before writing, the lines are checked to
  still read as when the edit started; otherwise nothing is written and a toast says so.
- **Table cells** are edited in place, in grouped tables too (a summary cell of a group edits
  the table's summary row): clicking a data or summary cell puts a text input
  with the cell's source (its value or `=formula`) into the cell. `Enter` or clicking elsewhere
  applies, `Esc` cancels, `Tab` / `⇧Tab` apply and move to the next / previous cell (grouped
  and filtered tables: the cells as shown). Only the row's line changes: the cell keeps its
  width when the value fits (padded per the column's alignment), a longer value widens just
  that cell; `|` is escaped and line breaks become spaces. Like block edits it is checked
  against the line as it was when the edit started, undoable and saved immediately. Header
  cells keep their column menu (8.6); checkboxes still toggle; dropdown cells open their picker.
- Links (while clickable, 4.2), checkboxes, `<summary>` of a `<details>` block and the chart and
  table toolbars keep their own click behaviour, as do column headers; chart tooltips still show
  on hover; selecting text to copy it doesn't start an edit; `⌥`-click still reveals the source
  line in the editor.

### 8.10 Presentation mode
- On by default; Settings → Appearance "Presentation mode" (`[ui] presentation`) turns it off,
  and the title bar icon, New Slides, the palette commands and the menu items then do
  nothing / don't show.
  Works like kayet's presentation mode.
- Only a **presentation** can be presented: a note with `view: slides` in its front matter
  (not a large one shown as plain text). It is otherwise an ordinary Markdown note, edited and
  previewed like any other. Other notes have no title bar icon, palette command or working menu
  item for it.
- **New Slides** creates `Slides.md` (`Slides_2.md`, …) with that key, an empty
  title heading and a first `---`, by the rules of New Note (5.3), and opens it in the editor with
  the cursor in the title; the file is then named after the title (4.2).
- An existing note becomes a presentation by adding the key, and stops being one without it. Slides
  are the parts of the note between lines of `---` (three or more dashes, up to three spaces of
  indent, nothing else on the line); such lines inside fenced code blocks and a YAML front
  matter block at the very start don't count (the front matter is never a slide). Slides with
  only whitespace are skipped; a note without separators is one slide.
- The note is rendered once, whole (its `---` lines as an empty comment, so a paragraph above
  doesn't turn into a heading and a list doesn't run on into the next slide), and its top-level
  blocks are grouped into slides by source line: tables, charts and formulas referring to each
  other across slides keep working.
- The screen icon in the title bar (after the eye), `View → Presentation` or `Toggle
  Presentation` in the palette start it from the first slide, showing the note as currently
  edited (unsaved changes included).
- One slide fills the window (over the sidebar, title bar, editor and preview), vertically
  centered when it fits and scrollable when it doesn't, rendered like the preview in larger type
  that scales with the window; read-only (no editing, table and chart toolbars, backlinks;
  checkboxes don't toggle). Previous / next buttons sit on the left and right edges (disabled at
  the very start / end), the slide number and count (`2 / 10`) in the lower right corner. On the
  last slide a button to the left of the count goes back to the first slide.
- By default (`[ui] presentation_steps = true`) a slide is revealed step by step: it opens with
  its first step, and moving forward reveals the next one, then goes to the next slide. A step
  is a block (paragraph, heading, code block, table, chart, quote, callout, image…) or a list
  item, nested items included; consecutive headings are one step. Blocks not revealed yet keep
  their place, so the slide doesn't shift. Moving back hides the last revealed step, then goes
  to the previous slide, revealed in full. With `presentation_steps = false` slides are shown
  whole and moving goes straight between them.
- `←` / `→`, `↑` / `↓`, `Page Up` / `Page Down`, `Space` / `⇧Space` and the previous / next
  buttons move through steps and slides. `Home` goes to the start of the first slide, `End` to
  the last slide, revealed in full.
- A hover-revealed strip at the top (it drags the window, like the title bar) holds an exit
  button; it, `Esc` or `Toggle Presentation` return to the note. Opening another note, going
  home, removing the `view` key or turning presentation mode off ends the presentation too. Changes to the note meanwhile
  (e.g. reloaded from disk) are followed, staying on the same slide and step. A link to a note
  ends the presentation and opens it.

### 8.11 Spreadsheet view
- A note with `view: spreadsheet` in its front matter opens as a **sheet**: its table fills the
  pane as a grid, with the note's charts and text beside it when it has any. It is still an ordinary Markdown table
  with the formulas, formats, dropdowns and limits of 8.3–8.6; elsewhere it reads as a table.
- **New Sheet** creates `Spreadsheet.md` (`Spreadsheet_2.md`, …) with that key and an empty
  table, by the rules of New Note (5.3), and opens it at `A1`. `Toggle Spreadsheet View` (palette)
  adds the key to the open note or removes it.
- `⌘E` / `⌘⇧P`, or the pencil and the table icon that takes the eye's place in the title bar (the
  one that shows is highlighted), swap the sheet and its **text**; never side by side. The text is
  edited without the Markdown helpers: no images, tables, charts, emoji, formatting, slash menu,
  note links, spell check or line wrapping (their icons, menu items and commands don't act); find,
  formula completion and table keys stay. Typing, pasting or deleting that would break the sheet
  (the `view` key gone, a table no longer one, rows cut off from it) isn't applied and a toast
  says so; `Toggle Spreadsheet View` lifts that.
- **Grid:** column letters, then the table's header row (**Name**: what `[Name]` refers to), then
  data rows numbered as formulas count them. Letters, names and row numbers stay in view. Empty
  cells go on past the table; typing in one grows it (at most 10,000 cells).
- **Charts and text:** everything in the note but its tables shows in a pane at the right, as in
  the preview (8.1, 8.7, 8.9: chart tooltips and export, tasks, editing in place, backlinks). It
  is open when there is more than headings; the list icon in the formula bar shows and hides it.
- **Several tables** show as tabs at the bottom, named by their `id` (or `tableN`).
- **Formula bar:** the active cell's name and source; with several cells selected also their sum,
  average and count.
- **Editing:** typing replaces the cell, `Enter` / `F2` / double click edits it (a dropdown cell
  offers its options and **New Option…**). `Enter` / `Tab` apply and move down / right, `⇧` the other way, `Esc`
  cancels, `Delete` clears. `Space` toggles a checkbox. In a formula, functions and `[Column]`
  names complete with `Tab`, and clicking or dragging over cells inserts their reference.
- **Calculate** (`Σ` in the formula bar, right click, the Sheet menu, palette), on the selection:
  - Sum (`⌥=`), Average, Min, Max, Median, Product, Count: a formula in the empty cell under each
    selected column, or right of a selected row; one cell takes the numbers above it, else at its
    left. Filled cells are never overwritten.
  - Percent of Total, Running Total, Difference from Previous: a column of formulas at the right
    (inserted when the next one is taken). A single cell stands for its whole column.
  - Increase / Decrease by %, Multiply by, Round to 2 Decimals: change the numbers in place;
    formulas are wrapped, numbers written with a unit are left alone and counted in a toast.
- **Moving:** arrows, `⌘` + arrows to the edge of the data, `⇧` extends, `⌘A` selects the data.
- **Copying:** `⌘C` / `⌘X` / `⌘V` exchange tab-separated values with other spreadsheets; copied
  within nodio, and by `⌘D` or the fill handle, formulas come along with their relative references
  moved. `$` keeps a reference fixed.
- **Rows and columns** (right click): insert, delete; columns also sort (rewrites the file),
  format, get a **Summary Row** calculation, become a **dropdown** (options and their colors
  included) and **Insert Chart**, as in 8.6. References within the table follow inserted and deleted rows
  and columns (`#REF!` when their cell is gone); references from other tables don't. Renaming a
  column renames it in the table's formulas and directive.
- **Sort View, Filter…, Group by** (right click a column) only change what shows, as in 8.6;
  chips under the formula bar name them and clear them. Rows keep their numbers, which formulas
  refer to. Groups show under a heading with their own summary rows (computed, not editable), the
  whole table's stay last. Moving, copying, pasting, filling, clearing and deleting act on the
  rows shown; a calculation that needs a range is refused when its rows aren't next to each other
  in the table. A row edited out of the filter stays until the selection leaves it. Grouping is
  remembered with the preview's (`table_groups`) and follows a renamed column; sort and filter
  last until the note is closed. Grouping and dropdowns need a named column.
- **Widths:** drag a column's edge, double click it to fit. Kept in the workspace state
  (`sheet_columns`, see 12), never in the Markdown.
- Edits go through the editor buffer: one undo step each (`⌘Z`), saved like typing (4.2); an edit
  inside the table changes only its rows' lines. `⌘`-click follows a link. No presentation mode.

## 9. Data & Metadata Policy (summary)
1. The `.md` files are the single source of truth. Everything nodio shows can be recomputed
   from them alone.
2. Sheet features use only standard Markdown plus invisible HTML comments
   (`<!-- nodio:… -->`) and ` ```chart ` fences — files stay valid, readable Markdown that
   renders sensibly on GitHub.
3. Images: `<note dir>/.img/`. Nothing else is written into the workspace (transcripts are
   ordinary notes, 4.9).
4. App state (config, per-workspace UI state, pinned notes, caches, search index, the speech
   model) lives in
   `~/.nodio/` and can be deleted at any time without losing data.
5. nodio preserves everything it doesn't understand (unknown directive attributes, front
   matter keys, HTML) byte for byte; edits from the preview change only the affected lines.

## 10. Theming

Identical model and file format to kayet and nox, so themes are shared across the family:
- `theme = "nodio"` (default, built-in palette) or the name of a theme file —
  `~/.nodio/themes/<name>.toml` or one bundled from kayet's `themes/` set (`catppuccin`,
  `everforest`, `flexoki`, `github`, `gruvbox`, `kanagawa`, `modus`, `nord`, `rose-pine`,
  `solarized`, `tokyo-night`, `zenwritten`, `1984`, `ayu`, `bluloco`, `vitesse`, `white`).
- `mode = "system"` (default, follows macOS live) | `"light"` | `"dark"`. Single-variant themes
  disable the mode toggle.
- Keys: `bg`, `bg-sidebar`, `bg-elevated`, `text`, `text-muted`, `border`, `accent`,
  `selection`, `caret`, `hl-keyword`, `hl-string`, `hl-number`, `hl-title`, `hl-comment`, plus
  `git-added`, `git-modified`, `git-conflict` (tree git status, see 4.5; built-in values when
  missing), plus nodio's optional `chart-1` … `chart-8`, `positive`, `negative`, `warning`,
  and `tag-gray`, `tag-brown`, `tag-orange`, `tag-yellow`, `tag-green`, `tag-blue`,
  `tag-purple`, `tag-pink`, `tag-red` (dropdown option colors, 8.6; built-in values when
  missing, so a color name always means that hue).
  Missing chart colors are derived from the theme's highlight colors and accent.
- `Switch Theme…` / `Switch Appearance…` (`⌘⇧L`) live-preview in the palette.
- Implemented with CSS custom properties; no hardcoded colors in components.

### Built-in palette `nodio` (indicative)

| Token          | Light       | Dark        |
|----------------|-------------|-------------|
| `bg`           | `#FFFFFF`   | `#161618`   |
| `bg-sidebar`   | `#F7F7F8`   | `#1C1C1F`   |
| `bg-elevated`  | `#FFFFFF`   | `#232326`   |
| `text`         | `#1D1D1F`   | `#EDEDEF`   |
| `text-muted`   | `#8A8A8E`   | `#8A8A8F`   |
| `border`       | `#E6E6E8`   | `#2A2A2E`   |
| `accent`       | `#0891B2`   | `#22D3EE`   |
| `selection`    | `#0891B233` | `#22D3EE33` |
| `positive`     | `#15803D`   | `#4ADE80`   |
| `negative`     | `#DC2626`   | `#F87171`   |
| `git-added`    | `#1A8A3A`   | `#5FD97A`   |
| `git-modified` | `#1F6FD1`   | `#5EA8FF`   |
| `git-conflict` | `#D1242F`   | `#FF5A5F`   |
| `tag-<color>`  | gray, brown, orange, yellow, green, blue, purple, pink, red — darker in light, lighter in dark |
| `chart-1…8`    | muted cyan, indigo, amber, rose, emerald, violet, orange, slate — final values chosen for WCAG AA (3:1 for graphics) against `bg` in both variants |

## 11. Architecture

```
nodio/
├── Cargo.toml                 # workspace
├── crates/
│   ├── nodio-core/            # pure, no Tauri: note model, render pipeline, index
│   │   └── src/
│   │       ├── markdown.rs    # pulldown-cmark → HTML with data-line, callouts, front matter
│   │       ├── check.rs       # tables / formulas / charts problems for agents (MCP)
│   │       ├── tasks.rs       # task list extraction + safe toggle (line + text check)
│   │       ├── tables.rs      # GFM table model, directive parsing, formatting / alignment
│   │       ├── images.rs      # .img paths, references, move / orphan detection
│   │       ├── links.rs       # links between notes: find, rewrite on rename / move, backlinks
│   │       ├── templates.rs   # template placeholders, daily note text
│   │       ├── index.rs       # workspace index: titles, tags, tasks, stats, full-text
│   │       └── sanitize.rs    # ammonia policy (+ SVG allow-list for charts)
│   ├── nodio-sheet/           # formula lexer/parser, values, functions, dependency graph, formats
│   ├── nodio-chart/           # chart spec parser + SVG renderer
│   └── nodio-whisper/         # Whisper on MLX: log-mel, encoder / decoder, tokenizer, decoding (4.9)
├── app/                       # Tauri app (bin)
│   ├── src/
│   │   ├── main.rs            # bootstrap, window, menu bar, nodio-img:// protocol
│   │   ├── commands.rs        # #[tauri::command] handlers
│   │   ├── workspace.rs       # open/switch workspace, tree listing, watcher
│   │   ├── fs_ops.rs          # atomic write, create, rename, move (with images), trash
│   │   ├── git.rs             # gix: discover, branch, remote, status, ahead/behind, activity
│   │   ├── git_files.rs       # tree colors: git status --porcelain (as in kayet)
│   │   ├── git_sync.rs        # Git Sync: proposed message, add + commit + pull + push; Discard
│   │   ├── config.rs          # ~/.nodio/config.toml + per-workspace state
│   │   ├── themes.rs          # bundled + user themes
│   │   ├── export.rs          # HTML / PDF export
│   │   ├── mcp.rs             # MCP server (rmcp, Streamable HTTP on 127.0.0.1) + stdio bridge
│   │   ├── cli.rs             # `nodio <command>`: the binary as a CLI (4.7)
│   │   ├── control.rs         # control socket for `nodio open`, Install Command Line Tool
│   │   ├── update.rs          # update check & install (as kayet)
│   │   └── transcribe/        # recording (cpal), model download / removal, worker, floating recorder (4.9)
│   ├── capabilities/
│   └── tauri.conf.json
├── ui/                        # Svelte 5 + TS
│   ├── App.svelte
│   ├── components/            # Sidebar, TitleBar, Editor, Preview, Palette, Home/*, Library,
│   │                          # Settings, Dialog, Toast, GitIndicator, TableMenu, ChartMenu
│   ├── lib/
│   │   ├── api.ts             # typed invoke / listen wrappers
│   │   ├── editor/            # CodeMirror setup, smart markdown, tables, slash menu, formula completion
│   │   ├── preview.ts         # inject HTML, checkbox / table / chart interactions, scroll sync
│   │   ├── stores.ts          # app state
│   │   └── theme.ts
│   └── styles/                # theme.css, markdown-body.css
├── themes/                    # bundled themes (shared format with kayet / nox)
└── SPEC.md
```

### 11.1 Responsibilities
- **Rust** owns everything touching the disk, git, parsing, formulas and charts. The web view
  has no file-system access; it renders what Rust returns and sends edits back.
- **UI** owns editing (CodeMirror buffer is the live source while a note is open), layout and
  interaction. Edits that originate in the preview (checkboxes, Σ row, formats, chart insert)
  are computed in Rust as text patches (`range → replacement`) for the current buffer text,
  applied by the UI as CodeMirror transactions (undoable), then saved. Block edits in the
  preview (8.9) are the same line patches, built by the UI from the block's `data-line` /
  `data-end`.

### 11.2 Workspace index
- Built at workspace open on a background thread (parallel walk, `ignore` crate rules for
  hidden dirs), then kept current from watcher events. Per note: path, title, tags, headings,
  mtime / ctime, word count, task counts and task lines, table / chart / image counts, image
  references, and a compact full-text representation (lowercased, for substring search).
- Persisted to `~/.nodio/cache/<workspace-hash>/index.json` (versioned) for instant
  start; validated against mtimes on load.
- Feeds the sidebar titles, quick open, search, library and every home widget.

### 11.3 Tauri commands (indicative)

| Command | Description |
|---------|-------------|
| `get_config / set_config` | Configuration |
| `open_workspace(path) -> WorkspaceInfo` | Switch workspace, start watcher + index |
| `list_tree() -> Tree` | Folders and notes with titles |
| `read_note(path) -> String` / `write_note(path, text)` | Atomic read / write |
| `create_spreadsheet(dir) -> path` | A note with an empty sheet (8.11) |
| `create_presentation(dir) -> path` | A note with `view: slides` and an empty title slide (8.10) |
| `create_note(dir) -> path` / `create_folder(dir, name)` | Create |
| `daily_note(date, time) -> CreatedNote` / `create_from_template(dir, template, date, time)` | Daily notes & templates (4.8) |
| `rename(path, name)` / `move_entry(path, dest_dir)` | Rename / move (images and links follow) |
| `trash(path, with_images)` | Move to macOS Trash |
| `import_image(note, bytes \| path) -> rel_path` | Save into `<note dir>/.img/` |
| `unused_images() -> Vec<Image>` | For Clean Up Unused Images |
| `render_note(text, path) -> Rendered` | HTML + headings, tables, tasks, links, backlinks |
| `toggle_task(text, line) -> Patch` | Checkbox toggle patch for the buffer |
| `toggle_task_on_disk(path, line, expected)` | Home Tasks widget (file not open) |
| `table_action(text, table, action) -> Patch` | Σ row, calculate, format, insert chart, sort, format table |
| `eval_formula(text, table, cell, src) -> Value` | Ghost value / autocomplete preview in the editor |
| `search(query) -> Vec<Hit>` | Full-text search |
| `home_data(widgets) -> HomeData` | Summary widgets data |
| `library(query, sort) -> Vec<NoteCard>` | Library listing |
| `git_status() -> Option<GitInfo>` | Repo, branch, remote kind, dirty count, ahead / behind, last commit |
| `note_history(path) -> Vec<NoteCommit>` / `note_version(path, hash) -> String` | Note panel: the commits that changed a note; its text as of one (4.5, 5.14) |
| `git_sync_plan() -> SyncPlan` / `git_sync(message) -> SyncResult` | Git Sync: changes + proposed message; commit + pull + push (4.5) |
| `git_discard()` | Discard: `git reset --hard`, after the user confirms (4.5) |
| `export_html / export_pdf / export_csv` | Exports |
| `list_themes / get_theme` | Themes |
| `check_for_updates / install_update / restart_app` | Updates (5.12) |
| `mcp_set_enabled(bool)` / `mcp_status() -> McpStatus` | Start / stop the MCP server; URL, port, clients |
| `mcp_regenerate_token()` / `mcp_client_config(kind) -> String` | Token and client config snippets |
| `transcription_status() -> TranscriptionStatus` / `transcription_start()` / `transcription_stop()` | Recording state (idle / recording / finishing, elapsed), start, stop (4.9) |
| `transcription_model()` / `transcription_download_model()` / `transcription_cancel_download()` / `transcription_remove_model()` | Speech model: status, download with progress, cancel, remove |
| `transcription_permissions() -> Permissions` / `transcription_request_permission(source) -> Permissions` | Microphone access status; ask macOS for `microphone` / `system_audio` access (shows its prompt, resolves when answered) |
| `open_privacy_settings(pane)` | Open System Settings → Privacy & Security at `microphone` / `system_audio` (fixed URLs) |
| `show_main_window()` | Bring the main window to the front (from the floating recorder) |

### 11.4 Events (Rust → UI)
`fs://changed` (tree / note changed on disk), `index://updated`, `git://changed`,
`theme://changed`, `notice` (toast), `update://checked` (a background check found a newer release), `mcp://status` (server started / stopped,
clients connected), `transcribe://status` (recording state, every second while recording),
`transcribe://model` (model download progress / state), `transcribe://done` (transcript saved: its path).

### 11.5 Security
- Tauri capabilities: no FS / shell access from the web view; all access through commands that
  validate paths are inside the workspace (or `~/.nodio/` for the settings file).
- Strict CSP; no remote scripts; preview HTML always sanitized (`ammonia` with an explicit SVG
  allow-list for chart output); `nodio-img://` serves only image files inside the workspace.
- No network access except the update check, remote images referenced by notes, only while
  the Weather widget is enabled its lookup (7.1), and the speech model download the user
  starts in Settings (4.9; Hugging Face and GitHub, pinned files checked by SHA-256).
- The MCP server (when enabled) listens on `127.0.0.1` only, requires a bearer token, checks the
  `Origin` header (rejects browser origins to prevent DNS-rebinding), uses the same path
  validation as the Tauri commands and never exposes delete.

## 12. Configuration

Location: `~/.nodio/config.toml` (missing keys → defaults, written back).

```toml
[workspace]
path = "~/.nodio/workspace"
recent = []                      # last 5 workspaces

[home]
screen = "summary"               # "summary" | "last_note" | "library" | "note"
note = ""                        # for screen = "note", relative to the workspace
widgets = ["recent", "tasks", "stats", "activity"]   # + "today", "weather", "daily", "pinned", "folders", "git"
beside = []                      # widgets starting a column right of the one before them (same row)
below = []                       # widgets stacked under the one before them (same column)
temperature_unit = "celsius"     # Weather widget: "celsius" | "fahrenheit"

[ui]
theme = "nodio"
mode = "system"                  # "system" | "light" | "dark"
sidebar_visible = true
sidebar_width = 248
note_panel_visible = false       # the panel right of the note (5.14)
note_panel_width = 240
preview_visible = true
side_by_side = false             # editor and preview side by side; false: one at a time
preview_editing = true           # click anything in the preview to edit its Markdown (8.9)
preview_split = 0.5
library_view = "list"            # "list" | "grid"
strike_done_tasks = true
clickable_links = true           # clicking a link in the preview opens it (4.2)
transparency = false             # translucent sidebar + title bar; the note pane stays opaque (5.1)
presentation = true              # present notes with `view: slides` as slides divided by --- (8.10)
presentation_steps = true        # reveal presentation slides step by step instead of whole (8.10)

[sidebar]
sort = "name"                    # "name" | "modified"
show_other_files = false

[notes]
autosave = true
rename_from_title = true
update_links = true              # renaming / moving a note or folder rewrites the links to it (4.2)
daily_folder = "Daily"           # daily notes (4.8); "" = the workspace root
templates_folder = "Templates"   # note templates (4.8); "" = none

[editor]
font_family = "mono"             # "mono" | "system" | font names
font_size = 15
line_height = 1.6
max_line_width = 72
line_numbers = false
line_wrapping = true
spell_check = true
table_autoformat = true
vim = false

[sheets]
decimal_separator = "."
thousands_separator = ","
currency = ""                    # default currency suffix for the Currency format, e.g. "€"
date_format = "YYYY-MM-DD"
inline_formulas = true

[mcp]
enabled = false                  # MCP server on / off (Settings → MCP)
access = "read"                  # "read" | "read_write"
port = 7339                      # 127.0.0.1 only; token is kept in the macOS Keychain

[transcription]
enabled = false                  # can be on only while the speech model is downloaded (4.9)
microphone = true
system_audio = true              # Zoom, Google Meet, … (macOS 14.4+)
language = ""                    # "" = detect; else a code such as "en", "pl"
folder = "Recordings"            # transcripts folder; "" = the workspace root

[updates]
check_automatically = true       # look for a new release at launch and once a day (see 5.12)
# skipped_version = "0.3.0"      # written by Skip This Version
```

Per-workspace state — `~/.nodio/workspaces/<hash>.toml`: table groupings of the preview
(`[table_groups."<note path>"]` with `<table id> = "<column>"`, see 8.6), tables shown at full
width (`wide_tables."<note path>" = [<table id>, …]`, 8.6) and charts likewise
(`wide_charts."<note path>" = ["chart0", …]`, 8.7), column widths of the spreadsheet view
(`sheet_columns`, 8.11), pinned notes, expanded folders, last
open note, note history, library sort / filters, recent palette commands.

## 13. Keyboard Shortcuts (summary)

| Action                         | Shortcut        |
|--------------------------------|-----------------|
| Command palette                | `⌘K`            |
| Quick open note                | `⌘P`            |
| Search all notes               | `⌘⇧F`           |
| Go to heading                  | `⌘⇧R`           |
| New note / new folder          | `⌘N` / `⌘⇧N`    |
| Open today's note              | `⌘⇧T`           |
| Close note (→ home)            | `⌘W`            |
| Home                           | `⌘⇧H`           |
| Library                        | `⌘⇧Y`           |
| Toggle sidebar                 | `⌘\`            |
| Toggle note panel              | `⌘⌥\`           |
| Toggle preview                 | `⌘⇧P`           |
| Read mode                      | `⌘E`            |
| Focus mode                     | `⌘⇧J`           |
| Back / forward                 | `⌘[` / `⌘]`     |
| Focus sidebar / editor         | `⌘1` / `⌘2`     |
| Pin note                       | `⌘⇧D`           |
| Open workspace                 | `⌘⇧O`           |
| Switch appearance              | `⌘⇧L`           |
| Settings                       | `⌘,`            |
| Save (autosave off)            | `⌘S`            |
| Find / replace                 | `⌘F` / `⌘⌥F`    |
| Bold / italic / strike / code  | `⌘B` / `⌘I` / `⌘⇧X` / `⌘⇧C` |
| Highlight (`==text==`)         | `⌘⇧M`           |
| Toggle task checkbox           | `⌘L`            |
| Insert table                   | `⌘⌥T`           |
| Next / previous table cell     | `Tab` / `⇧Tab`  |
| Zoom in / out / reset          | `⌘+` / `⌘-` / `⌘0` |

## 14. Performance Targets
- Cold start to interactive home screen < 400ms on Apple Silicon with a cached index;
  first index of 10,000 notes < 3s (background, UI usable meanwhile).
- Idle memory < 120MB.
- Preview render (incl. tables and charts) for a typical note (< 50KB) < 16ms; formula
  evaluation for a 1,000-row table < 10ms.
- Search over 10,000 notes < 50ms; quick open filter < 10ms.
- Checkbox click → file on disk < 50ms.

## 15. Testing
- `nodio-sheet`: unit tests per function, parser property tests, golden tests for summary-row
  detection, number parsing per locale, error kinds and cycles.
- `nodio-chart`: snapshot tests of SVG output per chart type.
- `nodio-core`: round-trip tests guaranteeing that preview-originated patches change only the
  intended lines (byte-for-byte elsewhere); image move / orphan detection on temp workspaces.
- UI: `vitest` for editor extensions (tables, slash menu, completion); `playwright` end-to-end
  flows (create note, paste image, toggle checkbox, Σ row, insert chart, switch workspace).

## 16. Acceptance Criteria (v1)
1. First launch asks for a working directory (or creates `~/.nodio/workspace` with a welcome
   note); the choice is remembered; it can be changed later from settings, menu and palette.
2. Notes are `.md` files; folders can be created, renamed, moved and deleted from the sidebar;
   changes made outside nodio appear live.
3. Pasting or dropping an image saves it into `.img/` next to the note and inserts a relative
   link that renders in the preview and on GitHub; moving the note keeps its images working.
4. The preview can be shown / hidden; it updates live while typing.
5. Clicking a checkbox in the preview updates the `.md` file on disk, and `⌘Z` in the editor
   reverts it.
6. A table with `=SUM([Amount])`, `=AVG(B)`, `=MIN(…)`, `=MAX(…)` and row formulas
   (`=[@Price]*[@Qty]`) shows computed values in the preview; the Σ / Calculate menus write
   those formulas into the file; the file still renders as a valid table on GitHub.
7. A ` ```chart ` block renders bar, line, area, pie / donut and scatter charts from a table,
   following the light / dark theme.
8. The sidebar can be hidden and shown; the command palette (`⌘K`) and quick open (`⌘P`) work.
9. The home screen defaults to the summary; it can be switched to last note, library or a
   chosen note in settings.
10. When the workspace is a git repository the sidebar footer shows the branch, and the GitHub
    mark when the remote is on GitHub.
11. Light / dark mode follow the system by default and can be pinned; bundled themes work.
12. The app runs on Apple Silicon Macs (macOS 14+) as a signed, notarized `.dmg`.
13. The MCP server can be turned on and off in Settings; when on, an MCP client (e.g. Claude
    Code) can list, search and read notes and get computed table values, and — with read &
    write access — create and update notes; when off, nothing listens.

## 17. Future Ideas (post-v1)
- Tabs / multiple windows; split view of two notes.
- Git: note history from git (commit, pull and push are Git Sync, 4.5).
- Cross-note references in formulas (`budget.md#expenses![Amount]`) and workspace-wide
  queries (e.g. a table of all notes with tag `#book`).
- Broken links in the problems report (`check_note`) and marked in the preview; heading
  completion after `#` in a link.
- Math (KaTeX) and Mermaid rendering in the preview.
- CSV import as a Markdown table; "bake values" (replace formulas with their results).
- Dropdown columns: multi-select (several tags per cell), renaming an option renames it in the
  cells, grouping and sorting by option order, coloring from the cell picker.
- Global capture hotkey and menu bar quick note.
- Note encryption for selected folders.
- MCP: image tools, per-folder access rules, prompts (e.g. "summarize this week's notes").
