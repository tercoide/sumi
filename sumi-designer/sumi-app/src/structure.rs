//! `Structure.Sync`: nodes and members kept consistent after any change, outside the Undo (it converges from
//! whatever Undo restores). A new, copied or loaded member takes the node at each end (its own if it is there,
//! else the nearest within the tolerance, else a new one); a member whose node ids changed goes to those nodes; a
//! node that moved takes its members along, and a member that moved takes its node. Columns out of plumb by no
//! more than the tolerance are set plumb (`Plumb`). Locked members (their part locked on their storey) hold their
//! nodes: a node of theirs moved goes back, and a member moved off one leaves it for a node of its own. Not yet:
//! deleting the nodes left without members (the Undo here goes by position, so nothing is removed outside it).

use std::collections::{HashMap, HashSet};

use glam::DVec3;
use sumi_file::{ElementData, Entity};

use crate::doc::Doc;

/// `Config.NodeTolerance`
const TOL: f64 = 0.001;

/// What the last sync saw (`Model.StructLinks`, `NodeSynced`): not saved.
#[derive(Default)]
pub struct SyncState {
    links: HashMap<String, String>,
    synced: HashMap<String, DVec3>,
    /// The next sync ignores the locks (`release_locks_once`)
    release: bool,
}

/// What the calculation uses of a member (`StructMember.Physics`): its section's geometry with its own material (a
/// section is only geometry, the user 2026-12-01). SI.ME.LA.: m, kN, E and G in MPa (x 1000 = kN/m2). None without
/// the section; without a known material, only the geometry.
pub fn member_physics(p: &sumi_file::Project, ctx: &sumi_geom::Ctx, m: &sumi_file::data::MemberData) -> Option<serde_json::Value> {
    let s = p.sections.iter().find(|s| s.name == m.section)?;
    let (area, ix, iy, j) = crate::app::tabs::section_props(ctx, s);
    let mut c = serde_json::json!({"section": s.name, "area": area, "ix": ix, "iy": iy, "j": j});
    let mat = p.materials.iter().find(|x| x.name == m.material).cloned()
        .or_else(|| crate::app::materials::library().materials.into_iter().find(|x| x.name == m.material));
    if let Some(mat) = mat {
        c["material"] = serde_json::json!(mat.name);
        c["E"] = serde_json::json!(mat.e);
        c["G"] = serde_json::json!(mat.g);
        c["density"] = serde_json::json!(mat.density);
        c["EA"] = serde_json::json!(mat.e * 1000.0 * area);
        c["EIx"] = serde_json::json!(mat.e * 1000.0 * ix);
        c["EIy"] = serde_json::json!(mat.e * 1000.0 * iy);
        c["GJ"] = serde_json::json!(mat.g * 1000.0 * j);
        c["weight"] = serde_json::json!(area * mat.density * 0.00981);
    }
    Some(c)
}

fn point(e: &Entity, k: usize) -> Option<DVec3> {
    e.pts.get(3 * k..3 * k + 3).map(|p| DVec3::new(p[0], p[1], p[2]))
}

fn set_point(e: &mut Entity, k: usize, p: DVec3) {
    if e.pts.len() >= 3 * k + 3 {
        e.pts[3 * k] = p.x;
        e.pts[3 * k + 1] = p.y;
        e.pts[3 * k + 2] = p.z;
    }
}

pub(crate) fn node_ids(e: &Entity) -> Vec<String> {
    let fields = ElementData::node_fields(&e.entity);
    let map = e.element().map(|d| d.to_json()).unwrap_or_default();
    fields.iter().map(|f| map.get(*f).and_then(|v| v.as_str()).unwrap_or("").to_string()).collect()
}

fn set_node_id(e: &mut Entity, k: usize, id: &str) {
    let fields = ElementData::node_fields(&e.entity);
    let Some(d) = e.element() else { return };
    let mut map = d.to_json();
    map.insert(fields[k].into(), serde_json::Value::String(id.into()));
    if let Some(d) = ElementData::from_json(&e.entity, &map) {
        e.set_element(&d);
    }
}

/// The next sync moves what is locked like the rest: a change to the whole building (a level raised, a storey
/// added) moves the nodes of locked members too, and they and what stands on them follow.
pub fn release_locks_once(d: &mut Doc) {
    d.sync.release = true;
}

