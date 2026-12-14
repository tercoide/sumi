//! Weld, Join, LoopCut and Subdivide on MESH entities (`Cmd.DoWeld`, `DoLoopCut`, `DoSubdivide`; engine in
//! `sumi_geom::meshedit`). Each works on copies first and is one Undo step.

use glam::DVec3;
use sumi_cad::{Change, History};
use sumi_geom::meshedit::{self as me, Indexed};
use sumi_geom::meshbool::Solid;

use crate::boolean::{solid_of, texture_of, with_solid};
use crate::Design;

fn indexed(s: &Solid) -> Indexed {
    Indexed::load(&s.faces, &s.looks)
}

fn solid(m: &Indexed) -> Solid {
    let (faces, looks) = m.faces();
    Solid { faces, looks }
}

fn is_mesh(d: &Design, i: usize) -> bool {
    d.entities().get(i).is_some_and(|e| sumi_geom::paint::can_paint(e))
}

/// The result of a Weld.
#[derive(Debug, Default, PartialEq)]
pub struct WeldDone {
    pub welded: usize,
    pub dropped: usize,
    pub modified: Vec<usize>,
    pub deleted: Vec<usize>,
}

impl Design {
    fn commit(&mut self, hist: &mut History, sets: Vec<(usize, sumi_file::Entity)>, delete: &[usize]) {
        let Some(mi) = self.model_index() else { return };
        let mut step = Vec::new();
        for (i, n) in sets {
            step.push(Change::Set { at: i, old: Box::new(self.project.models[mi].entities[i].clone()), new: Box::new(n.clone()) });
            self.project.models[mi].entities[i] = n;
        }
        let mut del = delete.to_vec();
        del.sort_unstable();
        del.dedup();
        for &i in del.iter().rev() {
            let e = self.project.models[mi].entities.remove(i);
            step.push(Change::Remove { at: i, e: Box::new(e) });
        }
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
    }

    /// `DoWeld`: the selected meshes (`join`: several become the first) get their near vertices joined.
    pub fn weld(&mut self, hist: &mut History, which: &[usize], dist: f64, join: bool) -> Result<WeldDone, String> {
        let meshes: Vec<usize> = which.iter().copied().filter(|&i| is_mesh(self, i)).collect();
        if meshes.is_empty() {
            return Err("Only a MESH can be welded".into());
        }
        let ents = self.entities();
        let mut work: Vec<(usize, Solid)> = Vec::new();
        let mut rest = Vec::new();
        if join && meshes.len() > 1 {
            let first = &ents[meshes[0]];
            let s0 = solid_of(first);
            let others: Vec<(Solid, String)> = meshes[1..].iter().map(|&i| (solid_of(&ents[i]), texture_of(&ents[i]))).collect();
            let refs: Vec<_> = others.iter().map(|(s, t)| (s.faces.as_slice(), s.looks.as_slice(), t.as_str())).collect();
            let (faces, looks) = me::join((&s0.faces, &s0.looks, &texture_of(first)), &refs);
            work.push((meshes[0], Solid { faces, looks }));
            rest = meshes[1..].to_vec();
        } else {
            for &i in &meshes {
                work.push((i, solid_of(&ents[i])));
            }
        }
        let mut done = WeldDone::default();
        let mut sets = Vec::new();
        for (i, s) in work {
            let (m, r) = me::weld(&indexed(&s), dist)?;
            done.welded += r.welded;
            done.dropped += r.dropped;
            sets.push((i, with_solid(&ents[i], &solid(&m))));
            done.modified.push(i);
        }
        done.deleted = rest;
        let del = done.deleted.clone();
        self.commit(hist, sets, &del);
        Ok(done)
    }

    /// `DoLoopCut` with the edge's ends.
    pub fn loop_cut(&mut self, hist: &mut History, i: usize, a: DVec3, b: DVec3, cuts: usize, at: f64) -> Result<me::Cut, String> {
        if !is_mesh(self, i) {
            return Err("LOOPCUT needs one MESH".into());
        }
        let e = &self.entities()[i];
        let (m, cut) = me::loop_cut(&indexed(&solid_of(e)), a, b, cuts, at, false)?;
        let n = with_solid(e, &solid(&m));
        self.commit(hist, vec![(i, n)], &[]);
        Ok(cut)
    }

    /// The edge of mesh `i` nearest to `p`, and the cut lines a loop cut there would make (`bDry`).
    pub fn loop_preview(&self, i: usize, p: DVec3, cuts: usize, at: f64) -> Option<((DVec3, DVec3), Vec<(DVec3, DVec3)>)> {
        if !is_mesh(self, i) {
            return None;
        }
        let m = indexed(&solid_of(&self.entities()[i]));
        let (a, b) = me::nearest_edge(&m, p)?;
        let (_, cut) = me::loop_cut(&m, a, b, cuts, at, true).ok()?;
        Some(((a, b), cut.preview))
    }

