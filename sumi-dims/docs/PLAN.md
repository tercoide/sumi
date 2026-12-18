# sumi-dims: plan

Started 2026-12-18. Goal: from sumi-struct3d's results, give the rebar and the joints by the rules of the user's country.

## Decisions (the user, 2026-12-18)
- **Unions = both:** steel connections (bolted / welded) and rebar anchorage, laps and joint detailing.
- **Countries as code sets:** a code set is data (`CodeSet`, JSON); the formulas are chosen by its `family`
  (`AciAisc` today: CIRSOC 201/301/304/305). Another country is a JSON file, or a new family if its formulas differ
  (Eurocode, ...). `dims code ar` prints the built-in set to start from.
- **Form:** library + CLI first, then an egui window like sumi-struct3d's, with DXF output for sumi-2d.

## Done (v0.0.1)
- `CodeSet` Argentina; development, lap, hook and bar/stirrup selection; beam-span detail (bottom, top at each
  support, stirrups by zones) from `e3d-design`; bolt shear/tension/bearing, fillet welds, shear tab. Unit tests.

## Done (steel connections, 2026-12-18)
- `steel::design`: strength combinations from `e3d-design`, envelope of end forces per steel beam end and reactions per support;
  shear tab (bolts, bearing, plate yielding/rupture/flexure/block shear, fillet welds, axial added to the bolts) and base plate
  (bearing, thickness, friction). `dims joints <file>`; example `Examples/portico-acero.std`.
