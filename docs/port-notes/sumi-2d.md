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
- **2026-12-04, Offset, Trim, Break, Divide.** `s2d_core::curves` is Gambas' `Curves` module: each curve's
  parameter (`range`, `point_at`, `param_at`; LINE 0..1, ARC and CIRCLE radians, ELLIPSE its parametric angle,
  LWPOLYLINE segment + fraction, SPLINE its knots; closed curves go round), `part` (a closed curve's part may go past
  the end; split bulges keep their piece's angle; splines split by knot insertion, Boehm, weights included),
  `pieces` and `intersect` (segments and arcs exactly; ellipses and splines as 360 segments; SOLID, 3DFACE, MLINE
  by their outline; RAY 1e7 long), `crossings`, `trim_ranges` (a cut right at an end counts: that side goes
  whole), `apply_ranges`, `offset` (lines, circles, arcs, ellipses with both half axes changed alike, polylines
  with straight corners joined and arcs keeping their bulge, splines as a 200-point polyline). Tools as
  `cadOffset` (distance, remembered while the program runs, as `Config.ToolParams` until there is a settings
  file; entity; side; again), `cadTrim` (edges until Enter, none = all; each click or crossing window trims, a
  window of several at its center; trimmed edges and their pieces still cut; one undo step a pick), `cadBreak`
  (a closed polyline opens; circles need Divide), `cadDivide`. New in the tool flow: steps that go back to the
  tool on the first pick (`Input::Picked`, `AskSelection`'s `bFirstOnly`), `Doc::edit` (changed, deleted and
  added entities as one command). Polyline bulges of 0.001 or less are drawn straight, as Gambas.
  Fixed on the way: a toolbar button kept the focus, so Enter pressed it again (the tool restarted instead of
  taking Enter); the click that finished a tool also selected what was under it.
  **Deliberate difference:** a spline's part drops the closed / periodic flags (Gambas keeps them).
  Unit tests: lines, circles, polylines, ellipses, splines in `curves`; Offset, Trim (all edges, an edge's piece
  cutting, a circle, a cut at an end), Break and Divide through `Job`. Driven in Xvfb (`focus` first: without
  it no key reaches the window): each tool from its button, then undo back to the file.
- **2026-12-04, Fillet, Chamfer, Explode, Array, Stretch.** `s2d_core::corner` is `LineCorner` with
  `cadFillet.DoFillet` / `cadChamfer.DoChamfer`: lines or straight segments of polylines (a polyline is exploded
  first, two segments of the same one too), each keeping the side it was picked on, the far end cut or
  lengthened to the tangent point (R / tan(angle / 2)) or the chamfer distance; the arc is the short one, with
  the first line's look; 0 only takes them to the crossing. The size typed becomes $FILLETRAD / $CHAMFERA, as
  Gambas. `s2d_core::explode`: INSERT (each MINSERT cell; visible ATTRIBs as texts), DIMENSION (its block's
  parts on its layer, ByBlock as its own), LWPOLYLINE (lines and arcs), MLINE (its lines), HATCH (closed
  polylines and the pattern's lines, dots as POINTs). `transform::stretch`: each gender's points as its
  `Translate` with only the selected points (line, polyline, spline control and fit points, solid / 3D face
  corners, leader and MLINE vertices, the ellipse's center and axis end each; a hatch's boundaries wholly caught;
  texts, inserts, circles, arcs, points, images, viewports whole by their reference point). Tools: Fillet /
  Chamfer (size, then two picks; a failure says why and asks for the first line again), Explode (one pick, or
  the selection there was, at once), Array (O: columns, dx, rows, dy; P: count, angle, center; the last values
  offered; at most 10000 copies), Stretch (crossing windows only, as Gambas' `AskSelection` with single picks
  off; base and destination; a selection made before moves whole). `Doc::copy_selection`,
  `Doc::stretch_selection`, `Doc::edit_with_blocks`.
  **Deliberate differences:** Explode takes an INSERT apart one level (nested inserts stay inserts, AutoCAD's
  way; Gambas flattens them all); its parts on layer "0" take the insert's layer and ByBlock colour / width /
  line type the insert's (the rule this program draws with; Gambas puts every part on the insert's layer and
  leaves ByBlock); an insert scaled differently in X and Y is refused (its arcs and texts can't stay arcs and
  texts). A dimension stretches only whole (all its points caught; Gambas moves the caught points and rebuilds
  it: that waits for the dimension builder).
  Not yet: exploding LEADER / MULTILEADER; Stretch's live preview (Gambas moves the entities as the mouse goes).
  Unit tests: fillet and chamfer (crossing lines, a polyline's own corner, too large, parallel), explode
  (polyline, insert turned and scaled, refused non-uniform), the tools through `Job` (Fillet picks, the same line
  twice, Chamfer too large, Explode, orthogonal and polar arrays with remembered values and the copy limit,
  Stretch by a window). Driven in Xvfb: fillet, polar array, stretch, explode of a typed rectangle.
- **2026-12-04, Ruler, Protractor, Area** (`cadRuler`, `cadProtractor`, `cadArea`). Points with the snaps, the
  path drawn as it grows (the area closed), the result on the prompt as the mouse moves (two decimals, Gambas'
  `FormatInquiries`) and on the status line when it ends (Gambas writes it to the log). Ruler: the last segment and
  the whole length, Enter ends. Protractor: first point, center, last point, counterclockwise 0 to 360. Area:
  corners until Enter. Commands RULER / DIST / DI, PROTRACTOR / MEASUREANGLE, AREA / AA.
  **Deliberate difference:** Area's perimeter includes the closing side (Gambas' `PoligonLength` leaves it out,
  a bug). Not yet: Area's fill (blue, red when the polygon crosses itself).
  Unit test through `Job`; driven in Xvfb.
- **2026-12-04, the text builder** (`cadTextBuilder`; `s2d-app/src/textedit.rs`). An MTEXT typed in the
  drawing: a new one follows the mouse until a click, or a drag gives its point 1 and 2 (a box as wide as the
  drag, turned along it). Letters at the caret, Ctrl+Enter a new paragraph, Enter ends, Esc cancels, Left /
  Right / Home / End, Backspace / Delete; a blinking caret (`text_layout::mtext_caret`). A double click on an
  MTEXT edits it: the original is hidden until the edit ends, then replaced in one undo step. `RichText` gained
  editing by position (`count`, `type_text`, `type_paragraph`, `delete`, `set_general`). Commands MTEXT / MT /
  TEXT / T. **Not yet:** the text bar has only height, bold, italic, underline and strike (no font, colour,
  stacking or selecting part of the text); the format applies to the whole text.
  Unit test; driven in Xvfb (write, place, edit by double click, undo).
- **2026-12-04, the hatch builder** (`cadHatchBuilder`, `HatchBoundary`; `s2d-core/src/boundary.rs`,
  `s2d-core/src/patterns.rs`). The dialog: pattern (SOLID and the 14 `.pat` files of GambasCAD, bundled), scale
  ×2 / ÷2, angle ±15°, Select objects, Pick points, OK, Cancel; the marked boundaries drawn in cyan, the last
  pattern, scale and angle remembered. Pick points finds the smallest closed region around the point in the
  graph of what can bound (lines, arcs, circles, polylines, ellipses, splines, split where they cross) with its
  islands; Select objects takes each connected group's outside. The hatch's loops are closed polylines (flags 3
  then 2). Commands HATCH / H / BHATCH.
  **Deviations:** no preview in the dialog; no "add pattern" file button (only the bundled ones); selected
  objects give each group's outer boundary through the graph instead of Gambas' `ChainStrips` trimming; picked
  points search all the entities, not first those on screen.
  Unit test; driven in Xvfb (Parquet_Wood_Floor in three regions, one of them half the circle).
- **2026-12-04, dimensions** (`cadDimension` and each kind's `MakeBlock`; `s2d-core/src/dimension.rs`,
  `s2d-app/src/dimtool.rs`). The block of a dimension from its points and its style with its overrides: extension
  lines (DIMEXO, DIMEXE, DIMSE1/2), the dimension line (DIMDLE with ticks, DIMSD1/2, DIMTOFL, DIMSOXD), the markers
  (`_CLOSEDFILLED` … `_INTEGRAL`, ticks by DIMTSZ, or the user's block), the text (DIMTAD, DIMTVP, DIMJUST,
  DIMTIH / DIMTOH, DIMTIX, DIMATFIT, DIMGAP, DIMLFAC, DIMRND, DIMDEC, DIMZIN, DIMDSEP, DIMPOST, DIMADEC, DIMAZIN,
  the override with `<>`), the text moved by hand with its leader, center marks (DIMCEN). Linear, aligned, radius,
  diameter, angular, arc length and ordinate; the block is `*D<n>` and the measure and text point are set as the
  DXF has them. LARGE_RADIAL keeps its file's block (Gambas has no tool for it either). Tools: Linear (the angle
  by where the line goes), Horizontal, Vertical, Continue and Baseline (from the last linear or aligned one,
  Baseline DIMDLI further out), Aligned, Angle, Arc, Radius, Diameter, Ordinate; each shown as it would be while
  the mouse moves; one undo step with its block. Commands DIMLINEAR / DLI, DIMALIGNED / DAL, DIMANGULAR / DAN,
  DIMDIAMETER / DDI, DIMRADIUS / DRA, DIMORDINATE / DOR, DIMARC / DAR, DIMHORIZONTAL / DHO, DIMVERTICAL / DVE,
  DIMBASELINE / DBA, DIMCONTINUE / DCO.
  **Not checked against Gambas' blocks part by part** (no oracle run for them yet): the layout follows
  `cadDimension`'s rules, but positions may differ by a gap here and there. Dimensions have no grips yet (moving,
  rotating, scaling and mirroring carry their block).
  Unit tests (numbers, each kind, the tools with continue / baseline and undo); driven in Xvfb (linear, radius,
  angle, diameter).
