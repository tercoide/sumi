# sumi-e → Rust: plan, decisions and progress

Started 2026-12-04. The Gambas source is `~/sumi-e` (branch `main`; its `CLAUDE.md`, 135 KB, documents everything:
read the part about the area being ported first).

## Decisions (the user, 2026-12-04)
- **Where:** `~/sumi/sumi-e`, in the suite workspace; code the other programs can use goes to `../shared`.
- **Share with sumi-designer by moving code to `shared/`:** sumi-designer's Rust app (`sumi-designer/sumi-app`)
  already has much of sumi-e's Models tab (the wgpu renderer and camera, sumi-e meshes and solids, PUSHPULL,
  REVOLVE, SWEEP, CUT, OFFSET, FILLET, NURBSFIT, textures with PBR, materials, coats, finishes, PAINT, the Cmd
  grammar). It is moved out of `sumi-app` into shared crates that both programs use (one copy; a fix reaches both),
  with sumi-designer's tests as the safety net. Not copied, and sumi-e does not depend on `sumi-app`.
- **The Gambas sumi-e is frozen:** no new features until the Rust version matches it. It is the reference (oracle)
  for every comparison. Bug fixes in Gambas only when a reference output needs them.
- **Order:** the file format, then the **Models tab first** (modelling, mostly the shared code), then Scenes and
  Environment in real time, Textures and Materials, Assets and Poly Haven, Renders (ray tracing), Sounds, Sprites.
- Platforms, folders, fonts, dialogs, CI: as the suite's other ports (`rust-port.md` › Platforms). GUI: egui 0.37
  + eframe on wgpu, as sumi-designer and sumi-2d; the GLSL in `~/sumi-e/.hidden/shaders` (19 files) becomes WGSL.

## Size of the source (2026-12-04)
~102k lines (its CLAUDE.md still says 51k): Library 28.7k (`glx` 5.7k, the mesh modules `MeshBool`, `MeshEdit`,
`MeshCut`, `MeshFillet`, `MeshImprint`, `MeshOffset`, `MeshStretch`, `MeshSweep`, `NurbsFit`, `StlExport`, glTF,
OBJ, STL, `TTFGlyphs`, `ProceduralTextures`, `TextureImport`, `Undo`), Drawing 24.3k (40 entity classes,
`SceneRenderer` 1.7k, `SceneTracer`, `Texture`, `Materials`, `Coats`, `Environment`, dimensions), Forms 15.8k
(23 forms), Tests 9.5k (`SmokeTest`: 73 sections, ~1700 `Check(`: ported as Rust tests area by area), Tools 8.1k
(39 tools), Commands 6.1k (`Cmd`, the assistant), Assets 2.6k (library, Poly Haven, anchors and hosts),
Json 1.5k, Sounds 0.2k.

## What sumi-designer's port already has, and what sumi-e adds
- Already in Rust (in `shared/sumi-geom` or `sumi-designer/sumi-app`): the entity file format (`sumi_file::Entity`),
  meshes and 3D faces, solids (box, cylinder, sphere, torus), PUSHPULL, DIVIDE, BREAK, CUT, OFFSET, FILLET, CHAMFER,
  REVOLVE, SWEEP, NURBSSURFACE, NURBSFIT, STRETCH, arrays, DISTANCE / ANGLE / AREA, textures (triplanar PBR, normal
  maps), materials, coats, finishes, PAINT, copy / paste, .glb export, the command line grammar and the assistant.
- Only sumi-e (to port): booleans (`MeshBool`, BSP), weld / loop cut / subdivide (`MeshEdit`), STL export for 3D
  printing, CAPSULE and TUBE, transforms on an asset's own axes (`OWN`), isolation as sumi-e has it, the
  Scenes tab (placements, lights, sun study, saved cameras, billboards, section cut, camera paths, walking),
  Environments (sky, 360 photo, weather, fog, grass and wind, water and fire), Renders (`SceneTracer`, the
  still image and full screen), the Textures editor and import, the Materials tab as sumi-e's, the Assets tab
  (library, Poly Haven, anchors and hosts), Sounds (OpenAL in Gambas), Sprites (only a shell in Gambas), lamps
  and night, procedural starter textures and the base project.

