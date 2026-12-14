# `.struc3d-proj` — sumi-struct3d project format (design)

Status: **phases 1 to 6 implemented** (file layer, `.ce5` conversion, CLI; materials in the open project with their tab; see *Plan*). The rest is design. Replaces `.ce5` as the format sumi-struct3d saves. `.ce5` stays readable for good.

## Why

`.ce5` is the Gambas estru3D format: tab-separated lines, created for what Gambas needed. Working on the STAAD import showed what it cannot hold:

| Problem | Today |
|---|---|
| Materials | the file stores only a **name**; E, G, density live in `materiales.estru3d-lib`. A material that is not in the library silently becomes "Unitario" (E = 1) |
| Plates / shells | `Model.plates` exists but is **not written** |
| Load states | fixed 10 states + 10 combinations, unnamed combinations |
| Sections | a flat table; the profile (IPE 200...) is lost, only its numbers stay |
| Units | per file, but nothing asks the user on import; E went through library units (kilo/cm²) |
| Unknown data | any line the reader does not know is dropped |
| Integrity | written in place, no version number to upgrade from |

## Conventions shared with the suite (`shared/sumi-file`)

- One JSON object. `"format": "struc3d"`, `"version": N` (integer, starts at 1).
- Files: `.struc3d-proj` (plain JSON, UTF-8, indented), `.struc3d-projz` (gzip, recognised by its first bytes whatever the name). A package (`-projx`) is not needed yet: nothing external is referenced.
- Written to `<name>.part` then renamed, so a reader never sees half a file.
- **Nothing is lost**: every object keeps the fields the reader does not know (`extra`), so an older program round-trips a newer file's data.
- Opening a file with a newer `version` works with a warning (`LoadedIsNewer`).
- `upgrade(map, version)` converts older JSON step by step, before it becomes a `Model`.
- Empty strings may come as `null` (Gambas heritage); reading accepts both.

## Units

