// Serves the production build from dist/ (run `bun run build` first).
const root = new URL("./dist/", import.meta.url).pathname;
const port = Number(process.env.PORT ?? 3000);

Bun.serve({
  port,
  async fetch(req) {
    const url = new URL(req.url);
    let path = decodeURIComponent(url.pathname);
    if (path.includes("..")) return new Response("Bad request", { status: 400 });
    // A folder without its trailing slash (`/docs`) redirects to it, as static hosts do.
    if (!path.endsWith("/") && !path.split("/").pop()?.includes(".") && (await Bun.file(`${root}${path.slice(1)}/index.html`).exists())) {
      return Response.redirect(`${path}/${url.search}`, 301);
    }
    if (path.endsWith("/")) path += "index.html";
    const file = Bun.file(root + path.slice(1));
    return (await file.exists()) ? new Response(file) : new Response("Not found", { status: 404 });
  },
});

console.log(`nodio website: http://localhost:${port}`);