    /// `Cmd FILLET` / `CHAMFER` on the mesh `i`: the edge nearest `p` is rounded with radius `size` (a flat cut at that
    /// distance for a chamfer); near a corner of three faces (within one and a half `size`) the corner is, with its
    /// three edges. Says what it did.
    pub fn fillet(&mut self, hist: &mut History, i: usize, p: DVec3, size: f64, chamfer: bool) -> Result<String, String> {
        if !self.entities().get(i).is_some_and(|e| e.entity == "MESH") {
            return Err("Point at a face of a mesh, near the edge or the corner".into());
        }
        let e = self.entities()[i].clone();
        let s = solid_of(&e);
        let mut f = sumi_geom::fillet::Fillet::new(&s.faces, chamfer);
        let corner = f.pos.iter().copied().filter(|v| v.distance(p) < size * 1.5).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
        let what = match corner {
            Some(v) if f.corner_fillet(v, size, chamfer).is_ok() => "corner",
            _ => {
                let [a, b] = f.nearest_edge(p).ok_or("The mesh has no edge to round")?;
                f.edge_fillet(a, b, size, chamfer)?;
                "edge"
            }
        };
        let faces = f.faces();
        let fill = s.looks.first().cloned().unwrap_or_default();
        let mut looks = s.looks.clone();
        looks.resize(faces.len(), fill);
        let new = with_solid(&e, &Solid { faces, looks });
        self.commit(hist, vec![(i, new)], &[]);
        Ok(format!("{} {} {}", if chamfer { "Chamfered" } else { "Rounded" }, what, crate_trim(size)))
    }

    /// `cadDivide` / `cadBreak` on a loose curve (a LINE, POLYLINE, CIRCLE or ARC): cut at `p1`, or with `p2` what is
    /// between the two points goes. The curve keeps its handle for the first piece; a second piece is a new curve
    /// with the same layer and line type. Pieces come out as lines or open polylines.
    pub fn cut_curve(&mut self, hist: &mut History, i: usize, p1: DVec3, p2: Option<DVec3>) -> Result<String, String> {
        let mi = self.model_index().ok_or("No model")?;
        let old = self.entities().get(i).cloned().ok_or("No such entity")?;
        let (pts, closed) = sumi_geom::imprint::curve_points(&old).ok_or("Point at a line, polyline, circle or arc")?;
        let (a, b) = match p2 {
            Some(p2) => sumi_geom::curvecut::break_between(&pts, closed, p1, p2)?,
            None => sumi_geom::curvecut::divide_at(&pts, closed, p1)?,
        };
        let piece = |pts: &[DVec3], base: &sumi_file::Entity| {
            let mut e = base.clone();
            e.entity = if pts.len() == 2 { "LINE" } else { "POLYLINE" }.into();
            e.pts = pts.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
            e.iparam = Some(if pts.len() == 2 { Vec::new() } else { vec![0] });
            e.fparam = Some(Vec::new());
            e
        };
        let first = piece(&a, &old);
        let mut step = vec![Change::Set { at: i, old: Box::new(old.clone()), new: Box::new(first.clone()) }];
        self.project.models[mi].entities[i] = first;
        let mut n = 1;
        if let Some(b) = b {
            let mut e = piece(&b, &old);
            e.id = self.new_id();
            let at = self.project.models[mi].entities.len();
            self.project.models[mi].entities.push(e.clone());
            step.push(Change::Insert { at, e: Box::new(e) });
            n = 2;
        }
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
        Ok(format!("{} {}", if p2.is_some() { "Broke into" } else { "Divided into" }, if n == 1 { "one piece".to_string() } else { "two pieces".to_string() }))
    }

    /// `Cmd PUSHPULL`: the face of mesh `i` nearest `p` moves `d` along its normal (negative: in), the sides following;
    /// a face imprinted by Divide comes out with new walls or goes in as a hole.
    pub fn push_pull(&mut self, hist: &mut History, i: usize, p: DVec3, d: f64) -> Result<String, String> {
        if d == 0.0 {
            return Err("The distance must not be zero".into());
        }
        let e = self.entities().get(i).filter(|e| e.entity == "MESH").cloned().ok_or("Click a face of a mesh")?;
        let (faces, looks) = sumi_geom::imprint::mesh_of(&e);
        let f = sumi_geom::imprint::face_near(&faces, p).ok_or("Click a face of a mesh")?;
        let mut m = sumi_geom::imprint::Mesh::new(&faces, &looks);
        m.push_pull(f, d)?;
        let new = sumi_geom::imprint::mesh_with(&e, &mut m);
        self.commit(hist, vec![(i, new)], &[]);
        Ok(format!("Face pushed {}", crate_trim(d)))
    }

