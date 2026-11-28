# Comparing Gambas and Rust estru3D

Both programs stay in use and are compared on the same files.

## Two modes

* **Fixed (default).** Rust does what estru3D is meant to do. Known Gambas
  bugs are corrected (list: `e3d fixes`, and the R/F ids below), so the
  comparison shows *where Gambas has to be fixed*. Gambas is fixed only after
  that comparison.
* **`--gambas-compat`.** Rust reproduces the Gambas program bugs included. Use
  it to check that every difference seen in fixed mode comes from a listed
  fix and not from a porting error: compat results must match Gambas to
  ~1e-14.

Workflow for a file: compare fixed vs Gambas (expect differences), compat vs
Gambas (expect none). Once Gambas is fixed, fixed vs Gambas must match.

## Workflow

```sh
# Rust (in ~/sumi/sumi-struct3d; Examples/ is a copy of the Gambas tree's samples)
cargo run -q -p e3d-cli -- dump "Examples/test-APP93.ce5" > /tmp/rust-model.txt
cargo run -q -p e3d-cli -- calc "Examples/test-APP93.ce5" > /tmp/rust-results.txt

# Gambas (needs the hook below and a compilable project)
gbc3 -a /home/martin/estru3d
gbx3 /home/martin/estru3d -- --dump "Examples/test-APP93.ce5" /tmp/gambas-model.txt /tmp/gambas-results.txt

python3 ~/sumi/sumi-struct3d/tools/compare.py /tmp/gambas-model.txt /tmp/rust-model.txt
python3 ~/sumi/sumi-struct3d/tools/compare.py /tmp/gambas-results.txt /tmp/rust-results.txt --rtol 1e-12
```

Gambas hook in `e3d.main()`, after `config.Load()` and before `fmain.Show`
(not applied yet):

```vb
If Application.Args.Count >= 4 And If Application.Args[1] = "--dump" Then
    Comparar.Batch(Application.Args[2], Application.Args[3], IIf(Application.Args.Count >= 5, Application.Args[4], ""))
    Quit
Endif
```

`e3d calc` options: `--state n`, `--solver band|gauss`, `--gambas-compat`,
`--no-sections`. `e3d fixes` lists the corrected behaviours.

### Script

`tools/compare-gambas.sh <gambas project> [--rust-flags "..."] [files]` runs
both programs on each file (Gambas on a virtual screen via `xvfb-run`) and
prints the model and results comparison. Keep the Gambas project under
`$HOME`: projects under `/tmp` fail to start ("Circular reference" on FMain).

### Reference programs

| Program | Reads | Compare with Rust flags |
|---|---|---|
| 2025 Gambas (this repo) | v6 files (`cargar5` crashes on v5 nodal loads) | `--gambas-compat` |
| 2024 Gambas (`~/Documents/estru3d`, commit a7b98d8) | v5 files, correctly: bar sections by key, no "unitaria" | `--compat-solver` (its solver has the same F1–F4 behaviour) |

Results so far (27 Nov 2026):

* 2025 Gambas vs `--gambas-compat`, v6 files (Puente sobre autopista, test,
  test 2025 b): model 0 differences, results within 2.3e-13.
* 2024 Gambas vs `--compat-solver`, all v5 examples (including the 1331-node
  benchmark, 26 745 result lines): model 0 differences, results within
  2.5e-13, except test-Apunte1 node 2 reactions Fx/Mz, which are ~1e-8/1e-7
  round-off on values that are zero. This also confirms R1: the 2024 reader
  resolves bar sections the way fixed mode does.

## Dump format (shared)

Tab separated, one record per line, nodes then bars in collection order.

| Record | Fields |
|---|---|
| `NODE`  | handle, x, y, z |
| `SUPP`  | node, rx, ry, rz, rmx, rmy, rmz |
| `NLOAD` | node, state, fx, fy, fz, mx, my, mz |
| `BAR`   | handle, ni, nf, releases, material, section, area, Ip, Iy, Iz |
| `BLOAD` | bar, state, type, px, py, pz, a, b, c |

Results, for every load state 1..20 that has loads:

| Record | Fields |
|---|---|
| `DISP` | state, node, dx, dy, dz, rx, ry, rz |
| `REAC` | state, node, fx, fy, fz, mx, my, mz (nodes with supports) |
| `ENDF` | state, bar, start n qy qz t my mz, end n qy qz t my mz (local axes, `EsfExtBar`) |
| `SECT` | state, bar, solicitation 1..6 (N Qy Qz T My Mz), 26 values (`EsfSec`) |

