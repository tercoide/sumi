# sumi
Suite de CAD/BIM

The sumi suite in Rust, starting with **sumi-designer** (the Gambas program in `../sumi-designer`, whose
`.hidden/plans/rust-port.md` has the plan and the progress). Linux, Windows and macOS.

| Crate | What |
|---|---|
| `sumi-file` | Projects: `.designer-proj`, `.designer-projz` (gzip), `.designer-projx` (package), `.sumi-proj`, `.gcd`; upgrades; the BIM elements' data classes (version 48 `"data"`, or the old `fparam`/`iparam`/`sparam`) |
| `sumi-geom` | The mesh of every element from its data, picking |
| `sumi-i18n` | Spanish by default, English (`SUMI_LANG=en`) |
| `sumi-app` | `sumi-designer`, the window (egui + wgpu) |
| `sumi-cli` | `sumi info <project>`, `sumi convert <in> <out>` |
| `sumi-struct3d/` | Structures: the Rust port of estru3D (its own cargo workspace; see its README) |

```sh
cargo run --release -p sumi-app -- ~/hotel/016-hbh-ros-canerias.designer-proj
#   --plan N (the N-th floor's plan), --view top|front|back|left|right|iso, --mode shaded|wireframe|xray, --en / --es
cargo test --workspace --release      # the real projects in ~/hotel etc. are tested when present
tools/shot.sh out.png 10 -- <app args>   # screenshot under Xvfb (software Vulkan), no GPU needed
tools/drive.sh "focus; move 700 450; click; key Escape; shot out.png" -- <app args>   # drive the window (tools/xdrive.py)
```

Using it: the views bar has 3D and one button per floor (its plan). In 3D: left drag orbits, right or middle drag
pans, the wheel zooms. In a plan any drag pans. Click selects (Shift adds), Delete deletes, Ctrl+Z / Ctrl+Y undo
and redo, Ctrl+S saves, Esc ends a tool. Drawing tools (wall, column, beam, slab) work in the plans, as in Gambas;
Move works anywhere. The left panel switches parts and storeys; the right one has the tools and the selected
element's data, editable (Apply = one undo step).
