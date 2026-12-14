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

/// ARRAY: copies of the selection, each by one of `ms` (the original stays), all in one Undo step.
pub fn array(d: &mut Design, hist: &mut History, which: &[usize], ms: &[DMat4]) -> Outcome {
    let mut out = Outcome::default();
    let mut step = Vec::new();
    let mut at = d.entities().len();
    for m in ms {
        for &i in which {
            let Some(old) = d.entities().get(i).cloned() else { continue };
            let mut e = old.clone();
            if !xform::transform(&mut e, m) {
                if !out.skipped.contains(&old.id) {
                    out.skipped.push(old.id);
                }
                continue;
            }
            e.id = d.new_id();
            out.created.push(at);
            step.push(Change::Insert { at, e: Box::new(e) });
            at += 1;
        }
    }
    history::apply(d, &step);
    hist.push(step);
    out
}

/// A rectangular array's matrices: `counts` copies along X, Y and Z, `spacing` apart (the first, at 0, is the original
/// and isn't in the list).
pub fn rectangular(counts: [u32; 3], spacing: DVec3) -> Vec<DMat4> {
    let mut v = Vec::new();
    for k in 0..counts[2].max(1) {
        for j in 0..counts[1].max(1) {
            for i in 0..counts[0].max(1) {
                if i + j + k > 0 {
                    v.push(DMat4::from_translation(spacing * DVec3::new(i as f64, j as f64, k as f64)));
                }
            }
        }
    }
    v
}

/// A polar array's matrices: `n` items in all, `angle` degrees apart about the axis through `centre`; if they
/// `rotate` each turns as it goes round, else it only moves (`about` is a point of the selection that goes round).
pub fn polar(centre: DVec3, axis: DVec3, n: u32, angle: f64, rotate: bool, about: DVec3) -> Vec<DMat4> {
    (1..n.max(1))
        .map(|k| {
            let r = xform::rotation(centre, axis, angle * k as f64);
            if rotate {
                r
            } else {
                DMat4::from_translation(r.transform_point3(about) - about)
            }
        })
        .collect()
}

/// `EntityArray.Path`: the copies along a path (`closed`: it goes round). `n` items in all, each `distance` from
/// the one before along the path (<= 0 spreads them over it); `base` (the path's start by default) goes to each
/// point; with `align` the items also turn as the path's direction turns.
pub fn along_path(path: &[DVec3], closed: bool, n: u32, distance: f64, base: Option<DVec3>, align: bool) -> Result<Vec<DMat4>, String> {
    let mut pts: Vec<DVec3> = Vec::new();
    for p in path {
        if pts.last().is_none_or(|q| q.distance(*p) >= 1e-9) {
            pts.push(*p);
        }
    }
    if pts.len() < 2 {
        return Err("The path has no length".into());
    }
    let n = n.max(2) as usize;
    let segs = if closed { pts.len() } else { pts.len() - 1 };
    let len: f64 = (0..segs).map(|i| pts[i].distance(pts[(i + 1) % pts.len()])).sum();
    let step = if distance <= 0.0 { len / if closed { n as f64 } else { n as f64 - 1.0 } } else { distance };
    if !closed && (n as f64 - 1.0) * step > len * (1.0 + 1e-9) {
        return Err(format!("{n} items at {step:.3} do not fit on the path ({len:.3} long)"));
    }
    let at = |mut s: f64| -> (DVec3, DVec3) {
        for i in 0..segs {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let l = a.distance(b);
            if s < l || i == segs - 1 {
                return (a + (b - a) * (s.clamp(0.0, l) / l), (b - a) / l);
            }
            s -= l;
        }
        (pts[0], DVec3::X)
    };
    let base = base.unwrap_or(pts[0]);
    let (_, t0) = at(0.0);
    Ok((1..n)
        .map(|k| {
            let mut s = k as f64 * step;
            if closed {
                s -= (s / len).floor() * len;
            }
            let (p, t) = at(s.min(len));
            let mut m = DMat4::from_translation(p);
            if align {
                let axis = t0.cross(t);
                if axis.length() > 1e-9 {
                    m *= DMat4::from_axis_angle(axis.normalize(), t0.dot(t).clamp(-1.0, 1.0).acos());
                } else if t0.dot(t) < 0.0 {
                    let up = if t0.y.abs() < 0.9 { DVec3::Y } else { DVec3::X };
                    m *= DMat4::from_axis_angle(t0.cross(up).normalize(), std::f64::consts::PI);
                }
            }
            m * DMat4::from_translation(-base)
        })
        .collect())
}

