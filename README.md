# sumi
Suite de CAD/BIM

The sumi suite in Rust: one folder per program, plus the code they share. Linux, Windows and macOS.
One cargo workspace: `cargo build --workspace` and `cargo test --workspace --release` from here cover every program.

| Folder | What |
|---|---|
| `shared/` | Code for every program: `sumi-file` (projects: `.designer-proj`, `.designer-projz`, `.designer-projx`, `.sumi-proj`, `.gcd`; upgrades; the BIM elements' data classes), `sumi-geom` (the mesh of every element from its data, picking), `sumi-i18n` (Spanish by default, English with `SUMI_LANG=en`), `sumi-cli` (`sumi info <project>`, `sumi convert <in> <out>`), `sumi-report` (the log and the error reports with crash recovery, as the Gambas programs' AppLog and ErrorReport) |
| `sumi-designer/` | BIM (ported from the Gambas sumi-designer, retired 2026-12-01); see its README |
| `sumi-struct3d/` | Structures (port of estru3D, `~/estru3d`); see its README |
| `sumi-2d/` | 2D CAD (port of GambasCAD, `~/GambasCAD`, frozen as the reference); see its README |
| `sumi-e/` | 3D CAD; still to port from Gambas (`~/sumi-e`) |
| `sumi-contract/` | Still to port |
| `docs/port-notes/` | The ports' plans, decisions and progress (from the Gambas tree's `.hidden/plans`) |
| `tools/` | Scripts: screenshots and driving the window under Xvfb, tables generated from the Gambas sources |
