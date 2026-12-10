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