Gambas prints 15 significant digits (`CStr`), Rust prints full precision, so
text comparison is good to ~1e-14; bit-for-bit checks would need a binary
dump.

## Known Gambas behaviours

Reader items marked **R1/R2** and solver items **F1–F4** are corrected in
fixed mode and reproduced with `--gambas-compat`. The rest are reproduced in
both modes (design decisions or not yet confirmed as bugs).

| # | Behaviour | Where | Rust |
|---|---|---|---|
| 1 | Loader chosen by **extension**: `.ce5` → `cargar5` even for v6 files (fields shift by one → wrong geometry). From the Open dialog `archivo` is empty, so `cargar6` is always used and v5 files are rejected. | `FMain.abrirProyecto` | dispatches on magic line; `Comparar.Batch` does the same |
| 2 | `cargar5` raises a runtime error on `nLoad` (`nudou[...]`), `Beam` (Add without key), `Slab` (`losasAdd` missing), `Wall` (`AddStruct` on a Collection). | `e3d.cargar5` | loads them, emits a warning |
| 3 | Duplicate keys in a Collection replace the element in place. Material library collapses to 5 entries: Unitario (slot 4), Acero_ADN420, Hormigon_H21, Hard_Wood, `<unnamed>` (slot 20). | gb runtime, `mats_load2` | reproduced |
| 4 | Material lookup: name → handle → first. v6 slabs: name → first. Spaces in names become `_`. | `cargar5/6` | reproduced |
| 5 | Section lookup by name among sections read *so far*, else first. In v5 files every bar gets the first section ("unitaria"). | `GetSeccionByName` | **R1** fixed: resolved after reading, by name, then key ("1", "2"...), then first |
| 5b | Old v6 files (e.g. `calculo1.ce5`) have a handle column in `Shape` lines; Gambas reads the name as "0" and the area as empty. | `cargar6` | **R2** fixed: column skipped when the `lShapes` header says "handle" |
| 6 | `,` is replaced by `.` in every field, text included. Missing fields read as `"0"`. | `Utils.GetParam` | reproduced |
| 7 | Bar loads are `Single` (f32). | `ClsCargaBarra` | stored f64; `BarLoad::as_gambas_single()` for exact comparison |
| 8 | Material E/G are scaled with unit factors computed in `PonerEnCero` **before** the file is read, i.e. with the previous project's units (metr/kilo in a fresh session). A file in tons gets E in kilo/m2: results off by 1000. Opening the same file twice in one session can give different results. | `PonerEnCero`, `mats_load2` | **F1** fixed: file's units; compat: metr/kilo (fresh session) |
| 10 | A new `Model` already holds section "unitaria" (A = I = W = 1); it is the "first section" every unmatched bar falls back to. | `Model._New` | reproduced |
| 9 | `factorANG` is never reset (0 in a new struct); "grad" uses 180/3.141567. | `calcular_factores` | starts at 1; flagged |

## Solver (phase 2)

`e3d-solver` is a literal port of `clc.module` and the Gambas solver in
`matrix8.module` (`solucionarXgaussBanda2`, `solucionarXgauss`). `libmatrix8`
(C) is no longer used by estru3D and is not ported. Same operation order,
same 12x12 work matrices, `x^n` by multiplication for -4..4 (as gbx does),
bar loads and combinations rounded to `Single`.

Gambas behaviours to keep in mind when reading results (F = fixed in the
default mode, reproduced with `--gambas-compat`):

