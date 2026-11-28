//! Editing: the drawing tools of the plans (wall, column, beam, slab), move and delete, and the Undo.
//!
//! As in Gambas the design is done in the plans (`PlanView.CanEdit`): the tools take points on the plan's
//! level. New members get their NODEs here (the same position within 1 mm is one node, as
//! `Config.NodeTolerance`); the rest of `Structure.Sync` (walls' limits, slab layers...) is Gambas' still, and
//! runs when Gambas opens the file.

use glam::DVec3;
use sumi_file::data::{MemberData, NodeData, SlabData, WallData};
use sumi_file::{ElementData, Entity};

use crate::doc::Doc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Wall,
    Column,
    Beam,
    Slab,
    Move,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::Select,
        Tool::Wall,
        Tool::Column,
        Tool::Beam,
        Tool::Slab,
        Tool::Move,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Wall => "Wall",
            Tool::Column => "Column",
            Tool::Beam => "Beam",
            Tool::Slab => "Slab",
            Tool::Move => "Move",
        }
    }

    /// What the tool asks for, given how many points it has.
    pub fn prompt(self, points: usize) -> &'static str {
        match (self, points) {
            (Tool::Wall, 0) => "Click the start of the wall",
            (Tool::Wall, _) => "Click the end of the wall (Esc ends)",
            (Tool::Column, _) => "Click where the column goes",
            (Tool::Beam, 0) => "Click the start of the beam",
            (Tool::Beam, _) => "Click the end of the beam (Esc ends)",
            (Tool::Slab, 0) => "Click a corner of the slab",
            (Tool::Slab, _) => "Click the opposite corner",
            (Tool::Move, 0) => "Click the base point",
            (Tool::Move, _) => "Click where it goes",
            (Tool::Select, _) => "",
        }
    }
}

/// One change to the entities of the main Model.
#[derive(Debug, Clone)]
pub enum Change {
    Insert {
        at: usize,
        e: Box<Entity>,
    },
    Remove {
        at: usize,
        e: Box<Entity>,
    },
    Set {
        at: usize,
        old: Box<Entity>,
        new: Box<Entity>,
    },
}

#[derive(Default)]
pub struct History {
    undo: Vec<Vec<Change>>,
    redo: Vec<Vec<Change>>,
}

impl History {
    pub fn push(&mut self, step: Vec<Change>) {
        if !step.is_empty() {
            self.undo.push(step);
            self.redo.clear();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, d: &mut Doc) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        let inverse: Vec<Change> = step.iter().rev().map(invert).collect();
        apply(d, &inverse);
        self.redo.push(step);
        true
    }

