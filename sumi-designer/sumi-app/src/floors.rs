//! The building's floors (`Floors.module`): a grouping over the levels, bottom up, with a kind (foundation, floor,
//! roof, tanks) and one level per storey (a "3rd to 10th" has eight, named `name (1)`...). Elevations and heights
//! stay in the levels: a level's height goes down to the one below (the lowest's is its foundation depth), and the
//! levels are stacked from the anchor, the first not underground (`Apply`). Not undoable, like the other tables.

use std::collections::{HashMap, HashSet};

use glam::DVec3;
use serde_json::json;
use sumi_file::data::ElementData;
use sumi_file::model::{Floor, Level};

use crate::doc::Doc;

pub const KINDS: [&str; 4] = ["foundation", "floor", "roof", "tanks"];
pub const MAX_STOREYS: usize = 200;
const TOL: f64 = 0.001;
/// How far under a level a point is still in its slab, m
const IN_SLAB: f64 = 0.25;

fn sorted(d: &Doc) -> Vec<(String, f64, f64)> {
    let mut v: Vec<(String, f64, f64)> = d.project.levels.iter().map(|l| (l.name.clone(), l.elevation, l.height)).collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    v
}

/// The height of each level, down to the one below (the lowest: its own) (`Gaps`)
fn gaps(lv: &[(String, f64, f64)]) -> Vec<f64> {
    (0..lv.len()).map(|i| if i > 0 { lv[i].1 - lv[i - 1].1 } else { lv[i].2 }).collect()
}

/// The first level not underground, or the highest (`Anchor`)
fn anchor(lv: &[(String, f64, f64)]) -> usize {
    lv.iter().position(|l| l.1 >= -TOL).unwrap_or(lv.len().saturating_sub(1))
}

fn base_of(d: &Doc) -> f64 {
    let lv = sorted(d);
    lv.first().map(|l| l.1 - l.2).unwrap_or(0.0)
}

fn level_names(floor: &str, n: usize) -> Vec<String> {
    if n == 1 { vec![floor.to_string()] } else { (1..=n).map(|i| format!("{floor} ({i})")).collect() }
}

/// `Apply`: the elevations those heights give from the anchor; each level's nodes move with it, and the level-less
/// ones at the old base (the footings') follow the base (`SetElevations`, `FollowBase`).
fn apply(d: &mut Doc, names: &[String], gap: &[f64], at: usize, y: f64, old_base: f64, fresh: &[String]) {
    let n = names.len();
    let mut ys = vec![0.0; n];
    ys[at] = y;
    for k in at + 1..n {
        ys[k] = ((ys[k - 1] + gap[k]) * 1e6).round() / 1e6;
    }
    for k in (0..at).rev() {
        ys[k] = ((ys[k + 1] - gap[k + 1]) * 1e6).round() / 1e6;
    }
    // the storeys before: (old elevation, name) bottom up
    let mut before: Vec<(f64, String)> = d.project.levels.iter().filter(|l| names.contains(&l.name) && !fresh.contains(&l.name)).map(|l| (l.elevation, l.name.clone())).collect();
    before.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut delta: HashMap<String, f64> = HashMap::new();
    for (k, name) in names.iter().enumerate() {
        if let Some(l) = d.project.levels.iter_mut().find(|l| &l.name == name) {
            if (ys[k] - l.elevation).abs() > 1e-12 {
                delta.insert(name.clone(), ys[k] - l.elevation);
            }
            l.elevation = ys[k];
            l.height = gap[k];
        }
    }
    // what isn't placed by nodes (walls, boxes, fixtures, conduits, pipes, ducts, stairs, lifts, drawn things)
    // moves point by point with the storey each point is on; the terrain stays
    if !delta.is_empty() {
        let lowest = before.first().map(|b| b.1.clone());
        for e in d.entities_mut().iter_mut() {
            if e.entity == "TERRAIN" || e.entity == "NODE" || !ElementData::node_fields(&e.entity).is_empty() {
                continue;
            }
            for q in e.pts.chunks_exact_mut(3) {
                // a point just under a level is in its slab (conduits, lines, ceiling lights): it goes with it
                let on = before.iter().rev().find(|b| b.0 <= q[1] + IN_SLAB).map(|b| b.1.clone()).or_else(|| lowest.clone());
                if let Some(dy) = on.and_then(|n| delta.get(&n)) {
                    q[1] += dy;
                }
            }
        }
    }
    let known: HashSet<String> = d.project.levels.iter().map(|l| l.name.clone()).collect();
    let new_base = ys.first().copied().unwrap_or(0.0) - gap.first().copied().unwrap_or(0.0);
    for e in d.entities_mut().iter_mut().filter(|e| e.entity == "NODE") {
        let Some(ElementData::Node(nd)) = e.element() else { continue };
        if e.pts.len() < 3 {
            continue;
        }
        if let Some(dy) = delta.get(&nd.level) {
            e.pts[1] += dy;
        } else if (nd.level.is_empty() || !known.contains(&nd.level)) && (e.pts[1] - old_base).abs() <= TOL && (new_base - old_base).abs() > 1e-9 {
            e.pts[1] = new_base;
        }
    }
}

