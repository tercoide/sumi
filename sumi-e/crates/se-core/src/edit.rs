//! Editing the Model's entities, as Gambas sumi-e's `Cmd` does it for the tools: DELETE, MOVE, COPY, ROTATE, SCALE
//! and MIRROR on a selection, each one Undo step (the shared `sumi_cad::History`). Each entity is transformed as
//! its class does it (`sumi_cad::xform`); the copies get new handles and go to the end of the Model.

use glam::{DMat4, DVec3};
use sumi_cad::history::{self, Change, History, Target};
use sumi_cad::xform;
use sumi_file::Entity;

use crate::Design;

impl Design {
    /// The Model being drawn (`Design.Model`): the first that isn't auxiliary.
    pub fn model_index(&self) -> Option<usize> {
        match self.project.models.get(self.current) {
            Some(m) if !m.is_auxiliar => Some(self.current),
            _ => self.project.models.iter().position(|m| !m.is_auxiliar),
        }
    }

    pub fn entities(&self) -> &[Entity] {
        match self.model_index() {
            Some(i) => &self.project.models[i].entities,
            None => &[],
        }
    }
}

impl Target for Design {
    fn entities_mut(&mut self) -> &mut Vec<Entity> {
        let i = self.model_index().expect("a design has a Model");
        &mut self.project.models[i].entities
    }

    fn changed(&mut self, _structural: bool, _touched: &[usize]) {
        self.dirty = true;
        self.rebuild = true;
    }
}

impl Design {
    /// The Assets attached to walls, slabs... follow them (`Hosting.SyncAll`): the indices of those that moved or were
    /// freed. `opening`: the first time after reading a file.
    pub fn sync_hosts(&mut self, opening: bool) -> Vec<usize> {
        let Some(mi) = self.model_index() else { return Vec::new() };
        let mut ents = std::mem::take(&mut self.project.models[mi].entities);
        let changed = sumi_geom::hosting::sync(&self.project, &mut ents, opening);
        self.project.models[mi].entities = ents;
        if !changed.is_empty() {
            self.dirty = true;
        }
        changed
    }
}

/// What a command did: the entities it made (their indices), changed, and the ones it couldn't (their ids).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Outcome {
    pub created: Vec<usize>,
    pub modified: Vec<usize>,
    pub skipped: Vec<String>,
}

/// `Cmd DELETE`: the entities go, in one step. How many.
pub fn delete(d: &mut Design, hist: &mut History, which: &[usize]) -> usize {
    history::delete(d, hist, which.to_vec())
}

/// MOVE, ROTATE, SCALE, MIRROR (`ApplyTransform`): each entity transformed by `m`; with `keep` the originals stay
/// and transformed copies are made (`COPY`, MIRROR keeping them).
pub fn transform(d: &mut Design, hist: &mut History, which: &[usize], m: DMat4, keep: bool) -> Outcome {
    let mut out = Outcome::default();
    let mut step = Vec::new();
    let mut copies = Vec::new();
    for &i in which {
        let Some(old) = d.entities().get(i).cloned() else { continue };
        let mut e = old.clone();
        if !xform::transform(&mut e, &m) {
            out.skipped.push(old.id);
            continue;
        }
        if keep {
            e.id = d.new_id();
            copies.push(e);
        } else {
            out.modified.push(i);
            step.push(Change::Set { at: i, old: Box::new(old), new: Box::new(e) });
        }
    }
    let start = d.entities().len();
    for (k, e) in copies.into_iter().enumerate() {
        out.created.push(start + k);
        step.push(Change::Insert { at: start + k, e: Box::new(e) });
    }
    history::apply(d, &step);
    hist.push(step);
    out
}

/// MOVE / COPY by a displacement.
pub fn translate(d: &mut Design, hist: &mut History, which: &[usize], delta: DVec3, copy: bool) -> Outcome {
    transform(d, hist, which, DMat4::from_translation(delta), copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi_file::library;

    fn design() -> Design {
        let text = r#"{"format":"sumi-e","version":30,"Models":[{"name":"Model","entities":[
            {"entity":"LINE","id":"A1","layer":"0","pts":[0,0,0,1,0,0]},
            {"entity":"INSERT","id":"A2","layer":"0","pts":[0,0,0]},
            {"entity":"MESH","id":"A3","layer":"0","pts":[0,0,0],"faces":[[0,0,0,1,0,0,0,0,1]]}]}]}"#;
        Design::load_bytes(text.as_bytes(), &library::defaults()).unwrap()
    }

    #[test]
    fn move_copy_delete_and_undo() {
        let mut d = design();
        let mut h = History::default();
        d.dirty = false;
        let o = translate(&mut d, &mut h, &[0, 1, 2], DVec3::new(0.0, 2.0, 0.0), false);
        assert_eq!(o.modified, [0, 2]);
        assert_eq!(o.skipped, ["A2"], "an INSERT is 2D");
        assert_eq!(d.entities()[0].pts, [0.0, 2.0, 0.0, 1.0, 2.0, 0.0]);
        assert_eq!(d.entities()[2].extra["faces"][0][1], 2.0);
        assert!(d.dirty && d.rebuild);
        // a copy: new handle, at the end; the original stays
        let n = d.entities().len();
        let o = transform(&mut d, &mut h, &[0], xform::rotation(DVec3::ZERO, DVec3::Y, 180.0), true);
        assert_eq!(o.created, [n]);
        assert_ne!(d.entities()[n].id, "A1");
        assert!((d.entities()[n].pts[3] + 1.0).abs() < 1e-9);
        assert_eq!(delete(&mut d, &mut h, &[0, n]), 2);
        assert_eq!(d.entities().len(), 2);
        // three steps back: as it was read
        assert!(h.undo(&mut d) && h.undo(&mut d) && h.undo(&mut d));
        assert_eq!(d.entities().len(), 3);
        assert_eq!(d.entities()[0].pts, [0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert!(!h.can_undo());
    }
}