    /// New MESH entities made from `faces`, with the layer and line type of `like`; they go in at the end, one Undo step.
    fn add_meshes(&mut self, hist: &mut History, made: Vec<(&sumi_file::Entity, Vec<Vec<DVec3>>)>) -> Vec<usize> {
        let Some(mi) = self.model_index() else { return Vec::new() };
        let mut step = Vec::new();
        let mut at = Vec::new();
        for (like, faces) in made {
            let mut base = like.clone();
            base.entity = "MESH".into();
            base.fparam = Some(Vec::new());
            base.iparam = Some(Vec::new());
            base.extrusion = None;
            let n = faces.len();
            base.pts = faces.first().and_then(|f| f.first()).map(|p| vec![p.x, p.y, p.z]).unwrap_or_default();
            let mut e = with_solid(&base, &Solid { faces, looks: vec![Default::default(); n] });
            e.id = self.new_id();
            let i = self.project.models[mi].entities.len();
            self.project.models[mi].entities.push(e.clone());
            step.push(Change::Insert { at: i, e: Box::new(e) });
            at.push(i);
        }
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
        at
    }

    /// `Cmd REVOLVE`: each selected profile turned `angle` degrees about the axis from `base` along `axis`, a MESH of
    /// each. The profiles stay. Returns the new entities.
    pub fn revolve(&mut self, hist: &mut History, which: &[usize], base: DVec3, axis: DVec3, angle: f64) -> Result<Vec<usize>, String> {
        let profiles: Vec<sumi_file::Entity> = which.iter().filter_map(|&i| self.entities().get(i).cloned()).collect();
        let mut made = Vec::new();
        let mut why = String::new();
        for e in &profiles {
            match sumi_geom::sweep::profile_points(e).and_then(|(p, c)| sumi_geom::sweep::revolve(&p, c, base, axis, angle, 0)) {
                Ok((faces, _)) if !faces.is_empty() => made.push((e, faces)),
                Ok(_) => {}
                Err(m) => why = m,
            }
        }
        if made.is_empty() {
            return Err(if why.is_empty() { "Select lines, polylines, circles or arcs to turn".into() } else { why });
        }
        Ok(self.add_meshes(hist, made))
    }

    /// `Cmd SWEEP`: each selected profile (not the path) carried along the path entity `path`, a MESH of each.
    pub fn sweep(&mut self, hist: &mut History, which: &[usize], path: usize) -> Result<Vec<usize>, String> {
        let pe = self.entities().get(path).cloned().ok_or("No such path")?;
        let (pp, pc) = sumi_geom::sweep::profile_points(&pe).map_err(|_| "The path must be a line or polyline".to_string())?;
        let profiles: Vec<sumi_file::Entity> = which.iter().filter(|&&i| i != path).filter_map(|&i| self.entities().get(i).cloned()).collect();
        let mut made = Vec::new();
        let mut why = String::new();
        for e in &profiles {
            match sumi_geom::sweep::profile_points(e).and_then(|(p, c)| sumi_geom::sweep::sweep(&p, c, &pp, pc, None, true)) {
                Ok((faces, _)) if !faces.is_empty() => made.push((e, faces)),
                Ok(_) => {}
                Err(m) => why = m,
            }
        }
        if made.is_empty() {
            return Err(if why.is_empty() { "Select the profiles to carry along the path".into() } else { why });
        }
        Ok(self.add_meshes(hist, made))
    }

    /// `Cmd STRETCH`: the selected meshes and polylines cut by the plane through `base` square to `axis` and
    /// stretched `dist` along it (negative: shortened). How many were changed.
    pub fn stretch(&mut self, hist: &mut History, which: &[usize], base: DVec3, axis: DVec3, dist: f64) -> Result<usize, String> {
        if dist == 0.0 {
            return Err("The distance must not be zero".into());
        }
        let mut sets = Vec::new();
        for &i in which {
            let e = self.entities()[i].clone();
            let mut st = sumi_geom::stretch::Stretch::new(base, axis, dist).ok_or("The direction has no length")?;
            if e.entity == "MESH" {
                let s = solid_of(&e);
                if let Some((faces, src)) = st.mesh(&s.faces)? {
                    let looks = src.iter().map(|k| k.and_then(|k| s.looks.get(k).cloned()).unwrap_or_default()).collect();
                    sets.push((i, with_solid(&e, &Solid { faces, looks })));
                }
            } else if let Some((pts, closed)) = sumi_geom::imprint::curve_points(&e).filter(|_| e.entity == "POLYLINE" || e.entity == "LINE") {
                if let Some(np) = st.polyline(&pts, closed)? {
                    let mut x = e.clone();
                    x.pts = np.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
                    if x.entity == "LINE" && np.len() != 2 {
                        x.entity = "POLYLINE".into();
                        x.iparam = Some(vec![i64::from(closed)]);
                    }
                    sets.push((i, x));
                }
            }
        }
        if sets.is_empty() {
            return Err("Nothing in the selection is cut by that plane".into());
        }
        let n = sets.len();
        self.commit(hist, sets, &[]);
        Ok(n)
    }