/// Syncs; the entities it changed (indices; new nodes are appended).
pub fn sync(d: &mut Doc) -> Vec<usize> {
    let mut changed: HashSet<usize> = HashSet::new();
    let mut state = std::mem::take(&mut d.sync);
    let mut new_nodes: Vec<Entity> = Vec::new();
    // the members whose part is locked on their storey: they and their nodes stay where they are
    let locked: HashSet<usize> = if std::mem::take(&mut state.release) {
        HashSet::new()
    } else {
        crate::parts::locked_entities(d).into_iter().filter(|&i| !ElementData::node_fields(&d.entities()[i].entity).is_empty()).collect()
    };
    let base_id = d.new_id();
    let mut next_id = u64::from_str_radix(&base_id, 16).unwrap_or(1);
    let ents = d.entities_mut();
    let n_ents = ents.len();
    // the nodes, by id, and the members (what has node fields)
    let mut nodes: HashMap<String, usize> = HashMap::new();
    let mut members: Vec<usize> = Vec::new();
    for (i, e) in ents.iter().enumerate() {
        if e.entity == "NODE" {
            nodes.insert(e.id.clone(), i);
        } else if !ElementData::node_fields(&e.entity).is_empty() && !e.pts.is_empty() {
            members.push(i);
        }
    }
    if nodes.is_empty() && members.is_empty() {
        d.sync = state;
        return vec![];
    }
    // Plumb: a column barely out of plumb gets its head over its base
    for &i in &members {
        let e = &mut ents[i];
        if e.entity != "COLUMN" {
            continue;
        }
        let (Some(a), Some(b)) = (point(e, 0), point(e, 1)) else { continue };
        let (top, bot) = if b.y >= a.y { (1, a) } else { (0, b) };
        let t = if top == 1 { b } else { a };
        let dd = ((t.x - bot.x).powi(2) + (t.z - bot.z).powi(2)).sqrt();
        if dd > 1e-12 && dd <= TOL {
            set_point(e, top, DVec3::new(bot.x, t.y, bot.z));
            changed.insert(i);
        }
    }
    let pos = |ents: &Vec<Entity>, new_nodes: &Vec<Entity>, i: usize| -> DVec3 {
        if i < n_ents { point(&ents[i], 0) } else { point(&new_nodes[i - n_ents], 0) }.unwrap_or(DVec3::ZERO)
    };
    let held: HashSet<String> = locked.iter().flat_map(|&i| node_ids(&ents[i])).filter(|x| !x.is_empty()).collect();
    // 1) the nodes that moved since the last sync; one a locked member holds goes back
    let mut moved: HashSet<String> = HashSet::new();
    for (id, &i) in &nodes {
        let p = pos(ents, &new_nodes, i);
        match state.synced.get(id) {
            Some(q) if q.distance(p) > 1e-9 && held.contains(id) => {
                set_point(&mut ents[i], 0, *q);
                changed.insert(i);
            }
            Some(q) if q.distance(p) > 1e-9 => {
                moved.insert(id.clone());
            }
            Some(_) => {}
            None => {
                state.synced.insert(id.clone(), p);
            }
        }
    }
    let nearest = |ents: &Vec<Entity>, new_nodes: &Vec<Entity>, nodes: &HashMap<String, usize>, p: DVec3| -> Option<(String, usize)> {
        let mut best: Option<(f64, String, usize)> = None;
        for (id, &i) in nodes {
            let dd = pos(ents, new_nodes, i).distance(p);
            if dd <= TOL && best.as_ref().is_none_or(|b| dd < b.0) {
                best = Some((dd, id.clone(), i));
            }
        }
        best.map(|b| (b.1, b.2))
    };
    // 2) new members connect by position; connected ones that moved take their node
    let mut target: HashMap<String, DVec3> = HashMap::new();
    for &i in &members {
        let ids = node_ids(&ents[i]);
        let link = ids.join("|");
        let id = ents[i].id.clone();
        let known = state.links.contains_key(&id);
        if state.links.get(&id) != Some(&link) {
            for (k, sid) in ids.iter().enumerate() {
                let Some(p) = point(&ents[i], k) else { continue };
                let mut n = nodes.get(sid).copied().filter(|_| !sid.is_empty());
                if let (Some(ni), false) = (n, known) {
                    if pos(ents, &new_nodes, ni).distance(p) > TOL {
                        n = None;
                    }
                }
                let nid = match n {
                    Some(_) => sid.clone(),
                    None => match nearest(ents, &new_nodes, &nodes, p) {
                        Some((nid, _)) => nid,
                        None => {
                            // a new node, with its id if that one is free (undo, old files)
                            let nid = if !sid.is_empty() && !nodes.contains_key(sid) {
                                sid.clone()
                            } else {
                                let v = format!("{next_id:X}");
                                next_id += 1;
                                v
                            };
                            let mut node: Entity = serde_json::from_value(serde_json::json!({"entity": "NODE", "id": nid, "layer": "Structure/Nodes", "pts": [p.x, p.y, p.z]})).unwrap();
                            node.set_element(&ElementData::new("NODE").unwrap());
                            nodes.insert(nid.clone(), n_ents + new_nodes.len());
                            new_nodes.push(node);
                            nid
                        }
                    },
                };
                if nid != *sid {
                    set_node_id(&mut ents[i], k, &nid);
                    changed.insert(i);
                }
            }
            state.links.insert(id, node_ids(&ents[i]).join("|"));
        } else {
            let mut relinked = false;
            for (k, sid) in ids.iter().enumerate() {
                let Some(p) = point(&ents[i], k) else { continue };
                let Some(&ni) = nodes.get(sid) else {
                    // deleted: put back, with the same id
                    let mut node: Entity = serde_json::from_value(serde_json::json!({"entity": "NODE", "id": sid, "layer": "Structure/Nodes", "pts": [p.x, p.y, p.z]})).unwrap();
                    node.set_element(&ElementData::new("NODE").unwrap());
                    nodes.insert(sid.clone(), n_ents + new_nodes.len());
                    new_nodes.push(node);
                    continue;
                };
                if moved.contains(sid) || target.contains_key(sid) {
                    continue;
                }
                if pos(ents, &new_nodes, ni).distance(p) <= 1e-9 {
                    continue;
                }
                // moved off a node a locked member holds (and not locked itself): it leaves it, for the node where
                // it now is or a new one, and the locked member stays
                if held.contains(sid) && !locked.contains(&i) {
                    let nid = match nearest(ents, &new_nodes, &nodes, p).filter(|(n, _)| n != sid) {
                        Some((nid, _)) => nid,
                        None => {
                            let nid = format!("{next_id:X}");
                            next_id += 1;
                            let mut node: Entity = serde_json::from_value(serde_json::json!({"entity": "NODE", "id": nid, "layer": "Structure/Nodes", "pts": [p.x, p.y, p.z]})).unwrap();
                            node.set_element(&ElementData::new("NODE").unwrap());
                            nodes.insert(nid.clone(), n_ents + new_nodes.len());
                            new_nodes.push(node);
                            nid
                        }
                    };
                    set_node_id(&mut ents[i], k, &nid);
                    changed.insert(i);
                    relinked = true;
                    continue;
                }
                target.insert(sid.clone(), p);
            }
            if relinked {
                state.links.insert(id, node_ids(&ents[i]).join("|"));
            }
        }
    }
    for (sid, p) in &target {
        let ni = nodes[sid];
        if ni < n_ents {
            set_point(&mut ents[ni], 0, *p);
            changed.insert(ni);
        } else {
            set_point(&mut new_nodes[ni - n_ents], 0, *p);
        }
    }
    // 3) members go where their nodes are
    for &i in &members {
        let ids = node_ids(&ents[i]);
        for (k, sid) in ids.iter().enumerate() {
            let Some(&ni) = nodes.get(sid) else { continue };
            let np = pos(ents, &new_nodes, ni);
            if point(&ents[i], k).is_some_and(|p| p.distance(np) > 1e-12) {
                set_point(&mut ents[i], k, np);
                changed.insert(i);
            }
        }
    }
    // 4) what is noted for the next time
    for (id, &i) in &nodes {
        state.synced.insert(id.clone(), pos(ents, &new_nodes, i));
    }
    let alive: HashSet<&String> = ents.iter().map(|e| &e.id).chain(new_nodes.iter().map(|e| &e.id)).collect();
    state.synced.retain(|k, _| alive.contains(k));
    state.links.retain(|k, _| alive.contains(k));
    let start = ents.len();
    let added = new_nodes.len();
    ents.extend(new_nodes);
    d.sync = state;
    let mut out: Vec<usize> = changed.into_iter().collect();
    out.extend(start..start + added);
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn files() -> Vec<PathBuf> {
        let mut v = vec![];
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(h).join(".config/sumi-designer/base/base.designer-proj"));
        }
        v.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj"));
        v.into_iter().filter(|p| p.exists()).collect()
    }

    /// A file Gambas synced opens unchanged: no node made, no point moved.
    #[test]
    fn opening_changes_nothing() {
        for f in files() {
            let (p, _) = sumi_file::load(&f).unwrap();
            let before = p.model().unwrap().entities.clone();
            let d = Doc::from_project(p);
            let after = d.entities();
            assert_eq!(after.len(), before.len(), "{}", f.display());
            for (a, b) in after.iter().zip(&before) {
                assert!(a.pts.iter().zip(&b.pts).all(|(x, y)| (x - y).abs() < 1e-9), "{} moved in {}", a.id, f.display());
                assert_eq!(node_ids(a), node_ids(b), "{} relinked", a.id);
            }
        }
    }

    /// Columns locked: a beam moved off them leaves their nodes for new ones, and nothing of theirs moves; a node
    /// of theirs dragged goes back.
    #[test]
    fn locked_members_hold_their_nodes() {
        let Some(f) = files().into_iter().next() else { return };
        let (mut p, _) = sumi_file::load(&f).unwrap();
        p.parts.get_or_insert_with(Default::default).locked.push("Structure/Columns".into());
        let mut d = Doc::from_project(p);
        let ents = d.entities();
        // a beam whose ends are both on column heads
        let col_nodes: HashSet<String> = ents.iter().filter(|e| e.entity == "COLUMN").flat_map(node_ids).collect();
        let bi = ents.iter().position(|e| e.entity == "BEAM" && node_ids(e).iter().all(|n| col_nodes.contains(n))).expect("a beam between columns");
        let old_ids = node_ids(&ents[bi]);
        let cols: Vec<(usize, Vec<f64>)> = ents.iter().enumerate().filter(|(_, e)| e.entity == "COLUMN").map(|(i, e)| (i, e.pts.clone())).collect();
        let n_before = ents.len();
        let shift = DVec3::new(0.0, 0.0, 0.5);
        for k in 0..2 {
            let p = point(&d.entities()[bi], k).unwrap() + shift;
            set_point(&mut d.entities_mut()[bi], k, p);
        }
        d.rebuild_some(&[bi]);
        let beam = &d.entities()[bi];
        let new_ids = node_ids(beam);
        assert!(new_ids.iter().zip(&old_ids).all(|(a, b)| a != b), "the beam left the columns' nodes: {old_ids:?} -> {new_ids:?}");
        assert!(d.entities().len() >= n_before + 2, "new nodes for its ends");
        for (k, nid) in new_ids.iter().enumerate() {
            let node = d.entities().iter().find(|e| &e.id == nid).unwrap();
            assert!(point(node, 0).unwrap().distance(point(beam, k).unwrap()) < 1e-9, "its new node is at its end");
        }
        for (i, pts) in &cols {
            assert_eq!(&d.entities()[*i].pts, pts, "column {} moved", d.entities()[*i].id);
        }
        // a column's node dragged goes back
        let ni = d.entities().iter().position(|e| e.id == old_ids[0]).unwrap();
        let was = point(&d.entities()[ni], 0).unwrap();
        set_point(&mut d.entities_mut()[ni], 0, was + shift);
        d.rebuild_some(&[ni]);
        assert!(point(&d.entities()[ni], 0).unwrap().distance(was) < 1e-9, "a locked column's node held");
        for (i, pts) in &cols {
            assert_eq!(&d.entities()[*i].pts, pts);
        }
        // the Move tool (which takes a member's nodes along): another beam on the columns moves, they stay
        let ents = d.entities();
        let b2 = ents.iter().position(|e| e.entity == "BEAM" && node_ids(e).iter().any(|n| col_nodes.contains(n))).expect("another beam on a column");
        let from = point(&ents[b2], 0).unwrap();
        let mut h = crate::tools::History::default();
        crate::tools::translate(&mut d, &mut h, &[b2], DVec3::new(0.3, 0.0, 0.0));
        assert!(point(&d.entities()[b2], 0).unwrap().distance(from + DVec3::new(0.3, 0.0, 0.0)) < 1e-9, "the beam moved");
        assert!(node_ids(&d.entities()[b2]).iter().all(|n| !col_nodes.contains(n)), "and left the columns' nodes");
        for (i, pts) in &cols {
            assert_eq!(&d.entities()[*i].pts, pts, "a locked column moved with the Move tool");
        }
    }

    /// A node moved takes its members along; a member moved takes its node.
    #[test]
    fn members_follow_nodes() {
        let Some(f) = files().into_iter().next() else { return };
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut d = Doc::from_project(p);
        let ents = d.entities();
        let (ci, col) = ents.iter().enumerate().find(|(_, e)| e.entity == "COLUMN").unwrap();
        let nid = node_ids(col)[1].clone();
        let ni = ents.iter().position(|e| e.id == nid).unwrap();
        let _ = ci;
        let users: Vec<usize> = ents.iter().enumerate().filter(|(_, e)| node_ids(e).contains(&nid)).map(|(i, _)| i).collect();
        assert!(users.len() >= 2, "a column head shared with beams");
        let old = point(&ents[ni], 0).unwrap();
        let to = old + DVec3::new(0.3, 0.0, -0.2);
        set_point(&mut d.entities_mut()[ni], 0, to);
        d.rebuild_some(&[ni]);
        for &u in &users {
            let e = &d.entities()[u];
            let k = node_ids(e).iter().position(|x| *x == nid).unwrap();
            assert!(point(e, k).unwrap().distance(to) < 1e-9, "{} didn't follow", e.id);
        }
        // and back, by moving a member's end: the node follows
        let u = users[0];
        let k = node_ids(&d.entities()[u]).iter().position(|x| *x == nid).unwrap();
        set_point(&mut d.entities_mut()[u], k, old);
        d.rebuild_some(&[u]);
        assert!(point(&d.entities()[ni], 0).unwrap().distance(old) < 1e-9);
        for &u in &users {
            let e = &d.entities()[u];
            let k = node_ids(e).iter().position(|x| *x == nid).unwrap();
            assert!(point(e, k).unwrap().distance(old) < 1e-9);
        }
    }
}

