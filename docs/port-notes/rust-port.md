# sumi-designer → Rust: starting notes

Written 2026-11-28 from the estru3D Rust port session, for the session that does this port.

## Decisions (the user, 2026-11-28)
- **One suite workspace: `~/sumi-rust`.** It holds estru3D's crates (now in `~/estru3d/rust`, branch `rust-port`: e3d-core, e3d-solver, e3d-mesh, e3d-report, e3d-i18n, e3d-cli, e3d-app) and sumi-designer's. Shared code includes geometry, i18n (Spanish default), glb writing and the structural model. Bring estru3D's history along when moving it (e.g. `git subtree` or filter-repo); ask the user before moving it.
- **Phase order:** (1) read/write `.designer-proj` (JSON, `JsonFile.FileVersion` 45, step-by-step `Upgrade`, also `.designer-projz` gzip, `.designer-projx` tar.gz, `.sumi-proj`) with the tables and entities; (2) **a 3D viewer of whole designs** (the user chose this before the structure link): open the hotel and see everything (walls, MEP, textures) in wgpu; then editing, structure → estru3D solver directly (no export file), building systems, assistant.
- No time estimates in weeks; report progress per phase.

## What is there (survey)
- ~114k lines of Gambas + 12.5k lines of `Tests/SmokeTest.module` (~2800 `Check(`); port the checks as Rust tests.
- Biggest areas: `Library` 27k (glx 5.7k, puntos 3.5k, glTF, DxfMesh, MeshImprint, Utils), `Smart` 24k (Analytical, Electrical, Plumbing, Wiring, Walls, Stairs, Pipes...), `Forms` 15k, `Drawing/Entities` 12.6k, `Tools` 7.3k, `Commands/Cmd` 5.8k.
- 172 symlinks into sumi-e / GambasCAD (shared classes).
- OpenGL only in `glx`, `VBO`, `EBO` (designed for porting); shaders in `.hidden/shaders`.
- `CLAUDE.md` (133 KB) documents everything; read it first.
- Real test data: `~/hotel/*.designer-proj` (16 files), `~/mesas.sumi-proj`, `~/test 1.sumi-proj`.

## Experience from the estru3D port that applies
- Keep Gambas as the reference: dump the same data from both (a headless Gambas `--dump` hook) and compare with tolerances; reproduce Gambas quirks behind a compat flag, fix them by default, and fix the Gambas side only after comparing.
- Gambas projects copied under /tmp fail ("Circular reference"): use copies under $HOME.
- egui/eframe 0.37 is used by estru3D's app (App::ui, egui::Panel, Modal, Id::unique); its 3D is drawn with the 2D painter, which is not enough for BIM meshes and textures: the viewer needs a wgpu renderer (eframe's wgpu backend, a paint callback), which estru3D's app can then reuse.
- Screenshots for checking UI: `xvfb-run` + PIL `ImageGrab` (script pattern in the estru3D session).
- Commit only when the user asks.