    pub fn redo(&mut self, d: &mut Doc) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        apply(d, &step);
        self.undo.push(step);
        true
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

fn invert(c: &Change) -> Change {
    match c {
        Change::Insert { at, e } => Change::Remove {
            at: *at,
            e: e.clone(),
        },
        Change::Remove { at, e } => Change::Insert {
            at: *at,
            e: e.clone(),
        },
        Change::Set { at, old, new } => Change::Set {
            at: *at,
            old: new.clone(),
            new: old.clone(),
        },
    }
}

/// Applies changes in order and rebuilds what they touched.
pub fn apply(d: &mut Doc, changes: &[Change]) {
    let mut structural = false;
    let mut touched = Vec::new();
    for c in changes {
        let ents = d.entities_mut();
        match c {
            Change::Insert { at, e } => {
                ents.insert((*at).min(ents.len()), (**e).clone());
                structural = true;
            }
            Change::Remove { at, .. } => {
                if *at < ents.len() {
                    ents.remove(*at);
                }
                structural = true;
            }
            Change::Set { at, new, .. } => {
                if let Some(slot) = ents.get_mut(*at) {
                    *slot = (**new).clone();
                    touched.push(*at);
                }
            }
        }
    }
    if structural {
        d.rebuild_all();
    } else {
        d.rebuild_some(&touched);
    }
    d.dirty = true;
}

/// Appending is cheaper than inserting: the new items are built alone.
pub fn append(d: &mut Doc, hist: &mut History, new: Vec<Entity>) -> Vec<usize> {
    let start = d.entities().len();
    let mut step = Vec::new();
    for (k, e) in new.into_iter().enumerate() {
        step.push(Change::Insert {
            at: start + k,
            e: Box::new(e.clone()),
        });
        d.entities_mut().push(e);
    }
    let idx: Vec<usize> = (start..d.entities().len()).collect();
    d.rebuild_some(&idx);
    d.dirty = true;
    hist.push(step);
    idx
}

/// Deletes entities (by index), in one Undo step.
pub fn delete(d: &mut Doc, hist: &mut History, mut which: Vec<usize>) -> usize {
    which.sort_unstable();
    which.dedup();
    // from the end, so indices stay valid; the Undo puts them back from the start
    let mut step = Vec::new();
    for &i in which.iter().rev() {
        if i < d.entities().len() {
            let e = d.entities_mut().remove(i);
            step.push(Change::Remove {
                at: i,
                e: Box::new(e),
            });
        }
    }
    let n = step.len();
    d.rebuild_all();
    d.dirty = true;
    hist.push(step);
    n
}

/// Moves entities by `delta` (their points and the points in their data), in one Undo step; the members'
/// nodes go with them.
pub fn translate(d: &mut Doc, hist: &mut History, which: &[usize], delta: DVec3) -> usize {
    let mut set: Vec<usize> = which.to_vec();
    // the nodes of moved members go too, unless another member keeps them... (Gambas' Sync: a node follows a
    // member that moved when the node didn't)
    let ids: std::collections::HashSet<String> = which
        .iter()
        .filter_map(|&i| d.entities().get(i))
        .filter_map(|e| match e.element() {
            Some(ElementData::Member(m)) => Some(vec![m.node_i, m.node_j]),
            Some(ElementData::Slab(s)) => Some(vec![s.node1, s.node2, s.node3, s.node4]),
            Some(ElementData::Footing(f)) => Some(vec![f.node]),
            _ => None,
        })
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    for (i, e) in d.entities().iter().enumerate() {
        if e.entity == "NODE" && ids.contains(&e.id) && !set.contains(&i) {
            set.push(i);
        }
    }
    let mut step = Vec::new();
    for &i in &set {
        let Some(old) = d.entities().get(i).cloned() else {
            continue;
        };
        let mut new = old.clone();
        for c in new.pts.chunks_exact_mut(3) {
            c[0] += delta.x;
            c[1] += delta.y;
            c[2] += delta.z;
        }
        // copies of the position some data keep (fixtures, boxes)
        if let Some(data) = new.data.as_mut() {
            for (k, v) in [("X", delta.x), ("Y", delta.y), ("Z", delta.z)] {
                if let Some(x) = data.get(k).and_then(|x| x.as_f64()) {
                    data.insert(k.into(), sumi_file::data::number(x + v));
                }
            }
        }
        step.push(Change::Set {
            at: i,
            old: Box::new(old),
            new: Box::new(new),
        });
    }
    let n = which.len();
    apply(d, &step);
    hist.push(step);
    n
}

// ------------------------------------------------------------------ new elements

fn base_entity(gender: &str, layer: &str, id: String, pts: &[DVec3]) -> Entity {
    Entity {
        entity: gender.into(),
        id,
        layer: layer.into(),
        linetype: "CONTINUOUS".into(),
        color: 0,
        linewidth: 1,
        visible: true,
        pts: pts.iter().flat_map(|p| [p.x, p.y, p.z]).collect(),
        ..Default::default()
    }
}

/// The NODE at p (within 1 mm), or a new one added to `new`.
fn node_at(d: &mut Doc, new: &mut Vec<Entity>, p: DVec3, level: &str) -> String {
    let near = |e: &Entity| {
        e.entity == "NODE"
            && e.points()
                .next()
                .is_some_and(|q| DVec3::from(q).distance(p) < 0.001)
    };
    if let Some(e) = d
        .entities()
        .iter()
        .find(|e| near(e))
        .or_else(|| new.iter().find(|e| near(e)))
    {
        return e.id.clone();
    }
    let id = d.new_id();
    let mut e = base_entity("NODE", "Structure/Nodes", id.clone(), &[p]);
    e.set_element(&ElementData::Node(NodeData {
        level: level.into(),
        ..Default::default()
    }));
    new.push(e);
    id
}

/// The level whose plan is `level` and the one under it (`PlanView.Base`): its base height.
fn base_of(d: &Doc, level: usize) -> f64 {
    if level > 0 {
        return d.levels[level - 1].elevation;
    }
    let lv = d.project.levels.iter().find(|l| l.name == d.levels[0].name);
    d.levels[0].elevation - lv.map(|l| l.height).filter(|h| *h > 0.0).unwrap_or(1.0)
}

pub fn wall(d: &mut Doc, level: usize, a: DVec3, b: DVec3) -> Vec<Entity> {
    let y = d.levels[level].elevation;
    let type_name = d.project.current.wall_type.clone();
    let kind = d
        .project
        .wall_types
        .iter()
        .find(|t| t.name == type_name)
        .map(|t| t.kind.clone())
        .unwrap_or_default();
    let layer = match kind.as_str() {
        "blocks" => "Walling/Blocks",
        "frame" | "steelframe" | "panels" => "Walling/Frames",
        _ => "Walling/Bricks",
    };
    let id = d.new_id();
    let mut e = base_entity(
        "WALL",
        layer,
        id,
        &[DVec3::new(a.x, y, a.z), DVec3::new(b.x, y, b.z)],
    );
    e.set_element(&ElementData::Wall(WallData {
        type_name,
        ..Default::default()
    }));
    vec![e]
}

pub fn column(d: &mut Doc, level: usize, p: DVec3) -> Vec<Entity> {
    let top = d.levels[level].elevation;
    let base = base_of(d, level);
    let lname = d.levels[level].name.clone();
    let below = if level > 0 {
        d.levels[level - 1].name.clone()
    } else {
        String::new()
    };
    let mut new = Vec::new();
    let (pa, pb) = (DVec3::new(p.x, base, p.z), DVec3::new(p.x, top, p.z));
    let ni = node_at(d, &mut new, pa, &below);
    let nj = node_at(d, &mut new, pb, &lname);
    let section = non_empty(&d.project.current.section, "R30x30");
    let id = d.new_id();
    let mut e = base_entity("COLUMN", "Structure/Columns", id, &[pa, pb]);
    e.set_element(&ElementData::Member(MemberData {
        section,
        node_i: ni,
        node_j: nj,
        hang: 0,
        ..Default::default()
    }));
    new.push(e);
    new
}

pub fn beam(d: &mut Doc, level: usize, a: DVec3, b: DVec3) -> Vec<Entity> {
    let y = d.levels[level].elevation;
    let lname = d.levels[level].name.clone();
    let mut new = Vec::new();
    let (pa, pb) = (DVec3::new(a.x, y, a.z), DVec3::new(b.x, y, b.z));
    let ni = node_at(d, &mut new, pa, &lname);
    let nj = node_at(d, &mut new, pb, &lname);
    let section = non_empty(&d.project.current.beam_section, "V20x50");
    let id = d.new_id();
    let mut e = base_entity("BEAM", "Structure/Beams", id, &[pa, pb]);
    e.set_element(&ElementData::Member(MemberData {
        section,
        node_i: ni,
        node_j: nj,
        hang: 1,
        ..Default::default()
    }));
    new.push(e);
    new
}

pub fn slab(
    d: &mut Doc,
    level: usize,
    a: DVec3,
    b: DVec3,
    material: &str,
    thickness: f64,
) -> Vec<Entity> {
    let y = d.levels[level].elevation;
    let lname = d.levels[level].name.clone();
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (z0, z1) = (a.z.min(b.z), a.z.max(b.z));
    if x1 - x0 < 0.05 || z1 - z0 < 0.05 {
        return vec![];
    }
    // corners in order around it (Estru3D's ClsLosa nudo1..4)
    let corners = [
        DVec3::new(x0, y, z1),
        DVec3::new(x1, y, z1),
        DVec3::new(x1, y, z0),
        DVec3::new(x0, y, z0),
    ];
    let mut new = Vec::new();
    let nodes: Vec<String> = corners
        .iter()
        .map(|c| node_at(d, &mut new, *c, &lname))
        .collect();
    let floor_type = d
        .project
        .current
        .extra
        .get("floor_type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let destination = d
        .project
        .current
        .extra
        .get("destination")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let id = d.new_id();
    let mut e = base_entity("SLAB", "Structure/Slabs", id, &corners);
    let s = SlabData {
        material: non_empty(material, "H21"),
        node1: nodes[0].clone(),
        node2: nodes[1].clone(),
        node3: nodes[2].clone(),
        node4: nodes[3].clone(),
        floor_type,
        destination,
        thickness,
        ..SlabData::default()
    };
    e.set_element(&ElementData::Slab(s));
    new.push(e);
    new
}

fn non_empty(s: &str, default: &str) -> String {
    if s.is_empty() {
        default.into()
    } else {
        s.into()
    }
}

/// The points a click can snap to on a plan: element ends and corners (nodes, wall and member ends,
/// slab corners) at the plan's storey, as (x, z).
pub fn snap_points(d: &Doc, level: usize) -> Vec<DVec3> {
    let mut out = Vec::new();
    for it in &d.items {
        if it.level != Some(level) {
            continue;
        }
        let e = &d.entities()[it.entity];
        match e.entity.as_str() {
            "NODE" | "WALL" | "COLUMN" | "BEAM" | "SLAB" | "LINE" | "POLYLINE" | "SHEARWALL" => {
                out.extend(e.points().map(DVec3::from))
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Option<Doc> {
        let p = crate::app::config_dir()?.join("base/base.designer-proj");
        p.exists().then(|| Doc::open(&p, None).unwrap())
    }

    #[test]
    fn draw_undo_redo_move_delete() {
        let Some(mut d) = base() else { return };
        let mut h = History::default();
        let n0 = d.entities().len();
        let level = d.levels.iter().position(|l| l.name == "Level 1").unwrap();
        let y = d.levels[level].elevation;

        // a column takes the node of the level below and makes the one on top
        let col = column(&mut d, level, DVec3::new(20.0, 0.0, 20.0));
        assert_eq!(col.iter().filter(|e| e.entity == "NODE").count(), 2);
        let idx = append(&mut d, &mut h, col);
        let c = d.entities()[*idx.last().unwrap()].clone();
        let pts: Vec<[f64; 3]> = c.points().collect();
        assert_eq!((pts[0][1], pts[1][1]), (d.levels[level - 1].elevation, y));
        let Some(ElementData::Member(m)) = c.element() else {
            panic!()
        };
        assert!(!m.node_i.is_empty() && !m.node_j.is_empty() && m.hang == 0);

        // a beam from the column's head shares its node
        let b = beam(
            &mut d,
            level,
            DVec3::new(20.0, 0.0, 20.0),
            DVec3::new(25.0, 0.0, 20.0),
        );
        assert_eq!(b.iter().filter(|e| e.entity == "NODE").count(), 1);
        let Some(ElementData::Member(bm)) = b.last().unwrap().element() else {
            panic!()
        };
        assert_eq!(bm.node_i, m.node_j);
        append(&mut d, &mut h, b);

        // a slab: four corners, four nodes (two shared)
        let s = slab(
            &mut d,
            level,
            DVec3::new(20.0, 0.0, 20.0),
            DVec3::new(25.0, 0.0, 24.0),
            "H21",
            0.15,
        );
        assert_eq!(s.iter().filter(|e| e.entity == "NODE").count(), 2);
        append(&mut d, &mut h, s);

        let w = wall(
            &mut d,
            level,
            DVec3::new(20.0, 0.0, 20.0),
            DVec3::new(25.0, 0.0, 20.0),
        );
        let wi = append(&mut d, &mut h, w);
        assert!(d.by_entity[wi[0]].is_some(), "the wall has geometry");
        let n1 = d.entities().len();
        assert_eq!(n1, n0 + 3 + 2 + 3 + 1);

        // move the wall 1 m along x
        translate(&mut d, &mut h, &wi, DVec3::X);
        assert_eq!(d.entities()[wi[0]].pts[0], 21.0);
        // undo the move, the wall, the slab
        assert!(h.undo(&mut d) && h.undo(&mut d) && h.undo(&mut d));
        assert_eq!(d.entities().len(), n0 + 5);
        assert!(h.redo(&mut d));
        assert_eq!(d.entities().len(), n0 + 8);

        // delete the beam and the slab, then undo
        let del: Vec<usize> = d
            .entities()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.entity == "SLAB" || e.entity == "BEAM")
            .map(|(i, _)| i)
            .skip(0)
            .collect();
        let before = d.entities().len();
        delete(&mut d, &mut h, del.clone());
        assert_eq!(d.entities().len(), before - del.len());
        h.undo(&mut d);
        assert_eq!(d.entities().len(), before);
        // ids are unique
        let mut ids: Vec<&str> = d.entities().iter().map(|e| e.id.as_str()).collect();
        ids.sort();
        let len = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), len);
        // every item points at its entity
        for (k, it) in d.items.iter().enumerate() {
            assert_eq!(d.by_entity[it.entity], Some(k));
        }
        // and it saves and reads back
        let out = std::env::temp_dir().join(format!(
            "sumi-app-test-{}.designer-proj",
            std::process::id()
        ));
        sumi_file::save(&out, &d.project).unwrap();
        let back = Doc::open(&out, None).unwrap();
        assert_eq!(back.entities().len(), d.entities().len());
        if let Ok(keep) = std::env::var("SUMI_KEEP_TEST_FILE") {
            std::fs::copy(&out, keep).unwrap();
        }
        let _ = std::fs::remove_file(out);
    }
}
