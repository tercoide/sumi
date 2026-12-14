//! The NURBS surface as sumi-e edits it: the test patch it is drawn as (`cadNurbsSurface.TestPatch`), its control
//! points moved one at a time (its grips) and a surface fitted to faces of a MESH (Cmd `NURBSFIT`).

use glam::DVec3;
use serde_json::{json, Value};
use sumi_cad::history::{self, Change, History};
use sumi_cad::xform;
use sumi_file::Entity;
use sumi_geom::nurbs::{uniform_knots, NurbsSurface};

use crate::Design;

/// A bicubic 4 x 4 patch of 3 x 3 m at `base` in the plane of `normal`: the 4 inner points raised 1.5 m and one of
/// them heavier, so the surface is rational.
pub fn test_patch(base: DVec3, normal: DVec3) -> NurbsSurface {
    let [x, y, n] = xform::local_axes(normal).unwrap_or([DVec3::X, DVec3::NEG_Z, DVec3::Y]);
    let mut control_points = Vec::new();
    let mut weights = vec![1.0; 16];
    for iv in 0..4 {
        for iu in 0..4 {
            let up = if (1..3).contains(&iu) && (1..3).contains(&iv) { 1.5 } else { 0.0 };
            let p = base + x * iu as f64 + y * iv as f64 + n * up;
            control_points.extend([p.x, p.y, p.z]);
        }
    }
    weights[5] = 3.0;
    NurbsSurface {
        name: "NurbsSurface".into(),
        count_u: 4,
        count_v: 4,
        degree_u: 3,
        degree_v: 3,
        knots_u: uniform_knots(4, 3),
        knots_v: uniform_knots(4, 3),
        weights,
        control_points,
        ..Default::default()
    }
}

