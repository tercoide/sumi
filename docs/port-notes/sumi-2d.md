# GambasCAD → sumi-2d: plan, decisions and progress

Started 2026-12-03. The Gambas source is `~/GambasCAD` (branch `main`, its `CLAUDE.md` documents the architecture).

## Decisions (the user, 2026-12-03)
- **Where:** `~/sumi/sumi-2d`, in the suite workspace; code other programs can use goes to `../shared`.
- **GUI:** egui 0.37 + eframe on **wgpu**, as sumi-designer (Linux, Windows and macOS; macOS has no usable OpenGL, so
  the GLSL shaders in `GambasCAD/.hidden/shaders` become WGSL).
- **The Gambas GambasCAD is frozen:** no improvements until the Rust version matches it. It is the reference
  (oracle) for every comparison. Bug fixes in Gambas only when they are needed to make a reference output right.
- Platforms, folders, fonts, dialogs, CI: as the suite's other ports (`rust-port.md` › Platforms).

## Size of the source (2026-12-03)
~64.5k lines in 198 files: Drawing 22k (42 entity classes, `rtext` 1.4k, `cadDimension` 1.4k, `cadHatch` 1.5k),
Library 12k (`glx` 3.2k, `puntos` 3.4k, `VBO` 0.9k, Earcut, WideLines, PickBuffer), Tools 9k (~35 tools,
`Curves` 1.1k, `cadSelection` 0.8k, `CadClipboard` 0.9k), Forms 8k (29 forms, `fMain` 2k), Dxf 4.5k (`dxf.module`
3.1k, `SvgImport` 1k), Commands 3.3k (`Cmd` 1.9k, the assistant). 8 small shaders, 37 LFF fonts, hatch patterns,
30 `.po` translations.

## Design
- **Ids, not references:** the Gambas object graph (`pLayer`, `Container`, `Children`, `gcd.*` globals) becomes a
  `Drawing` that owns everything; entities in a `SlotMap`, layers / styles / blocks referred to by id or name.
- **Entities:** a common header (layer, colour, line width, line type, handle, paper space) and
  `kind: EntityKind`, one enum variant per gender, each with its own typed data struct (no `fParam`/`iParam`/
  `sParam`: one data object per entity, as the user prefers). Behaviour by `match` per operation: geometry
  (`BuildGeometry`), draw, transform, grips, hit test, DXF in/out, JSON.
- **Edits are commands** (`Cmd`): each records the before/after of what it touched = one undo step. The assistant
  sees the same command list.
- **Tools are state machines** with named steps (`ExpectedParam` → an enum), one `input` function; Enter / right
  click / Esc keep Gambas' meanings (repeat last command, end selection, accept the bracketed default).
- **Our own DXF reader/writer**, ported from `dxf.module` (not a crate): it must keep GambasCAD's behaviour.
- **`.gcd`:** GambasCAD's own JSON (`"format": "GambasCAD"`, version 1, DXF-shaped), not the old sumi-designer
  `.gcd` that `sumi-file` reads (`OLD_EXTENSION`): tell them apart by `format`.