/// Level-less nodes at a level's height take it (`Structure.AdoptNodes`)
fn adopt_nodes(d: &mut Doc, name: &str, y: f64) {
    for e in d.entities_mut().iter_mut().filter(|e| e.entity == "NODE") {
        let Some(ElementData::Node(mut nd)) = e.element() else { continue };
        if !nd.level.is_empty() || e.pts.len() < 3 || (e.pts[1] - y).abs() > TOL {
            continue;
        }
        nd.level = name.to_string();
        e.set_element(&ElementData::Node(nd));
    }
}

/// The floors bottom up by their first level; a level without a floor gets one, a floor without levels goes
/// (`Reconcile`)
fn reconcile(d: &mut Doc) {
    let lv = sorted(d);
    let y: HashMap<String, f64> = lv.iter().map(|l| (l.0.clone(), l.1)).collect();
    let mut used = HashSet::new();
    let mut floors: Vec<Floor> = Vec::new();
    for mut f in std::mem::take(&mut d.project.floors) {
        f.levels = lv.iter().filter(|l| f.levels.contains(&l.0) && used.insert(l.0.clone())).map(|l| l.0.clone()).collect();
        if !f.levels.is_empty() {
            floors.push(f);
        }
    }
    for l in &lv {
        if used.contains(&l.0) {
            continue;
        }
        let mut name = l.0.clone();
        let mut i = 1;
        while floors.iter().any(|f| f.name == name) {
            i += 1;
            name = format!("{} {i}", l.0);
        }
        let mut f: Floor = serde_json::from_value(json!({"Name": name, "Kind": "floor"})).unwrap();
        f.id = d.new_id();
        f.levels = vec![l.0.clone()];
        floors.push(f);
    }
    floors.sort_by(|a, b| y[&a.levels[0]].total_cmp(&y[&b.levels[0]]));
    d.project.floors = floors;
}

pub fn reconcile_pub(d: &mut Doc) {
    reconcile(d);
}

/// After a change: the tables, the plans, the drawing
fn done(d: &mut Doc) {
    reconcile(d);
    // the levels move what is locked too: its nodes don't go back
    crate::structure::release_locks_once(d);
    d.dirty = true;
    d.refresh_levels();
    d.rebuild_all();
}

fn check_kind(k: &str) -> Result<(), String> {
    if KINDS.contains(&k) { Ok(()) } else { Err(format!("kind must be one of: {}", KINDS.join(" "))) }
}

fn check_size(n: usize, h: f64) -> Result<(), String> {
    if !(1..=MAX_STOREYS).contains(&n) {
        return Err(format!("storeys must be between 1 and {MAX_STOREYS}"));
    }
    if h <= 0.0 {
        return Err("height must be > 0".into());
    }
    Ok(())
}

fn check_level_names(d: &Doc, names: &[String], owner: Option<&Floor>) -> Result<(), String> {
    for n in names {
        if d.project.levels.iter().any(|l| &l.name == n) && !owner.is_some_and(|f| f.levels.contains(n)) {
            return Err(format!("There is already a level {n}"));
        }
    }
    Ok(())
}