    /// `Cmd CUT` (the 3D trim): the selection cut by the plane through `base` with that normal. `keep` is the side
    /// kept (+1 where the normal points, -1 the other); `None` keeps both, the second side as new entities. Meshes
    /// are capped, lines and polylines keep their runs. Entities wholly on the removed side go. One Undo step.
    pub fn trim(&mut self, hist: &mut History, which: &[usize], base: DVec3, normal: DVec3, keep: Option<i32>) -> Result<String, String> {
        use sumi_geom::meshcut::{cut_mesh, Plane};
        let mi = self.model_index().ok_or("No model")?;
        let sides: Vec<i32> = match keep {
            Some(k) => vec![if k < 0 { -1 } else { 1 }],
            None => vec![1, -1],
        };
        let mut sets: Vec<(usize, sumi_file::Entity)> = Vec::new();
        let mut adds: Vec<sumi_file::Entity> = Vec::new();
        let mut gone: Vec<usize> = Vec::new();
        for &i in which {
            let e = self.entities()[i].clone();
            // the pieces of this entity, one per side kept
            let mut pieces: Vec<Vec<sumi_file::Entity>> = Vec::new();
            for &side in &sides {
                let pl = Plane::new(base, normal, side).ok_or("The plane has no direction")?;
                let mut out: Vec<sumi_file::Entity> = Vec::new();
                if e.entity == "MESH" {
                    let sol = solid_of(&e);
                    let cap = sol.looks.first().cloned().unwrap_or_default();
                    let (faces, looks, _) = cut_mesh(&pl, &sol.faces, &sol.looks, &cap);
                    if !faces.is_empty() {
                        out.push(with_solid(&e, &Solid { faces, looks }));
                    }
                } else if let Some((pts, closed)) = sumi_geom::imprint::curve_points(&e).filter(|_| e.entity == "POLYLINE" || e.entity == "LINE") {
                    let runs = if e.entity == "LINE" {
                        let c = pl.side_of(&pts);
                        if c == 0 { vec![pl.cut_line(pts[0], pts[1]).to_vec()] } else if c == 1 || c == 2 { vec![pts.clone()] } else { Vec::new() }
                    } else {
                        pl.cut_polyline(&pts, closed)
                    };
                    for r in runs {
                        let mut x = e.clone();
                        x.entity = if r.len() == 2 { "LINE" } else { "POLYLINE" }.into();
                        x.pts = r.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
                        x.iparam = Some(if r.len() == 2 { Vec::new() } else { vec![0] });
                        x.fparam = Some(Vec::new());
                        out.push(x);
                    }
                }
                pieces.push(out);
            }
            if pieces.iter().all(|p| p.is_empty()) {
                if e.entity == "MESH" || e.entity == "POLYLINE" || e.entity == "LINE" {
                    gone.push(i);
                }
                continue;
            }
            let mut first = true;
            for mut x in pieces.into_iter().flatten() {
                if first {
                    sets.push((i, x));
                    first = false;
                } else {
                    x.id = self.new_id();
                    adds.push(x);
                }
            }
        }
        if sets.is_empty() && gone.is_empty() {
            return Err("Nothing in the selection is cut by that plane".into());
        }
        let (n_set, n_gone, n_new) = (sets.len(), gone.len(), adds.len());
        let mut step = Vec::new();
        for (i, n) in sets {
            step.push(Change::Set { at: i, old: Box::new(self.project.models[mi].entities[i].clone()), new: Box::new(n.clone()) });
            self.project.models[mi].entities[i] = n;
        }
        for x in adds {
            let at = self.project.models[mi].entities.len();
            self.project.models[mi].entities.push(x.clone());
            step.push(Change::Insert { at, e: Box::new(x) });
        }
        gone.sort_unstable();
        gone.dedup();
        for &i in gone.iter().rev() {
            let e = self.project.models[mi].entities.remove(i);
            step.push(Change::Remove { at: i, e: Box::new(e) });
        }
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
        Ok(format!("{n_set} cut, {n_new} new, {n_gone} removed"))
    }