## Design
- **The file:** `.sumi-proj` is read and written by `sumi_file::sumie` (shared, since sumi-designer opens these
  files too). sumi-e's version line is its own: `JsonFile.FileVersion` is 30 in sumi-e and 49 in sumi-designer,
  and the numbers above 18 mean different things, so a sumi-e file never goes through `sumi_file::io::load/save`
  (which would run sumi-designer's later steps and write it as a `designer-e` 49 project). Steps 3, 8, 14, 15, 18
  are shared (`sumi_file::upgrade::upgrade`); sumi-e adds 27 (structure entities and `levels` / `sections` dropped:
  designer-e's) and 28 (each scene's environment becomes a named one). Saving writes `SaveFile`'s key order and
  leaves out sumi-designer's empty tables.
- **sumi-e's own design data** (`se-core`): typed `Environment`, `Scene` (placements, lights, orbit camera, saved
  cameras, billboards = `SceneSprite`, placed sounds, ground height, switches, section cut), `SoundClip`, `SoundMix`,
  `Sprite`, each with Gambas' defaults and its `ImportJson` / `ExportJson` rules (`c.Exist` keeps defaults, Gambas'
  conversions). A scene keeps the rest of its object (the old sheet's paper, pan, zoom, print style) as it came.
- **Shared crates to extract (proposed, to be checked module by module before moving):**
  `shared/sumi-render` (wgpu renderer, camera, PBR textures, shadows, SSAO, picking: today `render.rs`,
  `camera.rs`), `shared/sumi-cad` (the document with undo, the Cmd core and its typed grammar, the generic entity
  commands and mesh operations, snaps, the generic tools, clipboard, glb, materials / coats / finishes / textures
  logic: today parts of `doc.rs`, `cmd*.rs`, `typed.rs`, `snaps.rs`, `tools*.rs`, `clipboard.rs`, `glb.rs`,
  `materials.rs`), `shared/sumi-ui` (egui pieces: icons, property widgets, settings, the error report window, the
  assistant panel). The BIM modules (walls, structure, floors, installations, pipes, wiring, quantities, issues,
  terrain...) stay in `sumi-app`.

### Crates (added when their phase starts)
| Crate | What | Gambas |
|---|---|---|
| `se-core` | sumi-e's design data on top of `sumi_file`: scenes, environments, sounds, sprites; later the asset library's data, anchors and hosts | Scene, Environment, Scene*, SoundClip, SoundMix, Sprite, AssetInfo, AssetAnchor, Hosting |
| `se-app` | the window `sumi-e`: tabs, dialogs, config, assistant (on the shared crates) | Forms, actions, main, Config |
| later | the scene renderer (sky, grass, water, fire, shadows, reflections, glow), the path tracer, sound | SceneRenderer, SceneLook, SceneTracer, SoundPlayer |

## Phases
0. **Setup:** these notes, the crate, the oracle hook. (done 2026-12-04)
1. **File and data:** the `.sumi-proj` with sumi-e's versions (done), scenes / environments / sounds / sprites typed
   (done); the tables as sumi-e has them and `LoadFile`'s loader, byte-identical saves (done); the Assets'
   anchors and mesh files move to phase 6.
2. **Shared crates + the Models tab:** move the common code out of `sumi-app` (its tests green after each move),
   then `se-app` with the Models tab on it: open a sumi-e project and model as in Gambas.
3. **What only sumi-e models:** booleans, weld / loop cut / subdivide, STL export, CAPSULE / TUBE, OWN, isolation.
4. **Scenes and Environments in real time:** placements, lights, sun study, saved cameras, billboards, section cut,
   sky / photo / weather / fog, grass and wind, water and fire, lamps and night, walking, camera paths.
5. **Textures and Materials tabs:** the editor (`Texture.Schema`), import (`TextureImport`), procedural starter
   textures, the base project.
6. **Assets:** library, measuring, thumbnails, Poly Haven, anchors and hosts (`Hosting.SyncAll`).
7. **Renders:** the path tracer (`SceneTracer`), still images, render all cameras, the full screen.
8. **Sounds and Sprites**, then parity: assistant, error reports, translations, packaging (the suite's release).

## Testing
- Gambas is the oracle. `docs/port-notes/sumi-e-oracle-hook.gambas.txt`: a `--roundtrip in out` hook pasted into a
  copy of the Gambas program in `~/sumi/target/gambas-check/sumi-e-oracle` (git-ignored; `~/sumi-e` itself is not
  touched), run headless with `xvfb-run`. Its outputs are in `target/gambas-check/sumie-rt`: `<n>-gambas.sumi-proj`
  (Gambas' save of the user's project n: 1 = `~/.config/sumi-e/base/base.sumi-proj`, then `~/*.sumi-proj` sorted),
  `<n>-rust.sumi-proj` (Rust's), `<n>-rust-gambas.sumi-proj` (Gambas' save of Rust's), and `9-synthetic` /
  `9-gambas` (every kind of scene data).
- Helpers: `cargo run -p se-core --example se_save -- in out` (Rust's load and save of a design, as sumi-e:
  compare its output with Gambas' byte by byte), `cargo run -p sumi-file --example sumie_save -- in out` (the
  file layer alone) and
  `--example sumie_rt -- file` (writes it twice and shows the first line that differs).
- The tests read the user's projects and those references when they are on the machine; on CI they check only
  what they can make themselves. The comparison with Gambas is Linux only.

## Progress
- **2026-12-04, phase 0:** these notes, `sumi-e/README.md`, crate `se-core` in the workspace, the oracle hook.
- **2026-12-04, phase 1 started:**
  - `sumi_file::sumie` (load, save, `upgrade_data` with steps 27 and 28, `SaveFile`'s key order). The user's four
    sumi-e projects (the base project, the two "lote 60" and "primer projecto", version 8) read and write with
    nothing lost and write the same twice; Gambas opens each file Rust wrote and saves exactly what it saves from
    the original; Rust's file equals Gambas' save of the original except for the handle seed (Gambas spends a few
    handles on load) and, for the version 8 file, the two default materials Gambas gives a design (to come with
    the typed tables).
  - Found on the way, in the shared writer: removing `"entities"` from a Model or Asset to write it on its own
    lines was a swap-remove (serde_json's ordered map), so the object's last key jumped to the front on each save.
    Fixed for both programs (`shift_remove`); only key order changed.
  - `se-core`: the scene data typed; on the four projects and a synthetic one (two environments, sounds, a partial
    mix, a sprite, an omni light, a sun study at 17:15, saved cameras with a lens out of range, a billboard, a
    placed sound, a section cut, a scene naming an environment that doesn't exist) the five parts written are what
    Gambas writes.
  - Not yet in the loader: new ids for an environment or scene without one, the first scene made when a design has
    none, an environment made for a scene when the design has none (files sumi-e wrote always have them).
- **2026-12-04, phase 1, the tables and the loader:** a sumi-e design read and saved by Rust is now
  **byte-identical** to what Gambas saves for the same file: the four projects, an empty design, the synthetic
  scene file, texts needing escapes and numbers in every form (`se-core/tests/design.rs`).
  - `sumi_file::gambas_json`: JSON as Gambas' `JSON.Encode` writes it (a Float: 15 significant digits,
    scientific when |x| <= 1E-4 or >= 1E+10, `E+10` / `E-5`; texts: only `"`, `\` and control characters
    escaped, `\u001F` uppercase). Pinned by probing the oracle. Known difference: a value exactly halfway at the
    16th digit rounds to even here and up in Gambas (Gambas never writes one itself).
  - `sumi_file::sumie::to_json` writes `SaveFile`'s layout (one table row per line, `, "entities": [`, the
    always-written empty tables and SoundMix) and each row of headers, linetypes, layers, dimstyles,
    materials, coats, finishes, Assets, Models and Scenes as its class writes it (`shape` with its
    `template`: Gambas' key order, the class defaults for what's missing; a null or empty value keeps the
    default, as `JSON.Decode` gives both as Null); entity keys in `EntityToJson` / `SaveJsonData` order;
    `current` as `CurrentToJson`. The templates (`sumie_templates.json`) are the oracle's own output for a file
    with one bare row of each, plus the four arrow Assets of `sumi.LoadCommon`. Keys a class doesn't know are
    kept after its own (Gambas drops them).
  - `sumi_file::library`: the materials / coats / finishes library (the user's `materials.json`, else the
    factory ones) moved out of `sumi-app/materials.rs`; sumi-designer uses it (one copy). Small fix on the
    way, as Gambas: a part of the user's file with no named rows falls back to the factory part.
  - `se_core::Design` (`project.rs`): `LoadFile`'s steps in order (see the module): unnamed or repeated rows
    dropped, CONTINUOUS / "0" / "standard" and H21 + F24 for a design without them, a layer's or entity's
    unknown linetype / layer becomes the first, the current ones checked, the arrow Assets, Models (`Model n`,
    ids, `IsModel`, auxiliary only after the Model, `IsAuxiliar_Write`'s plane), entity ids, environment ids
    and names, scenes (`<new scene>`, ids, the default environment, `AddScene` with its sun when there are
    none). The handle seed comes out as Gambas' because each step spends handles where Gambas does (the
    `New Model` / `New Scene` constructors too). `SceneData::load` takes the `NewId`; Orbit's yaw default is
    45 (`glCamera._new`), and an empty environment text or `grass_area` is left out as Gambas does.
  - Example `cargo run -p se-core --example se_save -- in out` (what the oracle's `--roundtrip` does). Oracle
    probes kept as fixtures in `se-core/tests/data` (empty design, escapes and numbers, missing / repeated ids).
  - Still to do in the loader, each with its phase: a texture row missing glTF fields (`Texture.ImportJson`,
    phase 5), each entity class's own params (a LINE always writes empty `fparam` / `iparam` / `sparam`) and
    dropping unknown classes (phase 2), mesh Assets' files and `MissingFiles`, textures' maps, the texture a
    default material brings from the texture library (`Materials.EnsureTexture`), linked Assets
    (`Hosting.SyncAll`, phase 6), sounds' files, `DimStyle.NormalizeMarker`; an auxiliary Model takes
    `Config.Plane2D` as 1 (its default).
  - Pre-existing failures seen, not from this work: sumi-file's `real_projects` stops at
    `~/hotel/24-03-26 IC_EST.dwg.gcd` (format `"GambasCAD"`), sumi-app's `edit_commands` (a ceiling route's
    lengths) and `measures_as_gambas` (AREA).
- **Phase 2 started (2026-12-04).**
  - `shared/sumi-render` (new): the 3D view both Models tabs use, moved out of `sumi-app` with its history
    (`render.rs`, `shader.wgsl`, `camera.rs`), plus `nav.rs`, the camera's movement (the user: "share the camera
    movement in both"), and `view.rs`, a frame's sun, background, tints, dot grid, axes, uniforms and ambient
    occlusion. sumi-designer calls them; its view is pixel-identical before and after (test1, shaded and
    shadows) and its tests are as before.
  - The movement is each program's own (the user, 2026-12-04: "the model's view has different behaviour on
    each program"): sumi-designer's in `sumi-app/src/nav.rs`; sumi-e's in `se-app/src/nav.rs`, Gambas'
    `MouseNav` (selecting: left on nothing orbits, right on nothing pans; with a tool right pans; middle always
    pans; orbit mode F5; 4 px threshold) and `glCamera` (0.4 degrees a pixel, pan scaled by the distance, the
    wheel 10 % of the distance a notch, left + right dolly), with Gambas' smoke-test cases as tests. Only the
    camera's data (`Orbit`) and the view are shared.
  - `sumi-e/crates/se-app` (new, binary `sumi-e`): `fMain`'s tabs (only Models works), File Open / Save /
    Save as (byte-identical to Gambas' save), View modes, orbit mode and Zoom to all, the Model drawn with
    `sumi_geom::build_model` on the shared view, a status line counting what is not drawn yet.
    `sumi-e file.sumi-proj --mode shaded --shot out.png` saves the view and quits. The user's four projects
    draw.
- **The Assets placed in the Model (2026-12-04).** `sumi_geom::asset_mesh` is `AssetMesh`: `.obj` (one `o`
  object or all; materials' `Kd`, or the average of `map_Kd` as `MapTint` takes it; `.obj` files read once while
  they don't change, so the eight trees of `trees9.obj` read it once), `.glb` / `.gltf` (nodes' transforms,
  triangles, strips, fans, lines and loops; `baseColorFactor` times the map's average, as `glTF.MaterialColor`),
  `.stl`; `Unit` and `UpAxis` to meters and Y up; `Asset.FindSource`'s places (Source, next to the project, the
  asset folders by SourceName and file name); a missing file is `MakePlaceholder`'s magenta box.
  `sumi_geom::asset3d` is `cad3DBlock`'s drawing: the matrix from `fparam` by columns, mesh Assets and Assets of
  entities, 3DAssets inside Assets down to 16. sumi-e's status line names the Assets whose file wasn't found.
  The user's projects draw their trees and lamps (`primer projecto`'s lamp is in `~/Descargas`, not there now:
  the box). Not yet: `.dwg` / `.dxf` Assets (`DxfMesh`, `DwgConvert`), the files' materials on their UVs
  (`Materials()`, with textures), `sway`, the lamps' light, the binary caches Gambas keeps next to big files.
  Pre-existing, not from this: sumi-geom's `storeys_of_slabs` fails before and after.
- **Selection and the transform tools (2026-12-04).** New shared crate `shared/sumi-cad` (committed first,
  with sumi-designer moved onto it): the Undo `History` (from `sumi-app`'s `tools.rs`; the program implements
  `Target`), `xform` (each Gambas class's `Transform`: points and normal, MESH faces reversed by a mirror,
  3DAsset matrices, CIRCLE, ARC, TEXT, 3D SPLINE, NURBSSURFACE; INSERT refused) and `select` (`ScreenSelect`:
  window and crossing on the screen, nothing behind the camera; `SelectionCombine`). `se_core::edit`: DELETE
  and MOVE / COPY / ROTATE / SCALE / MIRROR as `Cmd` runs them, one Undo step each, copies with new handles at
  the end. `se-app/src/edit.rs`: the tools as `cadMove`, `cadCopy` (`M`: copies until Esc, each from a base
  point again), `cadRotate` (base, axis point or Enter: vertical, angle by the mouse in the axis' plane or
  typed, 90 by default), `cadScale` (base, distance or typed factor), `cadMirror` (two points, a third or
  Enter, keep Y/N, Y by default), `cadErase`; started with nothing selected they ask for the selection first,
  Enter goes on; when done they let the selection go. In the window (`app.rs`): hover (the nearest face under
  the ray, else a line within 5 px), click with Ctrl adding and Shift removing, a click on nothing starts the
  window and the next click ends it (`RectActive`; over 10 px, left to right a window in green, right to left
  a crossing in red), Esc (text, orbit mode, window, then tool or selection), Delete, Ctrl+Z / Ctrl+Y or
  Ctrl+Shift+Z, the right button as Enter with a tool and as the last tool again on a hovered entity
  (`RepeatLastTool`). Tool points: an end point (the entities' points and their faces' corners) within 10 px,
  else the face under the mouse, else the drawing plane (y = 0); typed `x,y,z`, `@dx,dy,dz` (from the last
  point), a number, or a word, then Enter; the prompt and the text follow the cursor. The selection is drawn
  with the renderer's highlight, moved by the tool's preview matrix as the mouse goes; "Modified" in the status
  line until saved. `MouseNav.frame` now reports clicks (a press released without a drag). Tests: the editor
  (`edit.rs`) and the Models tab driven headless with egui events (hover, click, Ctrl / Shift, Esc, window and
  crossing, Move by a snapped click and a typed `@`, Undo, Rotate, the right button, Delete).
  `--select id,id` selects before `--shot`, to see the highlight.
  Deviations: a drag that orbits from nothing drops a started window (in Gambas `RectActive` stays and the
  next click ends it); the grid and Gambas' other snaps (mid, center, perpendicular, intersection...), grips,
  the property panel and the 3D panel's other tools are not here yet.
  Screenshots with the session locked: the compositor presents no frames, so `--shot` waits forever; use
  `xvfb-run` with lavapipe: `env -u WAYLAND_DISPLAY WGPU_BACKEND=vulkan
  VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json xvfb-run -a -s "-screen 0 1400x900x24" ...`.
- **Drawing and snaps (2026-12-04).** `se_core::draw` makes what is drawn as Gambas saves it: LINE; a polyline
  becomes a POLYLINE (`iparam` [closed]); CIRCLE, ARC, RECTANGLE stay so, with their `extrusion`; PARALLELEPIPED,
  SPHERE, TORUS, CAPSULE and TUBE become a MESH keeping their values in `fparam`; current layer and line type,
  colour 0, width 1, one Undo step. `sumi_geom::solids` gained `capsule` and `tube` (`cadCapsule`, `cadTube`).
  Checked against Gambas: the oracle hook has a `--cmd in cmds.jsonl out` mode (each line a `Cmd.RunJson`
  command; `docs/port-notes/sumi-e-oracle-hook.gambas.txt`); `target/gambas-check/sumie-draw` keeps the ADD of
  each kind and Gambas' save, and `se_core::draw`'s test compares every key and number (faces included).
  `se-app/src/draw.rs` is `cadEntityBuilder` with each class's steps: Line, Polyline (Enter ends, `C` closes, `U`
  undoes), Rectangle, Circle, Arc (center, radius, start and end angles by the mouse in the plane), Parallelepiped
  (offset `dx,dy,dz`, top factor, base points), Sphere, Torus, Capsule, Tube; lengths are the mouse's distance from
  the first point, angles around it; typed points, numbers, words; the shape shows as it would be (the hover
  highlight), with a line from its center while a length or angle is measured. When drawn it is selected and
  drawing ends; the right button repeats the last shape. `se-app/src/snaps.rs` is `CheckPOI3D`: end points (line
  ends, polyline and rectangle vertices, face corners), midpoints (those segments and face edges), centers (circles,
  arcs), nearest on an edge only when nothing else is near; buttons in the bar (End, Mid, Center on at start).
  sumi-geom now draws a RECTANGLE closed (`cadPolyline.ClosedOf`), as Gambas does.
  Deviations: Enter on a step with a value takes the class's default (`ParamDefault` by step; in Gambas the
  builder drops those defaults after the first step and Enter does nothing); a drawn circle, arc or rectangle is
  saved as `ADD` makes it (the builder leaves an extra 0 in their `fparam`); new entities take one handle (Gambas
  also spends handles on a new solid's faces, so later handles differ); snaps look at all the visible entities
  within 10 px, Gambas at the ones under the mouse. Not yet: drawing on the face under the mouse (its plane:
  `TakePlane`, and `AutoDivide`), the drawing plane other than XZ, the grid and its rounding (`sumi.Near`),
  ortho with Ctrl, the dynamic input, ellipse, spline, text, 3D face, mesh, NURBS, polygon, the other snaps
  (perpendicular, intersection, quadrant, tangent).
- **Drawing on faces (2026-12-04).** A circle, arc or rectangle takes the plane of the mesh face under the mouse
  until its first point (`TakePlane` with `Model.CurrentNormal`), else the drawing plane. A curve drawn closed
  inside a face, or open from edge to edge, divides it and is used up, in the same Undo step
  (`MeshImprint.AutoDivide`; `se_core::draw::add` with `sumi_geom::imprint`, which sumi-designer's DIVIDE already
  used); "Divide faces" in the bar turns it off (`Config.AutoDivide`, on by default), and the status line says
  which mesh was divided. Shared: `mesh_of`, `mesh_with` and `curve_points` moved from sumi-designer's
  `cmd_more.rs` to `sumi_geom::imprint`; `sweep::arc_points` lays a circle's or arc's points in its own plane
  (`ArcPoints` with `NormalOf`; without an `extrusion`, on the ground as before) and `profile_points` takes a
  RECTANGLE as closed. sumi-designer's tests as before (the same two failures with the same values).
  Not yet: `FindFace`'s skipping of meshes on locked or frozen layers or hidden by isolation (only invisible
  entities are skipped), the drawing plane other than XZ.
- **Textures in the Models tab (2026-12-04).** `se-app/src/textures.rs`: the design's texture table
  (`Design.Textures`; only those, as `Materials.TextureOf` checks) with their maps found as `Texture.Resolve` looks
  (next to the project, its `textures/` and `materials/` folders, `config.json`'s `TextureFolders`: shared
  `sumi_file::pack::texture_look`), read once in parallel, only the ones the model uses, and sent to the shared
  renderer, which places them from the three axes by tile size, rotation and offset as Gambas does. The status
  line names textures whose colour map wasn't found. "Shaded" is now the renderer's Textured mode (Gambas shows
  textures unless in wireframe: `fModels`' `VBO.ShowTextures`); `--mode shaded` too. Asset folders now come from
  `config.json`'s `AssetFolders` (else `assets/` in the config folder).
  `sumi_geom`: `build_model_textured` (and `asset3d::build_model` takes the ids); a MESH face's texture follows
  `Coats.FaceTexture`: the outermost coat of its finish that has a texture, else the face's own
  (`face_textures`), else the entity's own (`texture`), else its material's. Before, a face without a finish lost
  the entity's texture and a finish whose outermost coat had no texture showed none; this also changes what
  sumi-designer draws for such meshes (its tests as before). Test: `mesh_face_textures`.
  Deviations and not yet: the Shadows mode shows colours (the shared renderer textures only Textured and
  Rendered); the Materials view (colour by material), the textures of mesh Assets' own files (their UVs and
  maps), normal maps are used as the renderer does (no parallax), Assets inside Assets get no textures.
- **The mesh Assets' own materials (2026-12-04).** `sumi_geom::asset_mesh` reads, with the triangles, the UVs and
  the file's materials as `AssetMesh.LoadObj` / `glTF.ReadPrimitive` and `Materials()` do: an OBJ part whose
  `map_Kd` exists is a range of its material (`vt`, `-s` / `-o` applied, v turned down the image; white with its
  `d`, `Ns` as Blender writes it to roughness, `Pr`, `Pm`, cut out by `map_d`'s green, or by the map's own alpha
  when `map_d` is the same file); a glTF primitive with a material is a range of it (`TEXCOORD_0` in floats, its
  `KHR_texture_transform` as `glx.MapTransform`, `MASK` and `alphaCutoff`, a transmission making it see-through,
  glTF's defaults of metallic and roughness 1). `asset3d` gives each material drawn a texture id after the
  design's textures (one per material however many 3DAssets place it; past the renderer's 128, its colour), and
  Assets of entities now use the design's textures too. The shared renderer: vertices carry UVs (32 bytes), a
  texture can be laid on them instead of from the three axes, and a `MASK` cuts away where its alpha is below the
  cutoff (the trees' leaves). sumi-designer's vertices and textures are unchanged in effect (UVs unused).
  Tests: `obj_maps_on_their_uvs`, `gltf_materials_on_their_uvs`, `own_materials_after_the_design_textures`.
  Deviations and not yet: the Assets' normal, roughness and emissive maps; the cut-out isn't in the sun's shadow
  map (leaves cast square shadows in Shadows mode, where textures aren't shown anyway); `lightPower` dimming;
  textured BLEND materials take the factor's alpha, not the map's; a glTF's embedded image is read again from
  the file for each material using it (once per session).
- **The Textures tab (2026-12-04).** `se_core::texture` is Gambas' `Texture` / `TextureMap`: `ImportJson` /
  `ExportJson` (checked: the 56 textures of Gambas' saves of the user's projects come back byte for byte), the
  `Schema` with `GetValue` / `SetValue` by key (extensions added by their first value, a flag set false taking its
  extension away, Gambas' checks: a tile size above 0, effect NONE / WATER / FIRE, colours of 3 or 4), `Resolve`,
  `Copy`, the libraries (`Library`, `FromFolder`, `SaveToLibrary` copying the maps, `DeleteFromLibrary` leaving
  other files and the folder with them). The design's table: new and duplicate with free names, rename (entities
  and faces follow it, it goes last as `Remove` + `Add` leave it; materials and coats keep the old name, as they
  hold names in Gambas), delete (`Unuse`: users back to their colour, `face_textures` dropped when no face has one
  left), users counted in every Model, use in design (updating one of the same name), apply / clear on the
  selection in one Undo step (only entities with faces, not those with a material). `se-app/src/textures_tab.rs`
  is `fTextures`: the two lists with swatches, the properties by section (Base and Placement open, extensions
  open when used), each kind's editor (colour and alpha, 0-1 slider, numbers with Gambas' ranges, pair, switch,
  list, map with its picture, file in red when missing, choose, take away, and the scale of normal and occlusion
  maps), Gambas' questions (save a changed library texture before leaving it or the tab, delete, update, replace).
  A change to a design texture is redrawn in the Models tab at once. `--tab Textures` starts on it, and `--shot` on
  a tab without the view saves the whole window. Tests: `as_gambas_writes_them`, `values_by_key`,
  `the_design_table`, `the_library`, `edit_rename_apply`.
  Deviations and not yet: Import (`TextureImport`: map folders, zips, glTF, .mtl into the library) is a disabled
  button; no undo for table edits (Gambas has none either); thumbnails are read at 64 px without a cache across
  file changes; the "no texture folder" message names config.json instead of Settings > Files (no Settings yet).
- **The Materials tab (2026-12-10).** New shared crate `shared/sumi-ui` (egui pieces both programs show; the first is
  this tab): sumi-designer's Materials tab moved out of `sumi-app/materials.rs` into `sumi_ui::materials` behind a
  `Host` trait (the design's tables, its textures, who uses what, "changed", messages, and optionally applying to
  the selection); each program keeps its own users counting (designer: elements, sections' members, types; sumi-e:
  `Materials.Users` entities with the property, coats, `Coats.CoatUsers`, `FinishUsers`). sumi-e's `se-app/src/
  materials_tab.rs` is its host and the tab is on. Gambas' extras, now in both: library entries are editable, Save
  to library (`Materials.SaveLibraryPart`: `sumi_file::library::save_part`, the other parts untouched), delete from
  the library (asks), Apply to selection / Clear (materials: `se_core::material`: `CanHave`, `CanAssign` with
  `IsClosed`, `Assigned` dropping the textures, one Undo step). Thumbnails are decoded in the tab (no image loaders
  needed). sumi-e sets the language to English (the shared pieces translate; Spanish is the suite's default).
  Tests: `a_closed_mesh_takes_a_material_and_loses_its_textures`, `users_delete_and_library`, `a_saved_part_comes_back`.
  Not yet: applying a finish to the selection's faces (`PaintSelection`: PAINT is in sumi-designer's `cmd_more.rs`,
  to move to shared), the "save the changed library entry?" question when leaving the tab, a library entry's
  unsaved edits are kept in memory only, `Materials.Find` bringing a library material in on SET, the mass property
  sumi-designer's Gambas sheet has, "Rename" of a material (entities follow).
- **Finishes on faces (2026-12-10).** The core of PAINT moved to `sumi_geom::paint` (`can_paint`, `painted`; the
  designer's command uses it too); `Design::paint_on` paints every face of the selected meshes, one Undo step; the
  Materials tab's Finishes group has Apply / Clear. Picking single faces waits for the Paint tool.
- **Booleans (2026-12-10).** `sumi_geom::meshbool` ports `MeshBool` (BSP per solid as csg.js, `Rebuild` of the
  pieces of each face, `Mend`): `combine(a, b, Op)`; `se_core::boolean::Design::boolean` does `DoBoolean` (on copies
  first, tools deleted unless keep, one Undo step) and the "Solids" menu runs it on the selection (first = body).
  Differences: face order, and no hidden diagonals (`wireframe` isn't in the file). Tests: volumes of union/
  subtract/intersect of boxes, closed results, a hole through a wall with the tool's texture, refusals.
  Not yet: the typed commands UNION/SUBTRACT/INTERSECT with ids/tools/keep, a tool to pick the tools.
- **Rest of phase 3 (2026-12-10).**
  - `sumi_geom::meshedit` ports `MeshEdit` (Join, Weld with the 0.01 mm grid and the pairs of coincident faces
    dropped, LoopCut with `bDry` preview and `NearestEdge`, Catmull-Clark Subdivide into triangles by the shorter
    diagonal); `se_core::meshedit` runs them on the Design (copies first, one Undo step). App: Mesh menu (Weld,
    Subdivide) and the key L (loop cut at the edge nearest the cursor of the first selected mesh).
  - `sumi_geom::trimesh::clean` ports `TriMesh.Clean` (weld, T-junction split, orient, closed); `se_core::stl`
    ports `StlExport` (mm, Z up, scale as 1:20, flip, overlap, bed placement, report of open / thin / skipped
    pieces; binary STL) and `ParseScale`; File > Export STL... window.
  - CAPSULE and TUBE were already in (`sumi_geom::solids`). `se_core::own` is OWN (rotate, scale, mirror with keep,
    move on the asset's own axes, M' = M·L); Asset menu with turn 90° and mirror; the typed OWN command and
    ROTATE/SCALE/MIRROR/MOVE `own=` aren't wired (there is no command line in sumi-e's Rust yet beyond the tools).
  - `se_core::isolation` is `Isolation` (hidden ids, Undo floor, Keep merges the steps, Discard undoes them);
    Isolate menu; the app drops the hidden entities' items in `build()` so drawing, picking, bounds and STL skip
    them. Not yet: a tab in the Models row, its own camera (the same camera is kept), saving's "isolated" notice.
  - Deviations: the hidden diagonals (`wireframe`) aren't kept (not in the file); the Weld distance is fixed at
    1 mm in the menu (the command takes `distance`).
- **Phase 4, first part: the Scenes tab (2026-12-10).** `se-app/src/app/scenes_tab.rs`: scene picker and New scene
  (`add_scene`), name, environment, shadows, grid, ground height; placements (visible, position, rotation degrees,
  scale, add a Model, remove: `Placement::matrix` = T·Rz·Ry·Rx·S); lights (sun with its study: latitude, day, hour,
  north, sunset hour; omni; colour, intensity, shadow); saved views (save the current orbit, go to one, delete);
  the environment's background, ground and its colour, fog, ambient. The view draws each visible placement's Model
  (`build_model` of that Model, moved by its matrix), a ground square in the environment's colour, the first
  shining sun's direction and shadows (`Frame::uniforms_lit`, new in `sumi-render`), the fog as extra haze and the
  background colour. Edits mark the design changed (the file writes them with the rest). Tests: the placement
  matrix, the scene's sun. Seen on screen with the user's lote project.
  Not yet: sky / 360 photo / clouds, rain and snow, grass and wind, water and fire effects, omni lights' lighting
  and lamps at night, reflections, the section cut, camera paths, walking, billboards and sounds in the view,
  Gambas' undo for none of it (it has none either), a ground fade, the environment's own list (new / delete).
- **Phase 5 (2026-12-10).** `se_core::texture_import` is `TextureImport` (map folders and zips by file name, glTF /
  glb materials with the images inside the file, .mtl, a single image's folder; DirectX normals flipped, opacity
  into the colour's alpha, roughness / metal / occlusion packed; names made unique; saved to the first library);
  Textures tab > Import... (a file or a folder). `se_core::procedural` is `ProceduralTextures` (the 14 patterns
  with seamless noise and their normal maps; Glass, paints, Water, Fire without maps), made in the first library
  at startup in a thread, only for the names that lack a folder. The starter project (`base/base.sumi-proj`) is
  opened at start when it exists, as a template (Save asks for a name). Not yet: making the starter project when
  it is missing (it needs the ADD / SET / PAINT commands, which sumi-e's Rust doesn't have as commands yet).
- **Scenes (more):** the section cut (`SectionOn/Axis/At/Flip`) clips the placed triangles on the CPU in `build_scene` (`clip_item`, tested; no cap drawn). Rain, snow and wind sliders in the environment editor; the view overlays rain streaks and snow flakes (`weather`, a look, not a simulation). Not yet: grass and wind on the plants, water/fire, lamps at night, camera paths, walking, billboards/sounds in the view.
- **Camera paths (4/7):** `se-app/src/path.rs` (`CameraPath`: `through` = Catmull-Rom through the saved cameras with ease at both ends, `turntable`; tested). The Renders tab has Render all cameras, Render path (120 frames) and Turntable (72 frames): each asks for a folder and writes `camera 0001.png`, `path 0001.png`, `turntable 0001.png` (48 samples each, in a thread, with a count). Not run end to end (needs the folder dialog). Not yet: walking in a full screen window, animation record through ffmpeg.
- **Lamps and marks:** the tracer lights with the scene's omni lights that are on (`Lamp`: 1/d² falloff, shadow ray if the light and the scene cast shadows; tested), so a night scene is lit by its lamps in Renders. The Scenes view draws marks with names for lamps (ring), billboards (a pole and square) and sounds (a dot and ring); the lamps don't light the live view yet (it has one light). Marks not seen on screen (the test project has none).
- **Error control (parity):** `errors.rs`, as sumi-designer's: log in `<config>/logs`, a panic in a frame is caught (`App::frame` under `report::guard`), the design is saved to `<config>/recovery` if changed, the report to `<config>/reports` and shown (copy, save, open an issue at `IssuesUrl`); closing it closes the program; the recovered design is offered at the next start; File > Report a problem. `SUMI_CRASH_TEST=1` tries it (checked: panic caught, recovery copy and report written; the window itself not seen on screen).
- **Next:** the rest of phase 4, then 6 (Assets), 7 (Renders), 8 (Sounds, Sprites).

## Phase 4 (more), 6 and 7 (first parts)

- **Sky backdrop and hosts:** `Environment::backdrop(sun)` colours the Scenes view's background by sun height; `Design::sync_hosts` (Hosting.SyncAll) runs in `App::build()`.
- **Assets tab (6):** `se_core::asset_lib` scans the asset folders (glb/gltf/obj/stl, skipping `.sumi`), reads and writes the sidecar `<folder>/.sumi/<file>.json` (keys we don't read are kept), measures size/triangles, and `Design::place_asset` adds the Asset and a placed 3DAsset in the Model (one Undo step). The tab lists by category with search, edits unit/up/placement/licence/author/tags/description, Measure, Save, Add to the Model (at the origin). Checked on the user's library (361 assets). Not yet: thumbnails, Poly Haven, anchors editor, .dwg/.dxf, drop at the cursor.
- **Renders tab (7):** `tracer.rs` is a CPU progressive path tracer (BVH, sun disc shadows, sky light, emissive, metal mirror) run by threads; the tab picks the scene's camera or the Scenes view and a size, Render/Stop/Save image. `--render` starts one for `--shot`. Not yet: texture maps, glass, normal maps, fog, animation, render all cameras, full screen walk.
- **Sounds and Sprites (8):** `app/sounds_tab.rs`. Sounds: list (add/remove/up/down), name, file, group, loop, volume, fades, the mix strips and master; Play uses `aplay` (WAV only). Sprites: add/rename/delete list only (the Gambas tab has no more). Edits set `dirty`, not Undo, as in Gambas. Not yet: OGG/MP3/FLAC playback, sounds heard in the Scenes view.
- **Next:** the rest of phase 4 (weather, grass, water/fire, lamps at night, section cut, camera paths, walking), then parity.

## Packaging

`sumi-e` joins the release builds: `release.yml` builds `-p se-app` with the others (Windows zip, Inno installer with Start menu and optional desktop entries, a signed-ad-hoc `sumi-e.app` in the macOS dmg), and the release notes name it. No file type is registered for it: `.sumi-proj` is already the designer's association, so sumi-e opens projects from File > Open. Not run here (the workflow runs on a tag); the binary builds in release on Linux. Deciding to publish it before it reaches the Gambas program's features is the author's call: remove the three lines to hold it back.

## The window as the Gambas program has it (2026-12-10)

The first Rust UI had a menu bar and a Scenes-only environment editor, which the Gambas program doesn't have. Now:
- **No menu bar.** A row of buttons (New, Open, Save, Save as, Export STL, Zoom all, Undo, Redo, Report a problem), as `pnlToolbarTop`. New opens the starter project as a template. The Solids / Isolate / Asset / Mesh / view commands I had made as menus are frames in the Models tab's left panel (`side_tools`); the Gambas program has them as typed commands, which are still not wired.
- **Tabs in its order:** Models, Scenes, Renders, Textures, Materials, Assets, Environment, Sounds, Sprites.
- **Environment tab** (`environment_tab.rs`): the preview around a chosen scene, the environments as buttons (+, Delete when no scene uses it), every field of `fEnvironment` at the right (kind, photo, rotation, width, horizon, ambient, sky light, exposure, ground, fade, clouds, rain, snow, fog, wind, direction, gusts, grass). Scenes has only "Edit the environment…". Not yet: the ground texture combo, grass in the view.
- **Renders tab** as `fRenders`: the live view in the middle, at the right Scene, Camera, Mode (Still image), Detail (Wireframe, Color, Material, Texture, Ray traced; real time first), Samples, Denoise, Resolution (Fit the window or a size), Camera path with Seconds and fps; bottom: progress, Render (ray traced detail only), Stop, Save image, Render all cameras. The live detail maps onto the view modes we have (Color = hidden lines, Material = shaded, Texture = with shadows), which is an approximation. Denoise is an edge-keeping 5x5 filter. Not yet: animation (timeline, record), full screen surface.
- **Assets tab** as `fAssets`: Import files / folder, search, List toggle, categories tree, capabilities and licence filters, a grid of the Gambas thumbnails (`.sumi/<file>.png`), at the right a preview ray traced from a three-quarter view (a few seconds) and the details. Not yet: Export pack, New from selection, Source (Poly Haven), the anchors' editor.
- `--window` makes a Models `--shot` the whole window; `SE_ASSET=name` selects an asset for a check.

## Camera speed, water, fire, and VR's first step (2026-12-10)

- **Camera speed:** measured on software Vulkan, the Scenes view cost is all in the GPU draw (the egui frame is 0.5 ms); the scene is the same 20k triangles as in Models, but fills the screen, so a slow GPU is fill bound. While the camera moves (Scenes and Models) the view is now drawn at half size and without ambient occlusion; one full draw follows when it stops. Not measured on a real GPU.
- **Water:** `shader.wgsl` moves the level surfaces of a texture with the Water effect (`waterSlope` of Gambas' `scenepbr.frag`: crossing waves, bent by noise, finer than a pixel fades; smooth, `roughness` 0.04). Time is `look.z` of the uniforms. `TextureLook` now has `effect` and `flame_height`, `TexParams.uv.z` carries the effect. Not yet: the mirror of what is around bent by the waves, rain rings.
- **Fire:** textures with the Fire effect have embers that breathe, and flames: `Renderer::set_fires` draws a square facing the camera for each fire (`fs_fire` is `fire.frag` ported: 14 steps through a rising noise volume, light added, hidden by what is in front). A fire stands on the top of the box of what has the texture, radius a quarter of its two sides, height `flameHeight` or three radii (as `SceneLook.EmissiveLights`). Checked on the user's lot project (the fire pit). Not yet: the fire lighting around it (omni light), the glow pass.
- Both animate only in the Scenes-based views (Scenes, Renders live, Environment), repainting every 33 ms while something moves.
- **VR, first step:** `vr.rs` has the maths a headset asks for: eyes of a head (IPD), OpenXR's asymmetric field of view as a projection (wgpu depth range), view-projection of each eye; tested. The session is not written: the Gambas program stopped at its step 1 (`~/sumi-e/.hidden/vr`, an OpenXR + OpenGL test for WiVRn and the Quest 3S, no answer recorded). For Rust the path is OpenXR with wgpu's Vulkan device (`openxr` crate, swapchain images wrapped as wgpu textures), the scene drawn once per eye with `vr::stereo`, a "VR headset" entry in the Renders Surface list. It needs the runtime and the headset to try.
- The two tests that compare the user's `lote 60-brutalista-con luces.sumi-proj` with Gambas' output (`the_users_projects_as_gambas_saves_them`, `scenes_as_gambas_writes_them`) fail since that file was saved from sumi-e on 2026-12-10 (its environment is now a sky, HandSeed differs): the tests read a live file.

- **Camera = sumi-designer's (2026-12-10):** `nav` moved from sumi-designer to `sumi_render::nav` and sumi-e uses it: left drag orbits, Ctrl + left turns the view in place, right or middle drag pans, the wheel moves toward the cursor, arrows / PageUp / PageDown / W A S D fly while held (W A S D only when no command is being typed and no tool waits). The click is what differs: a press that moves under 4 px is the tool's (left: point or selection, right: Enter / last tool again); any drag, with any tool, moves the view. Gambas' orbit mode (F5), its zoom-by-10 % wheel and the left+right dolly are gone. The Scenes-based views use the same.

- **VR, second step: side by side (2026-12-10).** Scenes panel "VR view (side by side)" (`--vr` starts with it): the camera is the head, each eye is half the picture, drawn by one `Renderer::draw` with `stereo: Some(right-eye uniforms)` (two viewports of the same pass, own uniform buffers; no ambient occlusion in it; `vr::Head`/`Fov` give the eyes, IPD 63 mm, parallel axes). It is what a headset shows minus the lenses and the head tracking: it works on any screen, for a cardboard viewer or cross-eyed. The OpenXR session (WiVRn, Quest 3S) is the next step, to be written against a real runtime: Vulkan device from `xrGetVulkanGraphicsRequirements2KHR`, a swapchain per eye or one wide, the same `draw` with `stereo` and the poses from `xrLocateViews` (`vr::Fov` takes the four angles as given). Untested here: no runtime, no headset.

## The Models and Scenes tabs as the Gambas forms lay them out (2026-12-10)
Read from `fMain.form`, `fModels.form/.class`, `fScenes.form/.class` (the Gambas program could not be shown on the test display, so the forms are the source).
- **Icons:** `sumi_ui::icons` (moved from sumi-designer with its `icons/` folder and `sys_icons`) has every SVG of Gambas' `.hidden/svg` that the two forms use; both programs share them. The top bar, the left panels and the view rows are SVG toolbuttons (`app/gui.rs`: `tool_button`, `frame`, `tab_row`); no text buttons.
- **Models:** left, frames of 4 columns (selection, 3D, Entities, Dimensions, Asset, Tools, Measure and view) with all the Gambas buttons; the ones whose tool isn't ported are greyed with "(not ported yet)" in the tip. Above the view `pnlViews` (standard views, wireframe, snaps); under it one button per Model with "+", right click to rename or delete, and the isolated tab with its ×; right, Props (of what is selected, and the tool's help) and Layer.
- **Several Models:** `Design.current` (the Model on view), `model_tabs`, `add_model`, `rename_model`, `delete_model` (`se-core/models.rs`); each Model keeps its own Undo while another is shown (`App.model_history`).
- **Scenes:** left Camera, Lights, Shaders (wireframe, color, material, texture), Billboards, Sounds; under the view a button per scene with "+" and right click rename / delete; right the placements, lights, views and the environment button. Billboards, sounds and "move the selected camera" work since 2026-12-11 (below).
- Not ported in the forms: Gambas' Layers on screen, dimension styles and AI buttons of the top bar and its status bar toggles (DYN, DXY, ORBIT, ORTHO), (the scene's two tables are in since 2026-12-11, below).

- **Wind on what sways, and grass (2026-12-10):** an Asset with the `sway` property moves with the wind (`swayed` in `shader.wgsl`, from `scenepbr.vert`): each vertex carries how far the wind moves it (metres at full wind, the square of its height over the Asset's: nothing at the foot) in the spare byte of its normal (`GpuVertex::with_sway`), and `Uniforms.wind` (direction, strength = wind km/h / 60, gusts) with the time in `look.z` drive it, in the shadow pass too. The grass (`Renderer::set_grass`, `vs_grass`/`fs_grass`, from `grass.vert`/`grass.frag`): instanced blades on one even grid over the scene's `grass_area` or the Models' box, thinning out with distance, with the mask of what stands on the ground (rasterised from the triangles between 5 mm and 1 m over it, `grass_mask`); needs the environment's Ground and Grass on, as in Gambas. Not yet: the blade's picture (`blade_diffuse.jpg`; a gradient stands in), the fog on the blades, grass on a ground texture's fade.
- **New Model:** the Models tab built from the main Model, not the one on view (`p.model()`): fixed, a new Model is empty.

- **The environment behind the scene (2026-12-10):** `Renderer::set_environment` draws the sky (`sky_at`: gradient, sun, clouds, dusk and night) or the 360 degree photo (`fs_env`, from `post.frag`'s `environment`: rotation, span, horizon, mirrored past its edges) as the first thing of each eye's view, from the inverse view-projection. The photo is read in a thread (`read_photo`: EXR in linear light with ACES and the exposure of the Environment, JPG/PNG as sRGB; wider than 4096 it is made smaller) and uploaded as Rgba16Float; until it is read the background colour shows. Not yet: the photo in the Renders tab's ray tracer (it has its own sky), fog over the photo, the ground's fade over a photo.

- **The 360 photo in the ray tracer:** `tracer::Light.photo` (the same half-float picture the view uses, `Photo::at`: bilinear, mirrored, the environment's exposure, clamped to 8) is what a ray that hits nothing sees, and the sky light of every bounce. A render waits (the status says so; the auto render of `--render` retries) until the photo is read. Still not: fog over the photo, the ground fading into it.

- **Ground fade and the grid:** over a 360 photo the ground is a gridded square whose vertices go from opaque (inside the Models' box) to see-through `ground_fade` metres out (`scenes_tab.rs`), so the photo's own ground shows; a triangle with a see-through corner goes to the glass mesh whole (`upload`). Fog over the photo (Gambas fades all geometry's alpha with distance) is not done. The grid is drawn only in the Models tab; the Scenes checkbox is gone.

- **Glass and edges:** a face whose texture has a colour alpha below 1 (Glass, Water) is see-through (`upload` sends whole triangles to the glass mesh with the alpha), and its reflection keeps it as opaque as the reflection is (`shine` in `fs_tri`, Gambas' `alpha = max(base.a, env)`). `Renderer.no_edges` hides the scene's edges in the material and texture views (Models) and in Scenes. Still far from Gambas: reflections are the shader's fixed sky gradient, not the capture of the scene (`envMap`) nor the flat mirrors; no refraction, no SSR/GI.

- **Reflections (scene capture) and materials in Scenes:** `Renderer::set_reflections(box)` captures the scene (background, faces, sun shadows) in a 256 px cube from the camera (`capture`: 6 faces, MSAA, then `fs_blit` mips) when the scene, textures, environment or sun changed or the camera went more than half the scene's radius from where it was taken (`DrawCapture`); `fs_tri` reflects it along R moved to the scene's box (`reflected`), blurrier with roughness. The capture is bound in group 0 (bindings 1 to 3; the capture's own passes get a dummy cube), `Uniforms` gained `inv_vp` and `view` (filled in `draw`; the background uses them). Scenes with the Shadows shader now show the textures too (`with_textures`), as Gambas' scenes always do. Not yet: the flat mirrors (`planarMaps`), the capture of glass and fire/grass, refraction.

- **2026-12-11, flat mirrors and a fuller capture.** `SceneLook.Mirrors` is `scenes_tab::mirrors_of`: for each texture
  of each chunk with roughness <= 0.3, the planes (normal and distance rounded as Gambas does) holding at least 0.05 m2
  and 10 % of its triangles' area; the largest first, three at most (`render::MIRRORS`). `Renderer::draw_mirrors` draws
  the scene from the eye reflected in each plane, cut at the plane (`Uniforms::plane`, discard in `fs_tri`), into a
  layer of a 1024 px array with mips; `fs_tri` reads it by screen position for pixels on the plane (water bends the
  lookup). Not drawn in the VR side-by-side. The cube capture and the mirrors now include the glass (and the capture
  the grass); the flames are not in them (their squares face the main camera). Seen on screen only on the user's
  test scene, which has no smooth plane to mirror: the reflecting plane itself still needs a look with a mirror texture.
- **2026-12-11, fog.** `Uniforms::look.w` is the fog density (`Environment::fog_density`, set in `scenes_tab`); `fs_tri`
  mixes what is far into `env_color(direction)` (the sky, or the photo, with the direction held a little above the
  horizon), `exp(-density * distance)` as Gambas' alpha. For that the pipelines of the scene's faces now have the
  environment (uniform + photo) as bind group 2, so every pass that draws them sets `env_group`. The grass doesn't
  fade yet (its pipeline has the grass in group 2); the haze still thickens with the fog. Seen on the test scene
  with fog 0.5: the far trees and the sky blend.
- **2026-12-11, the tracer (Renders): glass, reflections.** `tracer::Tri` has `glass` (1 - the face's alpha; before,
  faces under 30 % opacity were dropped). Glass reflects or refracts as Fresnel says (index 1.5, Snell, total internal
  reflection) and tints what goes through; a part of the rays goes straight through, as an alpha. Shadow rays pass
  glass. Metal and roughness now come from each face's texture (they were constants, so nothing mirrored): metals
  as before, and any smooth surface mirrors a little at grazing angles (Schlick, scaled by (1 - roughness)^2).
  Water is smooth, fire glows. **Texture images** are in too (`Textures::trace_maps`, `tracer::TexMap`): the colour maps (cut to 1024 px),
  seen from the three axes as the view does, or on the UVs for an Asset's own maps, whose leaves are cut out by
  their alpha. **Still not in the tracer:** normal maps, fog, grass, the flames' light as lamps.

- **The scene's two tables, billboards, sounds, "move the selected camera" (2026-12-11).** The right panel of the Scenes tab is now `fScenes`' three frames (`app/scene_grid.rs`, rules in `se_core::scene_rows`, tested): "Models and lights" (`gvModels`: placements, lights, saved cameras, billboards, sounds in that order; the check shows / hides or switches on / off, a click selects, a camera row sends the view there; Add... lists the Models, Remove takes the selected one; Import... is greyed: a mesh file as a new Model isn't ported), "Properties" (`cmbObject` + `gvProps`: the selected one's values typed in place, Enter or leaving the cell saves, Esc drops it, a refused value keeps the old text; Yes/No, colour and the sound's kind are a checkbox, a colour button and a combo instead of text; a sun's solar time / date / latitude / north start or edit its sun study, "-" goes back to a typed direction, typing a direction does too; a camera is edited by eye and target and lens, `glCamera.Aim`), and "Environment" (which environment, the sun's time and date sliders and Morning / Noon / Dusk / Night, Shadows, Reflections, Emissive, Lines, Section, Ground height). A new lamp is "Point light N" 3 m up, a camera is "Camera N" (Gambas' names). Reflections is now a checkbox here (it was only in the file); Emissive and Lines are stored but the view doesn't draw them yet.
  - **Billboards** (`SpriteDef` in `scenes_tab.rs`): the Billboards button asks for a PNG / WebP and puts it at the view's target on the ground, 1.75 m tall. A billboard is a quad with its own material (the picture, alpha cut out at 0.5, as an Asset's own maps), the last item of the scene, turned to face the camera: when the yaw changes only its six vertices are written over in the GPU buffer (`Mesh::patch_tris`), the rest isn't sent again, and a render in the Renders tab turns them to the camera it is taken from. They cast a shadow as a whole rectangle (the shadow pass has no cut-out) and ignore their "casts shadows" flag; the VR view turns them to the head, not to each eye.
  - **Sounds**: the button lists the Sounds tab's clips and puts one at the view's target; they appear in the table and as marks in the view, and save with the project. They are not played in the scene: no audio engine (the Sounds tab plays WAV with `aplay`), so the distance / zone / cone rules (`reach`, `cone`, `cone_gain`) have nothing to drive yet.

- **Walking people and moving things (2026-12-11, asked by Martin).** Gambas' Sprites tab is only a list and its "skeleton" is a wireframe buffer (`xyzSkeleton`), so this is new, kept inside the same file objects so Gambas ignores it. `se_core::figure`: a skeleton of 15 boxes (hips, torso, head, arms and legs of three bones), `Pose::walk(phase)` (legs and arms swing against each other, knees bend, body bobs and sways), `mesh()` (always 540 vertices, flat normals, four parts: skin, shirt, trousers, shoes) and `along()` (a walk along a polyline at a speed, looping or stopping at the end, heading from the leg it is on); the stride is `cycle_length(height)` so feet don't slide. Data: a `Sprite` may carry `Preset: "walker"`, `Height` and the four colours (`Skin`, `Shirt`, `Trousers`, `Shoes`); a scene has `figures` (`PlacedFigure`: sprite id, stand position, heading, `path`, `speed`, `loop`, `visible`). Sprites tab (`app/sprites_tab.rs`): "Add a walking person", height and colours, a preview of it walking on the spot. Scenes tab: Add… lists the walker sprites under "People and moving things" and puts the figure walking across the view (5 m each side of the target); its row ("Figure") has Properties (stands at, faces, speed, goes round again, path typed as `x z; x z`); a "Time" frame (Play / Pause / Start and a 0-120 s slider) runs the scene's clock; the figures' vertices are written over in the view's buffer each frame (`Mesh::patch_tris`, as the billboards), and Renders photographs the moment the clock shows. Limits: one skeleton (the person; no way yet to load another or draw bones), no face, no animation other than the walk (a figure off its path stands), shadows are redrawn every frame while it plays, the VR view and the tracer's shadows treat figures as ordinary triangles. Measure tools: Distance (ruler) and Angle (protractor, three points) in the Models tab (`se_core::measure`); Area, select by volume and the rest of the greyed tools are still to do.

- **Array and Offset (2026-12-11).** Models tab, Tools frame. Array (`app/array_tool.rs`, matrices in `se_core::edit::{rectangular, polar}`, one Undo step through `edit::array`): the ladder of `cadArray`'s steps for the rectangular kind (counts typed, spacing typed or two points) and the polar kind (centre, axis, number, angle, turning or not); the array along a path says "not ported yet"; the copies aren't drawn while you answer (Gambas draws up to 500). Offset (`Design::offset_mesh`, `sumi_geom::offset`): the distance typed (negative = smaller), `S` toggles the hollow shell; only meshes, curves (the side click) are still to do.

- **Explode (2026-12-11).** Tools frame: a mesh with several faces becomes one mesh per face (each keeps its finish and texture), a polyline one LINE per leg (a closed one includes the closing leg); other entities stay and the message says if nothing could be exploded. `Design::explode`, one Undo step. Gambas also explodes inserts, dimensions and hatches: sumi-e has none of those yet. Divide (the curve drawn on a face imprints it; a loose curve is cut at a point) is still to do in the tool, though `sumi_geom::curvecut` has the cut.

- **Status bar toggles (2026-12-11).** Models tab, bottom: DYN (distance and angle from the last point, written at the middle of the leg), DXY (dx, dy, dz), ORBIT (a left press only turns the view, it doesn't select or give points) and ORTHO (F8 too; Ctrl while drawing or in a tool gives it for as long as it is held): the point follows the nearest world axis from the last one. Gambas draws DYN/DXY as boxes and an arc, and orthogonal follows a face's own axes; here it is text and the world's axes. The Layers on screen, dimension styles and AI buttons are still not ported.

- **The rest of the Tools and 3D frames (2026-12-11).** Done: Polygon (a closed POLYLINE, centre / corner / sides), Ray (drawn between its two points), 3D face (3DFACE of three or four corners), Fillet and Chamfer (click near an edge, or near a corner of three faces, then the size; `Design::fillet`, `sumi_geom::fillet`), Divide and Break of a loose line / polyline / circle / arc (`Design::cut_curve`; a curve drawn on a face is imprinted by the drawing itself, as before), Push/pull (`Design::push_pull`; the distance is typed, Gambas also follows the mouse along the normal), Revolve, Sweep and Stretch (`app/solid_tools.rs`, `Design::{revolve, sweep, stretch}`), Shell (a closed hollow with a wall, it starts the Offset tool in its shell mode; Gambas' open faces need an engine that isn't in `sumi_geom`). The pointing tools (Fillet, Chamfer, Divide, Break, Push/pull, Sweep) hear the entity under the mouse while they wait for it (`Editor::hover`; before, hover only followed the mouse when selecting). Still greyed: Area measure, Select by volume, Select with polyline, Alter properties, Trim, Ellipse, 3D text, Spline, Point, Mesh, NURBS surface and from faces, the dimensions, Layers on screen, dimension styles and the AI buttons.

- **More tools (2026-12-11).** Trim (a plane by three points, or two and Enter for square to the drawing plane, then the side to keep or `B` / Enter for both; `Design::trim`, meshes capped, lines and polylines by runs), Select by volume (two corners and a height, Enter for all of it, `C` also takes what the box cuts, Ctrl adds; it takes whole entities by their boxes), Area measure (click faces, Ctrl adds, Enter gives the total in m²; Gambas also gives the surface of what was selected first) and the four dimensions Linear / Horizontal / Vertical / Aligned (three clicks: the two points and where the line goes; they are drawn as the renderer draws them, lines and ticks, with the measure written over the view by the window). Still greyed, because each needs an entity the view doesn't draw yet or a form: Select with polyline, Toggle grid, Alter properties, Ellipse, 3D text, Spline, Point, Mesh, NURBS surface and from faces, the angle / diameter / radius / ordinate / arc / baseline / continue dimensions, Layers on screen, dimension styles, the AI buttons.

- **Scenes leftovers (2026-12-11).** "Lines and edges" now draws the Models' edges in the scene view (`Scene.ShowLines`; the faces-only look stays the default). The tracer has the fog (what is far fades into the sky behind it, as the view's shader does, from `Environment.fog_density`) and the flames' light (a warm lamp half way up each fire). The first Model put in an empty scene fits the view. Still not done: the tracer's normal maps and grass; Emissive glow (stored); Import... of a mesh as a Model; billboard shadows cut out by their picture and by their own flag; sounds heard in the view (no audio engine; the Sounds tab plays WAV with `aplay`); the VR view turning billboards to each eye.

- **Everything else of the list that could be done without a headset or a sound card (2026-12-12).**
  - *Models tools:* Toggle grid (hides the dots, the axes stay), Ellipse (centre, end of the major axis, minor radius; stored as a closed polyline), Spline (Catmull-Rom through the points, stored sampled), Point (a small cross), Select with polyline (click corners; Enter or right click closes; Alt also takes what it crosses; the same screen test as the window), Alter properties (layer, line type, colour, width, visible on the selection, one Undo step), Layer table (shown / frozen / locked, a new layer; a layer off or frozen is not drawn), Paint (click faces, Ctrl adds, type the finish's name, `-` takes it away; the faces are shaded in the view), Offset of lines, polylines, rectangles, circles and arcs (a copy `d` to the left in plan, negative to the right; corners mitered), Array along a path (click the curve, number, distance or Enter to spread, turn with the path), Radius and Diameter dimensions, the snaps Intersection, Perpendicular, Quadrant, Tangent and Node (the last two perpendicular/tangent work from the last point), a parallel / perspective switch, Preferences (snap distance, asset and texture folders, issues page, log level, kept in `config.json` with everything else that is in it), and a command box in the status bar (`L`, `CC`, `M`, `FF`, `UNDO`, `UNION`, `ALL`, `LAYERS`... start the tool as the Gambas command line does; the long forms of `Cmd` with JSON arguments belong to the assistant bridge and are not here).
  - *Scenes:* Import... a mesh file (glb, gltf, obj, stl) becomes a new Model holding it as an Asset, unit guessed by size, and is put in the scene.
  - *Renders:* a path or a turntable also becomes `<name>.mp4` with ffmpeg when it is installed (as `MakeVideo`). Gambas has the timeline and live recording switched off (`STILL_ONLY`), so those stay off here too.
  - *Assets:* Export pack... (a zip of the shown assets, or the chosen one, with the files each uses, its sidecar and thumbnail, by category) and Poly Haven... (the list kept a week in the config folder, search, resolution, Download into the library's first folder with a sidecar: CC0, author, source; only the model's id goes to the site). Not tried against the site from the window (it needs the display); the list, the plan of files and the zip are tested, and the site's list and a file list were fetched by hand to check their shape.
  - *Tests:* `tests/data/lote60.sumi-proj` is a fixed copy of the user's "lote 60" project; `the_lote_60_copy_reads_saves_and_reads_again` (se-core) and `the_lote_60_copy_builds_its_shapes` (se-app) read it instead of the live file.
  - *Not done, and why:* the VR headset session (needs the OpenXR runtime and a headset to try anything; `vr.rs` has the maths), sounds heard in the scene (no audio engine in the workspace, and nothing here to listen with), the Emissive glow of the live view and billboard shadows by their picture (shader work I can't judge by eye without the display), the tracer's normal maps and grass, the angle / ordinate / arc / baseline / continue dimensions, dimension styles, the AI buttons (they need the user's own API key and a decision about it), 3D text, Mesh and NURBS tools (each needs an entity the view doesn't draw yet), Shell with open faces.

## The answers, and the rest of the Models tools (2026-12-13)

Martin's answers are in `answered-questions-for-martin.md`: walking people stored as assets, with a real mesh moved by
the skeleton; all the missing entities (3D text and NURBS are the ones used); Shell with open faces; the AI buttons
(Claude API, key in `config.json`); sounds with rodio or cpal; VR on WiVRn + Quest 3S; Poly Haven as it is.

Done:
- **3D text** (`se_core::text3d`): `cadText.BuildGeometry` with ttf-parser (font lookup copied from
  `s2d_core::ttf`), added to the items after `sumi_geom`'s in Models and Scenes; steps point, angle, height, thickness,
  text. New texts default to 0.25 m high and 0.05 m thick (Gambas: 10 and 2). No way yet to edit a text once made.
- **NURBS surface** (test patch, in the plane under the mouse), **NURBS from faces** and **control point grips**
  (`se_core::nurbs`): grips show when one surface is selected; click one, then click or type where it goes.
- **Mesh** (one face by its corners) and **Shell** with faces left open (`Design::shell_mesh`).
- **Crash fixed:** `Mesh::upload`'s vertex buffers lacked `COPY_DST`, so `patch_tris` (billboards turning, people
  walking) closed the program (report of 2026-12-11 18:31). Tested headless in `sumi-render`.

Then the sounds, the people and the assistant (below).

### Sounds in the scene (2026-12-13)

- `se_core::sound`: the rules of `SceneSound` and `SoundVoice` (reach, distance, view cone, fades, a sound that
  doesn't loop waits for the camera to leave and come back).
- `se-app/src/audio.rs`: rodio (WAV, OGG, MP3, FLAC). Point sources are panned between the ears by hand (the Gambas
  program used OpenAL). No device: nothing sounds, nothing fails.
- There is no full-screen view here, so the scene is heard when the play button of the Scenes tab's Sounds frame is
  down. The Sounds tab's Play uses the same engine instead of `aplay`.
- Linux builds need `libasound2-dev` and `pkg-config` (added to `ci.yml`).
- Checked on the real device with a silent file only; nobody has listened to it yet.

### People as assets (2026-12-13; replaces the box figure of 2026-12-11)

- A person is a `<name>.person` file (JSON: height and the colours of skin, shirt, trousers, shoes) in
  `<first asset folder>/People`. It is a mesh Asset (`sumi_geom::asset_mesh` reads it standing), so the Assets tab
  lists it and the Models can hold it.
- `sumi_geom::figure` (was `se_core::figure`): a smooth skin (tubes round the limbs, a head with hair, eyes and nose)
  made in code, every corner following one bone of the 15-bone skeleton or two near a joint. The walk poses the bones.
  Loading somebody else's rigged glTF is not done.
- Where each one is put and walks is in `<project>.figures.json` next to the project (by scene id), so the project
  file has no new keys. A project written by the version of 2026-12-11 keeps its old `figures` and `Preset` keys
  untouched and unread.

### The assistant (2026-12-13)

- The "AI" button of the status bar, or Ctrl+Enter in the command box. `se-app/src/ai.rs` is sumi-2d's window and
  loop (six rounds, one undo step, asks before deleting or changing more than 50) with sumi-e's tools in
  `ai_tools.rs`, and Gambas' `ai-api.md` as the system prompt (`res/`).
- Settings are Gambas' keys in `config.json`: `AIApiKey` (else `ANTHROPIC_API_KEY`), `AIModel`, `AIEffort`,
  `AIOffline`. Nothing is sent until Send is pressed; with no key it writes the request to `<config>/ai`.
- Tools: the Models' ones (see `TOOLS` in `ai_tools.rs`). Not there: scenes, lights, cameras, environments, textures,
  coats and finishes (only `paint_faces` with an existing finish), assets, `transform_asset`, loop cut, array along a
  path, NURBS fit, angle/area measures, STL export, render, save, import, and `view_drawing`.
- Tested with scripts and offline; never against the real API.

### The assistant does what the window does (2026-12-13)

Martin asked for the assistant to do whatever a user can. The list is the Rust window's, not Gambas' (which it has
passed). Three sets of tools: `ai_tools.rs` (the Models), `ai_design.rs` (scenes and their items, environments,
people, sprites, sounds, materials, coats, finishes, textures, assets) and `app/ai_app.rs` (tabs and views, Models,
isolation, open / save, import, STL, render, the clock and sounds, Poly Haven, preferences).

- Deleting, writing over a file, opening over unsaved changes, downloading and changing a preference ask first.
- Only the Models' entities have Undo (one step per request and Model), as in the window.
- Not given to it: its own key and settings, and "Report a problem".
- `render_scene` traces in a thread (the Renders tab's set-up, `traced`); it shows its count there.
- Tested with scripts (two new tests); never against the real API.

Left: the VR session (needs the Quest 3S on WiVRn).