/// A level can go if its floor has nothing of its own there (`CheckRemovable`): what its plan shows, but nodes,
/// shafts, the terrain, lifts and their walls, and the copies of a repeated floor.
fn check_removable(d: &Doc, floor: &str, levels: &[String]) -> Result<(), String> {
    let index: HashMap<&str, usize> = d.levels.iter().enumerate().map(|(i, l)| (l.name.as_str(), i)).collect();
    let want: HashSet<usize> = levels.iter().filter_map(|l| index.get(l.as_str()).copied()).collect();
    for it in &d.items {
        let Some(l) = it.level else { continue };
        if !want.contains(&l) || it.is_2d || it.id.contains('~') {
            continue;
        }
        if matches!(it.gender.as_str(), "NODE" | "DUCT" | "TERRAIN" | "LIFT") {
            continue;
        }
        let e = &d.entities()[it.entity];
        if matches!(e.element(), Some(ElementData::ShearWall(w)) if !w.lift.is_empty()) {
            continue;
        }
        if e.element().is_none() {
            continue;
        }
        return Err(format!("Floor {floor} has elements: {} {}", it.gender, it.id));
    }
    Ok(())
}

/// New levels at position `at` of the sorted lists, each `height` high (`InsertLevels`)
fn insert_levels(d: &mut Doc, names: &mut Vec<String>, gap: &mut Vec<f64>, at: usize, new: &[String], height: f64) {
    let y = d.project.levels.iter().find(|l| names.get(at.min(names.len().saturating_sub(1))).is_some_and(|n| *n == l.name)).map(|l| l.elevation).unwrap_or(0.0);
    for (i, n) in new.iter().enumerate() {
        let mut l: Level = serde_json::from_value(json!({"Name": n, "Elevation": y, "Height": height})).unwrap();
        l.id = d.new_id();
        d.project.levels.push(l);
        names.insert(at + i, n.clone());
        gap.insert(at + i, height);
    }
}

/// `Floors.AddFloor`: above `above` or on top; what is above it goes up.
pub fn add_floor(d: &mut Doc, name: &str, kind: &str, storeys: usize, height: f64, above: Option<&str>) -> Result<(), String> {
    if d.project.floors.iter().any(|f| f.name == name) {
        return Err(format!("There is already a floor {name}"));
    }
    check_kind(kind)?;
    check_size(storeys, height)?;
    let after = match above {
        Some(a) => Some(d.project.floors.iter().find(|f| f.name == a).ok_or(format!("Unknown floor {a}"))?.levels.last().cloned().unwrap_or_default()),
        None => None,
    };
    let new = level_names(name, storeys);
    check_level_names(d, &new, None)?;
    let lv = sorted(d);
    let old_base = base_of(d);
    let mut names: Vec<String> = lv.iter().map(|l| l.0.clone()).collect();
    let mut gap = gaps(&lv);
    let anc = anchor(&lv);
    let (anc_name, anc_y) = lv.get(anc).map(|l| (l.0.clone(), l.1)).unwrap_or_default();
    let at = match after {
        Some(a) => names.iter().position(|n| *n == a).map_or(names.len(), |i| i + 1),
        None => names.len(),
    };
    insert_levels(d, &mut names, &mut gap, at, &new, height);
    let mut f: Floor = serde_json::from_value(json!({"Name": name, "Kind": kind})).unwrap();
    f.id = d.new_id();
    f.levels = new.clone();
    d.project.floors.push(f);
    let at_anchor = names.iter().position(|n| *n == anc_name).unwrap_or(0);
    apply(d, &names, &gap, at_anchor, if lv.is_empty() { 0.0 } else { anc_y }, old_base, &new);
    for n in &new {
        let y = d.project.levels.iter().find(|l| &l.name == n).map(|l| l.elevation).unwrap_or(0.0);
        adopt_nodes(d, n, y);
    }
    done(d);
    Ok(())
}

pub fn set_kind(d: &mut Doc, floor: &str, kind: &str) -> Result<(), String> {
    check_kind(kind)?;
    if let Some(f) = d.project.floors.iter_mut().find(|f| f.name == floor) {
        f.kind = kind.to_string();
        d.dirty = true;
    }
    Ok(())
}

