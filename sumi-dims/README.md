# sumi-dims

Rebar and joints for the sumi suite: takes what sumi-struct3d calculated and details it under the rules of a country.
Plan, decisions and what is left: `docs/PLAN.md`.

| Crate | What |
|---|---|
| `dims-core` | `code` (a country's rules as a JSON-serialisable set; Argentina built in), `rebar` (development, laps, hooks, bar and stirrup selection, beam-span, slab and column detail), `joints` (bolts, fillet welds, single-plate shear connection), `steel` (solves the strength combinations of a model and designs a shear tab (simple ends) or an extended end plate (rigid ends) at each steel beam end and a base plate under each column), `dxf` + `draw` (the results as a DXF sheet, 1:1 in mm: beam elevations and sections, shear tabs, end plates, base plates), `bridge` (from `e3d-design`'s results to the detail of each beam span) |
| `dims-app` | the window (`sumi-dims`, egui): open a model (or drop it on the window), pick the code set, tabs for beams (elevation), slabs (plan), columns (section), joints, the bar schedule and the notes; export the DXF sheet and the schedule CSV; the calculation runs in a thread |
| (project file) | `.dims-proj`: the model's path, the code set and the options; `dims project <model> -o x.dims-proj`, and any command or the window takes it in place of the model |
| (revision history) | `dims revise x.dims-proj -m "comment"` keeps a summary of the dimensioning (model file hash, rule set, settings, each item's section and bars, steel weight) inside the `.dims-proj`; `dims history x.dims-proj` lists the revisions and what changed between them; the window's History tab does the same and says when a new revision is due |
| `dims-i18n` | translations: English source strings, Spanish table; Spanish by default, `SUMI_LANG=en` for English |
| `dims-cli` | `dims codes / code <id> / rebar <file> / joints <file> / dxf <file> -o out.dxf / tab <Vu kN>` |

```sh
cargo run --release -p dims-cli -- rebar sumi-struct3d/Examples/test-APP93.ce5
cargo run --release -p dims-cli -- joints sumi-dims/Examples/portico-acero.std   # steel frame
cargo run --release -p dims-cli -- tab 120 --web 6          # shear tab for Vu = 120 kN
cargo run --release -p dims-app -- sumi-dims/Examples/portico-acero.std   # the window
cargo test --release -p dims-core
```

**Verification status of the code figures** (`docs/PLAN.md` has the detail): checked against the published texts of CIRSOC 301-2005 (steel) and
CIRSOC 201-2005 (chapters 7 and 12) and corrected where they differed from the ACI / AISC figures. Still unchecked: F-24's Fy and Fu, FEXX = 480
(CIRSOC 304), the base-plate and end-plate models, and the fillet-weld φ = 0,60 as printed in Tabla J.2.5.