- Moment connections (2026-12-18): a rigid beam end with Mu above 10 % of the beam's Mp gets an unstiffened four-bolt extended
  end plate (`joints::end_plate`: bolts in tension with a 20 % prying allowance, T-stub plate bending, shear bolts, flange and web
  welds, and the column's flange bending, web yielding, crippling and panel zone, flagged for stiffeners). `--no-moment` is the
  option `Options2.moment`; the flange thickness is solved from the profile's area (the tables have none).

- Stiffened end plates (2026-12-18): `end_plate` tries 4E, then 4ES (triangular stiffener, outer row taken as twice as strong), then
  8ES (two more bolt rows, stiffened), with the smallest bolt and plate (up to 38 mm) that pass; it sizes the stiffener, and where the
  column fails a check it designs continuity plates (thickness >= tf/2, to the flange tips, carrying Ff minus the column's own
  capacity) and a web doubler (0.9·0.6·Fy·dc·t >= Ff, without the flange's contribution to the panel zone).
  Unit-tested: 4E, 8ES and the column fixes; 4ES is not reached by any test case (plate bending rarely governs before the bolts).

- DXF output (2026-12-18): `dims dxf <file> -o out.dxf` draws 1:1 in mm, one drawing under another: each beam span (elevation with
  bars, stirrups by zone, three sections), each shear tab or end plate (front and side views, stiffener, notes) and each base plate
  (plan). Layers: CONCRETE, REBAR, STIRRUP, SUPPORT, BEAM, PLATE, BOLTS, WELD, STIFFENER, COLUMN, TEXT. A plain R12 writer
  (`dxf.rs`), tested by reading it back with `s2d-dxf`.

## CIRSOC 301-2005 check (2026-12-18)
Read from INTI's `reglamento_301.pdf` (a text layer: `pdftotext -layout` works). Found and fixed:
- **Tabla J.3.2 bolts** were AISC 360-05's values; CIRSOC 301-2005 is on AISC LRFD 1999: A307/ISO 4.6 Ft 260, Fv 140; A325/ISO 8.8
  Ft 620, Fv 330 (threads in the plane) / 415 (excluded); A490/ISO 10.9 Ft 778, Fv 414 / 517. φ = 0,75.
- **Block shear (J.4.3)** is the LRFD-99 pair (0,6 Fy Agv + Fu Ant when Fu Ant >= 0,6 Fu Anv, else 0,6 Fu Anv + Fy Agt), not the 360-05 minimum.
- **Standard holes (Tabla J.3.3):** d + 2 up to M22, d + 3 from M24 (was d + 2 always).
- **Fillet welds:** Tabla J.2.5 prints φ = 0,60 (AISC has 0,75): used as printed, which makes the welds a little larger. Worth a second look at the printed table.
- **Concrete bearing (J.9):** φc = 0,60 (was 0,65).
Confirmed as printed: edge distances (Tabla J.3.4, with the 32 mm allowance at shear plates for M22/M24 not used), minimum and maximum fillet
(Tabla J.2.4, J.2.2b), bearing 1,2 Lc t Fu <= 2,4 d t Fu φ 0,75 (J.3.10), rupture φ 0,75 (J.4.1, J.4.2), K.1.2 flange bending 6,25 tf² Fyf φ 0,9,
K.1.3 web yielding (5k + N) φ 1,0, K.1.4 crippling φ 0,75, K.1.7 panel zone 0,6 Fy dc tw φ 0,9.
Not found in 301's text, kept: F-24 (Fy 235, Fu 370), FEXX 480 (CIRSOC 304), base plate thickness and friction (Design Guide 1), the end-plate
T-stub model, the K.1.2 exemption for loads shorter than 0,15 b and the reduction near a member end.


- Slab rebar (2026-12-18): `bridge::detail_slabs` takes `e3d-design`'s per-metre steel of each slab (grillage or plates, Wood-Armer) and gives bars
  as Ø and spacing in 25 mm steps (>= 100 mm, <= min(2h, 25 db, 300): 7.6.5, 13.3.2), top bars past the support's face max(0,3 span of the longer
  adjacent span, d, 12 db) (the 13.3.8 figure for slabs without beams, used as the rule), ld and ldh of the top bars. `dims rebar` prints them,
  `dims dxf` draws the plan (bottom bars of each direction, top bars at the four edges).

- Columns (2026-12-18): `columns::design` solves the ultimate combinations and, for every rectangular concrete column, takes Pu and both
  moments from the force diagrams, applies 10.12 (slenderness limit 10-7, δns 10-9/10-10/10-12 with βd 0,6, M2,mín 10-14), and searches
  the smallest perimeter layout (1 % to 8 % of Ag, clear spacing 7.6.3) whose design strength surface (`section.rs`: strain compatibility,
  rectangular block, φ by net strain, φPn,máx 10-2, biaxial by the ray of the moment at the same Pu) covers every combination. Ties by
  7.10.5 (Tabla 7.10.5.1, s ≤ 12 db, 48 dbe, least side), shear with 11-4, cross-ties on the alternate bars, compression and Class B tension
  laps. `dims columns`, and a section per group of equal columns in `dims dxf`. First order only, braced frame: a sway frame needs 10.13.

- Bar schedule (2026-12-18): `schedule::build` turns the beam, slab and column details into marks (shape, Ø, cut length rounded up to 10 mm,
  quantity), a line per element, totals per diameter and the weight (nominal 7850 kg/m³: Ø6 0,222 ... Ø32 6,313 kg/m). `dims schedule <file>`
  prints it; `-o marks.csv` writes the marks and the element lines. Developed axis lengths without bend allowances; a slab edge shared by two
  slabs is counted once per slab; columns' bars are lu + one compression lap.

- Window (2026-12-18): `dims-app` (binary `sumi-dims`). `analysis::analyze` runs the whole pipeline (shared with the CLI), `report` holds the joint
  texts. Figures are drawn with the painter at scale. i18n (2026-12-18): `dims-i18n` (`t`, `tl`, `tr!("{} {:.0}", ...)` with `{:.N}` rounding and positional placeholders), English source strings and a Spanish table; Spanish by default in the programs, `SUMI_LANG=en` for English, a selector in the window (it recalculates, as the notes are written at calculation time); a test fails if a string in the sources has no Spanish text. Not translated: the notes that come from `e3d-design` (Spanish already), the `dims tab`/`code`/usage output of the CLI. Not yet: recent files, editing the code set in the window, a
  `.dims-proj` file, the DXF preview inside the window.

- `.dims-proj` (2026-12-18): `project.rs`. Versioned JSON: the model's path (relative to the project file when it can be), the code set (the id of a
  built-in one, or the whole set embedded if it is custom or edited) and the options (`analysis::Settings`); unknown keys survive a save; a newer
  version is refused. Results are not stored: they are calculated again. `analysis::open` takes a model or a project; the CLI takes a project
  wherever a model goes (its code set and options are the defaults, flags override) and `dims project <model> -o x.dims-proj` writes one; the window
  opens it, has Save project / Save project as, and marks a changed project with * in the title.

- Per-storey schedule (2026-12-18): a storey is a floor level as in sumi-struct3d (the elevations of the horizontal bars, `bridge::levels`). A beam
  span and a slab belong to the level of their first node, a column to the level it reaches from below. Every line of the schedule carries its storey;
  marks stay project-wide (a bar shape has one mark on every floor). `Schedule::storeys / storey_rows / storey_by_diameter / storey_weight`;
  `dims schedule --by-storey`, the CSV has the storey in every line and a table per storey, the window picks the whole project or a storey. A model
  that models stairs with horizontal bars has a level per step.
  Choosing the storeys (2026-12-18): `Settings.floors` = `all`, `auto` (default: the levels that hold a slab or a beam span) or `{"list": [mm, ...]}`, saved in the
  `.dims-proj`. An element on a level that is not a floor goes to the floor above it (the highest one if it is above all of them). `Analysis::set_floors`
  re-maps and rebuilds the schedule without calculating again: the window's Options has the mode and a checklist of the levels with what each holds;
  `dims levels <file>` lists them, `--floors all|auto|3.05,6.10,...` (metres) on `schedule` and `project`.