- **2026-12-04, the clipboard** (`CadClipboard`; `s2d-app/src/clipboard.rs`, `s2d-dxf/src/gcd_write.rs`).
  Ctrl+C / Ctrl+X / Ctrl+V and Edit's Cut, Copy, Paste. Copy puts GambasCAD's JSON on the clipboard
  (`{"format": "gambascad", "version": 1, "units", "unit_name", "entities"}`, inserts exploded, each entity as
  `JsonFile.EntityToJson` writes it) and keeps the entities with their blocks: pasting what is still on the
  clipboard pastes those. Another GambasCAD's (or sumi-2d's) JSON pastes its entities on their layer if the
  drawing has it, else the current one; sumi-e's pastes its "plan" scaled from meters. One line of text becomes
  an MTEXT; text with tabs or several lines a table (TABLE<n> block of lines and texts, numbers to the right).
  What is pasted is selected and follows the mouse (Move) from its lower left corner or the base point copied.
  `gcd::read_entities` reads the entities for a drawing.
  **Not yet:** pasting images or image files (egui gives only text), Copy with a base point (`cadCopyBase`),
  the list of entities for a spreadsheet (`EntitiesTable`). Not written to JSON: MULTILEADER, VIEWPORT, ATTDEF
  (inserts are exploded first).
  Unit tests (copy and paste here and in another drawing, text, a table, the JSON read back); driven in Xvfb.
  Phase 3 is complete but for what each entry says is not there yet.
- **2026-12-05, phase 4: layers, dimension styles, the toolbar** (`fLayers`, `fDimStyles`, `fColors`;
  `s2d-app/src/dialogs.rs`, `s2d-app/src/dimstyles.rs`).
  - Layer manager (Format › Layers…, the panel's Manage…, LAYER / LA): name, on, frozen, locked, colour, width,
    line type, print; Current, New, Delete (marks it; not the current one, layer 0, nor one with entities),
    Accept / Cancel. Nothing changes until Accept; not undoable, as in Gambas. A rename follows into every
    block's entities and ATTRIBs, block layers, viewports' frozen layers, the current layer, and the entities
    undo keeps (`Drawing::rename_layer`, `Doc::rename_in_history`; in Gambas layers are objects, so they
    follow by themselves). **Deviation:** Gambas' Accept looks the renamed layer up by its new name and
    misses it (a bug); here renaming works. ShowMode isn't there (the 3D column of the table).
  - The side panel: a click on a layer makes it current (Gambas has a layer list in its toolbar).
  - The colour palette (`fColors`): the 255 colours as AutoCAD lays them out, ByLayer / ByBlock where they
    apply. The properties panel edits colour, line type and line width of the selection with it (one undo
    step each).
  - Dimension styles (Format › Dimension styles…, DIMSTYLE / D / DDIM): choose, New (like the one shown),
    Rename (the dimensions follow, undo history too), Delete (not the last one nor one in use), Set current;
    the tabs Lines, Symbols, Text, Fit, Units with Gambas' fields and their mapping to the variables
    (arrowheads: DIMBLK when both ends are the same, else DIMBLK1 / DIMBLK2 with DIMSAH; DIMTAD, DIMTIH / DIMTOH
    as three choices, DIMZIN / DIMAZIN bits); the preview of Gambas' samples (an L piece with linear, aligned
    and a short dimension, a radius, an angle) built with the edited style. Save style rebuilds the
    dimensions that use it, Apply to selected gives them the style and keeps what differs as overrides, Reset
    text position: each one undo step (`Doc::rebuild_dimensions`: the parts of each dimension's block are
    replaced; Gambas doesn't undo these). Unsaved changes ask Save / Discard / Cancel on changing style or
    closing. New and Rename take the name from a field beside them (Gambas asks in an InputBox).
  - Toolbar: grouped (Select; Draw; Modify; Dimension and Measure as lists showing the tool at work; the
    snaps), two rows instead of three. Still words, not icons.
  Unit tests (layers added, renamed, deleted; styles saved with undo, new, renamed, applied with overrides,
  not deleted in use; every tool in the toolbar); driven in Xvfb (a layer added red and made current; ticks
  saved into a style redraw the drawing's dimension).
- **2026-12-05, settings** (`fSettings` with `DrawingSettings.Behaviour` and `Config.Behaviour`;
  `s2d-app/src/settings.rs`). One dialog, two uses: Format › Drawing settings… (UNITS / UN / DRAWINGSETTINGS)
  edits the drawing's (units, metric, text height, line type scale, line widths shown, fillet radius, chamfer
  distances, multiline style / scale / justification, plot colour style), Format › Settings… (SETTINGS /
  OPTIONS / OP) the program's. Sections, a search over labels, help and sections, Restore defaults, Cancel,
  Apply, OK. Apply copies only the fields the dialog shows, so what changed meanwhile (the current layer) stays.
  The program's settings are saved in `config.json` of sumi-2d's own configuration folder (`$XDG_CONFIG_HOME`
  or `~/.config`, `%APPDATA%` on Windows, then `sumi-2d`), with Gambas' key names; the file's other keys are
  kept. So far those sumi-2d uses: line width display, snap distance, pick tolerance, grip size, decimals of
  coordinates and of inquiries. **Changed:** their defaults are now Gambas' (snap 32 px, pick 8, grip 8,
  coordinates with 2 decimals); before, sumi-2d had its own fixed 12, 5, 6 and 4 decimals.
  **Not yet:** the plot pens button (with printing), and Gambas' program settings for what sumi-2d lacks
  (background and grip line colours, icons, default line width, arc density, regeneration, on-screen
  font, the assistant).
  While a dialog is open the drawing takes no keys (Gambas' dialogs are modal; here the drawing still takes
  the mouse).
  Unit tests (config.json read and written, every row reads and writes its setting, defaults); driven in Xvfb.