#[cfg(test)]
mod level_tests {
    use super::*;

    /// A level's change moves what is locked too: the same points with the columns locked as without
    #[test]
    fn a_level_change_moves_what_is_locked() {
        let base = crate::app::test_base_project();
        if !base.exists() {
            return;
        }
        let raised = |lock: bool| -> Vec<Vec<f64>> {
            let (mut p, _) = sumi_file::load(&base).unwrap();
            if lock {
                p.parts.get_or_insert_with(Default::default).locked.push("Structure/Columns".into());
            }
            let mut d = Doc::from_project(p);
            crate::floors::set_level_height(&mut d, "Level 1", 3.5).unwrap();
            d.entities().iter().filter(|e| matches!(e.entity.as_str(), "NODE" | "COLUMN" | "BEAM")).map(|e| e.pts.clone()).collect()
        };
        let (free, locked) = (raised(false), raised(true));
        assert_eq!(free.len(), locked.len());
        let differ = free.iter().zip(&locked).filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| (x - y).abs() > 1e-9)).count();
        assert_eq!(differ, 0, "{differ} nodes, columns or beams kept back by the lock");
    }

    /// Level 1 raised to 3.5 m: the levels, nodes, columns, beams and slabs where Gambas' LEVEL puts them.
    #[test]
    fn level_height_as_gambas() {
        let base = crate::app::test_base_project();
        let gambas = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/level1-3.5.designer-proj");
        if !base.exists() || !gambas.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&base).unwrap();
        let mut d = Doc::from_project(p);
        crate::floors::set_level_height(&mut d, "Level 1", 3.5).unwrap();
        let (g, _) = sumi_file::load(&gambas).unwrap();
        let lv = |p: &sumi_file::Project| {
            let mut v: Vec<(String, f64, f64)> = p.levels.iter().map(|l| (l.name.clone(), l.elevation, l.height)).collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        assert_eq!(lv(&d.project), lv(&g));
        let theirs: HashMap<&str, &Entity> = g.model().unwrap().entities.iter().map(|e| (e.id.as_str(), e)).collect();
        let mut n = 0;
        for e in d.entities() {
            if !matches!(e.entity.as_str(), "NODE" | "COLUMN" | "BEAM" | "SLAB" | "FOOTING") {
                continue;
            }
            let t = theirs[e.id.as_str()];
            assert!(e.pts.iter().zip(&t.pts).all(|(a, b)| (a - b).abs() < 1e-9), "{} {}: {:?} / {:?}", e.entity, e.id, e.pts, t.pts);
            n += 1;
        }
        assert!(n > 50);
    }
}