## Platforms (the user, 2026-11-28): Linux, Windows and macOS
Everything in the port must build and run on the three; a CI job (GitHub Actions, `ubuntu-latest`, `windows-latest`, `macos-latest`) builds and runs the tests on each from phase 1, so nothing Linux-only creeps in.
1. **Folders:** no fixed `~/.config/...`: the `directories` crate (Linux `~/.config/sumi-designer`, Windows `%APPDATA%\sumi-designer`, macOS `~/Library/Application Support/sumi-designer`); the suite's shared library (today sumi-e's `~/.config/sumi-e/materials.json` and texture folders) gets one place per system that every program finds.
2. **Text:** not Cairo (`TTFGlyphs`): `ttf-parser` / `fontdb` (or `cosmic-text`) read the system fonts on every OS.
3. **Shaders:** the GLSL in `.hidden/shaders` becomes WGSL (by hand or through `naga`); wgpu draws with Vulkan / DX12 on Windows, Metal on macOS, Vulkan on Linux.
4. **Interface:** file dialogs with `rfd` (native on each system), HTTP for the assistant with `reqwest` + `rustls` (no OpenSSL to install on Windows).
5. **Paths inside project files:** written with `/` and relative to the project (texture maps, mesh assets, `.designer-projx` entries), so a project made on one system opens on the others; read both `/` and `\`.
6. **Building and shipping:** each system builds on its own runner (no cross-compiling for macOS); to hand it to others, macOS needs signing and notarization (an Apple Developer account) and Windows signing avoids SmartScreen warnings.
- The Gambas reference comparison (`--dump`) is Linux only: a development tool, not a test the other systems must pass.
- The 172 symlinks into sumi-e don't carry over: shared code becomes shared crates (Git on Windows handles symlinks badly).

## Progress
- **2026-11-28, phase 1 started:** `~/sumi-rust` (now `~/sumi`) created (estru3D not moved yet: ask the user how). Crate `sumi-file`: reads and writes `.designer-proj`, `.sumi-proj`, `.gcd`, `.designer-projz` (gzip) and `.designer-projx` (tar.gz) into typed tables and entities, keeping every field it doesn't know yet (`extra`), so a round trip loses nothing; the JSON-level `Upgrade` steps; tests on the hotel files. `sumi-cli`: `info` and `convert`. CI for the three systems in `.github/workflows/ci.yml` (not run yet: the repo has no remote and nothing is committed). Checked: the 17 hotel files, the base project, `mesas` and `test 1` round-trip with nothing lost; Gambas (`--run`) opens a file written by Rust and saves it as 48 with `"data"`, and Rust reads that back. A save kept an older file's version (`io::written_version`) so that Gambas still did the steps that need the classes (10, 33, 46); since those are done on load (see below), every file is written as 48.
- **2026-11-28, the user asked for a working graphical sumi-designer before the rest of phase 1** (viewer first, then editing; Spanish by default; local commits allowed; estru3D not moved until the user says). Done in `~/sumi-rust` (see its README):
  - `sumi-file`: the 16 BIM data classes (`data.rs`, one macro: fields, defaults, `FromParams`, `ToJson` / `FromJson`); a save at 46+ writes `"data"` as Gambas does: on hotel 016 all 12,025 entities match Gambas' own version 48 save field for field.
  - `sumi-geom`: meshes from the data: members with Estru3D axes and section outlines (rect, circle, I, T, L, C, poly), hanging beams, slabs, walls with their layers (core centred, side A at +n) and openings, nodes, footings, shear walls, strip footings, stairs (straight, L, U, spiral, simplified), fixtures and boxes (sizes from `KindValues`), ducts and lifts as edges, pipes / conduits / air ducts as tubes, terrain (Delaunay), sumi-e meshes and 3D faces, 2D references. Not yet then: walls stepping under beams and cut at joins, slab holes (both done since, see below), frames and glass, textures.
  - `sumi-app`: egui 0.37 + wgpu (own colour/depth target, 4x MSAA, shown as an egui texture); 3D orbit and one plan per floor (top-down, cut at 1 m, walls in their type's colour, slabs and beams fainter); parts and storeys panel; hover inspector; properties with the element's data editable; tools wall / column / beam / slab (plans, with nodes made or shared within 1 mm, grid and end snaps, ortho) and move / delete with undo and redo; open, save, save as, recent files, example project, language, view modes (shaded, wireframe, X-ray), room names in the plans. The hotel opens in 0.12 s (Gambas 22 s). Gambas opens what Rust drew and keeps it (its sync links the nodes, computes the slab load).
  - Testing tools: `tools/shot.sh` (screenshot under Xvfb with lavapipe) and `tools/drive.sh` / `xdrive.py` (mouse and keys through XTest; `focus` first, there is no window manager).
- **2026-11-28, next stages (the user: "go next stages"):**
  - Walls as in Gambas (`sumi-geom/src/walls.rs`: `Walls.Analyze`, `Clip`, `CutFrom`, `JoinCut`, `Prevails`, `WallGrid`): steps under beams and slabs, cut at columns, joins. Checked against the limits (under, over, start, end) and pieces Gambas saved in each wall's signature: all 2380 walls of the base project and hotel 016 match (4 ends lie exactly at the join tolerance, 0.061 m, where Gambas' float parsing falls an ulp outside; the test accepts those).
  - Slab holes (`holes.rs`, `Plumbing.SlabHoles`): ducts and shafts, stairs arriving (`Stairs.Outline`), lift shafts, only wholly inside level slabs; polygons with holes by earcut's hole bridging. The 564 slabs of hotel 016 have the same 122 holes as their saved `Ducts` signature. Air ducts' holes not yet.
  - Window selection (`cadSelection`): click on empty space, second click; left to right inside, right to left crossing; Shift removes, Ctrl adds.
  - Packages: `sumi_file::pack::files` (`ProjectPack.Files`: texture maps where `Texture.Resolve` finds them, mesh assets and their companions); a package opens into its working folder; same file list as Gambas' package of the base project, and Gambas opens Rust's.
  - Every `Upgrade` step done on load (10's axes and 33's heights on the typed project; 8's `_deextrude` mark kept for Gambas, which applies it at any version; 46 needs nothing), so every file is written as 48; checked against Gambas on a version 9 and a version 30 file.
  - Floors on slabs (`floors.rs`, `FloorLayers`: `WallRects`, `Plumbing.FloorRects` with `Stairs.Footprint` and lift stops, `Pieces`, `Boundary`, `SubfloorCount`) and the wall lift on a subfloor; non-hanging slabs centred on their nodes (they were on top). The 2552 rects of hotel 016's 43 floored slabs match their saved signatures in order and value, and the lift of all 2380 walls (158 on a subfloor) matches. The hotel opens in 0.30 s with all of this.
  - Air ducts cut walls and slabs (`AirDucts.WallHoles`, `SlabQuads`), checked on the base project with ducts Gambas added (`target/gambas-check/air.designer-proj`).
  - Textures, the default view mode (`Materials.TextureOf`, `CoatTexture`, `Texture.Resolve`): triplanar colour maps with tile size, rotation and offset, from the design and the libraries. Normal maps and PBR lighting not yet.
- **2026-11-28: the code moved to `~/sumi`** (the user's public repo `github.com/tercoide/sumi`, history kept by a merge; not pushed). `~/sumi-rust` is left as it was. The Gambas reference files are in `~/sumi/target/gambas-check` (ignored by git: they hold the hotel).
- **2026-11-28, after the move:** CI green on Linux, macOS and Windows (first run, commit 75c1555). Shear walls as Gambas builds them (openings as notches or holes). **The window as Gambas lays it out** (the user: "something similar, not followed exactly", from their screenshots of Models, Building, Walls/wall edit, Materials, Plumbing, Slabs/grillage, Electrical): toolbar, main tabs, tool groups with Gambas' icons (`crates/sumi-app/icons`, built in), the view bar, black view, Model and plan buttons, Props / Layer / Parts with the parts tree as fParts, help text; read-only data tabs (Building, Walls, Slabs, Rooms, Electrical, Low currents, Plumbing, Sections, Materials) with Gambas' columns, a double click shows the element in its plan; Spanish from `.lang/es.po`.
- **2026-11-28, the user away ("do as much as you can to match the gambas version"):** the wall editor (fWallEdit: drawings, layers, openings placed and dragged with Gambas' checks, Walls.Stats equal to Gambas', this wall only / all of the type, Walls.FinishFor; Gambas reads the result); the Materials tab (fMaterials: tree, library or Gambas' defaults, property sheet, New / Duplicate / Delete / Use in design); the Sections tab (editable, area and inertias equal to Gambas' STRUCTURE); the Slabs tab (floor types, destinations); the Rooms tab (rooms and members); the dot grid and axes in 3D; hidden lines and light edges in wireframe; stairs as Gambas builds them; locks in the parts panel; fix: slabs on the storey of their nodes. `tools/es-from-gambas.py` takes the Spanish from Gambas' es.po.
  - Then: the Plumbing tab (system setup, consumption and reserve as Gambas'), HVAC and Wiring tables, the Quantities tab (Gambas' saved bill, not computed here).
  - Then: the Walls tab with the Wall types and Openings dialogs; the level below in grey in plans; `Structure.Sync` (`sumi-app/src/structure.rs`: links, moved nodes and members, plumb; not yet removing orphan nodes, since the Rust Undo goes by position); floor heights edited as Gambas' (same positions as Gambas' LEVEL). Found in Gambas: LEVEL height leaves the walls of the storeys that move where they were (Level 1's walls 0.5 m under their level after raising it to 3.5 m); told the user, not copied nor fixed.
- **Next:** the rest of the Building tab (storeys, kind, elevation, add / remove floors), the syncs of boxes, fixtures and conduits (they don't follow a level yet), the Electrical tab's controls (they need the placing tools), Terrain and Iron profiles, quantities computed in Rust, normal maps; the Move tool's column lines, a Gambas `--dump` to compare typed values; frames and glass only once Gambas has them (it draws none yet); then phase 2 of the plan.
- Note: `JsonFile.FileVersion` is 48 (CLAUDE.md still says 45); the hotel files are version 46.

### 2026-11-28: graphics and navigation (in ~/sumi)
- Lighting as Gambas' colours mode: a sun fixed in the world (north-west, ~50 degrees), a cool fill from the south-east, sky / ground ambient, a soft headlight in the inside views, ACES tone mapping, a distance haze sized by the model.
- Shadows mode: the sun's 4096 px shadow map over the model, redrawn only when the scene changes, 3 x 3 PCF.
- Openings draw a frame (windows and doors) and see-through glass (windows), in their own pass after the scene.
- Navigation: a double click in 3D stands there (through a wall into the room behind), PageUp / PageDown (E / Q) change floor while walking, Shift is faster, Go to (beside Coords) stands at typed x; height; z, `--eye` / `--at` on the command line; a sky behind windows when inside.
- Known: on the hotel a double click can be missed while the first click's selection rebuild is slow.

### To do, noted by the user 2026-11-28: ducts and voids missing in the concrete
Many ducts and voids are missing from the concrete in the Rust app: the slabs, and probably the beams and shear walls too, don't show the shafts, ducts and openings that cross them. Check every element that should be cut against Gambas (`Plumbing.SlabHoles` for ducts, air shafts, stairs and lifts; `AirDucts.WallHoles`; holes across a slab edge, which Gambas refuses but the file may hold; voids in beams and shear walls) on the base project and the hotel. Then cut what is missing in `sumi-geom` (`holes.rs`, slabs, walls, shear walls).

### 2026-11-28: missing voids as BCF issues (Rust only; Gambas set aside by the user)
- `sumi-geom/src/clash.rs`: runs (PIPE, CONDUIT (HVAC lines, and electrical ones only against columns), AIRDUCT, DUCT as its box) against the meshes of concrete elements (by material category: members, slabs, shear walls, footings, strip footings, stairs), so the voids the model cuts let them through; hits less than 0.8 m apart along a run are one penetration. Clearances are typical values: pipes and lines 25 mm a side, air 50, conduits 20.
- `sumi-app/src/issues.rs`: crossings of one element within 0.3 m are one issue (a bundle); they are kept in the file as `"issues"` (guid stable per key, status, auto-closed when the crossing is gone, comments), shown as a special view with the eye on the issue, and exported as BCF 2.1 `.bcfzip` (markup, viewpoint in IFC Z-up coordinates; no snapshots yet). The Issues tab and the assistant's `issues` tool (check, list, open).
- Found on the way: slab holes were covered by the hand-made ear clipper (two holes by one edge); now `earcutr`. The subfloor didn't stop at ducts.
- Base project: 24 crossings, 20 issues. Hotel 016: 1645 crossings, 466 issues; the check takes about 0.06 s.
- Next for issues: snapshots in the BCF, a pin marker in the view, making the void from an issue (slab hole; beam sleeve for the calculation), BCF import.

### 2026-11-28 (later): parity items
- Doors draw their leaf ajar (30 degrees toward side A) with handles; windows a frame and glass.
- Iron profiles tab: the SteelProfiles catalog, properties from the nominal outline (`elements::outline_of`), a double click adds the profile to the sections with the chosen metal.
- Terrain tab: `sumi-geom/src/terrain.rs` ports Tin (delaunator, exact clipped volumes) and Terrain.Report (work area, footprint, cut and fill to the platform, basement, pits, trenches, backfill, surplus, haul). The base project matches Gambas to four decimals (test `earthworks_as_gambas`). The settings are edited in place.
- Quantities: `sumi-app/src/quantities.rs` ports Quantities.Build (prisms, NetVolume with convex subtraction, WallOverlaps, floor stats, installations, circuits, earthworks), cached per `Doc::revision` and level. Base project: 98 of 101 rows equal; the 3 left are the feeders (Wiring.Feeders, not ported). Hotel: 76 of 76, in 0.36 s.
- Next: port Wiring (circuits build and size, feeders, balance, the conduits' wires and fill), then SSAO for the inside views, the Building tab's floors (storeys, kind, add and remove), the boxes, fixtures and conduits following level changes, and placing controls in the Electrical and HVAC tabs.
- Wiring ported (`sumi-app/src/wiring.rs`): build, size, balance, feeders, wires and fill; the base project's circuits, conduits, rebuilt circuits and the whole bill (101 of 101 rows) equal Gambas'. The Wiring tab computes once per revision and writes the results into the design when they change (Gambas' Refresh).
- Ambient occlusion (SSAO): two passes after the scene (render.rs AoParams, shader fs_ao and fs_comp).
- Building tab: floors edited (sumi-app/src/floors.rs, building_tab.rs); non-node elements follow their storey when levels move (Gambas leaves walls behind: the bug reported earlier). Repeated floors' copies are not made for new storeys yet (Gambas' designer.SyncCopies is not ported).
- Repeated floors' copies (sumi-app/src/copies.rs, designer.SyncCopies), synced on every rebuild. Not yet: Separate storeys (ExplodeFloor).
- Placing boxes, devices, fixtures, units and conduits/lines from the installation tabs (tools Box, Fixture, Conduit). Conduit routing is the basic way only (Gambas' Electrical.Route has wall L-routes, voids, slab and shaft routes between storeys: to port).
- Issues: a pin at the open issue. Still to do: snapshots in the BCF (render each viewpoint offscreen and read it back).
- Conduit routing ported (sumi-app/src/route.rs, Electrical.Route): 36 of 36 base conduits equal Gambas'. Pending after the user's test: pipe routing (Pipes.Route, the wall graph), Separate storeys.
- Separate storeys ported (copies.rs explode_floor, Building tab button).
- Pipe routing ported (sumi-app/src/pipes.rs: Pipes.Route with the wall graph, WallRoute, StretchClear, DuctTargets, the ceiling below / ground / under roof / roof / exposed ways, Limits; Pipes.Plan; Pipes.Sync with the signatures, 10 ms per edit on the hotel). The base project's 14 pipes route as Gambas saved them and its plan without pipes gives back the same 14 with their diameters; hotel 016's 144 have the same way, ends and length (6 are ties of two ways of equal length that Gambas breaks by float noise; the sync keeps the file's path on a tie). A wall head computed an ulp under 2.3 m blocked the water run over the doors: the head check has a 1e-9 tolerance. The Plumbing tab has its placing row again (it was never shown: Place fixture was unreachable), with the pipe system, diameter (usual), Draw pipe (tool) and Connect all (Cmd PIPES, one undo step); the assistant has connect_pipe and connect_plumbing.
- BCF snapshots: the export shows each issue in turn, reads the image back from the GPU (Renderer::read_image) and writes snapshot.png per topic (base project: 20 of 20).
- NEXT: the Estru3D export button; pipes given by points (`via`) and the PLUMBING report (pipes_missing, pipe_totals) in the assistant.

### 2026-11-29: the user parks the structural calculation ("forget about structural calculation for now and do the rest")
Order: (1) installations follow their hosts and are checked: Electrical.Sync (boxes and conduits), Plumbing.Sync
(fixtures), AirDucts.Sync, the plumbing / HVAC / electrical checks and reports, LOADS; (2) the Cmd commands and the
assistant's tools (Gambas has 53, Rust 8); (3) the remaining editing tools (copy, mirror, array, trim, offset, paint,
ruler, area, dimensions, text, stair, lift, shear wall, footing, node, grillage, duct, air duct); (4) editable tabs and
dialogs, Settings, .glb export, GambasCAD copy/paste, textures, assets. Slab plates (slab-plates.md) wait at stage 2.
- 2026-11-29: (1) started: `sumi-app/src/installs.rs` (Plumbing.Sync and Electrical.Sync: ducts, fixtures, boxes,
  conduits with signatures and problems; base and hotel open unchanged; 0.3 s on the hotel, only when a host or an
  installation changed; conduits re-routed by signature, the first sync takes the saved paths). Next in (1): AirDucts.Sync,
  the checks and reports (Plumbing.Check, Hvac.Check, ELECTRICAL's missing per area, LowCurrent.JoinProblem in conduits,
  Hvac.OutdoorProblem in fixtures), LOADS.
- 2026-11-29: AirDucts.Sync (cuts, counts, warning; slabs and walls rebuilt when a cutter changes; Gambas' air file opens
  unchanged); checks (`sumi-app/src/checks.rs`: Plumbing.Check, Hvac.Check, Electrical.Missing per apartment and level,
  Hvac.OutdoorProblem in fixtures) shown as "What is missing" in the Plumbing, HVAC and Electrical tabs; hotel 016's lists
  equal Gambas' commands' (66, 3, 125). Gambas' reports are in `target/gambas-check/checks-gambas.json`
  (from `checks-steps.json`; Gambas ran with decimal commas). The user: 5 mm tolerance is fine for nearly everything.
  Next in (1): LOADS (Loads.Info/MissingOf per room, Place typical outlets; Gambas' LOADS output is in
  checks-gambas.txt), LowCurrent.Report (systems, head ends, devices not reached) and JoinProblem/HeadProblem in
  conduits; the check messages are English only (Gambas translates them).
- 2026-11-29 (later): (1) done: installs.rs, checks.rs, loads.rs (Loads.Info/Place, Rooms tab), LowCurrent report,
  AirDucts.Sync, elements_sync.rs (ShearWalls/Stairs/Lifts.Sync, lift core = Gambas'). (2) done: cmd.rs, cmd_tables.rs,
  cmd_more.rs (INFO..TRACE, tables, WIRING, CIRCUIT, GRILLAGE, BATHROOM; 43 of ai-api.md's examples run); props.rs +
  props_table.rs (tools/props-from-gambas.py), ai_tools.rs + ai-api.md (tools/ai-from-gambas.py); a request = one undo
  step. Not yet: PAINT, PLANE, REVOLVE, SWEEP, DIVIDE, PUSHPULL (sumi-e mesh modelling), EXPORTE3D (parked).
  (3) started: tools_more.rs (node, footing, shear wall, strip footing, lift, stair, duct, air duct, line, polyline,
  rectangle, circle, point, copy, rotate, scale, mirror, ruler, area). Still None in shell.rs: select with polyline, grid
  toggle, 3D solids and mesh tools, ray, arc, ellipse, text, spline, polygon, dimensions, new Model, stretch, array,
  paint, protractor, isolate, alter properties. Then (4): editable tabs (Rooms, HVAC, Electrical...), Settings, .glb
  export, GambasCAD copy/paste, textures, assets.
- 2026-11-29 (end of session, usage limit): also done: Rooms tab editing, multi-selection property editor, .glb export
  (glb.rs, Export menu, write on save), copy/cut/paste (clipboard.rs), arc/spline/polygon/protractor tools, isolate,
  grid toggle.
- 2026-11-29, done (each checked against Gambas' output, 5 mm): a command line with Gambas' typed grammar (RunText:
  points, @, numbers, words, key=value, each command's form, Usage, LIST); ARRAY, ARRAYPOLAR, ARRAYPATH; STRETCH
  (MeshStretch) and its tool; select with a polygon; dimensions and texts (typed `Drawing` in sumi-file, Gambas'
  layout only at the file); Settings window; several Models; PAINT; sumi-e solids (box, cylinder, sphere, torus, in the
  drawing plane, PLANE); REVOLVE, SWEEP; PUSHPULL, DIVIDE, BREAK (MeshImprint, CurveCut); CUT (MeshCut); OFFSET
  (MeshOffset); FILLET, CHAMFER (MeshFillet); NURBSSURFACE and NURBSFIT; DISTANCE, ANGLE, AREA (FaceNear exact);
  TERRAIN edits (CSV, .asc, grid, contours); CONDUIT/PIPE via and route; MOVE..MIRROR with Gambas' args (the assistant's);
  check messages in Spanish. Every Gambas command exists in Rust but EXPORTE3D (parked with the calculation).
  Also done: the tabs' rows picked with a click and Gambas' edit bar (Electrical, Low currents, HVAC, Plumbing);
  textures drawn with their normal maps, metallic and roughness (PBR highlight and sky reflection).
  2026-11-29 (the user): real product models for fixtures (Rust only): FIXTUREMODEL, project `"fixture_models"`
  {kind: {file, scale}} and a fixture's `"model"` ({file, scale}, "none"); files in the project's assets/, packed;
  fixtures take the model's size. Gambas doesn't know these keys (saving there drops them). Not yet: the model's
  image textures and smooth normals, a turn for models whose front isn't +Z.
  LEFT: placed assets (3DBLOCK from glTF/OBJ, INSERT of blocks) and their hosts (Hosting.SyncAll): no design or
  sumi-e project here uses them, so waiting for the user. No textures editor: sumi-designer has none on purpose
  (textures are sumi-e's). Structural calculation parked. Known differences: a cap with holes (CUT) may be triangulated
  with other diagonals (earcut crate vs Gambas' port); Gambas' MOVE of a POLYLINE reported it moved but left its
  points (seen 2026-11-29, not looked into).

## 2026-11-30: the suite's folders (the user)
`~/sumi` is the suite, one folder per program and one cargo workspace (root `Cargo.toml`, one `Cargo.lock` and `target/`):
`shared/` (sumi-file, sumi-geom, sumi-i18n, sumi-cli), `sumi-designer/sumi-app`, `sumi-struct3d/crates/e3d-*`
(its own workspace folded in), `sumi-e/` (still to port), `sumi-contract/` and `sumi-viewer/` (TypeScript web programs, brought in 2026-12-04), `tools/`. Paths of the old `crates/` are gone.

## 2026-11-30: the notes moved
These notes (and the other plans here) moved from the Gambas tree's `.hidden/plans` into the suite, `~/sumi/docs/port-notes`.
The old `~/sumi-rust` workspace was deleted (its history is in `~/sumi`); the user considers the Rust sumi-designer to match and
go beyond the Gambas one, which stays in `~/sumi-designer` (and on GitHub) as a reference.

## 2026-12-01: sections are only geometry; the Gambas program retired
- The user: a section has no material; each COLUMN / BEAM has its own (`MemberData.material`, `"Material"` in `"data"`),
  and the calculation joins the two (`structure::member_physics`: area, inertias, E, G, density, EA, EIx, EIy, GJ,
  weight kN/m; STRUCTURE's members carry `material` and `physics`). File version 49: `upgrade_classes` gives each
  member its old section's material, the current sections' one to `current.column_material` / `beam_material`, and
  drops the sections' `Material`. SECTION's `material` is ignored with a warning; MATERIAL takes `current_column` /
  `current_beam`; ADD / SET refuse an unknown member material and bring a library one in; materials in use count
  members; the Sections tab picks the new members' materials and has no material column; the column / beam tools
  have a material combo; the quick section form and Iron profiles are geometry only; the grillage's sections are
  `N<b>x<h>` with the material on each rib. Done the same in Gambas first (its smoke test 4171/0); hotel version 026
  (`~/hotel/026-hbh-ros-secciones sin material.designer-proj`) was made by Gambas from 025: members kept their
  materials, 97 sections became 81.
- The user then retired the Gambas program (`~/sumi-designer` to be deleted): `props_table.rs` and `ai_tools.rs`
  are hand-edited now and the `tools/*-from-gambas.py` scripts have nothing to read. The Gambas reference outputs
  stay in `target/gambas-check` (git-ignored), with the base project Gambas built (`base-gambas.designer-proj`; the
  tests read `~/.config/sumi-designer/base/base.designer-proj`, which nothing here rebuilds).

## 2026-12-07: tests' base project, OpenGL, placed Assets
- The tests read `shared/testdata/base.designer-proj` (Gambas' `BaseProject.Build`, run in English from a copy of
  `~/sumi-designer` at 2026-11-25, file version 46), not the one in the user's config folder, which was older and made
  3 tests fail. `real_projects` skips `.gcd` (GambasCAD drawings).
- The 3D view on OpenGL (Intel HD 4000, whose Vulkan is software only): the ambient occlusion reads a one-sample depth
  drawn by its own pass (`gl_source`, `fs_depth`); texture arrays never have 1 or 6n layers.
- Placed Assets are drawn (`3DAsset` with the files' materials; `INSERT`: the block scaled, turned about Z and moved),
  and ADD takes both. Attached ones follow their host (`sumi_geom::hosting`, `Hosting.Sync`). Differences: a guest
  moved together with its host moves once (Gambas: twice); on opening, a frame from a host's triangle is only taken,
  not followed (the triangles' order may not be Gambas').
  Not yet: INSERT's attributes, and sumi-e doesn't sync hosts yet.

## 2026-12-10: the placing tool (cadAssets) and IFC openings
- Placing: `sumi_geom::hosting` has `Anchor` (`AssetAnchor`: the box's five by default, or the Asset's own `"anchors"`),
  `place_matrix`, `reference`, `role_fits`, `hit`, `target` (`Hosting.Target`: a node for a `node` anchor, else the face
  under the ray if its role fits) and `link_props`; the tests are Gambas' smoke test's numbers. In the app
  (`assets_win.rs`): an Assets window (button in the tools panel: Asset, anchor, scale, turn, mirrored, keep placing),
  `Tool::Asset` with a preview (the box and anchor outline where it goes, green on a host, blue free) in plan and 3D;
  a click runs ADD with the matrix and the link props, so Undo and the follow-the-host sync work. A block (no mesh) is
  inserted flat at the point. Test `placed_on_a_wall_follows_it` (ADD then MOVE of the wall).
  The window has "Add from a file..." (glTF, OBJ, STL: the file is referenced, as Gambas' `Asset.FromFile`; STL is Z up).
  Seen on screen (Xvfb) on the shed: preview green on a host, blue free, placed flush on the wall by `back`.
  The default anchor is `base` (a floor one), so on a wall pick `back` or the Asset goes free.
  While placing: `[` `]` turn 15 degrees (Shift 5), `+` `-` scale 10% (Shift 1%).
  The default anchor is the design Asset's `DefaultAnchor`, else `base`: `AssetInfo.Placement` belongs to the libraries (sumi-e).
  Not done: typing an anchor or an angle on the command line, the preview as the
  real mesh (it is the box), choosing from the asset folders' libraries (only a file dialog), the default anchor
- IFC: a wall that stays a mesh had no opening cut where its door or window is (IfcRelVoidsElement was only used for
  walls made as sumi walls). `sumi_ifc::geom::subtract_convex` cuts a convex void (a box) out of the mesh's faces
  (`cut_voids` in `product_as`); the reveals are not drawn. Seen on `~/Descargas/shed.2x3.ifc` (SketchUp's walls come
  as one brep each, thin and not recognised as walls). Unit test `a_box_leaves_a_hole`; a void that is not convex is skipped.

## 2026-12-13: the assistant does what the window does

The user asked that the AI assistant can do whatever the user can through the UI. The Rust window is what was
covered (the user: the Gambas API may be already surpassed).

- Commands without a tool got one: undo, redo, the three arrays, stretch, cut, offset, fillet, chamfer, NURBS fit,
  break, and the three measures. Every command of `cmd::LIST` has a tool (tested). `export_estru3d`, which only
  answered "not in this version", is gone.
- New `ai_window.rs`: select, parts (show, hide, lock, isolate), Models, tabs, new / open (also IFC) / save,
  export (glb, IFC, BCF), issues (close, reopen, comment), iron profiles, Assets (list, import, place at a point,
  against a host's face), the wall editor, the materials library, the clipboard, preferences.
- The model now gets the JSON schema of every tool (before, only the viewing tools had one), and the context has
  the selection's data, the Models, layers, wall types, sections, assets and hidden or locked parts.
  `ai-api.md` is edited by hand: it no longer calls itself sumi-e, and the appendix that was in `ai.rs` is in it.
- The assistant window asks before a step deletes, discards unsaved changes, writes over a file, touches the
  library or a preference (Allow / Don't allow).
- Not offered: the API key and the assistant's own settings, "Report a problem".
- Checked offline under Xvfb on the base project (isolate and delete a wall, with the question). Never run against
  the real API.