- **TEXT becomes MTEXT** (the user, 2026-12-03): a DXF TEXT as Gambas already does, and GambasCAD's own
  TEXT (`cadText`, TTF letters with an extrusion thickness, sumi-e's) too; no TEXT entity in Rust.
- **Fonts: LFF and TTF both** (the user, 2026-12-03). Gambas draws MTEXT only with LFF (`rtext.ResolveFont`:
  a TrueType name goes through `gcd.FontReplacements` to an LFF font). Rust: a font named by the style or `\f`
  that is an LFF font is stroked; a TrueType/OpenType font found on the system is drawn filled from its outlines;
  otherwise the LFF replacement, as Gambas. A setting forces "LFF only" so the comparisons with Gambas match.
- **Arcs are always counterclockwise** (Gambas' `iiiAnticlockwise` dropped; a clockwise arc is swapped when
  finished). **Paper sheets' plot settings** stay raw codes until phase 4 (both the user, 2026-12-03).
- **Shared crates used:** `sumi-i18n` (Spanish by default), `sumi-report` (AppLog / ErrorReport / recovery).
  `earcutr` as the suite. Curves, hatch boundaries and offsets start in sumi-2d and move to `shared` when another
  program needs them.

### Crates (added when their phase starts)
| Crate | What | Gambas |
|---|---|---|
| `s2d-core` | geometry, entities, tables, settings, line weights, commands/undo | Drawing, puntos, Curves, Lineweights, Undo, Cmd |
| `s2d-dxf` | DXF read/write, `.gcd`, SVG and DGN import | Dxf, Json, dgn |
| `s2d-render` | wgpu: layer buffers in chunks with culling, wide lines, GPU picking, fonts | glx, VBO, WideLines, PickBuffer, LFF/TTF |
| `s2d-tools` | selection, snaps, grips, entity builders, editing tools (headless-testable) | ToolsBase, cadSelection, DrawingAids, Tools |
| `s2d-plot` | print / PDF (tiny-skia, pdf-writer; printing = PDF to the system) | PaintPlot, fPrint |
| `s2d-app` | the window `sumi-2d`: main form, dialogs, config, autosave, assistant | Forms, actions, main, Config, AutoSave, Commands |

## Phases
0. **Setup:** folders, notes, crates in the workspace, CI (the suite's `ci.yml` covers it).
1. **Core + DXF:** all entity data, tables, settings, DXF read/write, `.gcd`. Done when every sample round-trips
   with 0 errors / 0 fixes in the ezdxf audit and the same geometry as Gambas.
2. **Viewer:** Model and paper sheets, layers, zoom/pan, text, hatches, inserts with instancing. Done when the
   benchmark DWG renders like Gambas (`imgcmp.py`) with frame times measured.
3. **Editing:** commands/undo, selection, grips, snaps, builders, every tool through the same key/click flow.
4. **Dialogs and output:** layers, properties, dim styles, settings, blocks/library, print/PDF, plot pens.
5. **Parity:** DWG (ODA / dwgread), SVG/DGN import, clipboard, assistant, autosave/recovery, error reports,
   translations, packaging (the suite's release workflow).
Separate milestones inside: MTEXT layout (`rtext`) and dimensions.

## Testing
- Gambas is the oracle: a headless harness (as `GambasCAD/.dev/tools/roundtrip-hook.gambas.txt`) writes DXF, dumps
  and shots from Gambas and from Rust; compare with `.dev/tools/dxfcheck.py`, `dxfdump.py`, `imgcmp.py`.
- Golden tests in `cargo test` for geometry (curves, offsets, trim pieces, hatch fills, dimension blocks).
- The comparison with Gambas is Linux only; the tests the CI runs must not need Gambas.

## Progress
- **2026-12-03, phase 0:** this file, `sumi-2d/README.md`, crates `s2d-core`, `s2d-dxf`, `s2d-app` (binary
  `sumi-2d`, an empty window) in the workspace.
- **2026-12-03, phase 1 data model proposed** (`s2d-core`: `entity.rs`, `text.rs`, `tables.rs`, `drawing.rs`; types
  only, builds clean with clippy). Reviewed by the user the same day: TEXT → MTEXT, the rest approved.
- **2026-12-03, DXF reader started** (`s2d-dxf`): tag stream (`tags.rs`: trimmed pairs, UTF-8 or Windows-1252,
  binary DXF refused), sections, HEADER → `Settings` (`header.rs`, the variables of `SetFromDxf`), TABLES
  (`tables.rs`: line types with their shapes, layers, text styles, dimension styles with Gambas' DXF defaults,
  arrows by BLOCK_RECORD handle, text style by STYLE handle; VPORT/VIEW/UCS/APPID kept raw), the next handle above
  every handle in the file. `DimStyle` is declared once by a macro (field, DXF code, default) with access by name
  and code, as Gambas' `Object.SetProperty`. `s2d_core::lineweights` = `Lineweights.Snap`.
  `examples/dxfsummary.rs` prints the counts per file. Checked on the 111 DXFs under `~` (depth 3): layer, line
  type, text style and dimension style counts equal an independent Python parser with Gambas' keying rules, no
  read errors; a 147 MB file reads in 0.8 s. (ezdxf in `GambasCAD/.dev/tools/pylib` is broken: `pyparsing.core`
  missing; repaired the same day with `sh .dev/setup.sh`.)
- **2026-12-03, sample collection `~/dxf-corpus`** (outside git): one copy of each of the 107 distinct DXFs under
  `~`, sorted by ezdxf 1.4.5 into `ok/` (36: opens, audit clean), `fixed/` (20: only after ezdxf repairs) and
  `broken/` (51: refused, mostly empty numeric values like `43 ""`, old GambasCAD writer output); `manifest.tsv`
  has each original path and SHA-1. Round trips are judged on `ok/`; `broken/` only checks we read what Gambas reads.
- **2026-12-03, BLOCKS and ENTITIES started** (`entities.rs`, `reader.rs`): the common data
  (`DXFImportToEntity`: layer created when missing, colour 256 / width ByLayer without 62 / 370, line type by
  table name or BYLAYER, 60 invisible, 67 paper, 210 extrusion), block shells per BLOCK_RECORD, placement by 330,
  orphans to the Model or `*Paper_Space` (paper sheets from LAYOUT not yet), and LINE, RAY, POINT, CIRCLE, ARC,
  ELLIPSE, LWPOLYLINE, SOLID, 3DFACE. Differences from Gambas: Z is read; a CIRCLE / ARC without radius is left
  out with a warning (Gambas hits a `Stop`); a BLOCK without ENDBLK ends at the next BLOCK (Gambas read the next
  block's entities into it and lost its header: 957 such blocks in 7 broken files). `read_dxf` gives a `Loaded`
  (drawing + warnings, among them the genders not ported yet).
  Checked: the 9 genders' Model counts equal ezdxf's on the 36 `ok/` files, and the geometry of all 91,731
  entities matches ezdxf's to 6 decimals (`examples/dxfgeom.rs` vs a Python twin); the whole collection reads
  without errors.
- **2026-12-03, POLYLINE/VERTEX/SEQEND, SPLINE, INSERT, ATTRIB, ATTDEF.** VERTEX records go into the POLYLINE
  before them (or the one their 330 names), ATTRIBs into the INSERT before them with 66 = 1 (or the one their 330
  names); neither is an entity of its own. `Spline.flags` keeps DXF 70 whole (closed / periodic / rational are
  methods); a SPLINE with fit points only is left out with a warning, as Gambas returns False there (63 in
  `broken/K5_INSTALACION_ELECTRICA_REAL.dxf`, 2 in `fixed/06_09_CC.dxf`: a later fix could build the control
  points). Difference from Gambas: an attribute's tag, prompt and flags are read anywhere when the file has no
  subclass markers (R12); Gambas read them only after `AcDbAttribute` and lost R12 tags.
  Checked with `dxfgeom --blocks` vs ezdxf: every entity of every block (363,617, among them 11,370 POLYLINE,
  1,900 SPLINE, 6,892 INSERT, 120 with ATTRIBs) equal on the 36 `ok/` files.
- **2026-12-03, MTEXT and TEXT (the user: "if you find a better way, try that").** `s2d_core::text` replaces
  `rtext`'s one-record-per-character list: `RichText` = paragraphs (each with its `\p` format, taken at its end
  as Gambas does) of runs (same-format text merged, or a `\S` stack); the common format (`FindGeneral`) is the
  computed `general()`. The parser is one pass with a `{ }` stack and Gambas' meaning for every code (`%%`
  codes, `\P \X \N \~ \L \O \K \U+ \M \H \W \T \Q \A \C \f \p \S`, tabs → 4 spaces, unknown `\x…;` skipped);
  `\~` is U+00A0. A DXF TEXT becomes an MTEXT as `cadDxfText.ToMText` (attachment from 72/73, anchor at 11 when
  justified, bottom raised by height/3, width factor and oblique into every run); **Aligned and Fit keep their
  second point** (`TextFrame::Aligned` / `Fit`) and are fitted at layout with the font's real widths, where
  Gambas measured them at load. `TextFrame::Box` is the MTEXT's 41; the insertion point is the file's 10.
  **Tag values now keep their spaces** (only CR is stripped; numbers, handles, record kinds and section names
  are compared trimmed): Gambas trimmed values and lost leading/trailing spaces of texts. Flags (66, 67) and
  handles are compared as numbers (padded values like `"     1"` exist).
  Checked vs ezdxf (`plain_text`) on `ok/`: 34,535 MTEXT/TEXT equal in insertion, height, rotation,
  attachment, box width and text, but for Gambas' own choices (`%%c` = U+2205 where ezdxf has Ø, tabs as 4
  spaces) and 7 column MTEXTs of 4 files (`ACAD_MTEXT_COLUMNS` XDATA: ezdxf folds them into their main MTEXT,
  Gambas and Rust read them as MTEXTs); the other 363,617 entities still equal.
- **2026-12-03, sheets and VIEWPORT** (`objects.rs`, `link_sheets`, `entities::viewport`). Each LAYOUT is a
  `Sheet` (name, or the plot settings' view name, or "Sheet n"; Model / model3d by name; tab order; layout
  flags; paper size 44/45; limits only when valid; the AcDbPlotSettings part kept raw until phase 4); a paper
  sheet's `.ctb` sets `plot_color_style` (monochrome 0, grayscale 1, else 2). Its block: the one whose
  BLOCK_RECORD names the LAYOUT (340) or the record the LAYOUT names (330); a sheet without a block is left out
  with a warning; the Model is made if missing; Model first, then tab order. VIEWPORT: rectangle from center
  10 and size 40 × 41, scale = paper height / view height (45), pan = center − (view center 12 + target 17) ×
  scale, status 68, flags 90 (`visible()`: status ≠ 0 and not 0x20000), frozen layers 331 by name. Gambas'
  viewport reader loops until an `AcDbViewport` marker (an R12 VIEWPORT has none); Rust reads codes anywhere.
  OBJECTS other than LAYOUT are dropped, as Gambas (`Drawing.raw_objects` removed).
  Checked vs ezdxf on `ok/`: 75 sheets and 62 viewports equal (name, tab order, block, limits; id, rectangle,
  status, scale, pan); ezdxf adds a `Layout1` to the 18 files without LAYOUT objects, Gambas and Rust don't.
- **2026-12-03, DIMENSION and HATCH.** DIMENSION, ARC_DIMENSION, LARGE_RADIAL_DIMENSION as
  `cadDimension.ImportDXF`: 8 points (codes 10–17), the type from 70 & 15 (2-line angular converted to 3 points
  as Gambas), 70 and 71 only the first time (ARC_DIMENSION repeats them), angles 50–53 to radians, the style or
  the drawing's first, XDATA `DSTYLE` overrides kept for variables GambasCAD knows with a valid value (handles
  1005 skipped), `keep_file_block` = the file's block exists and has entities (Gambas' `regen` 0); a missing block
  is built later. HATCH (`hatch.rs`): Gambas searched forward for each code; here a cursor walks the DXF order
  (loops → polyline or edges, source handles 97/330 → style, pattern type → pattern lines → seeds). Differences:
  ellipse edge angles are 50/51 in degrees (Gambas read 50 twice, as radians unless > 2π); spline edges keep
  rational and periodic as flag bits (Gambas added them); each control point's weight 42 follows it; a 97 after
  a spline edge is its fit count only if fit points follow or it is 0 (else it is the loop's source count).
  Clockwise arc / ellipse edges keep the file's mirrored angles (ezdxf converts them; the drawing code must
  handle `ccw` false).
  Checked vs ezdxf on `ok/`: 7,861 dimensions (with 1,334 carrying overrides) and 3,603 hatches equal; in
  `fixed/` the only differences are 829 dimensions ezdxf's repair deletes for lacking a geometry block (Gambas and
  Rust keep them and build the block). With them, all 409,616 entities of every block of `ok/` equal but the 7
  column MTEXTs. Not in any sample: angular, diameter, ordinate dimensions (a unit test covers the 2-line
  conversion and overrides).