fn surface(e: &Entity) -> Option<NurbsSurface> {
    e.extra.get("nurbs").and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// The control points of a NURBSSURFACE, in rows of v, and how many a row has; empty for anything else.
pub fn control_points(e: &Entity) -> (Vec<DVec3>, usize) {
    match surface(e).filter(|_| e.entity == "NURBSSURFACE") {
        Some(s) => (s.control_points.chunks_exact(3).map(|p| DVec3::new(p[0], p[1], p[2])).collect(), s.count_u),
        None => (Vec::new(), 0),
    }
}

/// The surface with its control point `k` at `to`.
pub fn with_control_point(e: &Entity, k: usize, to: DVec3) -> Option<Entity> {
    let mut x = e.clone();
    let points = x.extra.get_mut("nurbs")?.get_mut("ControlPoints")?.as_array_mut()?;
    for (i, v) in to.to_array().into_iter().enumerate() {
        *points.get_mut(k * 3 + i)? = json!(v);
    }
    Some(x)
}

impl Design {
    /// A grip of a NURBS surface dragged: control point `k` of entity `i` goes to `to`, one Undo step.
    pub fn move_control_point(&mut self, hist: &mut History, i: usize, k: usize, to: DVec3) -> Result<(), String> {
        let old = self.entities().get(i).cloned().ok_or("No such surface")?;
        let new = with_control_point(&old, k, to).ok_or("No such control point")?;
        let step = vec![Change::Set { at: i, old: Box::new(old), new: Box::new(new) }];
        history::apply(self, &step);
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
        Ok(())
    }

    /// `NURBSFIT`: a surface of `density` x `density` control points fitted to the `picked` faces of the MESH `i`;
    /// `replace` takes those faces out of the mesh. One Undo step; the surface's index and what to say.
    pub fn nurbs_fit(&mut self, hist: &mut History, i: usize, picked: &[usize], density: usize, replace: bool) -> Result<(usize, String), String> {
        let e = self.entities().get(i).filter(|e| e.entity == "MESH").cloned().ok_or("NURBS from faces works on the faces of a MESH")?;
        let (faces, looks) = sumi_geom::imprint::mesh_of(&e);
        let chosen: Vec<Vec<DVec3>> = picked.iter().filter_map(|&k| faces.get(k).cloned()).collect();
        if chosen.is_empty() {
            return Err("Click the faces to convert first".into());
        }
        let (s, max, _) = sumi_geom::nurbs::fit(&chosen, density, density, 3)?;
        let message = format!("NURBS surface {} x {}, max deviation {max:.3} m", s.count_u, s.count_v);
        let mut j = json!({"entity": "NURBSSURFACE", "layer": e.layer, "linetype": e.linetype, "color": e.color, "linewidth": e.linewidth,
            "pts": s.control_points[..3], "nurbs": s});
        if let Some(t) = e.extra.get("texture") {
            j["texture"] = t.clone();
        }
        let mut new: Entity = serde_json::from_value(j).map_err(|x| x.to_string())?;
        new.id = self.new_id();
        let at = self.entities().len();
        let mut step = vec![Change::Insert { at, e: Box::new(new) }];
        let mut index = at;
        if replace {
            let keep: Vec<usize> = (0..faces.len()).filter(|k| !picked.contains(k)).collect();
            if keep.is_empty() {
                step.push(Change::Remove { at: i, e: Box::new(e) });
                index -= 1;
            } else {
                let mut x = e.clone();
                x.extra.insert("faces".into(), json!(keep.iter().map(|&k| faces[k].iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
                for (key, finish) in [("face_finishes", true), ("face_textures", false)] {
                    let names: Vec<String> = keep.iter().map(|&k| looks.get(k).map(|l| if finish { l.0.clone() } else { l.1.clone() }).unwrap_or_default()).collect();
                    if names.iter().any(|n| !n.is_empty()) {
                        x.extra.insert(key.into(), Value::from(names));
                    } else {
                        x.extra.remove(key);
                    }
                }
                step.push(Change::Set { at: i, old: Box::new(e), new: Box::new(x) });
            }
        }
        history::apply(self, &step);
        hist.push(step);
        self.dirty = true;
        self.rebuild = true;
        Ok((index, message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi_file::library;

    fn design() -> Design {
        let j = json!({"format": "sumi-e", "version": 30, "Models": [{"name": "Model", "entities": [
            {"entity": "MESH", "id": "1", "layer": "0", "pts": [0, 0, 0], "faces": [[0, 0, 0, 1, 0, 0, 1, 0, -1, 0, 0, -1], [1, 0, 0, 2, 0.5, 0, 2, 0.5, -1, 1, 0, -1]]}]}]});
        Design::load_bytes(j.to_string().as_bytes(), &library::defaults()).unwrap()
    }

    #[test]
    fn a_surface_fitted_to_faces_and_a_grip_moved() {
        let mut d = design();
        let mut h = History::default();
        // one face replaced: the mesh keeps the other
        let (at, _) = d.nurbs_fit(&mut h, 0, &[1], 4, true).unwrap();
        assert_eq!((at, d.entities().len()), (1, 2));
        assert_eq!(d.entities()[0].extra["faces"].as_array().unwrap().len(), 1);
        let (points, row) = control_points(&d.entities()[1]);
        assert_eq!((points.len(), row), (16, 4));
        let to = DVec3::new(5.0, 6.0, 7.0);
        d.move_control_point(&mut h, 1, 3, to).unwrap();
        assert_eq!(control_points(&d.entities()[1]).0[3], to);
        assert!(d.move_control_point(&mut h, 1, 16, to).is_err());
        h.undo(&mut d);
        h.undo(&mut d);
        assert_eq!((d.entities().len(), d.entities()[0].extra["faces"].as_array().unwrap().len()), (1, 2));
        // all the faces replaced: the mesh goes
        let (at, _) = d.nurbs_fit(&mut h, 0, &[0, 1], 5, true).unwrap();
        assert_eq!((at, d.entities().len(), d.entities()[0].entity.as_str()), (0, 1, "NURBSSURFACE"));
    }
}
