import { resolve } from "node:path";

const prefix = "/deluac/";
export function preview(port = 0) {
  return Bun.serve({
    hostname: "127.0.0.1",
    port,
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/" || pathname === "/deluac") return Response.redirect(prefix, 302);
      const name = pathname.slice(prefix.length) || "index.html";
      if (pathname.startsWith(prefix) && /^[\w-]+\.[\w]+$/.test(name)) {
        const file = Bun.file(resolve(import.meta.dir, "dist", name));
        if (await file.exists()) return new Response(file, { headers: { "Cache-Control": "no-store" } });
      }
      return new Response("Not found", { status: 404 });
    },
  });
}

if (import.meta.main) {
  const server = preview(Number(process.env.PORT ?? 4173));
  console.log(`Local preview at ${new URL(prefix, server.url)}`);
}
