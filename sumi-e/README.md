# sumi-e
3D design and renders: the port of the Gambas sumi-e (`~/sumi-e`, frozen as the reference until this one matches
it). The plan, decisions and progress are in `../docs/port-notes/sumi-e.md`.

| Crate | What |
|---|---|
| `crates/se-core` | sumi-e's own parts of a design: scenes (placements, lights, saved cameras, billboards, sounds), environments, the sound mix and sprites |

The project file itself (`.sumi-proj`, sumi-e's version line 30) is read and written by the shared
`sumi_file::sumie`. From `~/sumi`:

```sh
cargo test -p sumi-file -p se-core
```
