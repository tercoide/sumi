# Slabs as FEM plates, handed to the solver directly (Rust suite only)

Decided with the user 2026-11-28: sumi-designer (Rust) stops building bar grillages for slabs. It builds
sumi-struct3d's `e3d_core::Model` in memory: members as bars, slabs (and stair flights, and later shear walls) as plate
regions that the solver's mesher turns into MITC4 shells. No `.ce5` is needed between them (one can still be written
from the model). The Gambas sumi-designer keeps its grillage and its `.ce5` export as they are.

## What exists
- `~/sumi/sumi-struct3d` (Estru3D's Rust port, its own cargo workspace): `e3d_core::Model` with `plates: Vec<Plate>`
  (4 nodes, thickness, material, slab handle, `PlateLoad` area loads per state); `e3d_solver::plates` MITC4;
  `Model::mesh_slabs` (mesh.rs) meshes axis-aligned floors with shared lines, `mesh_general` the others.
- Limits found there: the mesher takes its lines, spacing and loads from the slab bars of a grillage; it meshes a
  slab's whole rectangle (holes are lost); supports have no springs (`ClsApoyo` springs always 0); shear walls are
  not plates.
- In sumi-designer (Rust), from the grillage port started 2026-11-28 (`sumi-app/src/analytical.rs`, not committed):
  nodes, members split at the nodes on their axis, footings' restraints and springs, self weight, footing weights,
  wall loads on beams and slabs (`wall_weight`), floor weights per floor type, stair plates (`Plate`, landing parts in
  `sumi_geom::stairs::Piece::Landing`), shear-wall grids, slab holes for the calculation
  (`Holes::of_slab_calc`, lift shafts out to their walls' axes). These carry over; the slab grid, rim bars, net
  shares and stitching of slab bars go.

## Stages
1. **Solver: regions.** `e3d_core::Region { outline: Vec<[f64;3]> (planar), holes: Vec<Vec<[f64;3]>>, thickness,
   material, slab handle, loads: Vec<PlateLoad> (area loads per state), spacing }` and `Model::mesh_regions`: per floor,
   lines through region corners, hole corners and the floor's nodes (beams, columns, walls: hard), soft lines every
   `spacing`; cells inside a hole are skipped; beams on the floor split at the new nodes; inclined or skewed regions by
   `mesh_general`. Tests: a slab with a duct hole keeps the hole's area out and the total load = q x net area.
2. **Solver: springs.** Support springs (kN/m, kN.m/rad) in `Support` and in the stiffness assembly (the footings on
   soil and strip footings need them); written as the `Spring` records Gambas' export already writes.
3. **Designer: the model.** `sumi-app/src/structural.rs` builds `e3d_core::Model`: nodes (NODEs and members' ends),
   columns and beams split at nodes on their axis, sections and materials (E, G, fy, density), supports and springs,
   slab regions with their holes and loads (state 1 self weight x lightened, 2 the floor's weight or g, 3 the
   destination's p), stair flights and landings as regions (steps and finishes in 2, live in 3), wall loads (state 2)
   as line loads on beams or onto the plates below, footing weights. sumi-struct3d's crates join as path dependencies.
4. **Designer: run and see.** Calculate from the Building tab (or Cmd/assistant): mesh, solve, results back in the
   view (deflections, plate moments, member forces) and the report; Write .ce5 for the old Estru3D.
5. **Shear walls as plates** (vertical regions with their openings) once stages 1-4 work for slabs.
6. Checks: a single slab on four beams against the plate tables; the base project and the hotel: the total load per
   state equal to what the grillage export carried (Gambas' `.ce5` in `~/sumi/target/gambas-check`), and deflections in
   the same range as Estru3D's grillage with Hambly's properties.

## Progress
- 2026-11-29, **stage 1 done** (commit in ~/sumi, `e3d_core::regions`, as designed below; inclined and vertical regions
  still reported as skipped). Tests in e3d-core (hole, conforming neighbours, skewed side, beams split, columns met) and
  e3d-solver (Timoshenko within 1%, reactions = net load with a hole, a skewed slab solves). Next: stage 2 (springs).
- Stage 1 as designed: In `sumi-struct3d/crates/e3d-core`: a new module `regions.rs` with
  `pub struct Region { handle, outline: Vec<[f64;3]> (planar, convex), holes: Vec<Vec<[f64;3]>>, thickness, material,
  loads: Vec<PlateLoad> (per m2, gravity qy < 0), spacing }`, a report per region (plates, triangles, area, hole area),
  and `Model::mesh_regions(&mut self, &[Region])`:
  - level regions grouped by height (TOL 5e-4); per floor, X and Z lines through every region corner, hole corner and
    existing node / bar end on the floor inside a region (hard, deduped within TOL), each gap subdivided at the
    region's spacing (soft);
  - each grid cell clipped to each region's outline (Sutherland-Hodgman, convex outline): 4 vertices a quad, 3 a
    triangle (`Plate.nodes[3] == nodes[2]`), more split into convex quads + a triangle from vertex 0; pieces under
    1e-6 m2 dropped; a piece whose centroid is in a hole skipped (holes exact when axis-aligned: in the hotel all 15
    ducts are; 473 of 564 slabs are axis-aligned, 91 have a skewed side, which the clipping handles);
  - nodes keyed by rounded (x, z) per floor, reusing existing nodes, so neighbours conform; then
    `split_bars_at_nodes(&created)` (mesh.rs, make it `pub(crate)`) splits the beams on the floor; plates get the
    region's loads; `refresh_totals()`;
  - inclined regions (stair flights) and vertical ones (shear walls) later, in their own plane (as `mesh_general`).
  - tests: a 6 x 4 m slab with a 0.6 x 0.4 duct hole (no plate in the hole, total load = q x net area, beams split);
    two neighbours on different spacing conform (no hanging nodes; mesh.rs has a `hanging_nodes` test helper);
    a slab with a skewed side keeps its exact area.
- Also from the grillage attempt (uncommitted in ~/sumi): `sumi-app/src/analytical.rs` (members, footings, weights,
  wall loads to reuse in stage 3), `Holes::of_slab_calc`, `Piece::Landing.parts`, `wall_edit::wall_weight`,
  `quantities::coat_mass` made pub. Gambas' reference .ce5 of base and hotel in `~/sumi/target/gambas-check`.