Decided with the author: **each file has its working units, chosen by the user** (as estru3D's "Información básica del proyecto" form, `formInfo`, with its length / force / angle lists). Every number in the file is in them, materials included (E, G, fy in force/length², density in force/length³), and the header says which they are:

```json
"units": { "length": "m", "force": "kN", "angle": "rad" }
```

Names accepted: length `m | cm | in | ft`, force `kgf | tf | lbf | kN`, angle `rad | deg` (the `metr cent inch feet` / `kilo tons pndf knwt` of `.ce5` map 1:1).

**The units form opens on every import** (`Importar STAAD…`, and any later importer: DXF, IFC...). It shows:

1. what the file declares (`UNIT METER KN` for STAAD), or an orange warning when it declares nothing, which then must be chosen by the user (a file read with the wrong units is the worst silent error here);
2. the units of the file's numbers, editable (the choice replaces the file's first `UNIT`);
3. the working units of the new project (defaults to the open project's or m / kN), with a line such as "1 CM of the file = 0.01 m of the model".

The importer converts every number to the working units (coordinates, sections, loads, moments); the solver then uses them like any other project. Implemented for STAAD (`staad::ImportOptions`, `e3d --file-units METER,KN --work-units cent,tons`).

Changing the units of an open project later (the same form, in the project information) is a **conversion** of all values, never a relabel. Not done yet.

Fixed on the way: `UnitFactors::from_units` gave a wrong E for `cent` with any force other than kilo, and for `inch` / `feet` (10^4 too small). With the fix the same structure gives the same displacements in m/kN, cm/tf, in/lbf and ft/kgf.

## Layout

```json
{
  "format": "struc3d",
  "version": 1,
  "info": { "description": "Gaucho - predimensionado", "created": "2026-12-14T11:00:00Z",
            "modified": "...", "app": "sumi-struct3d 0.x", "source": "staad:estructura.std" },
  "units":   { "length": "m", "force": "kN", "angle": "rad" },
  "structure": { "type": "space-frame" },
  "materials": [ ... ],
  "sections":  [ ... ],
  "nodes":     [ ... ],
  "bars":      [ ... ],
  "plates":    [ ... ],
  "slabs": [], "walls": [], "beams": [], "columns": [],
  "groups": [], "sectors": [],
  "loadCases":    [ ... ],
  "combinations": [ ... ],
  "train": { ... },
  "settings": { ... }
}
```

`structure.type`: `plane-truss` | `space-truss` | `plane-frame` | `space-frame` (= the `Type` 1..4 of `.ce5`).

### Ids

Every element has a string `id`, unique inside its list (nodes `"12"`, bars `"M12"`, as the importer makes them). References are by id, never by position, so deleting an item never shifts the others. `.ce5` handles map 1:1 to ids.

### materials — the self-contained part

```json
{ "id": "hormigon", "name": "HORMIGON", "kind": "concrete",
  "E": 2.35e7, "G": 9.79e6, "nu": 0.2, "fy": 0, "density": 25.0, "alpha": 1e-5,
  "origin": "staad" }
```

- Lives **in the file**. The library `materiales.estru3d-lib` becomes a list of *templates* to copy from; a project never depends on it.
- `kind`: `concrete | steel | wood | other` (drives which design check applies, replacing today's guessing by name).
- `G` is stored (not derived) so a file can say what it means; if missing it is `E / (2 (1 + nu))`.
- `origin`: `library | staad | user` (information only).
- A bar, plate, slab or wall points to a material by `id`.

### sections

```json
{ "id": "R0.20x0.30", "name": "R0.20x0.30", "kind": "rect",
  "dims": { "b": 0.20, "h": 0.30 },
  "A": 0.06, "Ip": 0.00054, "Iy": 0.0002, "Iz": 0.00045, "Wp": 0.0, "Wy": 0.0, "Wz": 0.0 }

{ "id": "ipe200", "name": "IPE 200", "kind": "profile",
  "profile": { "series": "IPE", "name": "IPE 200", "replaced": false },
  "dims": { "h": 0.2, "b": 0.1 }, "A": 0.00285, "Ip": 7e-8, "Iy": 1.42e-6, "Iz": 1.94e-5 }
```

- `kind`: `rect | circle | profile | general`. `rect`/`circle` keep their dimensions so the editor can change them and recompute; `general` has only the numbers.
- `profile` carries the series and name, and `"replaced": true` when STAAD asked for a section that was not in the tables and the importer chose the nearest one (the warning stays visible in the UI).
- **All numbers are stored**, even for `rect`: the file is correct without the program recomputing anything.
- Axes: `Iz` is the strong axis (bending in local y), local y is "up" for horizontal bars, as in the solver and in STAAD.
- Replaces `Shape` lines; the "unitaria" section is just a normal section with id `"unit"`, not a hidden default.

### nodes

```json
{ "id": "1", "x": 1.43, "y": 0.0, "z": -5.1,
  "support": { "dx": true, "dy": true, "dz": true, "rx": true, "ry": true, "rz": true } }
```

`support` absent = free. Later: spring values (`"kx": 1e5`) where a DOF is not `true`/`false` but a number (STAAD `KFY`); a reader that does not know springs keeps them in `extra`.
Nodal loads are not inside the node: see *loads*.

### bars

```json
{ "id": "M25", "ni": "2", "nf": "10", "material": "hormigon", "section": "R0.20x0.30",
  "releases": { "start": ["rz"], "end": [] }, "angle": 0.0, "group": "0",
  "kind": "beam" }
```

- `releases` lists the released DOFs at each end (`rx ry rz` = rotations). Today's 0/1/2/3/4 integer is read as: 1 start, 2 end, 3 both, 4 = *tensor* (`"axial": "tension-only"`, kept as a separate field).
- `angle` is the roll angle (STAAD `BETA`), in radians. Replaces the "swap section" trick of the importer.
- `kind`: `column | beam | slab | ...` (the `tipo` of `.ce5`).
- `group`, `sector`, `axis`, `inverted`, `posx`, `posz` as in `.ce5` (only if non-default).

### plates

```json
{ "id": "P1", "nodes": ["37","38","40","39"], "thickness": 0.15, "material": "hormigon", "slab": "" }
```

3 or 4 nodes in perimeter order (a triangle has 3 ids; no repeated last node). Loads like bars. This is the field that `.ce5` could not store.

### loadCases and loads

States are no longer positions 1..10. A **load case** is a named object; loads point to it.

```json
"loadCases": [
  { "id": "L1", "name": "PERMANENTE", "type": "dead",  "selfWeight": [0, -1, 0] },
  { "id": "L2", "name": "USO",        "type": "live" } ],
"loads": [
  { "case": "L1", "on": "bar",  "ref": "M25", "kind": "uniform",  "global": true,  "q": [0, -4.35, 0] },
  { "case": "L1", "on": "bar",  "ref": "M30", "kind": "partial",  "global": true,  "q": [0, -2, 0], "a": 1.0, "b": 2.0 },
  { "case": "L2", "on": "bar",  "ref": "M31", "kind": "point",    "global": false, "q": [0, -10, 0], "a": 1.5 },
  { "case": "L1", "on": "node", "ref": "2",   "f": [5, 0, 0], "m": [0, 0, 0] },
  { "case": "L1", "on": "plate","ref": "P1",  "q": [0, -3, 0] } ]
```

- `selfWeight` is a direction vector times the factor; the program generates the loads (replaces the "state 1 = self weight" convention, and the 22-kind loads the importer writes).
- Bar load `kind`: `point | uniform | partial | triangular | temperature | ...` with `global` instead of "+20". The solver's numeric kinds are an internal detail.
- A flat `loads` list (not nested in bars) keeps one case's loads together and makes "delete case" trivial.
- `type` (dead, live, wind, snow, seismic, other) feeds the standard's combinations later.

```json
"combinations": [
  { "id": "C3", "name": "MAYORADA", "terms": [ {"case":"L1","f":1.35}, {"case":"L2","f":1.5} ] } ]
```

Combinations are unlimited and named (today they are 10 rows of a matrix with no names).

### Everything else of `.ce5` (kept, same meaning)

`slabs`, `walls`, `beams`, `columns` (lists as now, with `material`/`section` ids), `groups`, `sectors`, `train` (moving load), `settings` (design options, last calculation options). Anything not listed lands in the object's `extra`.

## Reading old files

`.ce5` (v5 and v6) is read by the existing `ce5.rs` into `Model` and then **converted**:

1. `Model` gets the materials it uses copied out of the library (by the same `resolve` rules), so the first save makes the file self-contained.
2. Units: the `.ce5` units are kept (they map to the new names), nothing is converted.
3. States 1..10 become cases `S1..S10` named by `nStateNN`; combination rows become combinations.
4. Sections keep their numbers; `G-Rectangular` becomes `rect` with `b = a`, `h = b` of the old shape.

Writing `.ce5` stays available as **Export for Gambas estru3D**, with a warning listing what it cannot carry (plates, materials, springs, more than 10 cases...).

## Where the code goes

- `e3d-core::project` — `serde`, `serde_json`, `flate2` added to `e3d-core` (it has no dependencies today). `Project { model, materials: Vec<Material>, ... }` is the in-memory form; `Model` keeps working as it does, which keeps `e3d-solver`, `e3d-design`, `e3d-report` unchanged in phase 1.
- Not in `shared/sumi-file`: that crate is the designer's project. A later `sumi-designer` ↔ struct3d link would pass the structure through this format.
- `e3d-core::staad` returns a `Project` instead of `Loaded` + library side effects.

## Plan

1. **File layer — done** (`e3d-core::project`, tests `project::tests` and `e3d-solver/tests/project_format.rs`): `project.rs` with read, write, upgrade framework, `extra` preservation; `.ce5` → project conversion. Tests: every file in `Examples/` converts, saves, reads again and solves to the same results as the `.ce5` (the existing Gambas comparison stays the reference); plain and gzip; a hand-edited file with unknown fields round-trips.
2. **Materials in the project — done**: `Doc` owns the material list instead of the global library; material editor in the app with "add from library"; STAAD import stops touching the library.
3. **App — done**: Open takes `.struc3d-proj[z]`, `.ce5` and `.std` (STAAD asks its units first); Save and Save as always write the project (a document that came from a `.ce5` or `.std` asks for a project name, suggested from the old one, and the `.ce5` is never overwritten); **File → Export for Gambas (.ce5)…** lists what the `.ce5` cannot carry (plates, materials not in the library, sections with the same name, data this version does not use) and asks before writing; exporting does not change the project's path or unsaved state.
4. **Plates — done**: *Plates* tab (add with 3 or 4 node handles, thickness, material, pressure of the current load state, delete); the core keeps plates consistent when nodes are renamed or removed; STAAD import brings `ELEMENT INCIDENCES SHELL`, `ELEMENT PROPERTY … THICKNESS`, `ELEMENT LOAD … PR GX/GY/GZ` and the self weight of plates. Not yet: drawing plates with the mouse (Slab tool still makes grillages), per-element property tables other than thickness.
5. **Load cases — done**: the model has `n_cases()` named cases (at least 10, no upper limit in the file; the app edits the number in the Project tab) and a square combination matrix; combination row `r` is the state `n_cases + 1 + r`, generated by the solver. The project saves `S1..Sn` and `C1..Cn`; STAAD imports every `LOAD` and `LOAD COMB`. A `.ce5` still holds 10: exporting more lists the loss. Combinations are still positional rows without names, and states remain numbers (a case is not yet an id).
6. **Sections as profiles — done**: `e3d-core::profiles` owns the tables (`data/perfiles/`: IPE, HEA, HEB, HEM, IPN, UPN) and builds a section in the model's length unit; the *Sections* tab has a family/profile picker ("Add profile") and a per-row ≈ button that replaces a section by the nearest table profile (area and depth); STAAD `TABLE ST` uses the same module. Not yet: the other tables of `~/estru3d/Librerias` (L, LD, T, circular, square), and a section that remembers which profile it came from.

Phases 1–3 are enough to fix the STAAD material problem. 4–6 each stand alone.

### What phase 1 does differently from the sketch above

- Section numbers are named as in `.ce5`: `A, Ip, Iy, Iz, Wp, Wy, Wz`. `rect` has `dims {b, h}` (width local z, depth local y); every other section is `kind: "general"` with its `.ce5` type in `shape` and its raw `a..f` in `dims` (`profile` is phase 6).
- Bar loads keep the solver's numeric `kind` (`22` = global uniform) and `q [px,py,pz]`, `a`, `b`, `c`; named kinds come with phase 5.
- Load cases are the ten positional states `S1..S10` (a load with state 0, which Gambas files carry, is case `S0`); combinations `C1..C10` are the rows of the matrix, with no names yet. States above 10 (generated combinations) are not saved, as in `.ce5`.
- Releases are lists of DOFs per end (`["rz"]` in a plane frame, `["ry","rz"]` in a space frame); the solver still has one hinge flag per end. `"tensor": true` is code 4, an unknown code is kept in `releaseCode`.
- Unknown fields are kept at top level and in every list item (`extra`), and written back.
- Materials: the file holds the ones the model uses, in the file's units; in memory they stay in library units and are converted with `UnitFactors`. `Project::library()` is what the solver gets.
- Plates are written and read (a triangle has three nodes in the file).
- `e3d roundtrip <in> <out.struc3d-proj[z]>` converts from `.ce5`, `.std` (STAAD materials end up in the file) or another project; every command reads `.struc3d-proj[z]`. The app does not open or save it yet (phase 3).

### Phase 2 in the app

- `Doc` owns `materials` (library units) and undo/redo restore them with the model. Everything that calculates (solver, design, report, self-weight, slab comparison, the modeler's pickers) uses `Doc::library()`; the global `materiales.estru3d-lib` is only the list of templates for **Materials → From the library**.
- Opening a `.ce5` copies the materials its bars, slabs and walls name out of the library. A new project starts with the library's materials.
- STAAD import works on a copy of the library: the global one is never changed; the file's materials (HORMIGON...) go into the new project.
- **Materials** tab: name (renaming updates every user), E, G, fy, density in the project's units, add from library, new, delete (only if unused).
- Save defaults to `.struc3d-proj`; saving a `.ce5` names the materials it will not find again.

## Not decided

- Whether phase 5 (cases) rides with the first release or follows it (it touches the solver's state loop).
- Spring supports and tension-only bars: format reserves the fields, the solver does not use them yet.