- **2026-12-03, LEADER, MULTILEADER, MLINE, IMAGE, ACAD_TABLE: every gender Gambas reads is now read.**
  LEADER as `cadLeader` (points, 71 arrow 1, 72 spline, 73 creation 3, 74 hook direction 1, 75 hook −1 when
  absent, 340 its MTEXT; style named, else current, else first). MULTILEADER from its `CONTEXT_DATA{` /
  `LEADER{` / `LEADER_LINE{` sections into named branches (connection, dogleg direction and length, lines; the
  text kept as its MTEXT string). MLINE read whole (every vertex's direction, miter and element / fill
  parameters; Gambas kept the first vertex's offsets only) and MLINESTYLE from OBJECTS. IMAGE: corner, U/V pixel
  vectors, size; its file from the IMAGEDEF in OBJECTS, resolved after reading as `ResolveImagePath` (`\\` → `/`,
  as written, relative to the DXF's folder, the name alone there). ACAD_TABLE: the INSERT of its `*T` block from
  the codes before `AcDbTable`. A sheet whose LAYOUT no block names (broken files) is kept, as Gambas: the Model
  takes `*Model_Space`, a paper sheet an unclaimed `*Paper_Space` or a new empty block. 3DSOLID, MESH, REGION,
  PARALLELEPIPED are not read: Gambas has no class for them (the warning says so).
  Test file `~/dxf-corpus/made/composites.dxf` (made by `made/make_composites.py` with ezdxf; audit clean): 3
  LEADER, 2 MULTILEADER (3 branches, 4 lines), 2 MLINE (custom style, closed), 2 IMAGE, and the dimension
  types the samples lack (2-line and 3-point angular, diameter, radius, ordinate X and Y): all equal to ezdxf but
  the 2-line angular, converted on purpose (checked by hand). Unit test for ACAD_TABLE, IMAGEDEF paths and
  MLINESTYLE. All 409,673 entities of `ok/` still equal but the 7 column MTEXTs and 2 IMAGE paths written with
  `\\`.
- **2026-12-03, `.gcd` reading** (`gcd.rs`, `read_gcd`). Tables, blocks and sheets by their Gambas field names
  (`ObjectToJson`); entities from `pts`/`fparam`/`iparam`/`sparam` by each class's slots plus the class extras
  (`spline`, `vertices`, `attribs`, `loops`/`patterns`/`seedpoints`, `dim`/`overrides`/`blockdata` — a kept
  dimension block goes into the drawing's blocks —, `mleader`, `viewport` with `visiblelayers` turned into frozen
  layers, MTEXT `text`/mode: Box gives the insertion `P0 + (P1 − P0) × col / 2` and the width, Fit keeps P1; old
  MTEXT in params; GambasCAD's own TEXT → MTEXT as `cadText.ToMText`); old files' `headers` through the DXF header
  names; not UTF-8 → Windows-1252 as the DXF reader. Repairs of what Gambas saved wrong: an LWPOLYLINE with any
  flag got its first point again (Gambas took 128 for closed) and is closed only by bit 1; a solid hatch's scale 0
  is 1; spline weights that don't match the control points are dropped.
- **2026-12-03, entities seen from below** (`s2d_core::ocs`, `Entity::to_world`, applied by both readers). Extrusion
  (0, 0, −1): the OCS genders (CIRCLE, ARC, LWPOLYLINE, 2D POLYLINE, SOLID, INSERT, TEXT/ATTRIB/ATTDEF, HATCH) are
  mirrored in X (arcs π − angle, bulges negated, inserts scale X negated and rotation −θ, hatch edges after
  writing clockwise ones counterclockwise; solid hatches keep angle 0); world-coordinate genders stay (an ELLIPSE
  only reverses: params −t). Gambas' `DeExtrude` mirrored every gender, so its ELLIPSEs (and real MTEXTs) seen from
  below land on the wrong side; texts keep their rotation as in Gambas. Checked vs ezdxf's own WCS points (arc and
  ellipse ends, circle centers, LWPOLYLINE vertices): 25,101 equal on `ok/`; only 2 arcs (×4 copies of the PLANO
  drawing) with a truly 3D extrusion differ — neither Gambas nor sumi-2d handle those (2D).
- **Gambas harness** (`~/gcad-harness`, outside git): a `git archive` of GambasCAD with `main.module`'s config
  folder moved to `~/gcad-harness/cfg` and a `GcdBatch` hook (`GCAD_GCD_LIST`: lines `input TAB output.gcd`; opens,
  saves with `JsonFile.SaveFile`, drops the drawing; quits); `run.sh` starts it on a private Xvfb `:77` (with
  `xatoms.py`); run under `systemd-run --scope -p MemoryMax=4G`. It saved the 36 `ok/` files and `made/composites`
  to `~/gcad-harness/out/*.gcd` (37 of 37, no reports).
  **Check: Rust reading each DXF vs Rust reading Gambas' `.gcd` of it** (`dxfgeom --blocks` on both): of 409,738
  entities, the differences are all Gambas': 14,547 entities of dimension blocks Gambas rebuilds (not saved),
  2,024 dimensions it rebuilt, 1,618 hatches whose source handles / per-loop flags `.gcd` doesn't keep, 502 MTEXTs
  whose spaces Gambas trimmed or angle it wrote another way (−10° for 350°), 67 MTEXTs with characters Gambas lost
  (non-UTF-8 °), 57 MLINEs without directions, 32 ELLIPSEs seen from below (Gambas mirrors them), 26 hatches
  whose spline edges Gambas' search-forward reader filled with other edges' knots and bulges, and 2 LINEs at a
  rounding boundary (JSON's 15 digits).
- **2026-12-03, DXF writer** (`writer.rs`, `write_dxf`, `dxf_string`; `RichText::to_codes` in core). AutoCAD
  2010 (AC1024) laid out as Gambas' output (studied from harness-written files, all audit-clean): HEADER with the
  `Settings` variables and `$HANDSEED` patched at the end; CLASSES for MULTILEADER / IMAGE; tables VPORT, LTYPE
  (BYBLOCK, BYLAYER, CONTINUOUS + the drawing's), LAYER, STYLE, VIEW, APPID (ACAD), UCS, DIMSTYLE (VARS order,
  340 text style), BLOCK_RECORD; BLOCKS (the Model's and the first paper sheet's entities go in ENTITIES, other
  sheets' blocks are `*Paper_Space0`, `1`… in tab order, the first paper sheet gets its viewport 1); OBJECTS:
  root dictionary, ACAD_LAYOUT + LAYOUTs (plot settings raw when read, else Gambas' A3 defaults),
  ACAD_MLINESTYLE + MLINESTYLEs (Standard always), ACAD_MLEADERSTYLE + Gambas' Standard, ACAD_IMAGE_DICT +
  IMAGEDEF / reactors. Entities keep their handles (a repeated one gets a new one); everything else gets new
  handles above them. Choices: hatches are written not associative (sources need reactors); a DXF TEXT that was
  Aligned / Fit goes back as that TEXT; a dimension without a block gets an empty `*Dn` (the dimension builder is
  later work); MTEXT codes from `to_codes` (runs in braces with what differs from the default; read back equal).
  Data the DXF can't hold is left out: ATTRIBs outside an INSERT, INSERTs of missing blocks, splines whose degree
  or knot count make no curve, stray `*Paper_Space…` blocks of no sheet, empty numbers in raw plot settings; an
  MLINE from a .gcd (no directions) gets its directions, miters and element parameters from vertices and style.
  Checked: the 36 `ok/` files written and read back: all 409,673 entities equal (paper block names normalised;
  hatch sources dropped by choice) but 12 zero-size closed LWPOLYLINEs that lose a repeated vertex on each read
  (the old-GambasCAD rule that drops a closed polyline's repeated first point). Unit test: write and read back.
  **ezdxf audit of everything written: 145 of 145 files with 0 errors and 0 fixes** — the 36 `ok/`, the 20
  `fixed/` and 51 `broken/` (bad input comes out as a clean DXF), `made/composites` and the 37 Gambas `.gcd`.
  Next: phase 1 is complete for files (DXF and .gcd read, DXF written); then phase 2, the viewer (wgpu).
- **2026-12-03, phase 2 started: the first view.** `s2d_core::color` (Gambas' 259-entry palette from
  `main.InitColors`), `s2d_core::geometry::strokes` (Gambas' `MakePolyLine`: each entity as world line strips;
  arcs 64 segments a turn; bulges; NURBS by de Boor, 16 points a span; INSERTs through their block with rows /
  columns, ByBlock colour and layer "0" from the INSERT, 16 levels deep at most; dimensions draw their block;
  hatches their boundaries; hidden or frozen layers left out), crate **`s2d-render`** (wgpu line list, 4× MSAA,
  offscreen texture egui shows as sumi-designer does; the strokes uploaded once relative to their center, a
  pan or zoom only writes the view uniform, no redraw while nothing changed) and the `sumi-2d` window (Open,
  Extents, wheel zoom at the cursor, middle-drag pan and double middle click for extents as Gambas, left-drag
  pans until there are tools, status bar with entities, strokes, read time and cursor; `--window x0 y0 x1 y1`
  opens at a box). Checked by screenshots under Xvfb + lavapipe: the P&ID sample and `PLANO CONFORME A OBRA`
  (74,777 entities read and drawn in 0.26 s). Extents take every entity, as Gambas: stray far entities shrink
  the drawing. Not drawn yet: texts, fills (solid hatches, SOLID), points, line types, widths, paper sheets.
  Next: texts (LFF strokes, then TTF), fills, then paper sheets; compare with Gambas' view (glshot harness).
- **2026-12-04, phase 2: a working window.** Texts: the LFF fonts embedded in `s2d-core` (36, parsed on first
  use, unknown names → the style's font → romans, missing characters from unicode.lff) and
  `text_layout::mtext_strokes` (port of `rtext.Build`: wrapping, paragraph alignment, stacks, under/over/strike,
  bold, italic, Fit / Aligned). Fills: solid hatches and SOLIDs triangulated (even-odd nesting + earcut). Line
  types: dashes from the LTYPE (BYLAYER / BYBLOCK resolved, scaled by `$LTSCALE` × the entity's; texts and fills
  never dashed). Hatch patterns: each family's lines cut by the loops (even-odd) and dashed from their origin;
  matches Gambas on `DOS-HATCHES` (hole included); more than 20,000 lines falls back to the boundary.
  Renderer rewritten: meshes in slots, each frame a list of draw calls (mesh, view, scissor, paper flag);
  positions as two f32 (high / low) so far coordinates keep f64 precision; white drawn black on paper.
  The window (`s2d-app`): menus File (New, Open, Save, Save as DXF; a .gcd is saved as DXF), Edit (Undo, Redo,
  Delete, Select all), View (Extents); tools bar Select / Line / Polyline / Circle (L, P, C; points snap to stroke
  ends; right click or Enter ends, Esc cancels then returns to Select; degenerate geometry refused); layers panel
  (on, frozen, locked; the drawing redraws); properties panel (type, handle, layer and colour editable as one
  undo step each, line type, width, the entity's main data); sheet tabs: the Model, and paper sheets as a white
  sheet on grey with each viewport (not 1, on, scale ≠ 0) drawing the Model clipped to its rectangle
  (paper = model × scale + pan); selection by click (Shift adds / toggles), window left→right inside and
  right→left crossing, highlighted in orange; undo/redo of commands that keep each changed entity before and
  after (`doc.rs`); status bar with the tool's prompt. `--sheet NAME` opens on a sheet. Checked by driving the
  real window under Xvfb (`tools/drive.sh` now takes `SUMI_BIN=sumi-2d`): select + Delete + Ctrl+Z, polyline /
  line / circle + undo on a new drawing, Delete + Ctrl+S on a copy of the P&ID sample (225 entities read back,
  ezdxf audit 0 / 0). `21-05-2021.dxf` reads in 0.9 s and builds 53,497 strokes in 0.04 s.
  **Deliberate difference:** ByBlock colour and layer "0" inside blocks take the INSERT's colour / layer
  (AutoCAD's rule); Gambas draws them with their own layer's colour.
  Not done yet: TTF fonts, line widths, points, viewport frozen layers, the dimension block builder, grips,
  the other tools (phase 3), layer locking enforced in picking.
- **2026-12-04, more drawing.** POINTs (one pixel each, as Gambas' GL points; picked and window-selected),
  layers frozen in a viewport (a Model mesh for each different list, cached in `Doc`), locked layers not
  selectable. Line widths (Gambas' `WideLines`): ByLayer / ByBlock / Default (0.25 mm) resolved in `geometry`;
  segments wider than 0.25 mm are instances of a wide-line pipeline that pushes the corners sideways in pixels
  (each end stretched half the width to cover joints, as Gambas below 3.5 px; no round joints yet), so zooming
  rebuilds nothing; paper sheets at true paper size, the Model at 4 px/mm when View › Line widths ($LWDISPLAY) is
  on. Paper mm per unit: $INSUNITS when inches / cm / m, else a sheet less than 3 units across is in metres
  (`PLANO CONFORME A OBRA` has A3 sheets of 0.42 × 0.297 and no units). Paper sheets open showing the sheet and
  what lies outside it (limits can be stale: `21-12-20 Preliminar…` has its content beside them).
  TTF / OTF fonts (`s2d_core::ttf`, ttf-parser): found by file name in the system's font folders, Windows fonts by
  their metric twins (Arial → Liberation Sans…), else by family name; letters flattened (8 pieces a curve) in "H"
  heights as Gambas' `TTFGlyphs`, filled (earcut, even-odd holes); bold drawn twice, italic sheared. A font name
  that is an LFF font draws strokes; a system font draws filled letters; else the style's font, else romans.
  **Deliberate differences:** Gambas draws TTF styles of MTEXT with LFF fonts (only its own 3D text fills TTF);
  viewports with status 68 = 0 are on unless flag 0x20000 says off (AutoCAD writes 0 for layouts not yet shown;
  Gambas takes them as off and shows them empty: `PLANO`'s sheets); without viewport ids the sheet's own viewport
  is the largest, not the first. `PLANO`'s A3a viewport looks at an empty spot of the Model in both programs
  (centre + target, as Gambas).
- **2026-12-04, phase 3 started: tools, command line, snaps.** `s2d_core::transform` (Gambas' per-class
  `Translate` / `Rotate` / `Scale` / `Mirror`): one similarity for every gender, arcs kept counterclockwise
  (a mirror swaps their ends), mirrored ellipses take −t, bulges change sign, texts stay readable after a mirror
  (MIRRTEXT 0), mirrored INSERTs get a negative Y scale, viewports stay upright and keep showing the same Model;
  a dimension's own `*D` block moves with it and a copy gets a copy of it (`Drawing::duplicate`, commands can add
  blocks and undo removes them). Tools (`s2d-app/src/tools.rs`, Gambas' `ToolsBase`): named steps
  (`select`, `base`, `final`, `angle`, `factor`, `second`, `keep`), points or typed text into one `input`,
  Enter / right click = empty text (default or end); Erase, Move, Copy (M: multiple, each asking its base as
  Gambas), Rotate (typed degrees, or a point; Enter takes the mouse's angle), Scale (Gambas' (pixels − 50) / 50
  from the mouse, or typed, 1e-6..1e6), Mirror (second point or angle, [90], keep Y/N); Line, Polyline (C
  closes), Circle (point or radius). The selection is previewed where the tool would put it. Command line as
  Gambas: typed letters go to it (drawn by the app, not a TextEdit, so Ctrl+Z and Delete stay the drawing's),
  AutoCAD names and short forms start tools, an empty Enter in Ready repeats the last tool; typed points "x,y",
  "@dx,dy", "d<angle", "@d<angle", or a length toward the mouse; beyond 1e9 refused. Object snaps
  (`s2d_core::snap`, Gambas' `CheckPOI3D`): end, middle (bulge arcs too), center, quadrant, node (insertion
  points, POINTs, dimension points) from the entities; intersection, perpendicular (from the tool's last point)
  and nearest on the drawn strokes in reach; closest wins, nearest only alone; AutoCAD markers; toggles on the
  tool bar, F3 all off / back. Default on: end, mid, center, intersection, node (Gambas starts with none).
  Unit tests: typed line + rotate + copy + undo, mirror keep / drop, erase asks a selection, typed points,
  snaps, transforms. Driven in Xvfb: typed line / circle / rotate (preview) / mirror / undo, snaps.
  Known: a scaled dimension keeps its file block's old text until the dimension builder exists.
- **2026-12-04, grips and more builders.** Grips (`s2d_core::grips`, Gambas' `GripEdit`): blue squares on the
  selection (first 100 entities), a click picks one up (red), the entity follows the mouse as a ghost, a click,
  Enter or a typed point ("@dx,dy" from the grip) puts it down as one undo step, Esc drops it; snaps work while
  moving it. A line's middle, centers and insertion points move the whole entity; ends, quadrants (radius), arc
  ends (angles), ellipse axes, vertices and corners reshape it; degenerate results are refused. A spline grip moves
  a control point and drops the fit points (AutoCAD does too). Builders as Gambas' steps: Arc (center, radius,
  start, end; numbers in degrees or points), Arc 3P (aligned refused), Rectangle (closed LWPOLYLINE), Polygon
  (3..1000 sides; a typed radius puts the first vertex on +X as Gambas, a clicked point is the first vertex: better
  than Gambas, which only took its distance), Ellipse (center, axis, ratio [0.5] or a point, start [0], end [360];
  a ratio over 1 swaps the axes), Point. Each builder shows the entity it would make (`Job::ghost`).
