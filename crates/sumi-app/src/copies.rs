//! Repeated floors (`designer.SyncCopies`, `SyncModel`): a floor with several storeys is drawn once, on its first;
//! the others get real copies of its BIM elements (not nodes, footings, shafts, the terrain, strip footings, lifts
//! or a lift's walls), with id `<original>~<k>`, so the calculation, the bill and the export see ordinary elements.
//! Copies follow their original (an edited copy goes back to it), keep their own place and nodes, and go when their
//! original or storey does. Outside the undo, like the structure's sync.

use std::collections::{HashMap, HashSet};

use sumi_file::data::ElementData;
use sumi_file::Entity;

use crate::doc::Doc;

fn is_copy(id: &str) -> bool {
    id.contains('~')
}

/// Brings the copies in line with their originals; true if anything changed.
pub fn sync(d: &mut Doc) -> bool {
    let p = &d.project;
    let Some(model) = p.models.get(d.model) else { return false };
    let ctx = sumi_geom::Ctx::with_entities(p, &[]);
    let mut lv: Vec<(String, f64, f64)> = p.levels.iter().map(|l| (l.name.clone(), l.elevation, l.height)).collect();
    lv.sort_by(|a, b| a.1.total_cmp(&b.1));
    let index: HashMap<&str, usize> = lv.iter().enumerate().map(|(i, l)| (l.0.as_str(), i)).collect();
    // what each copy should be: (original's index, storey k, its dy, the first storey's base)
    let mut wanted: Vec<(usize, usize, f64, f64)> = Vec::new();
    for f in &p.floors {
        if f.levels.len() < 2 || f.levels.iter().any(|l| !index.contains_key(l.as_str())) {
            continue;
        }
        let first = index[f.levels[0].as_str()];
        let top = lv[first].1;
        let base = if first > 0 { lv[first - 1].1 } else { lv[first].1 - lv[first].2 };
        for (i, e) in model.entities.iter().enumerate() {
            if is_copy(&e.id) || e.pts.is_empty() {
                continue;
            }
            if matches!(e.entity.as_str(), "NODE" | "FOOTING" | "DUCT" | "TERRAIN" | "STRIPFOOTING" | "LIFT") {
                continue;
            }
            let Some(data) = e.element() else { continue };
            if matches!(&data, ElementData::ShearWall(w) if !w.lift.is_empty()) {
                continue;
            }
            let (lo, hi) = e.points().map(|q| q[1]).fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
            if ctx.storey_of(&e.entity, lo, hi) != Some(first) {
                continue;
            }
            for k in 1..f.levels.len() {
                wanted.push((i, k, lv[index[f.levels[k].as_str()]].1 - top, base));
            }
        }
    }
    let ents = &mut d.project.models[d.model].entities;
    let mut changed = false;
    let pos: HashMap<String, usize> = ents.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
    let mut keep: HashSet<String> = HashSet::new();
    let mut new: Vec<Entity> = Vec::new();
    for &(i, k, dy, base) in &wanted {
        let master = ents[i].clone();
        let id = format!("{}~{k}", master.id);
        keep.insert(id.clone());
        let place = |c: &mut Entity| {
            for (q, m) in c.pts.chunks_exact_mut(3).zip(master.pts.chunks_exact(3)) {
                q[0] = m[0];
                q[1] = m[1].max(base) + dy;
                q[2] = m[2];
            }
        };
        match pos.get(&id) {
            Some(&j) => {
                let c = &mut ents[j];
                let before = (c.pts.clone(), c.data.clone(), c.color, c.layer.clone());
                if c.pts.len() != master.pts.len() {
                    c.pts = master.pts.clone();
                }
                place(c);
                // its data: the original's, but where it is and its nodes (`TakeFrom`, `OwnFields`)
                let mut data = master.element().map(|x| x.to_json()).unwrap_or_default();
                let mine = c.element().map(|x| x.to_json()).unwrap_or_default();
                for f in ElementData::own_fields(&c.entity).iter().chain(ElementData::node_fields(&c.entity)) {
                    match mine.get(*f) {
                        Some(v) => {
                            data.insert((*f).into(), v.clone());
                        }
                        None => {
                            data.remove(*f);
                        }
                    }
                }
                c.data = Some(data);
                c.fparam = None;
                c.iparam = None;
                c.sparam = None;
                c.color = master.color;
                c.layer = master.layer.clone();
                if before != (c.pts.clone(), c.data.clone(), c.color, c.layer.clone()) {
                    changed = true;
                }
            }
            None => {
                let mut c = master.clone();
                c.id = id;
                place(&mut c);
                if let Some(x) = master.element() {
                    let mut data = x.to_json();
                    for f in ElementData::node_fields(&c.entity) {
                        data.insert((*f).into(), serde_json::json!(""));
                    }
                    c.data = Some(data);
                    c.fparam = None;
                    c.iparam = None;
                    c.sparam = None;
                }
                new.push(c);
                changed = true;
            }
        }
    }
    let n = ents.len();
    ents.retain(|e| !is_copy(&e.id) || keep.contains(&e.id));
    changed |= ents.len() != n;
    ents.extend(new);
    if changed {
        d.dirty = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level 1 as three storeys: its elements copied 3 and 6 m up, with their nodes; back to one, they go.
    #[test]
    fn storeys_get_copies() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut d = Doc::from_project(p);
        // the structure and walls only: installations hosted on the roof slab go up with it and would stay in the
        // top storey (right, but not what this test is about)
        d.entities_mut().retain(|e| matches!(e.entity.as_str(), "WALL" | "BEAM" | "SLAB" | "COLUMN" | "NODE" | "FOOTING"));
        d.rebuild_all();
        let originals: Vec<(String, String, f64)> = d.entities().iter().filter(|e| matches!(e.entity.as_str(), "WALL" | "BEAM" | "SLAB")).map(|e| (e.id.clone(), e.entity.clone(), e.pts[1])).collect();
        crate::floors::set_storeys(&mut d, "Level 1", 3).unwrap();
        let by: HashMap<&str, &Entity> = d.entities().iter().map(|e| (e.id.as_str(), e)).collect();
        let copies = d.entities().iter().filter(|e| is_copy(&e.id)).count();
        assert!(copies > 20, "{copies} copies");
        // a wall of Level 1 (at 3 m) has its copies at 6 and 9 m
        let (wid, _, wy) = originals.iter().find(|o| o.1 == "WALL" && (o.2 - 3.0).abs() < 1e-9).cloned().unwrap();
        assert!((by[format!("{wid}~1").as_str()].pts[1] - (wy + 3.0)).abs() < 1e-9);
        assert!((by[format!("{wid}~2").as_str()].pts[1] - (wy + 6.0)).abs() < 1e-9);
        // a copied beam got nodes of its own
        let beam = d.entities().iter().find(|e| e.entity == "BEAM" && is_copy(&e.id)).unwrap();
        let Some(ElementData::Member(m)) = beam.element() else { panic!() };
        assert!(!m.node_i.is_empty() && !m.node_j.is_empty() && !is_copy(&m.node_i));
        // what isn't copied: nodes, footings
        assert!(!d.entities().iter().any(|e| is_copy(&e.id) && matches!(e.entity.as_str(), "NODE" | "FOOTING")));
        crate::floors::set_storeys(&mut d, "Level 1", 1).unwrap();
        assert_eq!(d.entities().iter().filter(|e| is_copy(&e.id)).count(), 0);
    }
}
