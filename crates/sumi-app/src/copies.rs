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

    /// Level 1 as three storeys, separated: single floors whose elements are real ones
    #[test]
    fn separate_storeys() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut d = Doc::from_project(p);
        d.entities_mut().retain(|e| matches!(e.entity.as_str(), "WALL" | "BEAM" | "SLAB" | "COLUMN" | "NODE" | "FOOTING" | "ELECBOX"));
        d.rebuild_all();
        crate::floors::set_storeys(&mut d, "Level 1", 3).unwrap();
        let copies = d.entities().iter().filter(|e| is_copy(&e.id)).count();
        let n = explode_floor(&mut d, "Level 1").unwrap();
        assert_eq!(n, copies);
        assert_eq!(d.entities().iter().filter(|e| is_copy(&e.id)).count(), 0);
        let names: Vec<&str> = d.project.floors.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(d.project.floors.len(), 5, "{names:?}");
        assert!(d.project.floors.iter().all(|f| f.levels.len() == 1));
        // a box of a separated storey names a wall of its own storey, not the first's
        let ids: HashSet<&str> = d.entities().iter().map(|e| e.id.as_str()).collect();
        for e in d.entities() {
            if let Some(ElementData::ElecBox(b)) = e.element() {
                assert!(b.host.is_empty() || ids.contains(b.host.as_str()), "{} names {}", e.id, b.host);
            }
        }
    }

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

/// Separate storeys (`designer.ExplodeFloor`): a floor of repeated storeys becomes single floors; the copies become
/// elements with new ids, what they named (their wall, their boxes...) becomes their storey's, the levels they name
/// shift with them, the rooms are copied per storey and the circuits take the new ids. Not undoable, like the tables.
pub fn explode_floor(d: &mut Doc, floor: &str) -> Result<usize, String> {
    let Some(f) = d.project.floors.iter().find(|f| f.name == floor).cloned() else { return Err(format!("Unknown floor {floor}")) };
    if f.levels.len() < 2 {
        return Err(format!("Floor {} has only one storey", f.name));
    }
    if let Some(l) = f.levels.iter().find(|l| !d.project.levels.iter().any(|x| &x.name == *l)) {
        return Err(format!("Level {l} does not exist"));
    }
    sync(d);
    let mut names: Vec<(f64, String)> = d.project.levels.iter().map(|l| (l.elevation, l.name.clone())).collect();
    names.sort_by(|a, b| a.0.total_cmp(&b.0));
    let names: Vec<String> = names.into_iter().map(|x| x.1).collect();
    // every copy of this floor's storeys gets a new id: copy id -> (new id, k)
    let ks = f.levels.len();
    let copies: Vec<(String, usize)> = d
        .entities()
        .iter()
        .filter_map(|e| {
            let (_, k) = e.id.rsplit_once('~')?;
            let k: usize = k.parse().ok()?;
            (k >= 1 && k < ks).then(|| (e.id.clone(), k))
        })
        .collect();
    // only the copies of this floor: their original stands on its first level
    let first = f.levels[0].clone();
    let ctx = sumi_geom::Ctx::with_entities(&d.project, &[]);
    let first_ix = {
        let mut lv: Vec<f64> = d.project.levels.iter().map(|l| l.elevation).collect();
        lv.sort_by(f64::total_cmp);
        let y = d.project.levels.iter().find(|l| l.name == first).map(|l| l.elevation).unwrap_or(0.0);
        lv.iter().position(|v| (*v - y).abs() < 1e-9)
    };
    let originals: HashMap<&str, &Entity> = d.entities().iter().map(|e| (e.id.as_str(), e)).collect();
    let mine: Vec<(String, usize)> = copies
        .into_iter()
        .filter(|(id, _)| {
            let base = id.rsplit_once('~').unwrap().0;
            originals.get(base).is_some_and(|o| {
                let (lo, hi) = o.points().map(|q| q[1]).fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
                ctx.storey_of(&o.entity, lo, hi) == first_ix
            })
        })
        .collect();
    drop(ctx);
    let mut new_id: HashMap<String, String> = HashMap::new();
    for (id, _) in &mine {
        let n = d.new_id();
        new_id.insert(id.clone(), n);
    }
    // ids in a text (one, or several with ;): a copy or its original becomes storey k's new element
    let map_ids = |v: &str, k: usize| -> Option<String> {
        if v.is_empty() {
            return None;
        }
        let mut any = false;
        let parts: Vec<String> = v
            .split(';')
            .map(|x| {
                if let Some(n) = new_id.get(&format!("{x}~{k}")) {
                    any = true;
                    n.clone()
                } else if let Some(n) = new_id.get(x) {
                    any = true;
                    n.clone()
                } else {
                    x.to_string()
                }
            })
            .collect();
        any.then(|| parts.join(";"))
    };
    let k_of: HashMap<String, usize> = mine.iter().cloned().collect();
    for e in d.entities_mut().iter_mut() {
        let Some(&k) = k_of.get(&e.id) else { continue };
        let nodes = ElementData::node_fields(&e.entity);
        if let Some(map) = e.data.as_mut() {
            for (key, v) in map.iter_mut() {
                if nodes.contains(&key.as_str()) {
                    continue;
                }
                let Some(s) = v.as_str() else { continue };
                if matches!(key.as_str(), "Level" | "Bottom" | "Top") {
                    // the levels it names: k storeys up (`ShiftLevels`)
                    if let Some(i) = names.iter().position(|n| n == s) {
                        if let Some(up) = names.get(i + k) {
                            *v = serde_json::json!(up);
                        }
                    }
                    continue;
                }
                if let Some(m) = map_ids(s, k) {
                    *v = serde_json::json!(m);
                }
            }
        }
        e.id = new_id[&e.id].clone();
    }
    // the rooms: one per storey with the new elements
    let mut rooms = Vec::new();
    for t in &d.project.rooms {
        for k in 1..ks {
            let members: Vec<String> = t.members.iter().filter_map(|m| new_id.get(&format!("{m}~{k}")).cloned()).collect();
            if members.is_empty() {
                continue;
            }
            let mut r = t.clone();
            r.id = String::new();
            r.name = format!("{} ({})", t.name, f.levels[k]);
            r.members = members;
            rooms.push(r);
        }
    }
    for mut r in rooms {
        if !d.project.rooms.iter().any(|x| x.name == r.name) {
            r.id = d.new_id();
            d.project.rooms.push(r);
        }
    }
    // the circuits that named copies
    for c in d.project.circuits.iter_mut() {
        if let Some(list) = c.get_mut("Members").and_then(|m| m.as_array_mut()) {
            for m in list.iter_mut() {
                if let Some(n) = m.as_str().and_then(|s| new_id.get(s)) {
                    *m = serde_json::json!(n);
                }
            }
        }
    }
    // the floor keeps its first level; each other level gets its own floor (`Reconcile`)
    if let Some(fl) = d.project.floors.iter_mut().find(|x| x.name == floor) {
        fl.levels.truncate(1);
    }
    crate::floors::reconcile_pub(d);
    d.dirty = true;
    d.refresh_levels();
    d.rebuild_all();
    Ok(mine.len())
}
