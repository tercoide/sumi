# sumi-designer
BIM: sumi-designer, ported from Gambas (the Gambas program was retired on 2026-12-01; its reference outputs are in
`../target/gambas-check`, the base project it built as `base-gambas.designer-proj`). The port's
plan, decisions and progress are in `../docs/port-notes/rust-port.md`.

| Crate | What |
|---|---|
| `sumi-app` | `sumi-designer`, the window (egui + wgpu) |

It uses the suite's shared crates in `../shared` (`sumi-file`, `sumi-geom`, `sumi-i18n`). From `~/sumi`:

```sh
cargo run --release -p sumi-app -- ~/hotel/016-hbh-ros-canerias.designer-proj
#   --plan N (the N-th floor's plan), --view top|front|back|left|right|iso, --mode shaded|wireframe|xray, --en / --es
cargo test --workspace --release      # the whole suite; the real projects in ~/hotel etc. are tested when present
tools/shot.sh out.png 10 -- <app args>   # screenshot under Xvfb (software Vulkan), no GPU needed
tools/drive.sh "focus; move 700 450; click; key Escape; shot out.png" -- <app args>   # drive the window (tools/xdrive.py)
```

Using it: the views bar has 3D and one button per floor (its plan). In 3D: left drag orbits, right or middle drag
pans, the wheel moves the camera toward the cursor and back, as a zoom at the cursor in 2D CAD (0.2 m a notch, so it goes
through walls; Shift 0.8 m); W / S do the same held, A / D move sideways (3 m/s, Shift faster). In a plan the wheel zooms; any drag pans. Click selects (Shift adds), Delete deletes, Ctrl+Z / Ctrl+Y undo
and redo, Ctrl+S saves, Esc ends a tool. Drawing tools (wall, column, beam, slab) work in the plans, as in Gambas;
Move works anywhere. The left panel switches parts and storeys; the right one has the tools and the selected
element's data, editable (Apply = one undo step).

Errors (`src/errors.rs`, over `shared/sumi-report`): the log is in `~/.config/sumi-designer/logs` (`sumi-designer-rs-<date>.log`,
the last 7 days; the level in Settings › Reports). A panic saves the open design to `recovery/` (offered at the next start)
and its report to `reports/`, and shows it (copy, save, or a new issue at the Issues page set in Settings).
`SUMI_CRASH_TEST=1` tries it.