    /// `cadExplode`: a mesh becomes one mesh for each of its faces, a polyline one line for each of its legs. What
    /// can't be exploded stays. Returns the new entities' indexes (after the originals went) and how many were taken.
    pub fn explode(&mut self, hist: &mut History, which: &[usize]) -> Result<(Vec<usize>, usize), String> {
        let mi = self.model_index().ok_or("No model")?;
        let mut made: Vec<sumi_file::Entity> = Vec::new();
        let mut gone: Vec<usize> = Vec::new();
        for &i in which {
            let e = self.entities()[i].clone();
            if is_mesh(self, i) && e.entity == "MESH" {
                let s = solid_of(&e);
                if s.faces.len() < 2 {
                    continue;
                }
                for (k, f) in s.faces.iter().enumerate() {
                    let mut x = with_solid(&e, &Solid { faces: vec![f.clone()], looks: s.looks.get(k).cloned().into_iter().collect() });
                    x.id = self.new_id_after(&made);
                    made.push(x);
                }
                gone.push(i);
            } else if e.entity == "POLYLINE" && e.pts.len() >= 6 {
                let n = e.pts.len() / 3;
                let closed = e.iparam.as_ref().and_then(|v| v.first()).is_some_and(|c| *c != 0);
                let legs = if closed { n } else { n - 1 };
                for k in 0..legs {
                    let (a, b) = (k * 3, ((k + 1) % n) * 3);
                    let mut x = e.clone();
                    x.entity = "LINE".into();
                    x.pts = vec![e.pts[a], e.pts[a + 1], e.pts[a + 2], e.pts[b], e.pts[b + 1], e.pts[b + 2]];
                    x.iparam = Some(Vec::new());
                    x.fparam = Some(Vec::new());
                    x.id = self.new_id_after(&made);
                    made.push(x);
                }
                gone.push(i);
            }
        }
        if gone.is_empty() {
            return Err("Nothing to explode: a mesh of several faces or a polyline".into());
        }
        gone.sort_unstable();
        gone.dedup();
        let mut step = Vec::new();
        for x in &made {
            let at = self.project.models[mi].entities.len();
            self.project.models[mi].entities.push(x.clone());
            step.push(Change::Insert { at, e: Box::new(x.clone()) });
        }
        for &i in gone.iter().rev() {
            let e = self.project.models[mi].entities.remove(i);
            step.push(Change::Remove { at: i, e: Box::new(e) });
        }
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
        let total = self.project.models[mi].entities.len();
        Ok(((total - made.len()..total).collect(), gone.len()))
    }

    /// A new handle that isn't used by the design nor by `pending` entities not yet in it.
    fn new_id_after(&mut self, pending: &[sumi_file::Entity]) -> String {
        loop {
            let id = self.new_id();
            if !pending.iter().any(|e| e.id == id) {
                return id;
            }
        }
    }

    /// `DoOffset` on meshes: each selected mesh becomes a bigger copy (a smaller one if `d` is negative), or with
    /// `shell` a hollow one with a wall of that thickness (inside if negative, outside if positive).
    pub fn offset_mesh(&mut self, hist: &mut History, which: &[usize], d: f64, shell: bool) -> Result<Vec<usize>, String> {
        let meshes: Vec<usize> = which.iter().copied().filter(|&i| is_mesh(self, i)).collect();
        if meshes.is_empty() {
            return Err("Only a MESH can be offset".into());
        }
        let mut sets = Vec::new();
        for &i in &meshes {
            let e = &self.entities()[i];
            let s = solid_of(e);
            let strip = s.looks.first().cloned().unwrap_or_default();
            let (faces, looks) = sumi_geom::offset::offset_mesh(&s.faces, &s.looks, d, shell, &strip)?;
            sets.push((i, with_solid(e, &Solid { faces, looks })));
        }
        self.commit(hist, sets, &[]);
        Ok(meshes)
    }

    /// `Cmd SHELL`: mesh `i` made hollow with a wall `thickness` thick, grown inward (or `outward`); the faces in
    /// `open` are taken out first, and a strip closes the wall around each hole. One Undo step.
    pub fn shell_mesh(&mut self, hist: &mut History, i: usize, open: &[usize], thickness: f64, outward: bool) -> Result<String, String> {
        if thickness <= 0.0 {
            return Err("The thickness must be over zero".into());
        }
        let e = self.entities().get(i).filter(|e| e.entity == "MESH").cloned().ok_or("Shell works on a MESH")?;
        let s = solid_of(&e);
        let keep = |k: &usize| !open.contains(k);
        let faces: Vec<_> = (0..s.faces.len()).filter(keep).map(|k| s.faces[k].clone()).collect();
        let looks: Vec<_> = (0..s.faces.len()).filter(keep).map(|k| s.looks.get(k).cloned().unwrap_or_default()).collect();
        let strip = s.looks.first().cloned().unwrap_or_default();
        let (faces, looks) = sumi_geom::offset::offset_mesh(&faces, &looks, if outward { thickness } else { -thickness }, true, &strip)?;
        self.commit(hist, vec![(i, with_solid(&e, &Solid { faces, looks }))], &[]);
        Ok(match s.faces.len() - (0..s.faces.len()).filter(keep).count() {
            0 => "Made hollow (closed)".into(),
            n => format!("Made hollow, {n} faces open"),
        })
    }