- **2026-12-05, blocks** (`fBlocks2`, `FBlocks`, `cadBlocks`, `FAttrib`, `cadInsert.AddAttribs`;
  `s2d-core/src/blocks.rs`, `s2d-app/src/blockui.rs`). The left panel switches between Layers and Blocks. The
  Blocks tab lists the blocks people insert (not the sheets', `*` or `_` ones) with a drawn preview, a search,
  scale, angle and mirror; a double click or Insert (or INSERT / I with one chosen) places the block with the
  mouse, held by its base point unless that is far from its contents (then their middle, Gambas' `GrabPoint`),
  in the current layer, colour and line width, one Undo step. ATTDEFs that aren't constant ask their values
  (prompt or tag, the default filled in) before the insert is made; Cancel inserts nothing; on layer 0 the
  ATTRIBs take the insert's layer. A right click offers Insert and "Remove from the drawing", refused while a
  sheet or another block inserts it. The block creator (New block…, or BLOCK / B / BMAKE) takes the selection
  (Add the selection, Remove entities), a name, the insertion point typed or picked in the drawing with snaps,
  "Include layer, line and colors" (else layer 0, ByBlock colour, the first line type) and "Explode all
  inserts"; the drawing's entities stay where they are. As in Gambas, creating and removing blocks are not undone.
  **Changed:** Gambas' creator shrinks to a help line while one selects in the drawing; here it stays open
  (it isn't modal) and takes what is selected when "Add the selection" is pressed.
  **Not yet:** the block library (`FLibrary`, `FAddToLibrary`, "Export to database"), importing SVG / DXF files as
  blocks.
  Unit tests (made with and without data, grab point near and far, placed turned, ATTRIBs with their values and
  layer, in use; created, inserted at scale, refused removal, undone, removed; attributes asked); driven in Xvfb.
- **2026-12-05, plot pens** (`FPlotPens`, `PlotPens`; `s2d-core/src/plot_pens.rs`, `s2d-app/src/pens.rs`). A pen
  width in mm for each colour 1..255 (`Drawing::plot_pens`, empty when none), read from the .gcd's
  `drawing.plotpens` / `plotpensfile`, edited in Format › Plot pens… (PLOTPENS / PENS, or the button in Drawing
  settings › Plotting): the 255 colours with their swatch, a width typed with a point or a comma (0 to 10, empty
  = none), Load AutoCAD pens (.ctb) (zlib text after the header, or found further on as Gambas does), Clear, Ok,
  Cancel. On paper sheets (their own entities and the Model through viewports) a stroke whose colour has a pen
  takes its width; the Model tab keeps the entities' widths.
  **Changed:** the pen follows the colour the stroke is drawn with (ByBlock parts of an insert: the insert's);
  Gambas' `PenFor` takes the part's layer colour for ByBlock. **Not kept:** sumi-2d saves DXF, which (as in
  Gambas) has no place for the pens, so they last until the drawing is closed unless it came from a .gcd.
  Unit tests (a .ctb packed in the test, widths typed and refused, Clear); driven in Xvfb (red 1 mm and magenta
  2 mm on the Autodesk sample's paper sheet).
- **2026-12-05, printing** (`fPrint`, `fPrintPreview`, `PaintPlot`; `s2d-core/src/print.rs`, `s2d-core/src/pdf.rs`,
  `s2d-app/src/printing.rs`). File › Print… (PRINT / PLOT). The Model: paper A0..A5 (portrait or landscape) or a
  custom size, fit to page (85 % of it, centred, as Gambas) or a scale (Gambas' list, or paper : drawing typed;
  drawing units in mm by $INSUNITS, `MMPerUnit`), all the drawing, the view on screen or a window picked with two
  corners (only what falls in it), placed centred, top left or at a distance from the left and top edges. A paper
  sheet prints 1:1 on its own size, the Model through each viewport that is on (clipped to it, without the layers
  frozen there), then the sheet's entities, not its own viewport. Both: layers not to plot are left out; colour,
  black (`PlotColor`: everything black) or grays (whites black, no lighter than 153), one setting with the
  drawing's paper sheets as in Gambas; widths by the plot pens, else the entities' (at least 0.05 mm); round ends
  and joints. Print Preview draws the page in the dialog. "Print to PDF file" asks where, next to the drawing
  named drawing-sheet.pdf; a printer (CUPS' `lpstat -e` list) gets the same PDF through `lp`.
  **Changed:** Gambas prints through Qt's Printer; sumi-2d writes the PDF itself (vector, zlib-packed) and hands
  printers that file. Gambas' "Top left" and "Custom" place the area from the page's lower edge (its Paint
  translation); here Top left is the top left corner and Custom's "Top" is measured from the top. **Not yet:**
  named print styles (Gambas' "Print Styles" box, saved in its configuration), keeping the dialog's choices in
  the sheet's plot settings, images (Gambas prints them first).
  **Fixed on the way:** paper sheets on screen centred each viewport's piece of the Model on the middle of the
  screen instead of placing it by the viewport's pan and scale, so viewports away from the middle showed the wrong
  part of the Model (seen in the Autodesk sample: STAIR SECTION 1 and STAIR DETAIL 2 were empty).
  Unit tests (colours, fitted and 1:2 top left pages, pens, layers not plotted, the PDF's clip, colours, size,
  title and xref, the dialog's paper, area and placing); driven in Xvfb (preview of the Model fitted, a window
  picked, the paper sheet in colour); PDFs of the sample's Model and sheet checked with poppler.
- **2026-12-05, the block library** (`BlockLibrary`, `FLibrary`, `FAddToLibrary`, `fBlocks2.AddFromLibrary`,
  `btnImport_Click`; `s2d-core/src/library.rs`, `s2d-app/src/libui.rs`). A third tab on the left, Library: the
  families (folders) and subfamilies (All, or one) of the library folder, a search over all of it (at most 300
  files), each file with its drawing. A double click makes the file a block of the drawing and places it (scale
  1, no turn, as `InsertFile`); "Add to drawing" only makes it a block. When the drawing has a block by that name
  it asks: Use it, Load as a new block (Name1, Name2...), Cancel. The file's Model becomes the block, its entities
  on layer 0, the line types, text and dimension styles it uses brought along when the drawing lacks them, and
  the blocks its inserts use (a named one the drawing has is used as it is; anonymous ones get free names).
  "Import files…" brings DXF files from anywhere, each with a free name. In the Blocks tab, "Add to library…"
  asks the name, family and subfamily (written or chosen; no / \ : * ? " < > |), asks before replacing a file,
  and saves the block as a DXF of its own: inserts exploded, hidden parts left out, its base point at the origin,
  with the layers, line types and styles it uses.
  **Changed:** the library folder is GambasCAD's (`~/.config/gambascad/blocks`) when it exists, so both programs
  share it; else `blocks` in sumi-2d's configuration folder. Files are read with the DXF reader only: SVG files
  (Gambas' `SvgImport`) aren't blocks yet. The block creator's "Export to database" is the Blocks tab's "Add to
  library…" here.
  Unit tests (names, a block saved with its nested insert exploded and brought back, an insert's block brought
  along, the dialog's path, the tab's listing by family, subfamily and search, the name question, importing);
  every file of the user's GambasCAD library (14) loads as a block; driven in Xvfb (the families, a file placed).
- **2026-12-05, the properties table** (`fProps.FillProperties`, `ApplyChanges`, `Cmd.DoSet`;
  `s2d-core/src/props.rs`, the panel in `app.rs`). Under the common rows (layer, colour, line type, width) the
  panel shows what depends on the type, as Gambas' table: points, centre, radius, start and end angles (degrees),
  base point, block, X / Y scale, rotation, an MTEXT's text with its codes, height and style, an INSERT's
  attributes by tag. Several entities show each row once, `<< varies >>` where they differ, and with more than one
  type a filter (All types, or one). A value typed and confirmed with Enter changes every shown entity that has
  the row, in one Undo step ("Change properties"); Escape or leaving the field gives the value back. As `DoSet`,
  all are checked first (a number, a point as "x, y" with a point or comma, height and radius over 0, scale not
  0) so nothing is half done; rotation turns about the base point and the X / Y scale are in the block's own axes,
  its attributes going along; a new centre or base point moves the entity.
  **Changed:** Gambas shows a polyline's points in one row edited with `fPointsEdit`; here one row a vertex (the
  first 100), and the start and end of a line in two rows. A line also shows its length. TEXT is read as MTEXT
  here, so its rows are MTEXT's. Types the table doesn't know (hatch, attdef, viewport) show their values read-only.
  Unit tests (numbers and points, a line, an arc, an insert turned and scaled); driven in Xvfb (a circle's radius
  changed and undone, a mixed selection with varies).
- **2026-12-05, the sheet dialog** (`fSheet`; `s2d-core/src/sheets.rs`, `s2d-app/src/sheetui.rs`). Format ›
  Sheets…, the command SHEET, the "+" after the sheet tabs (a new one) and a paper tab's right click "Sheet…" open
  it. As Gambas: the sheet (or "(new sheet)"), its name, the paper (A0–A5 or a custom size in mm), portrait or
  landscape, and colours. Create makes a paper sheet after the others with the name written (taken: "Name (2)";
  none: "SheetN") and shows it; Save changes the name (not another sheet's or a block's, not starting with Model)
  and the paper: the border keeps its corner and takes the size (in inches when the plot settings say so), the
  plot settings read from the file get the size and the paper's name (rotation 0), and the paper's viewport 1 the
  new border. Not undoable, as in Gambas.
  **Changed:** the colours are the drawing's (`plot_color_style`, which the print dialog also uses), not each
  sheet's own. A new sheet's block is `*Paper_SpaceN`, as the DXF wants (Gambas names it as the sheet). The form's
  scale and pen frames, which Gambas' code never reads, aren't here.
  Unit tests (names, a new sheet, a sheet changed with its plot settings; the dialog new then changed); driven in
  Xvfb (a sheet made, saved as DXF and read back, renamed and turned to A4 portrait, saved again).
- **2026-12-05, named print styles** (`PrintStyle`, `main.LoadPrintStyles` / `SavePrintStyles`, `fPrint.ShowStyle`,
  `SetStyle`, `btnCreateNewPrintStyle_Click`; `s2d-app/src/printstyles.rs`). The print dialog starts with Print
  style: choosing one fills the dialog (paper by its name, else a custom size; orientation; fit or scale; what to
  print, with its window; placing and offsets; colours), and "Save style" keeps the dialog under the name written,
  asking before replacing one. Each style is a JSON file named as it, with Gambas' keys; the keys sumi-2d doesn't
  use (margins, PrintInvert, PlotFlags...) are kept as the file had them, and a new style gets PrintStyle's
  defaults for them.
  **Changed:** the folder is GambasCAD's (`~/.config/gambascad/printstyles`) when it exists, so both programs share
  the styles; else `printstyles` in sumi-2d's configuration folder. A style is written when it is saved, not when
  the program closes. Gambas fills the dialog with the first style when it opens (the folder's order); here the
  dialog opens as it was and a style is used when chosen. "Current viewport" keeps the view's corners in the style,
  as Gambas' window.
  Unit test (a style saved and shown again; a Gambas file with an extra key kept; a file that isn't JSON passed
  over); driven in Xvfb with HOME on a copy of the user's styles (A4 chosen, a new style saved, the overwrite
  question).
- **2026-12-05, leaders drawn whole and exploded; Stretch's preview; Area's fill** (`cadLeader.MakePolyLine`,
  `cadMULTILEADER.MakePolyLine`, `cadExplode`, `cadArea.Draw`; `dimension::leader_parts`). A LEADER is drawn with
  its arrow (DIMLDRBLK of its style) and its path as a curve when it is a spline (12 pieces between points,
  Catmull-Rom as Gambas); a MULTILEADER with its arrows, landing (dogleg) and text (before, only their lines were
  drawn). Explode makes them those parts (lines, the arrow's solid, the text as MTEXT), colour and width the
  leader's. As Gambas the text goes at its point with the attachment of the file's first 171, so texts AutoCAD
  sets to the left of a landing pointing right sit a little apart here too. Stretch shows the entities as they'd
  be while the second point is asked (what moves whole, moved). Area fills the polygon in blue, or outlines it in
  red without filling when it crosses itself. Unit tests (a leader and a multileader exploded, a crossing
  polygon); driven in Xvfb (the multileaders of the architectural sample, a stretch, Area both ways).
- **2026-12-05, Copy / Cut with a base point, Copy as table** (`cadCopyBase`, `CadClipboard.Copy(pBase)`,
  `EntitiesTable`). Edit › Copy (Cut) with base point and the commands COPYBASE / CUTBASE ask the point that
  follows the mouse when pasting (Enter: none, the lower left corner as a plain copy); it goes in the JSON as
  `base`, so another drawing or GambasCAD pastes by it too. Edit › Copy as table puts the selection on the
  clipboard as tab-separated rows for a spreadsheet: type, id, layer, colour, line type, first point, a line's
  second point, length, radius, area (circles and closed polylines), text, block. **Changed:** Gambas has the
  function but nothing calls it; here it has its menu item. A polyline's length and area are measured along
  what is drawn (its arcs in pieces), as Gambas' `PolyLine`. Unit tests (the base point in the JSON, here and in
  another drawing; the table's cells); driven in Xvfb (a circle copied by its centre and pasted).
- **2026-12-05, IMAGEs shown and printed** (Gambas' `cadImage` drawing and `PaintPlot`'s images first). The
  picture of an IMAGE (PNG or JPEG, read with the `image` crate the suite already uses; larger than 4096 pixels a
  side, made smaller) is laid on its corners under everything else: on screen a textured pass in `s2d-render`
  (`pictures.wgsl`, each file read once), so it shows in the Model, in blocks and through paper viewports; in the
  PDF as an image object on the same corners (grays when printing in grays). Before, only its frame was drawn.
  **Not yet:** the print dialog's preview shows the frame only; transparency (70 & 8), clipping boundaries,
  brightness / contrast / fade aren't applied; other picture formats (BMP, GIF, TIFF) aren't read.
  Unit test (a picture in the PDF on its corners); checked on screen and in a PDF (pdftoppm) with a test IMAGE.
- **2026-12-05, the print dialog's choices kept with the drawing** (`fPrint.SetStyle` into the sheet's
  `PrintStyle`, written by `objLayout.SaveDxf`). Printing the Model keeps the paper (4 as the dialog names it, 44,
  45), offsets (46, 47), area (74: 0 all, 1 view, 2 window, Gambas' values) with its window (48, 49, 140, 141) and
  scale (142 drawing units, 143 paper) in the Model's plot settings, which the DXF writes; the dialog opens with
  them. **Changed:** Gambas keeps fit-to-page and placing only in its .gcd's PrintStyle; here they go in the DXF's
  own codes as AutoCAD reads them (75: 0 fit, 16 a scale; 70 & 4 centred), so they come back from a DXF too. A
  file whose Model has no paper size leaves the dialog as it starts. Paper sheets print 1:1 and keep nothing. The
  .gcd's per-sheet PrintStyle isn't read or written. The default plot settings are one function
  (`sheets::default_plot_settings`) for the writer and the dialog. Unit test (the choices written and read back).
- **2026-12-05, background colour and scale bar** (`Config.ModelBackgroundColor`, `ShowScaleBar`,
  `DrawingAids.DrawScaleBar`). Program settings › Display has the Model's background colour (config.json's
  `ModelBackgroundColor`, 0xRRGGBB as Gambas keeps it) and "Show scale bar". The bar is Gambas': a power of ten at
  most a tenth of the view's width, at the lower right corner, white on a black box, written in the drawing's units
  (mm on paper; nothing when unitless), the text in a gap of the bar or above it when the bar is short. Paper sheets
  keep their grey surround. Gambas' "selected" and grip line colours aren't used by Gambas itself and aren't ported.
  Unit test (config.json's keys); checked on screen.
- **2026-12-05, autosave and recovered drawings** (`AutoSave`, `ErrorReport.OfferRecovery`). Every
  `AutoSaveMinutes` (Program settings › Files, 15 by default, 0 never; checked once a minute), a drawing with
  unsaved changes and no tool half used is copied to `recovery/autosave-<process id>-<name>.dxf` in sumi-2d's
  configuration folder (written to a .tmp first). The copy goes when the drawing is saved or closed, and all go on a
  clean exit. At the start, copies of a sumi-2d no longer running (its process id not in /proc) are offered: Open
  each (as a new drawing: Save asks where, the copy is removed), Discard all, or Later. **Changed:** the copies are
  DXF, not .gcd (sumi-2d writes DXF only); one drawing open, so one copy. A panic writes one too (see the
  error report, below). Unit test (names, kept,
  offered, removed); checked in the app with a left-over copy.
- **2026-12-05, the text bar's font and colour** (`fMain.cmbTextFont`, `cadTextBuilder.ApplyFormat` /
  `TopBarColor`). While writing or editing an MTEXT the bar has the font list ("(style font)", then the LFF fonts,
  Gambas' `FontList`): the whole text takes it at once, as the height and B / I / U / S; the toolbar's current
  colour chosen while writing colours the text. Editing a text shows its font and colour. **Not ported:** Gambas' builder also has
  codes at the caret (symbols, stacked fractions), overline, width factor / oblique / tracking, paragraph
  alignment and clear format, but no part of Gambas' interface calls them; formatting a part of the text (a
  selection) isn't in Gambas either. Unit test (font and colour set and shown again); checked in the app.
- **2026-12-05, current colour, line type and line width** (`Drawing.CurrColor`, `CurrLineType`, `CurrLineWt`;
  the `color_*`, `ltype_change_*`, `linewt_change_*` actions; `EntityBase.NewEntity`). The toolbar has the
  colour (palette, ByLayer, ByBlock), line type and line width of new entities: every entity the user draws,
  writes, dimensions, inserts or pastes as a block takes them with the current layer (`Doc::new_entity`). A choice
  also changes the selected entities (one undo step) and clears the selection, as Gambas. They are the DXF's
  `$CECOLOR`, `$CELTYPE`, `$CELWEIGHT`, read and written; a drawing opened or new starts with ByLayer line type
  (`UpdateLTypeButton`). Gambas' "more colours" dialog (FColors) is the same palette here. Unit test (new
  entities with each); checked in the app (a red line drawn).
- **2026-12-05, translations (in progress)** (Gambas' `.lang`). `s2d-app/src/i18n.rs`: GambasCAD's .po files
  that have translations (cs, de, es, es_AR, es_ES, fr, it, pl, pt, ru) are built in (`lang/`), plus sumi-2d's own
  Spanish for texts Gambas lacks (`lang/sumi-2d/es.po`, usted as Gambas). Language: `SUMI_LANG`, else LC_ALL /
  LC_MESSAGES / LANG; es_AR falls back to es.po (which keeps the obsolete `#~` entries, e.g. the menus). `tr()`
  and `tf("… {0}", args)` wrap the menus, buttons, labels, hovers, window titles, tool names, settings rows,
  prompts, status and error messages; tests always run in English. **Left:** a few formatted messages, the
  snap / colour names in s2d-core, other languages' texts sumi-2d adds; packaging not started.
- **2026-12-05, the last forms** (`FErrorReport` / `ErrorReport` / `AppLog`, `FCompletion`, `FInspector`, `fDebug`,
  `fAbout`; `s2d-app/src/errors.rs`, `completion.rs`, `infowin.rs`). Of Gambas' 29 forms, these were the ones
  its interface reaches that sumi-2d lacked.
  - **Log and error reports** (the suite's `sumi-report`, as sumi-designer): the log in `logs/sumi-2d-<date>.log`
    of the configuration folder (the last 7 days), from `LogLevel` (Settings › Display › Log level, saved by name
    as Gambas); opening and saving are logged. A panic in a frame is caught: a drawing with unsaved changes is
    copied where the autosave puts its copies (so the next start offers it, and the clean-exit cleanup leaves it),
    the report goes to `reports/`, and the report fills the window (copy, save, "Report on GitHub…" when
    config.json has `IssuesUrl`; Gambas' address is GambasCAD's own, so it isn't built in). Closing it closes
    sumi-2d. Help › Report a problem shows the same window without an error. `SUMI_CRASH_TEST=1` panics once a
    drawing is open, to try it.
  - **Command completion** (`FCompletion`): while selecting, a word typed shows the commands it begins in a list
    over the command line (8 rows, scrolled): Up / Down choose (wrapping), Esc closes it until the text changes,
    Enter takes the one chosen, a click runs it. **Changed:** the list is the long names sumi-2d understands
    (tools and dialogs), not Gambas' entity classes; and a short form typed (L, CO…) is a command, so Enter on "L"
    draws a line where Gambas would take LAYER from the list. The list sits over the command line, as sumi-2d has
    no box of typed text at the cursor.
  - **Inspector** (`FInspector`, F5): the first selected entity next to the mouse: handle and type, layer, and for
    a LINE its length, for a CIRCLE its radius, with line width and type (Gambas fills only those two). F5
    without a selection hides it; it goes when the entity does.
  - **Debugging window** (`fDebug`): View › Debugging window, the log's last 300 lines white on black, following
    the end. Gambas' F3 opened it with internal state; F3 is the snaps' switch here (AutoCAD).
  - **About** (`fAbout`): Help › About this program: name, version, authors and thanks as Gambas, its logo
    (`res/logo.png`, Gambas' 256 px one), the forum, GambasCAD's page and the DWG converters' pages.
  - **Not ported:** `fSplash` (sumi-2d's window is up at once: nothing to wait for); `fAI`, the assistant's
    window, comes with the assistant (`Cmd`, `AIClient`, `AssistantBridge`, `AssistantTools`, ~3.3k lines);
    `FColors16`, `fFloatInput`, `fLayersOnScreen` and `fPoiOptions` are in Gambas' source but nothing opens them.
  Unit tests (the list for what is typed, every command understood, dialog commands opening their dialogs,
  the inspector's rows, the report's text and title, the log level in config.json); checked in the app under
  Xvfb (completion with arrows / Esc / Enter, F5 on a line, the debugging window, About, Report a problem, the
  crash with its copy offered at the next start).
- **2026-12-05, DWG** (`gcd.ODA_DWGtoDXF`, `ODA_DXFtoDWG`, `LibreDWGtoDXF`, `OdaCommand`, `main.module`'s
  converter choice, `file_open` / `file_save`; `s2d-dxf/src/dwg.rs`). A DWG is opened by converting it to DXF
  with the ODA File Converter or LibreDWG's `dwgread`, then read as any DXF; the drawing keeps the DWG's path.
  Save on a DWG (and Save as… with the DWG filter) writes a DXF and converts it to AutoCAD 2010 with ODA, as
  Gambas (LibreDWG doesn't write DWG there either). Settings › Files › DWG converter (`FileConversion`, ODA or
  LibreDWG by name): the one chosen if installed, else the other. ODA is found in PATH, in Windows' `Program
  Files\ODA\…` (the newest) or macOS' Applications; `dwgread` in PATH. Gambas' folders `dwgin`, `dxfin`,
  `dwgout`, `dxfout` in the configuration folder, each conversion in a subfolder of its own (ODA converts whole
  folders); a DWG not changed since its last conversion (path, size, time in `dxfin/<name>.dxf.src`) is read from
  that DXF at once. ODA opens its window even from the command line: on Linux it runs on a private Xvfb
  (`-displayfd`; it only has Qt's xcb plugin, so offscreen doesn't work), as Gambas. The open dialog offers
  DWG only with a converter; the conversion runs in the background with "Converting…" on the status line.
  **Changed:** Gambas' open uses ODA whenever installed, whatever `FileConversion` says; here the setting is
  followed. Gambas checks LibreDWG by `/usr/local/lib/libredwg.so`; here by `dwgread` (what it runs), and
  LibreDWG's conversions are cached too. `OdaCommandLine` (no row in Gambas' settings) isn't read. Not done:
  Gambas' `.bak` of the file replaced (sumi-2d's save of DXF doesn't make one either).
  Unit tests (the converter chosen, the cache with a pretend `dwgread`, and with ODA installed a drawing saved as
  DWG — AC1024 — and read back); in the app under Xvfb: the 189 KB sample (1846 entities, 1.5 s with the
  conversion), `grande.dwg` (29369 entities: 4 s, 0.26 s from the cache), Ctrl+S on its copy written as DWG by
  ODA and opened again with the same 29369 entities.
- **2026-12-05, the main window as GambasCAD's** (`fMain.form`, `fMain.LoadButtons`, `UiStatus.HelpText`,
  `StepHelp`, `DrawCursorInfo`, `btnGoTo_Click`; `s2d-app/src/shell.rs`, `help.rs`, `icons.rs`, `theme.rs`).
  The layout of GambasCAD on Ubuntu's dark Yaru theme (the user's screenshot): no menu bar.
  - **Top toolbar** (`pnlToolbarTop`): new, open, save, save as, print | undo, redo | cut, copy and paste
    (with a base point, as Gambas' buttons; a right click on copy gives Copy as table) | zoom window, zoom
    extents | the layer table, the current layer (its colour; choosing one moves the selection to it, as
    `mbtLayers`), colour, line type, width | dimension style and the styles' table | the text format (font,
    height and its list, B / I / S / U), always there: while writing it is that text's, else that of new texts
    (with the drawing's text height) | on the right preferences, report a problem, about. It wraps to a
    second row when the window is narrow.
  - **Palette** on the left (`pnlToolbarLeft`): Selection, Entities, Dimmensions, Blocks, Tools, Inquiry,
    framed, four buttons a row, Gambas' icons (its `colors` SVGs, built in, the black lines drawn light for the
    dark panels, and the fonts their texts ask for given fallbacks: without Arial, Linux drew no text in them).
    Alter properties shows the Props tab.
  - **Right** (`TabPanel1`): Props / Layer / Blocks / Library tabs (Caddy, the assistant, greyed); under them
    the help: "Ready." and how to start, or the prompt, what to do in this step (Gambas' `StepHelp` texts) and
    Esc, after the last message.
  - **Centre**: the drawing's tab (its file's name, `<new>`), the sheets' tabs (the one shown orange; their menu
    has Sheet… and Sheets…), the status bar: Coord X / Y (typed, the arrow or Enter centres the view there),
    the units (opens the drawing settings), Gambas' 12 snaps, then grid, grid size, ortho, line widths, scale
    bar, dynamic input, dX/dY, and the debugging window.
  - **At the cursor** (`DrawCursorInfo`): the prompt of what is being drawn in a dark box, what is typed under
    it in a light yellow one; the commands' list opens under them. The bottom command line is gone.
  - **Not in sumi-2d yet, greyed and saying so**: Ray, Multiline, Attribute definition, 3D text, Leader,
    Multileader, Spline, Solid, 3D face, Viewport, Select with polyline; the snaps apparent intersection,
    geometric centre and tangent; grid, its size, ortho, dynamic input, dX/dY.
  **Changed:** Gambas' snap buttons Insert and Node both map to sumi-2d's Node snap (one kind for both). File ›
  Quit is gone with the menu (the window's close). Unit tests (every tool in the palette, every icon built in,
  the palette's commands open dialogs, the help for each tool's first step, the icons' fonts); checked in the
  app under Xvfb in English and Spanish (a tool's prompt and typing at the cursor, the commands' list, zoom
  window, the Layer and Blocks tabs, a paper sheet).
- **2026-12-05, big drawings in chunks** (Gambas' `glx` VBOs per entity / `PickBuffer`; `s2d-core/src/chunks.rs`,
  `s2d-render`, `doc.rs`). Opening `gigante.dwg` (102 261 entities, 20 M vertices) closed sumi-2d: the Model was
  one vertex buffer of 281 MB, over the device's 256 MB. Each sheet is now kept in chunks of entities, in the
  block's order (at most 4096 vertices or 64 entities a chunk), each with its shapes, snap points and box:
  - an edit (a command, undo, redo, an entity hidden while edited) builds again only the chunks of the
    entities it changed; what changes more than a sheet's entities (blocks, layers, styles) is drawn whole again;
  - the renderer keeps each chunk in its own small buffers (split again at the device's largest buffer) and
    uploads only the chunks whose version changed; chunks off the view are not drawn;
  - picking, snapping and selection windows look only at the chunks near the mouse or the window
    (intersections between chunks are found as before).
  Measured on this machine's Intel HD 4000 (headless, `gpubench.rs`): the first upload 0.5-0.8 s; a frame of
  the whole drawing 140 ms, of 1/100 of it 10 ms; moving one entity 1.7 ms to build and upload its chunk
  (before: 2.25 s to build the whole geometry again, and a full upload). In the app: a crossing selection deleted
  and undone, 9 chunks in about 1 ms each time. Slow frames and uploads go to the log at the debug level.
  Also: the text bar no longer marked a drawing without a text height changed on opening it.
  Unit tests (chunks against the whole drawing, an edit rebuilding only its chunk, a deleted entity coming back
  to its chunk, pieces under the buffer limit); `SUMI_BENCH=file.dxf` runs the ignored `bench_big` (CPU) and
  `bench_gpu`.
- **2026-12-06, sheets switched without uploading; the entity under the mouse** (`DrawHoveredEntity`,
  `HoveredEntity`, `clsEntities.DrawRemark`, `gcd.ColorRemark`). Going from the Model to paper and back took
  seconds each time in `gigante.dwg`: on paper the Model's chunks were uploaded again with the plot pens'
  widths. Now each chunk keeps its wide lines twice (own widths, and pens' widths when a pen changes some) and a
  draw on paper takes the second: after the first visit, switching uploads nothing. The first visit to a paper
  sheet still builds what it shows once (its own entities, and a Model without the layers its viewports
  freeze: 3.3 s under Xvfb for `gigante.dwg`).
  While selecting, the entity under the mouse is drawn remarked as Gambas: halfway to white (to the background
  if it is white), a pixel wider; looked for only when the mouse moves, in the chunks near it, and only
  entities that can be selected. Unit test (the remark colour); checked in the app (the switching in the log,
  the remark on a circle).
- **2026-12-06, recent files; one window per drawing** (`Config.FilesLastOpen1`...`10`, `AddFilesOpen`,
  `MenuButton1` with `mnuFiles`; GambasCAD's `tabDrawings`). The arrow by Open lists the last 10 files opened
  (the last first; one no longer there greyed), kept in `config.json` under Gambas' keys and read again each
  time, so every sumi-2d window adds to the same list. Recovered autosave copies are left out. Gambas swaps a
  file opened again with the first; here it moves to the front, as the list's order says.
  GambasCAD opens each drawing in a tab; sumi-2d gives each drawing its own window instead: with a drawing
  shown, New (`--new`), Open and the recent files start another sumi-2d (one untouched new drawing is replaced
  instead; the drawing already shown is not opened twice). Each window stays as quick as one alone, and big
  drawings don't share memory or a crash. The window title is the file's name, with * when unsaved.
  Unit test (the list's order and length); checked in the app (the arrow's list, another window opening a
  recent file).
- **2026-12-06, the palette's last tools** (`cadRay`, `cadSPLine`, `cadSolid`, `cad3DFACE`, `cadMLine`,
  `cadLeader`, `cadMULTILEADER`, `cadAttdef`, `cadText`, `cadViewport`, `cadSelection` with `SelectTypePoly`).
  Each `NewParameter` by sumi-2d's step names in `builders.rs`, previewed as the mouse moves, one undo step:
  ray (more from the same start until Enter); spline (control points, clamped uniform knots as `UniformKnots`;
  C closes, U undoes); solid (zigzag corners, refused without area); 3D face (I hides the next edge, Enter at
  the fourth a triangle); multiline (J justification, S20 scale, C, U; the drawing's current style, scale and
  justification); leader (S curved, U; then its text: an MTEXT after a hook, of the current dimension style,
  that the leader names); multileader (text past a dogleg on the side the last segment goes); attribute
  definition (point, angle, tag in capitals, prompt, default value); 3D text (point, angle, height remembered,
  text); viewport (two corners on a paper sheet, the Model shown to mark its window, Enter for all of it, then
  back to the paper; Esc there goes back too); select with polyline (Enter: wholly inside, C: touching too).
  Differences: a spline with fewer than four points is of the degree they allow (Gambas draws the polygon until
  the fourth); Enter at a solid's fourth corner makes a triangle; 3D text is the flat TEXT sumi-2d reads
  GambasCAD's as (no thickness); angles may also be given with a click. Selection polygons don't snap (their
  corners landed on what they should take). A paper sheet without the paper's own viewport (made here) no
  longer takes its largest viewport for it. The DXF writer's multiline miters moved to s2d-core
  (`geometry::mline_vertices`) so new multilines draw exactly as saved.
  Rays are drawn 1e6 long (Gambas 1e7): right on the Intel HD 4000 at any zoom (the ignored `ray_on_the_gpu`
  reads the pixels back, `Renderer::pixels`); Xvfb's software renderer loses them, only there.
  Unit tests for each tool, a save and read back of all of them, the polygon pick; checked in the app (spline,
  leader, multiline, solid, 3D text, attribute definition, multileader, select with polyline).
- **2026-12-06, no drawing tab.** With one drawing per window the tab above the view (GambasCAD's
  `tabDrawings`) said nothing the title can't: it is gone, and the window title has the drawing's whole path
  (the home folder as ~), * when unsaved. Unit test (the path shown).
- **2026-12-06, Caddy, the assistant** (`fAI`, `AIClient`, `AssistantBridge`, `AssistantTools`, the commands of
  `Cmd` they call). A window floating over the drawing, as sumi-designer's, opened and closed by the Caddy button on the top bar.
  The user writes (Enter sends, Shift+Enter a new line), may attach images, PDFs and text files (or drop them)
  and send a picture of the window; the model answers GambasCAD's script `{message, steps, continue}` with
  GambasCAD's `ai-api.md` as it is (`res/`, its name changed on the way) plus what this version lacks and the
  tools' schemas. Up to six rounds a request, with the results, the drawing context again and the pictures
  view_drawing made; the last twenty turns go with each request. All the rounds of a request are one undo step
  (`Doc::merge_undo`, "Assistant: …"). Deleting, or changing more than 50 entities, waits for Allow / Don't
  allow in the window. Online with `AIApiKey` (else `ANTHROPIC_API_KEY`; it can be typed in the window),
  `AIModel` (claude-opus-5-5), `AIEffort` (medium) and the server's fallbacks for the models that take them;
  offline (`AIOffline` or no key) through `<settings>/ai` as Gambas (`request.json`, `prompt.txt`,
  `attachments/`, `reply.json` → `reply.done.json`, `say.txt`), a reply still being written waiting for the next
  look. Tools: drawing_info, list_layers, list_entities, get_entity, add_entities (LINE, CIRCLE, ARC, POINT,
  LWPOLYLINE, MTEXT, 3DFACE and the five dimensions, with `frame`), delete, move, copy, rotate, scale, mirror,
  set_properties, add_leader, add_multileader, add_multiline, drawing_settings, dimension_style, set_layer,
  view_drawing (the sheet drawn on the CPU, 1400 px, on black) and check_dimensions. Not yet: add_table,
  add_image, import_svg, plot_pens (the model is told). Ids are the DXF handles. Differences: entities read
  back in add_entities' own terms (LWPOLYLINE `closed` and `bulges`, not `iparam`/`fparam`); INSERT rotation
  and scale only (no attribute values); what the assistant makes out of sight brings the view to the whole
  drawing. Several dimensions in one add_entities got the same block name before their blocks were in the
  drawing: each goes in as it is made. No local model (Ollama) yet.
  Unit tests for each tool, the context, the questions, the script reading, the system prompt and attachments;
  checked in the app offline (two rounds with a view and a dimension check, one undo, Allow before deleting).
- **2026-12-06, the title fixed; Caddy on the top bar.** A title set each frame since the first window (the file
  name alone) overwrote the one with the path: it is gone. Caddy's tab on the right panel became a button by
  Preferences. Checked under X: the window's name has the path.
- **2026-12-06, a title bar on Wayland.** GNOME draws no title bar for Wayland windows and winit, built without
  `wayland-csd-adwaita`, drew one with no text: the title never showed. s2d-app now asks winit for it (sctk-adwaita,
  the title in GNOME's style, its font from fc-match).

- **2026-12-11, SVG import, Caddy's last tools, settings** (`s2d-dxf/src/svg.rs` = Gambas' `SvgImport`, with the
  same mapping: LINE; LWPOLYLINE with bulges for straight and circular segments; cubic SPLINE for Bezier and
  elliptical arcs; CIRCLE or ELLIPSE when the transformation deforms it; Y flipped, mm with absolute units; colour
  from stroke else fill, nearest CAD colour, black = ByLayer; text, images, `<use>`, CSS `<style>` left out).
  The block library lists and previews `.svg` files and "Import files as blocks" takes them
  (`library::is_block_file`, `libui::read_file`). Caddy has `import_svg`, `add_table` (`clipboard::make_table`),
  `add_image` (PNG, JPG, BMP, GIF, TIFF: the `image` features were added to s2d-core and s2d-render; the size is
  read from the file, proportions kept, rotation about the lower left corner) and `plot_pens` (read, set, clear,
  load a .ctb): `NOT_YET` is gone and the system prompt no longer lists missing tools. The print preview now paints
  the IMAGEs (`printing::picture_texture`, cached). Settings: Default line width (`LwDefault`:
  `lineweights::default_width()` replaces the constant in the geometry, set when the settings are applied and
  the drawing redrawn).
  Checked in the notes against the code: Area's fill, exploding LEADER / MULTILEADER, Copy with a base point,
  the Stretch preview, paper sheets from LAYOUT and the text bar's font were already done (the "Not yet" lines
  above are older than the code).
  **Done after your answers (2026-12-11):** a part of a text can be formatted in the drawing: Shift+arrows,
  Shift+Home/End, Ctrl+A or a drag select; the top bar's font, height, B / I / S / U and the colour button then
  change only the selection (the bar shows the selection's format), and "a/b" stacks a selected 1/2, 1#2 or 1^2;
  a click in the text puts the caret, a click outside ends (`textedit.rs`; `RichText::{delete_range,
  range_formats, format_range, stack_range}`). Ctrl+V with no text on the clipboard pastes a picture (arboard):
  image files copied in the file manager, or a picture saved as PNG in the drawing's `images` folder; they
  become IMAGEs that follow the mouse. Not looked at on screen (Xvfb has no clipboard).
  **Really left:** image transparency (70 & 8), brightness, contrast and fade (you said not needed); Gambas' `ArcDensity` and regeneration settings (this version's geometry is not pixel based);
  `IconFamily`; a local model (Ollama) for Caddy. Tests: svg (3), `import_svg`, `table_image_and_pens`.
