# Missing voids as BCF issues (the user, 2026-11-28)

## The idea
Every crossing of an installation through concrete needs a void. When the model doesn't have one, the program
finds the crossing and pins an issue there, in BCF (the BIM Collaboration Format), pointing at what to fix. Two cases,
same issue:
- **A survey of an existing building:** the hole is there in reality but missing in the model, so it should be modeled.
- **A future building modeled from PDF plans:** the hole has to be there, so it should be designed and drawn on the
  structural plans (and checked by the calculation).

## What it finds
Each installation element against each concrete element it crosses, where no void of the model covers the crossing:
- **The installation side:** pipes, conduits, HVAC lines, air ducts, and shafts (DUCT: plumbing, cables, air).
- **The concrete side:** slabs, beams, columns, shear walls and footings.
- **What counts as a void:** what the model already cuts:
  - in slabs, `Plumbing.SlabHoles` (ducts, air shafts, stairs, lifts);
  - in walls, the openings and `AirDucts.WallHoles`.
- **Already known today, made into issues:** an air duct cutting a beam is a warning in Gambas (`AirDucts.Cuts`), a
  column a refusal; a duct across a slab edge is refused.
- Each crossing gives the size the void needs: the element's diameter or section plus a clearance (typical values,
  for the user to check), and where: a point, the element crossed and its face.

## The issue (BCF 2.1 / 3.0 topic)
- **Title:** e.g. "Missing void: pipe 4112 (cold, 25 mm) through slab 40B9".
- **Type and labels:** type "Clash" or "Missing void", labels by discipline; status Open; assigned to structure.
- **Pinned:** a viewpoint at the crossing: a camera looking at it, the two components selected (their ids; IFC
  GUIDs when there is an IFC export, none today), and the rest see-through.
- **Description:** the size of the void needed and both elements.
- **Export:** a `.bcfzip` (markup.bcf and viewpoint.bcfv per topic, with a snapshot) that other BIM tools read.
- **Kept in the design:** a list of issues (status, comments), so a crossing fixed later closes its issue. In the app:
  a list to step through, each one opening its viewpoint (the special-view machinery: ghost plus selection).

## Then
Optionally a command that makes the void (a slab hole, a sleeve in a beam) from an issue, in one undo step. The
calculation must see slab holes (it does) and beam sleeves (not yet).

## Open questions for the user
- Which program first: Gambas, the master today, or the Rust port.
- BCF version (2.1 is the most widely read; 3.0 is newer).
- The clearance around each kind of element.