    /// `cadOffset` on curves: a parallel copy of each selected line, polyline, rectangle, circle or arc, `d` away in
    /// the drawing plane (positive: to the left of the way it goes seen from above, or a bigger circle; negative: the
    /// other side), all one Undo step. The copies' indices.
    pub fn offset_curve(&mut self, hist: &mut History, which: &[usize], d: f64) -> Result<Vec<usize>, String> {
        let Some(mi) = self.model_index() else { return Err("No Model".into()) };
        let mut made = Vec::new();
        for &i in which {
            let Some(e) = self.entities().get(i) else { continue };
            if let Some(n) = offset_entity(e, d)? {
                made.push(n);
            }
        }
        if made.is_empty() {
            return Err("Nothing to offset: select lines, polylines, circles or arcs".into());
        }
        let mut step = Vec::new();
        let mut at = Vec::new();
        for mut e in made {
            e.id = self.new_id();
            let i = self.project.models[mi].entities.len();
            self.project.models[mi].entities.push(e.clone());
            step.push(Change::Insert { at: i, e: Box::new(e) });
            at.push(i);
        }
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
        Ok(at)
    }

    /// `DoSubdivide`.
    pub fn subdivide(&mut self, hist: &mut History, which: &[usize], levels: usize) -> Result<Vec<usize>, String> {
        let meshes: Vec<usize> = which.iter().copied().filter(|&i| is_mesh(self, i)).collect();
        if meshes.is_empty() {
            return Err("Only a MESH can be subdivided".into());
        }
        let mut sets = Vec::new();
        for &i in &meshes {
            let e = &self.entities()[i];
            let m = me::subdivide(&indexed(&solid_of(e)), levels)?;
            sets.push((i, with_solid(e, &solid(&m))));
        }
        self.commit(hist, sets, &[]);
        Ok(meshes)
    }
}

