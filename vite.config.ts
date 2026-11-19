// The server side of the test: Vite serves the page, and this plugin adds two addresses that hand out the
// designs as they are (the browser does all the work):
//   /api/designs          the list of .designer-proj files in data/ (or SUMI_DESIGNS)
//   /api/designs/<name>   one file's text
//   /api/notes/<name>          GET: the design's review notes (BCF topics, src/notes.ts)
//   /api/notes/<name>/<guid>   PUT: adds or replaces one note
// Notes are kept in <folder>/notes/<name>.json.
// The same plugin runs under `vite` (development) and `vite preview` (the built page).

import { defineConfig, type Plugin } from "vite";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { IncomingMessage, ServerResponse } from "node:http";

const folder = resolve(process.env.SUMI_DESIGNS || "data");

const notesFile = (name: string) => join(folder, "notes", name + ".json");

function readNotes(name: string): any[] {
  const f = notesFile(name);
  return existsSync(f) ? JSON.parse(readFileSync(f, "utf8")) : [];
}

function notes(req: IncomingMessage, res: ServerResponse, url: string, names: string[]) {
  const [name, id] = url.slice("/api/notes/".length).split("/");
  if (!names.includes(name)) {
    res.statusCode = 404;
    return res.end("No such design");
  }
  if (req.method === "GET" && !id) {
    res.setHeader("Content-Type", "application/json");
    return res.end(JSON.stringify(readNotes(name)));
  }
  if (req.method === "PUT" && id && /^[0-9a-f-]{36}$/i.test(id)) {
    let body = "";
    req.on("data", (c) => {
      body += c;
      if (body.length > 20e6) req.destroy();   // a note with its snapshot is far less
    });
    req.on("end", () => {
      try {
        const note = JSON.parse(body);
        if (note.guid !== id || typeof note.title !== "string") throw new Error("Not a note");
        const all = readNotes(name).filter((n) => n.guid !== id);
        all.push(note);
        mkdirSync(join(folder, "notes"), { recursive: true });
        // written beside and then renamed, so a crash never leaves half a file
        writeFileSync(notesFile(name) + ".tmp", JSON.stringify(all, null, 1));
        renameSync(notesFile(name) + ".tmp", notesFile(name));
        res.end("ok");
      } catch (err) {
        res.statusCode = 400;
        res.end(String((err as Error).message));
      }
    });
    return;
  }
  res.statusCode = 405;
  res.end("Not allowed");
}

function designs(req: IncomingMessage, res: ServerResponse, next: () => void) {
  const url = decodeURIComponent((req.url || "").split("?")[0]);
  if (url.startsWith("/api/notes/")) {
    const names = readdirSync(folder).filter((f) => f.endsWith(".designer-proj")).map((f) => f.replace(/\.designer-proj$/, ""));
    return notes(req, res, url, names);
  }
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
  base: "./",          // the built page works from any folder: sumi-contract serves it at /viewer/
  plugins: [designsPlugin],
  server: { host: "localhost" },
  preview: { host: "localhost" },
});
