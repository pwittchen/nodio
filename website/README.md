# nodio website

Static landing page, served and bundled with [Bun](https://bun.sh), in the style of the kayet,
nox, zora and horin sites.

```sh
bun run dev       # dev server with hot reload (http://localhost:3000), dev.ts
bun run build     # production build into dist/
bun run preview   # build, then serve dist/ (PORT env var, default 3000)
```

- `index.html`, `style.css`, `script.js`: the landing page. Colors are the app's built-in `nodio`
  palette (SPEC.md §10); `theme.js` is the page's System / Light / Dark toggle.
- Look: Linear/shadcn style on top of those colors: hairline borders (`--line`), a light top edge
  on cards and buttons (`--highlight`), 10px buttons and 14px cards, solid text (no gradient text),
  a light beam and a faint 64px grid (with the notebook's margin line) behind the hero, a
  "See what's new" pill to the GitHub releases above the title, and cards lit under the cursor
  (`script.js`). Every home page section after the showcase starts with a small label (`.eyebrow`).
- The window preview is a mock of the app drawn in HTML: the title bar, the sidebar and a note
  with its Markdown source and live preview. `script.js` evaluates the table, the inline
  formulas and the chart from the editable Plan / Spent cells, toggles tasks from the preview
  into the source, and recolors the window with the theme picked under it (`DARK` / `LIGHT`
  tables: the built-in palette and a few of `themes/*.toml`). Keep it in step with the app (SPEC §5,
  §8) and the tables with the bundled themes.
- `docs.html`, `docs.css`, `docs.js`: the documentation, served at `/docs/` (the build copies
  `dist/docs.html` to `dist/docs/index.html` with `../` asset paths). Layout as the nox docs: a
  filterable contents sidebar with a scroll spy, and code blocks colored by `data-lang`
  (`md` with formulas and chart blocks, `sh`, `toml`, `json`) with copy buttons. Keep it in step
  with SPEC.md and `docs/formulas-and-charts.md`, `docs/cli.md`.
- The version pill in the download section is plain HTML, set by `scripts/set-version.sh`
  (run by `scripts/release.sh` and the release workflow, which then deploys the website).
- `llms.txt` (an [llmstxt.org](https://llmstxt.org) index) and `llms-full.txt` (features,
  formulas, charts, MCP, CLI, shortcuts and config in plain text), `robots.txt` and `og.png`
  (the share image, from `promo/01-hero.png`) are copied into `dist/` as is. Keep the `llms`
  files in sync with `index.html`, the README and SPEC.md.
