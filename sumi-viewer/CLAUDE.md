# designer-web-test-ts

**The start of sumi-designer's web viewer** (TypeScript chosen 2026-11-19). Began as a test (2026-11-19): the same sumi-designer web viewer as `~/sumi-suite/old/designer-web-test`
(Gambas web), written in TypeScript, so the user can compare the two before deciding (they don't know TypeScript).
Same designs, same shapes (`src/design.ts` follows Gambas's `Design.module` rule by rule), same 3D drawing,
same filter tree (parts, storeys, types), same picking. Read-only, as decided for the designer's web part.

## Running it
`npm install` once, then `npm start` (checks the types, builds, serves on http://localhost:8072), or `npm run dev`
(live reload while changing the code). Designs: `data/*.designer-proj` (gitignored: the user's files) or `SUMI_DESIGNS`.
Also `.designer-projz` (gzip) and `.designer-projx` (tar.gz package): `src/projfile.ts` unpacks them in the browser
(also for Publish, which sends the JSON); its twin is sumi-contract-web's `client/src/projfile.ts`.

## What it does (2026-11-19)
- Laid out as the app (the user's request): tools on top (design, 3D / Plan + storey, Fit Top Front Side, + Note,
  Export / Import BCF, "You"), the filter tree on the left, properties and notes on the right, stats at the bottom
  (shown, concrete m³, wall m², storeys, notes open, selected, mode).
- **Plan** (`src/plan.ts`): a storey as SVG from the shapes (walls and columns filled, slabs and meshes light, beams
  and footings dashed); wheel zooms, drag pans, click picks. Slabs belong to the storey on them (their top).
- **Notes = BCF topics** (`src/notes.ts`): "+ Note" then a click on an element or a point (3D or plan) opens a
  form (title, type, priority, for, due, text); kept with a viewpoint (camera, selection, hidden ids, the filter's
  unchecked keys, mode, storey, a snapshot PNG). Status, replies, "Show as it was seen". Pins in 3D (sprites) and
  in the plan, coloured by status. Server: `GET /api/notes/<design>`, `PUT /api/notes/<design>/<guid>`, kept in
  `<designs>/notes/<design>.json` (written to .tmp and renamed). Export / import `.bcf` (BCF 2.1 zip via fflate,
  MIT): elements as `AuthoringToolId` until the designer has IFC GUIDs; BCF is Z up, the design Y up (converted).
- "You": the author's name, kept in the browser until there are logins.

- **Inside the CDE** (2026-11-19): built with `base: "./"`, sumi-contract's server serves `dist/` at
  `/viewer/?project=<id>`; then the list is the project's published versions (`/api/projects/<id>/designs`),
  **Publish…** uploads a new one, and notes go to `/api/projects/<id>/notes` (one list per project). Without
  `?project=` it works on its own as before (`npm start`, port 8072). After changing it: `npx vite build` so
  sumi-contract serves the new one.

## How it's made
- Everything runs in the browser: the server (Vite, `vite.config.ts`) only lists and hands out the design files
  (`/api/designs`, `/api/designs/<name>`; only names from the list).
- `src/design.ts` the file -> shapes and details; `src/viewer.ts` three.js (orbit, picking, show only);
  `src/tree.ts` the checkbox tree (with half-checked parents, which gb.web.gui's WebTree can't show);
  `src/main.ts` the page.
- Dependencies: three 0.170.0 (MIT), fflate 0.8.2 (MIT), vite 5.4 (MIT), typescript 5.6 (Apache-2.0).
- Test notes against a copy: `SUMI_DESIGNS=<a temp folder> npx vite preview --port 8073` (notes go into that folder).
- Test with Playwright from `~/sumi/sumi-contract` (it has the package), WebGL headless with
  `--use-gl=angle --use-angle=swiftshader --enable-unsafe-swiftshader`.
