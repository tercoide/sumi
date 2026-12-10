//! A material on entities as `Materials` does it (`CanHave`, `CanAssign`, `IsClosed`, `Assigned`): MESH,
//! PARALLELEPIPED and CILINDER carry it as their `"material"` property; a mesh must be closed to have one; an entity
//! that gets one loses its own textures (it shows its material's).

use std::collections::HashMap;

use serde_json::{json, Value};
use sumi_cad::{Change, History};
use sumi_file::Entity;

use crate::Design;

/// Whether the class can have a material of its own (`Materials.CanHave`).
pub fn can_have(e: &Entity) -> bool {
    matches!(e.entity.as_str(), "MESH" | "PARALLELEPIPED" | "CILINDER")
}

/// Whether the faces close a volume: every edge between two faces (`Materials.IsClosed`, `TriMesh.Closed`), the faces'
/// points taken to the micrometre. Fewer than a triangle's worth is not closed.
pub fn is_closed(e: &Entity) -> bool {
    let Some(faces) = e.extra.get("faces").and_then(Value::as_array) else { return false };
    let key = |x: f64| (x * 1e6).round() as i64;
    let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    let mut any = false;
    for f in faces {
        let n: Vec<f64> = f.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default();
        let pts: Vec<[i64; 3]> = n.chunks_exact(3).map(|c| [key(c[0]), key(c[1]), key(c[2])]).collect();
        if pts.len() < 3 {
            continue;
        }
        any = true;
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if a == b {
                continue;
            }
            // an edge counted by its two ends in any order
            let k = if a < b { (a, b) } else { (b, a) };
            *edges.entry(k).or_default() += 1;
        }
    }
    any && edges.values().all(|&c| c == 2)
}

/// Why the entity can't have that material ("" = it can): `Materials.CanAssign`. A name that isn't in the design is
/// unknown (the library's ones are brought in first).
pub fn can_assign(d: &Design, e: &Entity, name: &str) -> String {
    if !can_have(e) {
        return format!("{} can't have a material", e.entity);
    }
    if name.is_empty() {
        return String::new();
    }
    if e.entity == "MESH" && !is_closed(e) {
        return "Only a closed mesh can have a material".into();
    }
    if !d.project.materials.iter().any(|m| m.name == name) {
        return format!("Unknown material {name}");
    }
    String::new()
}

/// What `PaintSelection` did.
#[derive(Debug, Default, PartialEq)]
pub struct Painted {
    /// Faces that got the finish (or lost it).
    pub faces: usize,
    /// Entities that aren't meshes.
    pub skipped: usize,
}

/// What `SetOnSelection` did.
#[derive(Debug, Default, PartialEq)]
pub struct Assigned {
    pub done: usize,
    pub skipped: usize,
    /// The reason of the first one skipped.
    pub why: String,
}

impl Design {
    /// `SetOnSelection`: the selected entities that can have it take material `name` ("" takes it away), in one Undo
    /// step; each then loses its own textures (`Assigned`).
    pub fn set_material_on(&mut self, hist: &mut History, which: &[usize], name: &str) -> Assigned {
        let mut out = Assigned::default();
        let Some(mi) = self.model_index() else { return out };
        let mut step = Vec::new();
        for &i in which {
            let Some(e) = self.project.models[mi].entities.get(i) else { continue };
            let why = can_assign(self, e, name);
            if !why.is_empty() {
                if out.skipped == 0 {
                    out.why = why;
                }
                out.skipped += 1;
                continue;
            }
            let mut n = e.clone();
            let props = n.props.get_or_insert_with(Default::default);
            props.insert("material".into(), json!(name));
            if !name.is_empty() {
                n.extra.shift_remove("texture");
                if let Some(Value::Array(f)) = n.extra.get_mut("face_textures") {
                    for t in f.iter_mut() {
                        *t = json!("");
                    }
                }
            }
            if n != *e {
                step.push(Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(n.clone()) });
                self.project.models[mi].entities[i] = n;
            }
            out.done += 1;
        }
        if !step.is_empty() {
            hist.push(step);
            self.dirty = true;
            self.rebuild = true;
        }
        out
    }
}