## CIRSOC 201-2005 check (2026-12-18)
Read from INTI's `reglamento201completo.pdf` (downloaded to the scratchpad, 11.7 MB, `pdftotext -layout`). The ACI-based figures
were wrong in several places; fixed:
- **Development length (Tabla 12.2.2):** the small-bar group is db <= 16 mm (was 20) and the coefficients are 12/25 and 18/25 (db <= 16),
  3/5 and 9/10 (db > 16) times fy ψt λ db / √f'c; λ multiplies (it divided). ψt = 1,3 for top bars (300 mm of concrete below). Minimum 300 mm.
- **Compression (12.3.2):** max(0,24 fy db/√f'c, 0,04 fy db) (was 0,043), minimum 200 mm; no λ. **Compression lap (12.16.1):** 0,07 fy db
  (was 0,071), f'c >= 20 MPa. Tension laps (12.15.1) 1,0 / 1,3 ld, minimum 300 mm, as before; class B unless As provided >= 2 As required and <= 50 % spliced.
- **Hooks:** 180° extension max(4 db, 60 mm) (was 65); stirrups 6 dbe with no 75 mm minimum (Tabla 7.1.3); mandrel 6 db up to 25, 8 db up to 32 (was 36), 10 db above;
  stirrups 4 dbe up to 16 mm. Hook development (12.5.2) 0,24 ψe λ fy db/√f'c, >= 8 db and 150 mm, as before (λ multiplies).
- **Cover (Tabla 7.7.1):** beams and columns not exposed: 20 mm to stirrups, main bars db (20 to 40 mm): the 20 mm clear to the stirrups already in the code set is right
  (the ACI 40 mm I remembered is not CIRSOC's). Exposed to the air or the ground: 30 mm (db <= 16) / 35 mm; +30 % (A3, Q1, C1) or +50 % (CL, M, C2, Q2, Q3).
Confirmed: clear spacing >= db, 25 mm, 1,33 x aggregate (7.6.1) and 25 mm between layers (7.6.2); φ 0,90 flexure, 0,75 shear (9.3.2); As,min (10-3), Vc (11-3),
Av,min (11-13) as in `e3d-design`; negative steel: 1/3 to extend le >= max(d, 12 db, ln/16) past the inflection point (12.12.3; the code still uses ln/3 from the face as a stand-in).
Not yet used: reduction of ld for excess steel (12.2.5), bundles (12.4), the general expression (12-1).

## Local reference material (~/Documentos/INFORMACION)
- `Cirsoc/` holds the 1982 CIRSOC 301/304 as HTML (superseded; F-24 there is Fy 240, Fu 420) and the 2005 201 as HTML; `Cirsoc PDF/` the 201 chapters.
- `CIRSOC tablas de perfiles.pdf` (Troglia): real tf, tw, r, Zx, ... for IPN, IPB (HEB), IPBI (HEA), IPBv (HEM), IPE, W, HP. Used for `data/flange-tables.csv`
  (tf and tw by profile; before, tf was solved from the area, 6-8 % thick). Zx is in there too (the plastic moment is still estimated as 1,14 W).
- `barras-dn-a420.pdf` (Acindar): ADN 420 diameters 6 to 40 mm, weights (kg/m), 12 m bars, bending mandrels: for the bar schedule.
- `Armado para cargas puntuales en vigas.doc` (hanger bars under point loads), `Encepados Rigidos.xls`, `Armadura - Cabezal de 3 pilotes.JPG`, `PILOTES, ENCEPADOS Y VIGAS DE ATADO.pdf`:
  pile caps, for later. `CIRSOC-FLEX ...xls`: a concrete design workbook to compare against.

## Next
1. Verify every constant and clause against the CIRSOC editions (the figures are ACI/AISC-based); cite clauses in code.
2. Rebar: column elevation (splice zones, tie zones near joints), sway frames (10.13), circular and L columns, footings, slab corner bars (13.3.6), openings, beam-column joints, cut-off points from
   the moment envelope instead of the L/3 rule, bar schedule (marks, lengths, bending list, weight).
3. Joints: flange-plate connections, haunches, column splices, beam-to-beam coped joints, bracing gussets,
   base plates with moment and anchors, member checks (CIRSOC 301) to confirm the profile, tf in the profile tables.
4. Input as a `.dims-proj` file (code set, cover, bars in stock, user overrides per member), kept next to the struct3d project.
5. Window (egui): member list, detail drawing, schedule; CSV/HTML (e3d-report). DXF: dimensions and weld symbols, bar marks, one sheet per detail.
6. Shared i18n (`sumi-i18n`), launcher entry for the window.
