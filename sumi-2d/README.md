# sumi-2d
2D CAD: the port of GambasCAD (`~/GambasCAD`, frozen as the reference until this one matches it). The plan,
decisions and progress are in `../docs/port-notes/sumi-2d.md`.

| Crate | What |
|---|---|
| `crates/s2d-core` | The drawing: entities, tables, settings, geometry, commands and undo |
| `crates/s2d-dxf` | DXF and `.gcd` reading and writing, imports |
| `crates/s2d-render` | Drawing on the GPU (wgpu) |
| `crates/s2d-app` | `sumi-2d`, the window (egui + wgpu) |

From `~/sumi`:

```sh
cargo run --release -p s2d-app -- drawing.dxf      # or a GambasCAD .gcd; --window x0 y0 x1 y1, --sheet NAME
cargo test -p s2d-core -p s2d-dxf
```
