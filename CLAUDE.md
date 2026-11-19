# designer-web-test-ts

A test, not a program (2026-11-19): the same sumi-designer web viewer as `~/sumi-suite/designer-web-test`
(Gambas web), written in TypeScript, so the user can compare the two before deciding (they don't know TypeScript).
Same designs, same shapes (`src/design.ts` follows Gambas's `Design.module` rule by rule), same 3D drawing,
same filter tree (parts, storeys, types), same picking. Read-only, as decided for the designer's web part.

## Running it
`npm install` once, then `npm start` (checks the types, builds, serves on http://localhost:8072), or `npm run dev`
(live reload while changing the code). Designs: `data/*.designer-proj` (gitignored: the user's files) or `SUMI_DESIGNS`.

## How it's made
- Everything runs in the browser: the server (Vite, `vite.config.ts`) only lists and hands out the design files
  (`/api/designs`, `/api/designs/<name>`; only names from the list).
- `src/design.ts` the file -> shapes and details; `src/viewer.ts` three.js (orbit, picking, show only);
  `src/tree.ts` the checkbox tree (with half-checked parents, which gb.web.gui's WebTree can't show);
  `src/main.ts` the page.
- Dependencies: three 0.170.0 (MIT), vite 5.4 (MIT), typescript 5.6 (Apache-2.0).
- Test with Playwright from `~/sumi-suite/sumi-contract` (it has the package), WebGL headless with
  `--use-gl=angle --use-angle=swiftshader --enable-unsafe-swiftshader`.
