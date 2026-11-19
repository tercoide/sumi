// The server side of the test: Vite serves the page, and this plugin adds two addresses that hand out the
// designs as they are (the browser does all the work):
//   /api/designs          the list of .designer-proj files in data/ (or SUMI_DESIGNS)
//   /api/designs/<name>   one file's text
// The same plugin runs under `vite` (development) and `vite preview` (the built page).

import { defineConfig, type Plugin } from "vite";
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { IncomingMessage, ServerResponse } from "node:http";

const folder = resolve(process.env.SUMI_DESIGNS || "data");

function designs(req: IncomingMessage, res: ServerResponse, next: () => void) {
  const url = decodeURIComponent((req.url || "").split("?")[0]);
  if (!url.startsWith("/api/designs")) return next();
  const files = readdirSync(folder).filter((f) => f.endsWith(".designer-proj")).sort();
  if (url === "/api/designs") {
    res.setHeader("Content-Type", "application/json");
    res.end(JSON.stringify(files.map((f) => f.replace(/\.designer-proj$/, ""))));
    return;
  }
  const name = url.slice("/api/designs/".length);
  // only a name from the list: nothing else on the disk can be asked for
  if (!files.includes(name + ".designer-proj")) {
    res.statusCode = 404;
    res.end("No such design");
    return;
  }
  res.setHeader("Content-Type", "application/json");
  res.end(readFileSync(join(folder, name + ".designer-proj")));
}

const designsPlugin: Plugin = {
  name: "sumi-designs",
  configureServer(server) { server.middlewares.use(designs); },
  configurePreviewServer(server) { server.middlewares.use(designs); },
};

export default defineConfig({
  plugins: [designsPlugin],
  server: { host: "localhost" },
  preview: { host: "localhost" },
});
