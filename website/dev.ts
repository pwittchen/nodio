// Dev server with hot reload (`bun run dev`). Bun's `bun ./index.html ./docs.html` serves the docs
// only at `/docs`, but the site links to `/docs/` (what the production build serves), so the docs
// page is registered here under both.
import index from "./index.html";
import docs from "./docs.html";

const root = new URL("./", import.meta.url).pathname;
const port = Number(process.env.PORT ?? 3000);

const server = Bun.serve({
  port,
  development: { hmr: true, console: true },
  routes: { "/": index, "/docs": docs, "/docs/": docs },
  // Plain files the pages link to but don't bundle (llms.txt, robots.txt, og.png).
  async fetch(req) {
    const path = decodeURIComponent(new URL(req.url).pathname);
    if (path.includes("..")) return new Response("Bad request", { status: 400 });
    const file = Bun.file(root + path.slice(1));
    return (await file.exists()) ? new Response(file) : new Response("Not found", { status: 404 });
  },
});

console.log(`nodio website (dev): ${server.url}`);