impl Design {
    /// `PaintSelection`: every face of the selected meshes takes finish `name` ("" takes it away), in one Undo step.
    /// The finish must be in the design (a library one is brought in first).
    pub fn paint_on(&mut self, hist: &mut History, which: &[usize], name: &str) -> Painted {
        let mut out = Painted::default();
        let Some(mi) = self.model_index() else { return out };
        let mut step = Vec::new();
        for &i in which {
            let Some(e) = self.project.models[mi].entities.get(i) else { continue };
            if !sumi_geom::paint::can_paint(e) {
                out.skipped += 1;
                continue;
            }
            let all: Vec<usize> = (0..sumi_geom::paint::face_count(e)).collect();
            out.faces += all.len();
            if let Some(n) = sumi_geom::paint::painted(e, &all, name) {
                step.push(Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(n.clone()) });
                self.project.models[mi].entities[i] = n;
            }
        }
        if !step.is_empty() {
            hist.push(step);
            self.dirty = true;
            self.rebuild = true;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design() -> Design {
        // a closed tetrahedron, an open triangle and a line
        let tet = json!([[0,0,0, 1,0,0, 0,1,0], [0,0,0, 0,1,0, 0,0,1], [0,0,0, 0,0,1, 1,0,0], [1,0,0, 0,0,1, 0,1,0]]);
        let text = json!({"format": "sumi-e", "version": 30, "materials": [{"Name": "Brick", "Colour": 255}],
            "Models": [{"name": "Model", "entities": [
                {"entity": "MESH", "id": "A1", "layer": "0", "faces": tet, "texture": "Wood", "face_textures": ["Wood", "", "", ""]},
                {"entity": "MESH", "id": "A2", "layer": "0", "faces": [[0,0,0, 1,0,0, 0,1,0]]},
                {"entity": "LINE", "id": "A3", "layer": "0", "pts": [0,0,0, 1,1,1]}]}]});
        Design::load_bytes(text.to_string().as_bytes(), &sumi_file::library::defaults()).unwrap()
    }

    #[test]
    fn a_closed_mesh_takes_a_material_and_loses_its_textures() {
        let mut d = design();
        let mut h = History::default();
        assert!(is_closed(&d.entities()[0]) && !is_closed(&d.entities()[1]));
        let r = d.set_material_on(&mut h, &[0, 1, 2], "Brick");
        assert_eq!((r.done, r.skipped), (1, 2));
        assert_eq!(r.why, "Only a closed mesh can have a material");
        let e = &d.entities()[0];
        assert_eq!(e.props.as_ref().unwrap()["material"], json!("Brick"));
        assert!(e.extra.get("texture").is_none());
        assert_eq!(e.extra["face_textures"], json!(["", "", "", ""]));
        assert_eq!(can_assign(&d, &d.entities()[0], "Nope"), "Unknown material Nope");
        assert_eq!(can_assign(&d, &d.entities()[2], "Brick"), "LINE can't have a material");
        // taken away, then undone
        let r = d.set_material_on(&mut h, &[0], "");
        assert_eq!(r.done, 1);
        assert_eq!(d.entities()[0].props.as_ref().unwrap()["material"], json!(""));
    }

    #[test]
    fn a_whole_mesh_is_painted_and_undone() {
        let mut d = design();
        let mut h = History::default();
        let r = d.paint_on(&mut h, &[0, 2], "Painted");
        assert_eq!(r, Painted { faces: 4, skipped: 1 });
        assert_eq!(d.entities()[0].extra["face_finishes"], json!(["Painted", "Painted", "Painted", "Painted"]));
        let r = d.paint_on(&mut h, &[0], "");
        assert_eq!(r.faces, 4);
        assert!(d.entities()[0].extra.get("face_finishes").is_none());
    }
}