/// MOVE / COPY by a displacement.
pub fn translate(d: &mut Design, hist: &mut History, which: &[usize], delta: DVec3, copy: bool) -> Outcome {
    transform(d, hist, which, DMat4::from_translation(delta), copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi_file::library;

    #[test]
    fn copies_go_along_a_path_and_turn_with_it() {
        // an L: 4 m along X, then 4 m along -Z
        let path = [DVec3::ZERO, DVec3::new(4.0, 0.0, 0.0), DVec3::new(4.0, 0.0, -4.0)];
        let ms = along_path(&path, false, 5, 0.0, None, false).unwrap();
        let at: Vec<DVec3> = ms.iter().map(|m| m.transform_point3(DVec3::ZERO)).collect();
        assert_eq!(at.len(), 4);
        assert!((at[0] - DVec3::new(2.0, 0.0, 0.0)).length() < 1e-9 && (at[1] - DVec3::new(4.0, 0.0, 0.0)).length() < 1e-9);
        assert!((at[3] - DVec3::new(4.0, 0.0, -4.0)).length() < 1e-9);
        // turned: a point 1 m along X from the start goes along -Z once the path does
        let ms = along_path(&path, false, 5, 0.0, None, true).unwrap();
        let q = ms[3].transform_point3(DVec3::X);
        assert!((q - DVec3::new(4.0, 0.0, -5.0)).length() < 1e-9, "{q}");
        // too many at a distance, and a closed one goes round
        assert!(along_path(&path, false, 5, 3.0, None, false).is_err());
        let sq = [DVec3::ZERO, DVec3::X * 2.0, DVec3::new(2.0, 0.0, 2.0), DVec3::Z * 2.0];
        let ms = along_path(&sq, true, 4, 0.0, None, false).unwrap();
        assert!((ms[1].transform_point3(DVec3::ZERO) - DVec3::new(2.0, 0.0, 2.0)).length() < 1e-9);
    }

    fn design() -> Design {
        let text = r#"{"format":"sumi-e","version":30,"Models":[{"name":"Model","entities":[
            {"entity":"LINE","id":"A1","layer":"0","pts":[0,0,0,1,0,0]},
            {"entity":"INSERT","id":"A2","layer":"0","pts":[0,0,0]},
            {"entity":"MESH","id":"A3","layer":"0","pts":[0,0,0],"faces":[[0,0,0,1,0,0,0,0,1]]}]}]}"#;
        Design::load_bytes(text.as_bytes(), &library::defaults()).unwrap()
    }

    #[test]
    fn arrays_make_the_copies_of_their_kind() {
        let r = rectangular([3, 2, 1], DVec3::new(2.0, 5.0, 0.0));
        assert_eq!(r.len(), 5);
        assert_eq!(r[1].transform_point3(DVec3::ZERO), DVec3::new(4.0, 0.0, 0.0));
        assert_eq!(r[2].transform_point3(DVec3::ZERO), DVec3::new(0.0, 5.0, 0.0));
        // six round a centre, 60 degrees apart
        let p = polar(DVec3::ZERO, DVec3::Y, 6, 60.0, true, DVec3::X);
        assert_eq!(p.len(), 5);
        let q = p[1].transform_point3(DVec3::X);
        assert!((q.x + 0.5).abs() < 1e-9 && (q.z.abs() - 3f64.sqrt() / 2.0).abs() < 1e-9, "{q:?}");
        // not turning: the point goes round, the item keeps its way
        let n = polar(DVec3::ZERO, DVec3::Y, 2, 180.0, false, DVec3::X);
        assert!((n[0].transform_point3(DVec3::X) - DVec3::new(-1.0, 0.0, 0.0)).length() < 1e-9);
        assert!((n[0].transform_vector3(DVec3::X) - DVec3::X).length() < 1e-9);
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