| # | Behaviour | Where |
|---|---|---|
| S1 **F2** | Bandwidth = (max(nf − ni) + 1) × gr counting only **positive** differences. A bar whose start node has a higher index than its end node may fall outside the band and its terms are silently dropped. `e3d calc` warns ("terms fell outside the band"). `error_nimayor` exists but is never checked. | `maxdifnod`, `addBanda` |
| S2 | Supports by penalty: diagonal × 1e200, so supported displacements come out ~1e-200 instead of 0. Prescribed displacements and springs of `ClsApoyo` are not stored in the file (always 0). | `CondicionesBorde` |
| S3 **F3** | Point load, bar hinged at one end (restriccion 1 or 2): end shear uses `VecCarBarAux[2]` instead of `[1]` (and `[3]`, always 0, for z). | `GenVecAccBar`, poresppun |
| S4 **F4** | Uniform load, restriccion 2: both end shears are 5/8 qL (one should be 3/8). | `GenVecAccBar`, poresprep |
| S5 | Space frame releases are tested with `And`: restriccion 3 behaves as 1 (the `= 3` branch is unreachable); 4, 5, 6 give a zero stiffness matrix. Loads use `=` tests, so 4+ give no equivalent loads. Hinged bars lose their torsional stiffness. | `GenMatPorEsp` |
| S6 | Load types 23..26 (global partial/temperature/triangular) produce equivalent nodal loads but no section forces. | `EsfenBar` |
| S7 | Plane frame/truss use the top-left of the 3D rotation; bars pointing to −X get a mirrored local frame (det = −1). Plane trusses keep 3D leftovers in the rotation matrix if z ≠ 0. | `GenMatRot` |
| S8 | Section forces: moments are linear between the end values plus the simply supported moment of each load; shears are constant plus the load term. | `calcularesfuerzos` |
| S9 | Structure type <= 0 becomes 1 (plane truss); > 4 is rejected. | `chequeoestructura`, `SetGL` |
| S10 **F5** | Deflected shape, global uniform load (type 22): z deflection uses the point-load formula. | `generar_elastica` |
| S11 **F6** | `ElasticaTriangInv`: `84 / 4320 * x` misses `l³` (not dimensionally consistent). Fixed: 7/360 l³ x. | `ElasticaTriangInv` |
| S12 **F7** | `VerificarResultados` zeroes \|d\| < 1e-100 but returns at the first node that moves, so only the nodes before it are cleaned. Fixed: every node. | `VerificarResultados` |
| S13 **F8** | Drawing the deflected shape: `Local3D` multiplies by the global→local matrix instead of its transpose; inclined and vertical bars are drawn mirrored about their chord. | `grf.Local3D` |
| S14 | `generar_elastica` stores x = a·l/(n+1) but evaluates at a·l/n (x is not used for drawing). | `generar_elastica` |
| S15 | `clc.IniciarCalculosEnvolventes` and `IniciarCalculosCompletos` are called (formEnvolventes, FMain) but defined nowhere: those menus fail at runtime. Not ported. `GenElaBar`/`GenElaGlo` are dead code. | `clc.module` |

### Added in Rust (both modes)

| Id | Check | Why |
|---|---|---|
| A1 | Before solving, any node dof with zero stiffness stops the calculation with the node, the dof and the bars at that node (with their releases), e.g. `node 2 has no stiffness for rz. Bars at this node: bar 1 (end node, restriccion 2: hinged here), bar 2 (start node, restriccion 1: hinged here)`. | A zero diagonal always ends in a zero pivot (Gambas: division by zero, no hint). Gambas declares `error_rotulas` but never checks it. |

## Load generation (GenerarPesoPropio, GenerarSobrecargas)

`e3d loads <file> [-o out.ce5] [--gambas-compat]` generates self-weight
(state 1) and slab loads g / p (states 2 / 3), clearing those states first as
Gambas `BorrarEstado` does, and prints totals against g x area.

| id | Gambas | fixed |
|----|--------|-------|
| G1 | slab bar width = 0.5 x its own length | each grid cell (bounded face of the planar graph) gives area/sides to each straight side; edge beams take the edge share; T-junctions between grids of different spacing handled |
| G2 | slab bars found by `grupo` = slab handle; old files (grupo 1) get nothing, and `GenerarPesoPropio` stops on a Null slab | geometric membership when no bar matches the handle |
| G3 | reader: v5 slab lines without a Sector column are misread (corners shifted) | layout taken from the `lSlabs` header; missing `alivianado` = 1 |

Totals measured (Gambas formula vs exact g x area): `2 losas` / `10 losas`
(edge beams) -5 %; a slab whose border bars are slab bars +(n+1)/n (+12.5 % for
8 x 8 cells). Fixed mode matches g x area to round-off on every project in
`Estru3D proyects` that has slab loads (2 losas, 10 losas, UNNE, Kevin 4 - 1 PISO,
test-crear elemento plano 5x3).

