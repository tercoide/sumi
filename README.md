# sumi
Suite de CAD/BIM

The sumi suite in Rust: one folder per program, plus the code they share. Linux, Windows and macOS.
One cargo workspace: `cargo build --workspace` and `cargo test --workspace --release` from here cover every program.

| Folder | What |
|---|---|
| `shared/` | Code for every program: `sumi-file` (projects: `.designer-proj`, `.designer-projz`, `.designer-projx`, `.sumi-proj`, `.gcd`; upgrades; the BIM elements' data classes), `sumi-geom` (the mesh of every element from its data, picking), `sumi-ifc` (IFC import: IFC4.3, IFC4 and IFC2x3 from Revit, ArchiCAD, Allplan..., extrusions or triangles: storeys, walls with their openings and finish layers (curved ones along their chords), slabs of any outline, flat or sloped, with their floor types, columns and beams with their sections, rooms from the spaces; the rest as meshes in their colours, half-space cuts made; Open… takes `.ifc`; and IFC4 or IFC4.3 export: storeys, walls with their layers, openings, doors and windows, slabs with their holes and floor coverings, columns and beams with their profiles, rooms as spaces, the rest as triangles in their colours, the common property sets (`Pset_WallCommon`...) and base quantities (`Qto_...`) and a `sumi-designer` set with each element's own data, GlobalIds kept), `sumi-i18n` (Spanish by default, English with `SUMI_LANG=en`), `sumi-cli` (`sumi info <project>`, `sumi convert <in> <out>`, `sumi import-ifc <in.ifc> <out>`, `sumi export-ifc <project> <out.ifc> [--ifc4x3]`), `sumi-report` (the log and the error reports with crash recovery, as the Gambas programs' AppLog and ErrorReport) |
| `shared/sumi-launcher/` | The launcher: lists the programs and opens each one's latest build (`cargo run --release -p sumi-launcher`); see its README |
| `sumi-designer/` | BIM (ported from the Gambas sumi-designer, retired 2026-12-01); see its README |
| `sumi-struct3d/` | Structures (port of estru3D, `~/estru3d`); see its README |
| `sumi-dims/` | Rebar and joints from sumi-struct3d's results by the rules of a country (code sets; Argentina first); see its README |
| `sumi-2d/` | 2D CAD (port of GambasCAD, `~/GambasCAD`, frozen as the reference); see its README |
| `sumi-e/` | 3D design and renders, being ported from the Gambas sumi-e (`~/sumi-e`, frozen as the reference); see its README |
| `sumi-contract/` | Paperwork web program (TypeScript, Node, React): tasks, budget, contractors, progress, payments; see its README (was `~/sumi-contract-web`) |
| `sumi-viewer/` | The design viewer on the web (TypeScript, three.js, read-only, BCF notes); served by sumi-contract at `/viewer/` (was `~/sumi-designer-viewer`) |
| `docs/port-notes/` | The ports' plans, decisions and progress (from the Gambas tree's `.hidden/plans`) |
| `tools/` | Scripts: screenshots and driving the window under Xvfb, tables generated from the Gambas sources |