fn crate_trim(x: f64) -> String {
    let t = format!("{x:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The offset copy of one curve; Ok(None) when it isn't a curve, Err when it would have no size.
fn offset_entity(e: &sumi_file::Entity, d: f64) -> Result<Option<sumi_file::Entity>, String> {
    let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
    let mut n = e.clone();
    match e.entity.as_str() {
        "CIRCLE" | "ARC" => {
            let r = e.fparam.as_ref().and_then(|f| f.first()).copied().unwrap_or(0.0) + d;
            if r <= 1e-9 {
                return Err("The circle would have no radius".into());
            }
            n.fparam.as_mut().expect("has a radius")[0] = r;
        }
        "LINE" | "POLYLINE" | "LWPOLYLINE" | "RECTANGLE" => {
            let closed = matches!(e.entity.as_str(), "RECTANGLE") || e.iparam.as_ref().and_then(|a| a.first()).is_some_and(|i| i & 1 == 1) && e.entity != "LINE";
            let Some(out) = offset_points(&pts, closed, d) else { return Err("That curve can't be offset by so much".into()) };
            n.pts = out.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
        }
        _ => return Ok(None),
    }
    Ok(Some(n))
}

/// A polyline's points moved `d` to the left in plan, the corners mitered.
pub fn offset_points(p: &[DVec3], closed: bool, d: f64) -> Option<Vec<DVec3>> {
    let mut v: Vec<DVec3> = Vec::new();
    for q in p {
        if v.last().is_none_or(|l| l.distance(*q) > 1e-9) {
            v.push(*q);
        }
    }
    if closed && v.len() > 1 && v[0].distance(v[v.len() - 1]) < 1e-9 {
        v.pop();
    }
    if v.len() < 2 {
        return None;
    }
    let seg = |i: usize| -> (DVec3, DVec3) {
        let dir = (v[(i + 1) % v.len()] - v[i]).normalize();
        (dir, DVec3::Y.cross(dir).normalize())
    };
    let segs = if closed { v.len() } else { v.len() - 1 };
    let mut out = Vec::with_capacity(v.len());
    for k in 0..v.len() {
        let (before, after) = (if k > 0 || closed { Some(seg((k + segs - 1) % segs)) } else { None }, if k < segs { Some(seg(k)) } else { None });
        let q = match (before, after) {
            (Some((_, n0)), Some((_, n1))) => {
                let c = 1.0 + n0.dot(n1);
                if c < 1e-6 {
                    return None;
                }
                v[k] + (n0 + n1) * (d / c)
            }
            (Some((_, n)), None) | (None, Some((_, n))) => v[k] + n * d,
            (None, None) => return None,
        };
        out.push(q);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn design() -> Design {
        let q = |a: [f64; 12]| a.to_vec();
        let faces = json!([
            q([0.,0.,0., 0.,1.,0., 1.,1.,0., 1.,0.,0.]), q([0.,0.,1., 1.,0.,1., 1.,1.,1., 0.,1.,1.]),
            q([0.,0.,0., 1.,0.,0., 1.,0.,1., 0.,0.,1.]), q([0.,1.,0., 0.,1.,1., 1.,1.,1., 1.,1.,0.]),
            q([0.,0.,0., 0.,0.,1., 0.,1.,1., 0.,1.,0.]), q([1.,0.,0., 1.,1.,0., 1.,1.,1., 1.,0.,1.])]);
        let text = json!({"format": "sumi-e", "version": 30, "Models": [{"name": "Model", "entities": [
            {"entity": "MESH", "id": "A", "layer": "0", "faces": faces}]}]});
        Design::load_bytes(text.to_string().as_bytes(), &sumi_file::library::defaults()).unwrap()
    }

    #[test]
    fn curves_are_offset_to_one_side_in_plan() {
        // a square 2 x 2, walked X first then +Z: to its left (seen from above) is outside or inside by the way it goes
        let sq = [DVec3::ZERO, DVec3::new(2.0, 0.0, 0.0), DVec3::new(2.0, 0.0, 2.0), DVec3::new(0.0, 0.0, 2.0)];
        let inner = offset_points(&sq, true, 0.5).unwrap();
        assert!(inner[0].distance(DVec3::new(-0.5, 0.0, -0.5)) < 1e-9 || inner[0].distance(DVec3::new(0.5, 0.0, 0.5)) < 1e-9, "{:?}", inner[0]);
        let line = offset_points(&[DVec3::ZERO, DVec3::new(4.0, 0.0, 0.0)], false, 1.0).unwrap();
        // to the left of +X seen from above is -Z
        assert!(line[0].distance(DVec3::new(0.0, 0.0, -1.0)) < 1e-9 && line[1].distance(DVec3::new(4.0, 0.0, -1.0)) < 1e-9, "{line:?}");
        let text = json!({"format": "sumi-e", "version": 30, "Models": [{"name": "Model", "entities": [
            {"entity": "LINE", "id": "A", "layer": "0", "pts": [0, 0, 0, 4, 0, 0]},
            {"entity": "CIRCLE", "id": "B", "layer": "0", "pts": [0, 0, 0], "fparam": [2.0]}]}]});
        let mut d = Design::load_bytes(text.to_string().as_bytes(), &sumi_file::library::defaults()).unwrap();
        let mut h = History::default();
        let at = d.offset_curve(&mut h, &[0, 1], 1.0).unwrap();
        assert_eq!(at, vec![2, 3]);
        assert_eq!(d.entities()[3].fparam.as_ref().unwrap()[0], 3.0);
        assert!(d.offset_curve(&mut h, &[1], -2.0).is_err());
    }

    #[test]
    fn an_edge_is_rounded_and_a_corner_chamfered() {
        let mut d = design();
        let mut h = History::default();
        let m = d.fillet(&mut h, 0, DVec3::new(0.5, 0.0, 0.0), 0.1, false).unwrap();
        assert!(m.starts_with("Rounded edge"), "{m}");
        let n = sumi_geom::paint::face_count(&d.entities()[0]);
        assert!(n > 6, "{n}");
        assert!(h.undo(&mut d));
        assert_eq!(sumi_geom::paint::face_count(&d.entities()[0]), 6);
        let c = d.fillet(&mut h, 0, DVec3::new(0.02, 0.02, 0.02), 0.1, true).unwrap();
        assert!(c.starts_with("Chamfered corner"), "{c}");
        assert!(d.fillet(&mut h, 5, DVec3::ZERO, 0.1, false).is_err());
    }

    #[test]
    fn a_polyline_is_divided_and_broken() {
        let mut d = design();
        let mut h = History::default();
        let poly = serde_json::from_value(json!({"entity": "POLYLINE", "id": "P", "layer": "0", "pts": [0., 0., 0., 4., 0., 0., 4., 0., 3.], "iparam": [0]})).unwrap();
        d.project.models[0].entities.push(poly);
        let m = d.cut_curve(&mut h, 1, DVec3::new(2.0, 0.0, 0.1), None).unwrap();
        assert_eq!(m, "Divided into two pieces");
        assert_eq!(d.entities().len(), 3);
        assert_eq!(d.entities()[1].pts, vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
        assert_eq!(d.entities()[2].pts, vec![2.0, 0.0, 0.0, 4.0, 0.0, 0.0, 4.0, 0.0, 3.0]);
        assert!(h.undo(&mut d));
        assert_eq!(d.entities().len(), 2);
        // between two points the middle goes
        let m = d.cut_curve(&mut h, 1, DVec3::new(1.0, 0.0, 0.0), Some(DVec3::new(4.0, 0.0, 1.0))).unwrap();
        assert_eq!(m, "Broke into two pieces");
        assert!(d.cut_curve(&mut h, 0, DVec3::ZERO, None).is_err());
    }

    #[test]
    fn push_pull_moves_a_face_out_and_in() {
        let mut d = design();
        let mut h = History::default();
        // the top of the unit box, 0.5 up
        let m = d.push_pull(&mut h, 0, DVec3::new(0.5, 1.0, 0.5), 0.5).unwrap();
        assert!(m.starts_with("Face pushed"), "{m}");
        let top = d.entities()[0].extra["faces"].to_string();
        assert!(top.contains("1.5"), "{top}");
        assert!(h.undo(&mut d));
        assert!(d.push_pull(&mut h, 0, DVec3::new(0.5, 1.0, 0.5), 0.0).is_err());
    }

    #[test]
    fn a_profile_is_turned_and_a_box_stretched() {
        let mut d = design();
        let mut h = History::default();
        let prof = serde_json::from_value(json!({"entity": "POLYLINE", "id": "R", "layer": "0", "pts": [1., 0., 0., 1., 2., 0., 0.5, 2., 0.], "iparam": [0]})).unwrap();
        d.project.models[0].entities.push(prof);
        let m = d.revolve(&mut h, &[1], DVec3::ZERO, DVec3::Y, 360.0).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(d.entities()[2].entity, "MESH");
        assert!(sumi_geom::paint::face_count(&d.entities()[2]) > 4);
        assert!(h.undo(&mut d));
        assert_eq!(d.entities().len(), 2);
        // the box's top is cut at y = 0.5 and everything above moves 2 up: it is 3 high now
        assert_eq!(d.stretch(&mut h, &[0], DVec3::new(0.0, 0.5, 0.0), DVec3::Y, 2.0).unwrap(), 1);
        let faces = d.entities()[0].extra["faces"].to_string();
        assert!(faces.contains("3.0") || faces.contains("3,") || faces.contains("3]"), "{faces}");
        assert!(d.stretch(&mut h, &[0], DVec3::new(0.0, 50.0, 0.0), DVec3::Y, 2.0).is_err());
    }

    #[test]
    fn a_plane_trims_a_box_and_can_keep_both_halves() {
        let mut d = design();
        let mut h = History::default();
        let m = d.trim(&mut h, &[0], DVec3::new(0.0, 0.5, 0.0), DVec3::Y, Some(-1)).unwrap();
        assert!(m.starts_with("1 cut"), "{m}");
        let f = d.entities()[0].extra["faces"].to_string();
        assert!(!f.contains("1.0,1.0") || f.contains("0.5"), "{f}");
        assert!(h.undo(&mut d));
        d.trim(&mut h, &[0], DVec3::new(0.0, 0.5, 0.0), DVec3::Y, None).unwrap();
        assert_eq!(d.entities().len(), 2);
    }

    #[test]
    fn explode_splits_a_mesh_into_its_faces_and_undoes() {
        let mut d = design();
        let mut h = History::default();
        let (made, n) = d.explode(&mut h, &[0]).unwrap();
        assert_eq!((made.len(), n, d.entities().len()), (6, 1, 6));
        let ids: std::collections::HashSet<_> = d.entities().iter().map(|e| e.id.clone()).collect();
        assert_eq!(ids.len(), 6);
        assert!(d.explode(&mut h, &[0]).is_err());
        assert!(h.undo(&mut d));
        assert_eq!((d.entities().len(), sumi_geom::paint::face_count(&d.entities()[0])), (1, 6));
    }

    #[test]
    fn a_mesh_offset_grows_and_a_shell_is_hollow() {
        let mut d = design();
        let mut h = History::default();
        d.offset_mesh(&mut h, &[0], 0.5, false).unwrap();
        let f = sumi_geom::paint::face_count(&d.entities()[0]);
        assert!(f >= 6, "{f}");
        assert!(d.offset_mesh(&mut h, &[0], 0.0, false).is_err());
        assert!(h.undo(&mut d));
        assert_eq!(sumi_geom::paint::face_count(&d.entities()[0]), 6);
        d.offset_mesh(&mut h, &[0], -0.1, true).unwrap();
        assert!(sumi_geom::paint::face_count(&d.entities()[0]) > 6);
    }

    #[test]
    fn cut_then_subdivide_then_undo() {
        let mut d = design();
        let mut h = History::default();
        let c = d.loop_cut(&mut h, 0, DVec3::ZERO, DVec3::Z, 2, 0.5).unwrap();
        assert_eq!((c.faces, c.closed), (4, true));
        assert_eq!(sumi_geom::paint::face_count(&d.entities()[0]), 6 + 4 * 2);
        d.subdivide(&mut h, &[0], 1).unwrap();
        assert_eq!(sumi_geom::paint::face_count(&d.entities()[0]), (2 + 4 * 3) * 4 * 2 - 0 * 0 + 0);
        assert!(h.undo(&mut d) && h.undo(&mut d));
        assert_eq!(sumi_geom::paint::face_count(&d.entities()[0]), 6);
        assert!(d.loop_preview(0, DVec3::new(0.0, 0.1, 0.0), 1, 0.5).is_some());
        let w = d.weld(&mut h, &[0], 0.001, true).unwrap();
        assert_eq!(w, WeldDone { welded: 0, dropped: 0, modified: vec![0], deleted: vec![] });
    }
}