Lightening (`alivianado`) is the average factor over the whole slab (the
author's practice): the total weight to beams and columns is right; a real
slab is solid at the perimeter and lighter in the middle. Missing or
meaningless values (<= 0, > 1) count as solid in fixed mode.

## Beam and slab design (not in Gambas)

`e3d design <file>` and the report's "Dimensionado (CIRSOC 201)" section
(`crates/e3d-design`). Gambas only listed extreme forces of the last state
(`formDimVigas`, `formDimLosas`); here:
- design combinations built from the simple states (states 1, 2 = D; 3 and
  unknown = L; "viento" = W, "sismo" = E): 1.4D, 1.2D+1.6L, 1.2D+1.6L±0.8W,
  1.2D±1.6W+1.0L, 0.9D±1.6W, 1.2D±1.0E+1.0L, 0.9D±1.0E; service D+L;
  solved as extra load states (101.., 201..);
- beams: `lBeams` (or chains of beam bars) cut into spans at columns and
  supports; M−/M+/M− and V envelopes; As top/bottom, stirrups; immediate
  elastic deflection, gross section, relative to the span's supports;
- slabs: grillage bar force / strip width (2 x tributary width) per
  direction; supports = first and last fifth of the span; As per metre,
  shear check without stirrups; deflection relative to the corners.
Checked against the two-span continuous beam (−qL²/8, 9qL²/128, 3/8 and
5/8 qL, qL⁴/185EI).

## Slabs as finite elements against the grillage (not in Gambas)

`e3d fem <file>`: three models with the same nodes, beams, columns and loads
(`Model::comparison_loads`: slab self-weight d·ρ·alivianado per area, g, p),
service D + L:
1. the grillage of the file (Gambas generator: slab bars b = half the
   spacing, torsion = polar Ip, slab edges hinged at the beams);
2. Hambly's grillage on the same grid (I = b t³/12, J = b t³/6, b = strip
   width, no edge hinges);
3. MITC4 shell elements on the same nodes (`e3d_solver::plates`; validated
   against Timoshenko: simply supported and clamped square plates, w and
   M within 1-5 %).
Regular grids (2 losas, 10 losas): Hambly ≈ FEM within 0-5 % (slab M+),
4-7 % (beam M); the file's grillage gives beam M+ +11..15 %, beam M−
+21 % (conservative), slab deflection about twice, and no slab edge
moments (hinges). Irregular slabs (UNNE, Paraguay) need triangles at grid
transitions (degenerate MITC4: stiff, poor stresses): their slab moments
are not reliable until slabs get their own quad mesh.

Every slab model is available on real projects (the file always keeps the
grillage; the others are built at calculation time):
- `e3d calc|report|design|solvers <file> --slabs archivo|hambly|mef`
- app: Calcular → Modelo de losas (archivo / Hambly / elementos finitos),
  and "Comparar modelos de losa (informe)" for the three side by side.
In FEM the loads of the slab bars (any state, any type except temperature)
go to their end nodes by the lever rule, so totals are kept; the report
lists plate forces (mx, my, mxy, qx, qy) and the colour map shows mX, mZ,
mXZ, qX, qZ per metre.

Own mesh (`Model::mesh_slabs`, used by `--slabs mef`, the app and `e3d fem`):
every floor of horizontal slabs along X/Z gets one set of grid lines (slab
edges, beam/column nodes, grillage lines; hard lines closer than 1/10 of
the grid spacing are merged and their nodes moved), so neighbouring slabs
on different grids share edge nodes with quads only; beams are split at the
mesh nodes; slab-bar loads and loads of removed nodes go to the plate under
them (bilinear). Regular grids give the grillage's own mesh (same results).
UNNE: 390 quads, aspect 1.0, nodes moved ≤ 13 mm.
Slabs not on such a floor (a skewed side, stair flights, vertical shaft
walls, rotated wings) get their own mesh in their plane
(`Model::mesh_general`): rows along a pair of parallel sides, columns
through neighbour mesh nodes, beams and the own grillage (leaning grillage
lines of a skewed slab clustered into one column), triangles only where a
row ends on a skewed side; sides already meshed by a neighbour keep its
nodes (no hanging nodes: checked on every project). Paraguay (Py 940 V2):
10 769 elements, 170 triangles (was 689), worst aspect 13 (was 142).
Found on the way, both fixed:
- tributary-area loads (`e3d loads`, `comparison_loads`) used the
  parallelogram of three corners as the slab outline, so slabs with a
  skewed side lost the strip along it (Paraguay: 15 slabs, 12–20 % of their
  area, 26.7 m² in all); the outline is now the four corners;
- a slab bar claimed by two overlapping slabs (Kevin 4) moved its loads to
  the plates once per slab (+26 % of state 1); now once.
Slab design from plates: Wood–Armer moments (mxy included), bottom over the
whole slab, top over each half. App: with plates the calculation model is
drawn (read only) with mX/mZ/mXZ/qX/qZ per metre; grillage maps per metre.