/// A level renamed in every reference: nodes' and shear walls' level, stairs', lifts' and ducts' bottom and top,
/// the current one (`Structure.Rename` "level")
fn rename_level(d: &mut Doc, old: &str, new: &str) {
    if let Some(l) = d.project.levels.iter_mut().find(|l| l.name == old) {
        l.name = new.to_string();
    }
    for f in d.project.floors.iter_mut() {
        for l in f.levels.iter_mut().filter(|l| *l == old) {
            *l = new.to_string();
        }
    }
    if d.project.current.level == old {
        d.project.current.level = new.to_string();
    }
    for e in d.entities_mut().iter_mut() {
        let Some(map) = e.data.as_mut() else { continue };
        for k in ["Level", "Bottom", "Top"] {
            if map.get(k).and_then(|v| v.as_str()) == Some(old) {
                map.insert(k.into(), json!(new));
            }
        }
    }
}

pub fn rename_floor(d: &mut Doc, floor: &str, name: &str) -> Result<(), String> {
    if d.project.floors.iter().any(|f| f.name == name) {
        return Err(format!("There is already a floor {name}"));
    }
    let Some(k) = d.project.floors.iter().position(|f| f.name == floor) else { return Ok(()) };
    let old = d.project.floors[k].levels.clone();
    let new = level_names(name, old.len());
    check_level_names(d, &new, Some(&d.project.floors[k].clone()))?;
    d.project.floors[k].name = name.to_string();
    for (o, n) in old.iter().zip(&new) {
        if o != n {
            rename_level(d, o, n);
        }
    }
    done(d);
    Ok(())
}

/// The levels go and what is above comes down to the one below (`RemoveAndClose`); their nodes go down to it,
/// joining a node already there (`MergeDown`); the copies of a repeated floor on them go too.
fn remove_and_close(d: &mut Doc, remove: &[String]) {
    let lv = sorted(d);
    let old_base = base_of(d);
    let anc = anchor(&lv);
    let anc_name = lv[anc].0.clone();
    let mut names: Vec<String> = lv.iter().map(|l| l.0.clone()).collect();
    let mut gap = gaps(&lv);
    let first = remove.iter().filter_map(|r| names.iter().position(|n| n == r)).min().unwrap_or(names.len());
    let below = if first > 0 { Some(lv[first - 1].clone()) } else { None };
    // the copies on the levels that go
    let index: HashMap<&str, usize> = d.levels.iter().enumerate().map(|(i, l)| (l.name.as_str(), i)).collect();
    let gone: HashSet<usize> = remove.iter().filter_map(|r| index.get(r.as_str()).copied()).collect();
    let copies: HashSet<String> = d.items.iter().filter(|it| it.id.contains('~') && it.level.is_some_and(|l| gone.contains(&l))).map(|it| it.id.clone()).collect();
    for r in remove {
        if let Some(i) = names.iter().position(|n| n == r) {
            names.remove(i);
            gap.remove(i);
        }
    }
    d.entities_mut().retain(|e| !copies.contains(&e.id));
    if !names.is_empty() {
        let (at, y) = match names.iter().position(|n| *n == anc_name) {
            Some(i) => (i, lv[anc].1),
            None => {
                let rest: Vec<(String, f64, f64)> = lv.iter().filter(|l| !remove.contains(&l.0)).cloned().collect();
                let a = anchor(&rest);
                (a, rest[a].1)
            }
        };
        if first == 0 {
            if let Some(l) = lv.iter().find(|l| l.0 == names[0]) {
                gap[0] = l.2;
            }
        }
        apply(d, &names, &gap, at, y, old_base, &[]);
    }
    // the nodes go down (the level below has moved: its elevation now)
    let below = below.map(|b| (b.0.clone(), d.project.levels.iter().find(|l| l.name == b.0).map(|l| l.elevation).unwrap_or(b.1)));
    for r in remove {
        merge_down(d, r, below.as_ref());
        d.project.levels.retain(|l| &l.name != r);
    }
}

