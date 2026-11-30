# sumi-struct3d

Structural analysis for the sumi suite: the Rust port of estru3D (Gambas, `~/estru3d`), improved. Gambas is
the reference: the port runs with Gambas' errors fixed by default, `--gambas-compat` reproduces Gambas
(see `docs/COMPARISON.md`).

| Crate | What |
|---|---|
| `e3d-core` | The model, `.ce5` read/write, load generation, slabs as plates (own mesh) |
| `e3d-solver` | Stiffness method: band (Gambas), Gauss, sparse LDLᵀ (default), PCG; MITC4 shells |
| `e3d-design` | CIRSOC 201: combinations, beam and slab reinforcement, deflections; slab model comparison |
| `e3d-report` | HTML / CSV reports |
| `e3d-mesh` | Solid model, STL / OBJ / GLB export |
| `e3d-i18n` | Spanish by default, English (`ESTRU3D_LANG=en`) |
| `e3d-app` | `estru3d`, the window (egui): modeler, results, colour maps |
| `e3d-cli` | `e3d info / calc / report / loads / design / fem / solvers <file.ce5>` |

From `~/sumi` (the suite workspace):

```sh
cargo run --release -p e3d-app -- sumi-struct3d/Examples/test-APP93.ce5
cargo run --release -p e3d-cli -- fem sumi-struct3d/Examples/test-APP93.ce5     # grillage vs Hambly vs FEM
cargo test --release -p e3d-core -p e3d-solver -p e3d-design -p e3d-mesh -p e3d-report
```

`Examples/` and `data/materiales.estru3d-lib` are copies of the Gambas tree's samples and material library.