fn merge_down(d: &mut Doc, level: &str, below: Option<&(String, f64)>) {
    let ents = d.entities_mut();
    let nodes: Vec<usize> = (0..ents.len()).filter(|&i| matches!(ents[i].element(), Some(ElementData::Node(n)) if n.level == level)).collect();
    let mut gone: HashSet<String> = HashSet::new();
    for i in nodes {
        let Some(ElementData::Node(mut nd)) = ents[i].element() else { continue };
        let Some((bname, by)) = below else {
            nd.level.clear();
            ents[i].set_element(&ElementData::Node(nd));
            continue;
        };
        let p = DVec3::new(ents[i].pts[0], *by, ents[i].pts[2]);
        let there = (0..ents.len()).find(|&j| j != i && ents[j].entity == "NODE" && !gone.contains(&ents[j].id) && ents[j].pts.len() >= 3 && DVec3::new(ents[j].pts[0], ents[j].pts[1], ents[j].pts[2]).distance(p) <= TOL);
        match there {
            Some(j) => {
                // its members go to the node already there, and it goes
                let (old, new, np) = (ents[i].id.clone(), ents[j].id.clone(), [ents[j].pts[0], ents[j].pts[1], ents[j].pts[2]]);
                for e in ents.iter_mut() {
                    let Some(map) = e.data.as_mut() else { continue };
                    let fields = sumi_file::data::ElementData::node_fields(&e.entity);
                    for (k, f) in fields.iter().enumerate() {
                        if map.get(*f).and_then(|v| v.as_str()) == Some(old.as_str()) {
                            map.insert((*f).into(), json!(new));
                            if e.pts.len() >= (k + 1) * 3 {
                                e.pts[k * 3..k * 3 + 3].copy_from_slice(&np);
                            }
                        }
                    }
                }
                gone.insert(old);
            }
            None => {
                ents[i].pts[1] = *by;
                nd.level = bname.clone();
                ents[i].set_element(&ElementData::Node(nd));
            }
        }
    }
    ents.retain(|e| !gone.contains(&e.id));
}

/// `Floors.SetStoreys`: levels added on top of its own, or its top ones taken if they have nothing of their own
pub fn set_storeys(d: &mut Doc, floor: &str, n: usize) -> Result<(), String> {
    let Some(k) = d.project.floors.iter().position(|f| f.name == floor) else { return Ok(()) };
    let f = d.project.floors[k].clone();
    let old = f.levels.len();
    let lv = sorted(d);
    let idx = |name: &str| lv.iter().position(|l| l.0 == name);
    let g = gaps(&lv);
    let height = if old > 1 { idx(&f.levels[1]).map(|i| g[i]).unwrap_or(3.0) } else { idx(&f.levels[0]).map(|i| g[i]).unwrap_or(3.0) };
    check_size(n, height)?;
    if n == old {
        return Ok(());
    }
    let names = level_names(&f.name, n);
    check_level_names(d, &names, Some(&f))?;
    if n > old {
        let old_base = base_of(d);
        let mut order: Vec<String> = lv.iter().map(|l| l.0.clone()).collect();
        let mut gap = g.clone();
        let anc = anchor(&lv);
        let at = idx(&f.levels[old - 1]).map_or(order.len(), |i| i + 1);
        let new: Vec<String> = names[old..].to_vec();
        insert_levels(d, &mut order, &mut gap, at, &new, height);
        let at_anchor = order.iter().position(|x| *x == lv[anc].0).unwrap_or(0);
        apply(d, &order, &gap, at_anchor, lv[anc].1, old_base, &new);
        d.project.floors[k].levels.extend(new.iter().cloned());
        for x in &new {
            let y = d.project.levels.iter().find(|l| &l.name == x).map(|l| l.elevation).unwrap_or(0.0);
            adopt_nodes(d, x, y);
        }
    } else {
        let removed: Vec<String> = f.levels[n..].to_vec();
        check_removable(d, &f.name, &removed)?;
        remove_and_close(d, &removed);
        d.project.floors[k].levels.truncate(n);
    }
    let cur = d.project.floors[k].levels.clone();
    for (o, nn) in cur.iter().zip(&names) {
        if o != nn {
            rename_level(d, o, nn);
        }
    }
    done(d);
    Ok(())
}

/// `Floors.DeleteFloor`: refused if it has elements of its own
pub fn delete_floor(d: &mut Doc, floor: &str) -> Result<(), String> {
    if d.project.floors.len() <= 1 {
        return Err("Can't delete the only floor".into());
    }
    let Some(f) = d.project.floors.iter().find(|f| f.name == floor).cloned() else { return Ok(()) };
    check_removable(d, &f.name, &f.levels)?;
    remove_and_close(d, &f.levels);
    d.project.floors.retain(|x| x.name != floor);
    done(d);
    Ok(())
}

/// `Floors.MoveTo`: the whole building moves so this floor is at that elevation
pub fn move_to(d: &mut Doc, floor: &str, elevation: f64) -> Result<(), String> {
    let Some(f) = d.project.floors.iter().find(|f| f.name == floor).cloned() else { return Ok(()) };
    let Some(first) = d.project.levels.iter().filter(|l| f.levels.contains(&l.name)).map(|l| l.elevation).min_by(f64::total_cmp) else { return Ok(()) };
    let delta = elevation - first;
    if delta.abs() < 1e-12 {
        return Ok(());
    }
    let lv = sorted(d);
    let old_base = base_of(d);
    let names: Vec<String> = lv.iter().map(|l| l.0.clone()).collect();
    let anc = anchor(&lv);
    apply(d, &names, &gaps(&lv), anc, ((lv[anc].1 + delta) * 1e6).round() / 1e6, old_base, &[]);
    done(d);
    Ok(())
}

/// `Floors.SetLevelHeight`
pub fn set_level_height(d: &mut Doc, level: &str, height: f64) -> Result<(), String> {
    check_size(1, height)?;
    let lv = sorted(d);
    let Some(i) = lv.iter().position(|l| l.0 == level) else { return Ok(()) };
    let old_base = base_of(d);
    let names: Vec<String> = lv.iter().map(|l| l.0.clone()).collect();
    let mut gap = gaps(&lv);
    gap[i] = height;
    let anc = anchor(&lv);
    apply(d, &names, &gap, anc, lv[anc].1, old_base, &[]);
    done(d);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Option<Doc> {
        let f = crate::app::test_base_project();
        let (p, _) = sumi_file::load(&f).ok()?;
        Some(Doc::from_project(p))
    }

    #[test]
    fn add_storeys_and_remove_them() {
        let Some(mut d) = base() else { return };
        let y = |d: &Doc, n: &str| d.project.levels.iter().find(|l| l.name == n).map(|l| l.elevation);
        let roof = y(&d, "Roof").unwrap();
        let light = |d: &Doc| d.entities().iter().find(|e| e.id == "4132").map(|e| e.pts[1]).unwrap();
        let before = light(&d);
        // two storeys over Level 1: the roof goes up 6 m with its nodes, and the light under its slab with it
        add_floor(&mut d, "Upper", "floor", 2, 3.0, Some("Level 1")).unwrap();
        assert_eq!(y(&d, "Roof"), Some(roof + 6.0));
        assert_eq!(y(&d, "Upper (1)"), Some(roof));
        assert!(d.entities().iter().filter(|e| matches!(e.element(), Some(ElementData::Node(n)) if n.level == "Roof")).all(|e| (e.pts[1] - (roof + 6.0)).abs() < 1e-9));
        assert!((light(&d) - (before + 6.0)).abs() < 1e-9);
        // that light is now under the roof, in the upper storey: it can't go
        assert!(set_storeys(&mut d, "Upper", 1).is_err());
        // a floor on top has nothing: one storey less, then the floor, and nothing moved below
        let Some(mut d) = base() else { return };
        add_floor(&mut d, "Tanks", "tanks", 2, 2.5, None).unwrap();
        assert_eq!(y(&d, "Tanks (2)"), Some(roof + 5.0));
        assert_eq!(y(&d, "Roof"), Some(roof));
        set_storeys(&mut d, "Tanks", 1).unwrap();
        assert!(y(&d, "Tanks").is_some() && y(&d, "Tanks (2)").is_none());
        delete_floor(&mut d, "Tanks").unwrap();
        assert_eq!(d.project.floors.len(), 3);
        assert_eq!(light(&d), before);
        // a floor with elements can't go
        assert!(delete_floor(&mut d, "Level 1").is_err());
    }
}

