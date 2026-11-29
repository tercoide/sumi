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
    /// An electrical or low-current box
    Box,
    /// A fixture or an HVAC unit
    Fixture,
    /// A conduit or an HVAC line between two boxes or units
    Conduit,
    /// A pipe between two fixtures or ducts
    Pipe,
    /// The other tools, each made of points in a plan and a command (tools_more.rs)
    Do(Kind),
}

/// The tools made of points and a command
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Node,
    Footing,
    ShearWall,
    StripFooting,
    Lift,
    Stair,
    Duct,
    AirDuct,
    Line,
    Polyline,
    Rectangle,
    Circle,
    Point,
    Copy,
    Rotate,
    Scale,
    Mirror,
    Ruler,
    Area,
    Protractor,
    Arc,
    Spline,
    Polygon,
    DimHorizontal,
    DimVertical,
    DimAligned,
    Text,
    Stretch,
    SelectPolygon,
    DimLinear,
    Solid,
    Cylinder,
    Sphere,
    Torus,
}

impl Kind {
    /// How many points it takes (0: until Enter)
    pub fn points(self) -> usize {
        match self {
            Kind::Node | Kind::Footing | Kind::StripFooting | Kind::Duct | Kind::Point => 1,
            Kind::ShearWall | Kind::Lift | Kind::Stair | Kind::Line | Kind::Rectangle | Kind::Circle | Kind::Copy | Kind::Rotate | Kind::Mirror => 2,
            Kind::Scale | Kind::Protractor | Kind::Arc => 3,
            Kind::Polygon => 2,
            Kind::DimHorizontal | Kind::DimVertical | Kind::DimAligned => 3,
            Kind::Text => 1,
            Kind::Stretch => 4,
            Kind::SelectPolygon => 0,
            Kind::DimLinear => 3,
            Kind::Solid | Kind::Cylinder | Kind::Sphere | Kind::Torus => 2,
            Kind::AirDuct | Kind::Polyline | Kind::Ruler | Kind::Area | Kind::Spline => 0,
        }
    }
}

impl Tool {

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Wall => "Wall",
            Tool::Column => "Column",
            Tool::Beam => "Beam",
            Tool::Slab => "Slab",
            Tool::Move => "Move",
            Tool::Box => "Box",
            Tool::Fixture => "Fixture",
            Tool::Conduit => "Conduit",
            Tool::Pipe => "Pipe",
            Tool::Do(k) => match k {
                Kind::Node => "Node",
                Kind::Footing => "Footing",
                Kind::ShearWall => "Shear wall",
                Kind::StripFooting => "Strip footing",
                Kind::Lift => "Lift",
                Kind::Stair => "Stair",
                Kind::Duct => "Duct",
                Kind::AirDuct => "Air duct",
                Kind::Line => "Line",
                Kind::Polyline => "Polyline",
                Kind::Rectangle => "Rectangle",
                Kind::Circle => "Circle",
                Kind::Point => "Point",
                Kind::Copy => "Copy",
                Kind::Rotate => "Rotate",
                Kind::Scale => "Scale",
                Kind::Mirror => "Mirror",
                Kind::Ruler => "Distance measure",
                Kind::Area => "Area measure",
                Kind::Protractor => "Angle measure",
                Kind::Arc => "Arc 3 point",
                Kind::Spline => "Spline",
                Kind::Polygon => "Polygon",
                Kind::DimHorizontal => "Horizontal dimension",
                Kind::DimVertical => "Vertical dimension",
                Kind::DimAligned => "Aligned dimension",
                Kind::Text => "3D text",
                Kind::Stretch => "Stretch",
                Kind::SelectPolygon => "Select with polyline",
                Kind::DimLinear => "Linear dimension",
                Kind::Solid => "Parallelelpiped",
                Kind::Cylinder => "Cylinder",
                Kind::Sphere => "Sphere",
                Kind::Torus => "Torus",
            },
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
            (Tool::Box, _) => "Click by a wall, on the side the box goes (Esc ends)",
            (Tool::Fixture, _) => "Click by a wall, on the side it goes; away from walls it stands free (Esc ends)",
            (Tool::Conduit, 0) => "Click the box or unit it starts from",
            (Tool::Conduit, _) => "Click the box or unit it goes to (Esc ends)",
            (Tool::Pipe, 0) => "Click the fixture or duct the pipe starts from",
            (Tool::Pipe, _) => "Click the fixture or duct where it ends (Esc ends)",
            (Tool::Select, _) => "",
            (Tool::Do(k), n) => match (k, n) {
                (Kind::Node, _) => "Click where the node goes",
                (Kind::Footing, _) => "Click a node: the footing goes under it",
                (Kind::ShearWall, 0) => "Click the start of the shear wall",
                (Kind::ShearWall, _) => "Click its end",
                (Kind::StripFooting, _) => "Click a shear wall: the strip footing goes under its base",
                (Kind::Lift, 0) => "Click the center of the lift's shaft",
                (Kind::Lift, _) => "Click where its door faces",
                (Kind::Stair, 0) => "Click the foot of its first riser",
                (Kind::Stair, _) => "Click where it climbs to",
                (Kind::Duct, _) => "Click where the duct goes",
                (Kind::AirDuct, _) => "Click the points of its axis, Enter to end",
                (Kind::Line, 0) => "Click the start of the line",
                (Kind::Line, _) => "Click its end (Esc ends)",
                (Kind::Polyline, _) => "Click its points, Enter to end",
                (Kind::Rectangle, 0) => "Click a corner",
                (Kind::Rectangle, _) => "Click the opposite corner",
                (Kind::Circle, 0) => "Click the center",
                (Kind::Circle, _) => "Click a point of the circle",
                (Kind::Point, _) => "Click where the point goes",
                (Kind::Copy, 0) => "Click the base point",
                (Kind::Copy, _) => "Click where a copy goes (Esc ends)",
                (Kind::Rotate, 0) => "Click the center of the turn",
                (Kind::Rotate, _) => "Click the direction its +X turns to",
                (Kind::Scale, 0) => "Click the center",
                (Kind::Scale, 1) => "Click a reference point",
                (Kind::Scale, _) => "Click where the reference goes",
                (Kind::Mirror, 0) => "Click a point of the mirror line",
                (Kind::Mirror, _) => "Click another point of it",
                (Kind::Ruler, _) => "Click points: the distances are measured; Enter reports, Esc ends",
                (Kind::Area, _) => "Click the corners of the area, Enter to measure",
                (Kind::Protractor, 0) => "Click a point of the first side",
                (Kind::Protractor, 1) => "Click the vertex",
                (Kind::Protractor, _) => "Click a point of the second side",
                (Kind::Arc, 0) => "Click the start of the arc",
                (Kind::Arc, 1) => "Click a point it passes through",
                (Kind::Arc, _) => "Click its end",
                (Kind::Spline, _) => "Click its points, Enter to end",
                (Kind::Polygon, 0) => "Click the center",
                (Kind::Polygon, _) => "Click a corner (six sides)",
                (Kind::DimHorizontal | Kind::DimVertical | Kind::DimAligned, 0) => "Click the first point to measure",
                (Kind::DimHorizontal | Kind::DimVertical | Kind::DimAligned, 1) => "Click the second point",
                (Kind::DimHorizontal | Kind::DimVertical | Kind::DimAligned, _) => "Click where the dimension line goes",
                (Kind::Text, _) => "Type the text in the command line, then click where it goes",
                (Kind::Stretch, 0) => "Click a corner of the window: the points inside it move",
                (Kind::Stretch, 1) => "Click its opposite corner",
                (Kind::Stretch, 2) => "Click the base point",
                (Kind::Stretch, _) => "Click where it goes",
                (Kind::DimLinear, 0) => "Click the first point to measure",
                (Kind::DimLinear, 1) => "Click the second point",
                (Kind::DimLinear, _) => "Click where the dimension line goes: horizontal or vertical by where it is",
                (Kind::Solid, 0) => "Click a corner of the base (its height: a number in the command line, else 1 m)",
                (Kind::Solid, _) => "Click the opposite corner",
                (Kind::Cylinder | Kind::Sphere | Kind::Torus, 0) => "Click the center (a cylinder's height: a number in the command line, else 1 m)",
                (Kind::Cylinder | Kind::Sphere | Kind::Torus, _) => "Click a point at its radius",
                (Kind::SelectPolygon, _) => "Click the corners of the area, Enter selects what is inside",
            },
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
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    /// The steps from the k-th on become one (an assistant's request)
    pub fn merge_from(&mut self, k: usize) {
        if self.undo.len() > k + 1 {
            let merged: Vec<Change> = self.undo.drain(k..).flatten().collect();
            self.undo.push(merged);
        }
    }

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

/// The part layer a new element of that type goes on (`designer.AssignLayers`)
pub(crate) fn default_layer(gender: &str) -> &'static str {
    match gender {
        "COLUMN" => "Structure/Columns",
        "BEAM" => "Structure/Beams",
        "SLAB" => "Structure/Slabs",
        "FOOTING" => "Structure/Footings",
        "NODE" => "Structure/Nodes",
        "SHEARWALL" => "Structure/Shear walls",
        "STRIPFOOTING" => "Structure/Footings",
        "STAIR" => "Structure/Stairs",
        "LIFT" => "Structure/Lifts",
        "WALL" => "Walling/Bricks",
        "PLUMBFIX" => "Plumbing/Fixtures",
        "DUCT" => "Plumbing/Ducts",
        "PIPE" => "Plumbing/Water",
        "ELECBOX" => "Electrical/Power",
        "CONDUIT" => "Electrical/Conduits",
        "AIRDUCT" => "HVAC/Air",
        "TERRAIN" => "Site/Terrain",
        _ => "0",
    }
}

pub(crate) fn base_entity(gender: &str, layer: &str, id: String, pts: &[DVec3]) -> Entity {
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

// ---------------------------------------------------------------- installations (Electrical, Plumbing, HVAC)

/// A wall's frame (`Electrical.WallFrame`): its start, its unit direction in plan, its length
pub(crate) fn wall_frame(e: &Entity) -> Option<(DVec3, glam::DVec2, f64)> {
    let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
    if p.len() < 2 {
        return None;
    }
    let u = glam::DVec2::new(p[1].x - p[0].x, p[1].z - p[0].z);
    let l = u.length();
    (l > 1e-9).then(|| (p[0], u / l, l))
}

/// From a wall's line to its finished face on that side: half the core and the layers (`FaceOffset`)
fn face_offset(d: &Doc, w: &WallData, side: &str) -> f64 {
    let ctx = sumi_geom::Ctx::with_entities(&d.project, &[]);
    match sumi_geom::walls::type_thickness(&ctx, &w.type_name) {
        Some((core, a, b)) => core / 2.0 + if side == "B" { b } else { a },
        None => 0.1,
    }
}

/// The wall nearest a click on a plan's level (within `max` of its line, between its ends): its index, along, the
/// signed distance (side A positive)
fn wall_near(d: &Doc, level: usize, p: DVec3, max: f64) -> Option<(usize, f64, f64)> {
    let y = d.levels[level].elevation;
    let mut best: Option<(usize, f64, f64)> = None;
    for (i, e) in d.entities().iter().enumerate() {
        if e.entity != "WALL" || e.id.contains('~') {
            continue;
        }
        let Some((o, u, l)) = wall_frame(e) else { continue };
        if (o.y - y).abs() > 0.01 {
            continue;
        }
        let q = glam::DVec2::new(p.x - o.x, p.z - o.z);
        let (s, n) = (q.dot(u), u.perp_dot(q));
        if s < -0.02 || s > l + 0.02 || n.abs() > max {
            continue;
        }
        if best.is_none_or(|b| n.abs() < b.2.abs()) {
            best = Some((i, s.clamp(0.0, l), n));
        }
    }
    best
}

/// The slab over a point (its bottom face): (index, bottom y), the lowest above `y + 1`
fn slab_over(d: &Doc, p: DVec3) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (i, e) in d.entities().iter().enumerate() {
        let Some(ElementData::Slab(s)) = e.element() else { continue };
        let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
        if q.len() < 4 {
            continue;
        }
        let poly: Vec<glam::DVec2> = q[..4].iter().map(|v| glam::DVec2::new(v.x, v.z)).collect();
        let pt = glam::DVec2::new(p.x, p.z);
        let inside = (0..4).all(|k| (poly[(k + 1) % 4] - poly[k]).perp_dot(pt - poly[k]) >= -1e-9) || (0..4).all(|k| (poly[(k + 1) % 4] - poly[k]).perp_dot(pt - poly[k]) <= 1e-9);
        if !inside {
            continue;
        }
        let top = q[0].y + if s.hang != 0 { 0.0 } else { s.thickness / 2.0 };
        let bottom = top - s.thickness;
        if bottom < p.y + 1.0 || best.is_some_and(|b| b.1 <= bottom) {
            continue;
        }
        best = Some((i, bottom));
    }
    best
}

/// The heading of what looks along f (`Plumbing.Heading`: 0 looks to +Z, 90 to +X)
fn heading_of(f: glam::DVec2) -> f64 {
    let a = f.x.atan2(f.y).to_degrees();
    if a.abs() < 1e-9 { 0.0 } else { a }
}

/// `Electrical.KindValues` (power): width, tall, depth, usual height
pub fn box_values(kind: &str) -> (f64, f64, f64, f64) {
    match kind {
        "special" => (0.055, 0.10, 0.05, 0.60),
        "single" => (0.10, 0.10, 0.05, 1.20),
        "switch" => (0.055, 0.10, 0.05, 1.10),
        "light" => (0.09, 0.09, 0.04, 2.00),
        "junction" => (0.10, 0.10, 0.05, 2.20),
        "secondary" => (0.30, 0.25, 0.10, 1.50),
        "main" => (0.40, 0.50, 0.12, 1.50),
        "storey" => (0.30, 0.40, 0.12, 1.50),
        "meter" => (0.35, 0.50, 0.20, 1.50),
        _ => (0.055, 0.10, 0.05, 0.30),
    }
}

/// `LowCurrent.KindValues`: width, tall, depth, usual height
pub fn low_values(kind: &str) -> (f64, f64, f64, f64) {
    match kind {
        "panel" | "controller" => (0.30, 0.30, 0.10, 1.50),
        "keypad" | "touch" => (0.12, 0.12, 0.03, 1.40),
        "motion" => (0.07, 0.11, 0.05, 2.20),
        "contact" => (0.04, 0.08, 0.02, 2.00),
        "siren" => (0.20, 0.20, 0.08, 2.50),
        "smoke" | "heat" => (0.11, 0.11, 0.05, 2.50),
        "callpoint" => (0.10, 0.10, 0.05, 1.40),
        "sounder" => (0.12, 0.12, 0.08, 2.30),
        "pass" | "actuator" => (0.10, 0.10, 0.05, 2.20),
        "storey" => (0.30, 0.40, 0.12, 1.50),
        "recorder" => (0.40, 0.30, 0.12, 1.50),
        "camera" => (0.10, 0.10, 0.05, 2.50),
        "monitor" => (0.50, 0.30, 0.05, 1.50),
        "rack" => (0.55, 0.50, 0.12, 1.50),
        "accesspoint" => (0.18, 0.18, 0.04, 2.50),
        "entry" => (0.12, 0.30, 0.05, 1.40),
        "handset" => (0.10, 0.22, 0.04, 1.40),
        "splitter" => (0.20, 0.20, 0.08, 2.20),
        "amplifier" => (0.45, 0.30, 0.12, 1.50),
        "speaker" => (0.20, 0.20, 0.08, 2.50),
        "control" | "button" => (0.055, 0.10, 0.05, 1.10),
        "reader" => (0.05, 0.12, 0.03, 1.20),
        "lock" => (0.04, 0.15, 0.04, 1.05),
        "sensor" => (0.07, 0.07, 0.04, 1.50),
        _ => (0.055, 0.10, 0.05, 0.30),
    }
}

/// `LowCurrent.Kinds`
pub fn low_kinds(system: &str) -> &'static [&'static str] {
    match system {
        "alarm" => &["panel", "keypad", "motion", "contact", "siren"],
        "fire" => &["panel", "smoke", "heat", "callpoint", "sounder", "pass", "storey"],
        "cctv" => &["recorder", "camera", "monitor"],
        "data" => &["rack", "outlet", "accesspoint"],
        "intercom" => &["entry", "handset"],
        "tv" => &["splitter", "outlet"],
        "audio" => &["amplifier", "speaker", "control"],
        "access" => &["controller", "reader", "lock", "button"],
        "automation" => &["controller", "sensor", "actuator", "touch"],
        "low" => &["pass", "storey"],
        _ => &[],
    }
}

fn box_part(kind: &str, system: &str) -> String {
    if !system.is_empty() && system != "power" {
        return format!("Low currents/{}", match system {
            "alarm" => "Alarm",
            "fire" => "Fire",
            "cctv" => "CCTV",
            "data" => "Data",
            "intercom" => "Intercom",
            "tv" => "TV",
            "audio" => "Audio",
            "access" => "Access",
            "automation" => "Automation",
            _ => "Boxes",
        });
    }
    match kind {
        "outlet" | "special" | "single" => "Electrical/Power",
        "switch" | "light" => "Electrical/Lighting",
        "main" | "secondary" | "meter" | "storey" => "Electrical/Boards",
        _ => "Electrical/Boxes",
    }
    .to_string()
}

/// A box clicked by a wall in a plan (`cadElecBox`, `Electrical.Place`): on the side the click falls, at its kind's
/// usual height, its front on the finished face; a light away from walls goes under the slab above.
pub fn elec_box(d: &mut Doc, level: usize, p: DVec3, kind: &str, system: &str) -> Result<Vec<Entity>, String> {
    let low = !system.is_empty() && system != "power";
    let (w, t, dp, usual) = if low { low_values(kind) } else { box_values(kind) };
    let ceiling = if low { matches!(kind, "smoke" | "heat" | "accesspoint" | "speaker") } else { kind == "light" };
    let mut data = sumi_file::data::ElecBoxData { kind: kind.into(), system: if system.is_empty() { "power".into() } else { system.into() }, width: w, tall: t, depth: dp, ..Default::default() };
    let at = match wall_near(d, level, p, 0.6) {
        Some((i, along, n)) => {
            let host = d.entities()[i].clone();
            let Some(ElementData::Wall(wd)) = host.element() else { return Err("no wall".into()) };
            let (o, u, _) = wall_frame(&host).unwrap();
            let along = (along * 1e4).round() / 1e4;
            let side = if n < 0.0 { "B" } else { "A" };
            let off = face_offset(d, &wd, side) * if side == "B" { -1.0 } else { 1.0 };
            let nrm = glam::DVec2::new(-u.y, u.x);
            let q = glam::DVec2::new(o.x, o.z) + u * along + nrm * off;
            data.host = host.id.clone();
            data.side = side.into();
            data.along = (along * 1e4).round() / 1e4;
            data.height = usual;
            data.rotation = heading_of(if side == "B" { -nrm } else { nrm });
            DVec3::new(q.x, o.y + usual, q.y)
        }
        None if ceiling => {
            let probe = DVec3::new(p.x, d.levels[level].elevation, p.z);
            let (i, bottom) = slab_over(d, probe).ok_or("No wall near and no slab above to hang it from")?;
            data.host = d.entities()[i].id.clone();
            data.side = "bottom".into();
            DVec3::new(p.x, bottom, p.z)
        }
        None => return Err("Click near a wall: a box goes on a wall".into()),
    };
    (data.x, data.y, data.z) = (at.x, at.y, at.z);
    let id = d.new_id();
    let mut e = base_entity("ELECBOX", &box_part(kind, system), id, &[at]);
    e.set_element(&ElementData::ElecBox(data));
    Ok(vec![e])
}

/// The finished floor's top at a point of a level: the slab's top plus its floor's layers (`Plumbing.FloorTop`)
fn floor_top(d: &Doc, level: usize, p: DVec3) -> f64 {
    let y = d.levels[level].elevation;
    let ctx = sumi_geom::Ctx::with_entities(&d.project, &[]);
    for e in d.entities() {
        let Some(ElementData::Slab(s)) = e.element() else { continue };
        let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
        if q.len() < 4 || (q[0].y - y).abs() > 0.01 {
            continue;
        }
        let poly: Vec<glam::DVec2> = q[..4].iter().map(|v| glam::DVec2::new(v.x, v.z)).collect();
        let pt = glam::DVec2::new(p.x, p.z);
        let inside = (0..4).all(|k| (poly[(k + 1) % 4] - poly[k]).perp_dot(pt - poly[k]) >= -1e-9) || (0..4).all(|k| (poly[(k + 1) % 4] - poly[k]).perp_dot(pt - poly[k]) <= 1e-9);
        if !inside {
            continue;
        }
        let top = q[0].y + if s.hang != 0 { 0.0 } else { s.thickness / 2.0 };
        let layers = ctx
            .floor_types
            .get(&s.floor_type)
            .map(|(ftop, _)| sumi_geom::floors::layers_of(&ctx, ftop).iter().filter_map(|n| ctx.coats.get(n)).map(|c| c.0).sum::<f64>())
            .unwrap_or(0.0);
        return top + layers;
    }
    y
}

/// A fixture or an HVAC unit clicked by a wall in a plan (`cadPlumbFix`): against the wall on the side the click
/// falls, standing on the finished floor, its point the middle of what it occupies; outdoor units and equipment far
/// from walls stand free.
pub fn fixture(d: &mut Doc, level: usize, p: DVec3, kind: &str) -> Result<Vec<Entity>, String> {
    let (_, depth, _, _) = sumi_geom::fixtures::kind_values(kind);
    let hvac = crate::app::tabs::is_hvac_kind(kind);
    let mut data = sumi_file::data::PlumbFixData { kind: kind.into(), ..Default::default() };
    let at = match wall_near(d, level, p, 0.6 + depth / 2.0) {
        Some((i, along, n)) => {
            let host = d.entities()[i].clone();
            let Some(ElementData::Wall(wd)) = host.element() else { return Err("no wall".into()) };
            let (o, u, _) = wall_frame(&host).unwrap();
            let along = (along * 1e4).round() / 1e4;
            let side = if n < 0.0 { "B" } else { "A" };
            let sign = if side == "B" { -1.0 } else { 1.0 };
            let off = (face_offset(d, &wd, side) + depth / 2.0) * sign;
            let nrm = glam::DVec2::new(-u.y, u.x);
            let q = glam::DVec2::new(o.x, o.z) + u * along + nrm * off;
            data.wall = host.id.clone();
            data.side = side.into();
            data.along = (along * 1e4).round() / 1e4;
            data.rotation = heading_of(nrm * sign);
            let probe = DVec3::new(q.x, o.y, q.y);
            DVec3::new(q.x, floor_top(d, level, probe), q.y)
        }
        None => {
            data.wall = "none".into();
            DVec3::new(p.x, floor_top(d, level, p), p.z)
        }
    };
    (data.x, data.y, data.z) = (at.x, at.y, at.z);
    let layer = if hvac {
        match kind {
            "condenser" | "chiller" | "heatboiler" => "HVAC/Outdoor units",
            "grille" | "diffuser" => "HVAC/Air",
            _ => "HVAC/Indoor units",
        }
    } else {
        match kind {
            "heater" | "boiler" | "tank" | "cistern" | "pump" => "Plumbing/Equipment",
            "biodigester" | "bed" | "network" | "chamber" => "Plumbing/Sewage",
            _ => "Plumbing/Fixtures",
        }
    };
    let id = d.new_id();
    let mut e = base_entity("PLUMBFIX", layer, id, &[at]);
    e.set_element(&ElementData::PlumbFix(data));
    Ok(vec![e])
}

/// A conduit (or an HVAC line) from one box or unit to another, routed as Gambas does (`Electrical.Route`): along a
/// shared wall, else up, across the slab above and down (through the floor if an opening blocks a rise), and between
/// storeys through the slab between them or a cable shaft.
pub fn conduit(d: &mut Doc, a: usize, b: usize, system: &str, tube: &str, diameter: f64) -> Result<Vec<Entity>, String> {
    let (ea, eb) = (d.entities()[a].clone(), d.entities()[b].clone());
    let path = {
        let r = crate::route::Router::new(&d.project, d.entities());
        r.route(&ea, &eb, "auto")?
    };
    let mut data = sumi_file::data::ConduitData {
        tube: tube.into(),
        from_id: ea.id.clone(),
        to_id: eb.id.clone(),
        system: system.into(),
        diameter,
        auto: 1,
        ..Default::default()
    };
    crate::route::derive(&mut data, &path);
    let layer = match system {
        "refrigerant" | "condensate" | "heating" => "HVAC/Lines".to_string(),
        "power" | "" => "Electrical/Conduits".to_string(),
        _ => "Low currents/Conduits".to_string(),
    };
    let id = d.new_id();
    let mut e = base_entity("CONDUIT", &layer, id, &path);
    e.set_element(&ElementData::Conduit(data));
    Ok(vec![e])
}

#[cfg(test)]
mod placing_tests {
    use super::*;

    /// A click at each box and fixture Gambas placed on a wall gives the same point and heading.
    #[test]
    fn placing_as_gambas() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut d = Doc::from_project(p);
        let list: Vec<Entity> = d.entities().to_vec();
        let mut checked = 0;
        let mut bad = Vec::new();
        for e in &list {
            let q = DVec3::from(e.points().next().unwrap_or([0.0; 3]));
            match e.element() {
                Some(ElementData::ElecBox(b)) if b.side == "A" || b.side == "B" => {
                    let Some(level) = d.levels.iter().rposition(|l| l.elevation <= q.y + 0.001) else { continue };
                    let Ok(new) = elec_box(&mut d, level, q, &b.kind, &b.system) else { bad.push(format!("{} refused", e.id)); continue };
                    let Some(ElementData::ElecBox(nb)) = new[0].element() else { continue };
                    let np = DVec3::from(new[0].points().next().unwrap());
                    let low = !b.system.is_empty() && b.system != "power";
                    let same_h = (b.height - if low { low_values(&b.kind).3 } else { box_values(&b.kind).3 }).abs() < 1e-9;
                    if (np.x - q.x).abs() > 1e-6 || (np.z - q.z).abs() > 1e-6 || (same_h && (np.y - q.y).abs() > 1e-6) || nb.side != b.side || nb.host != b.host {
                        bad.push(format!("{} {}: {:?} side {} host {} / gambas {:?} side {} host {}", e.id, b.kind, np, nb.side, nb.host, q, b.side, b.host));
                    }
                    checked += 1;
                }
                Some(ElementData::PlumbFix(x)) if !x.wall.is_empty() && x.wall != "none" => {
                    let Some(level) = d.levels.iter().rposition(|l| l.elevation <= q.y + 0.001) else { continue };
                    let Ok(new) = fixture(&mut d, level, q, &x.kind) else { bad.push(format!("{} refused", e.id)); continue };
                    let Some(ElementData::PlumbFix(nx)) = new[0].element() else { continue };
                    let np = DVec3::from(new[0].points().next().unwrap());
                    if np.distance(q) > 1e-6 || (nx.rotation - x.rotation).abs() > 1e-6 || nx.wall != x.wall {
                        bad.push(format!("{} {}: {:?} rot {} wall {} / gambas {:?} rot {} wall {}", e.id, x.kind, np, nx.rotation, nx.wall, q, x.rotation, x.wall));
                    }
                    checked += 1;
                }
                _ => {}
            }
        }
        println!("{checked} checked");
        assert!(checked > 10 && bad.is_empty(), "\n{}", bad.join("\n"));
    }
}

/// The fixture (within 0.35 m in plan) or pipes duct (the click inside it) at p on a level (`cadPipe.EndNear`)
pub fn pipe_end_near(d: &Doc, level: usize, p: DVec3) -> Option<usize> {
    let lv = d.levels[level].elevation;
    let next = d.levels.get(level + 1).map(|l| l.elevation).unwrap_or(f64::MAX);
    let mut best: Option<(f64, usize)> = None;
    for (i, e) in d.entities().iter().enumerate() {
        let Some(q) = e.points().next().map(DVec3::from) else { continue };
        match e.element() {
            Some(ElementData::Duct(dd)) if !matches!(dd.usage.to_lowercase().as_str(), "cables" | "air") => {
                if !crate::pipes::duct_at(e, lv) {
                    continue;
                }
                let c = sumi_geom::holes::rect_corners(q.x, q.z, dd.width, dd.depth, dd.rotation);
                let x = glam::DVec2::new(p.x, p.z);
                let inside = (0..4).all(|k| (c[(k + 1) % 4] - c[k]).perp_dot(x - c[k]) >= -0.02) || (0..4).all(|k| (c[(k + 1) % 4] - c[k]).perp_dot(x - c[k]) <= 0.02);
                if inside {
                    return Some(i);
                }
            }
            Some(ElementData::PlumbFix(_)) if !e.id.contains('~') && q.y >= lv - 0.6 && q.y < next - 0.01 => {
                let f = glam::DVec2::new(q.x - p.x, q.z - p.z).length();
                if f <= 0.35 && best.is_none_or(|b| f < b.0) {
                    best = Some((f, i));
                }
            }
            _ => {}
        }
    }
    best.map(|b| b.1)
}

/// A pipe from one fixture or duct to another, routed as Gambas does (`Pipes.Route`); diameter 0 = the usual one
pub fn pipe(d: &mut Doc, a: usize, b: usize, system: &str, diameter: f64) -> Result<Vec<Entity>, String> {
    let (ea, eb) = (d.entities()[a].clone(), d.entities()[b].clone());
    let id = d.new_id();
    let pr = crate::pipes::PipeRouter::new(&d.project, d.entities());
    Ok(vec![crate::pipes::new_pipe(&pr, &ea, &eb, system, diameter, id)?])
}

/// Every pipe the installation still needs (Cmd `PIPES`): the new pipes and what was skipped, with why
pub fn connect_plumbing(d: &mut Doc) -> (Vec<Entity>, Vec<String>) {
    let mut skipped = Vec::new();
    let plan = {
        let pr = crate::pipes::PipeRouter::new(&d.project, d.entities());
        pr.plan(&mut skipped)
    };
    let ids: Vec<String> = plan.iter().map(|_| d.new_id()).collect();
    let pr = crate::pipes::PipeRouter::new(&d.project, d.entities());
    let mut new = Vec::new();
    for (c, id) in plan.into_iter().zip(ids) {
        let (Some(a), Some(b)) = (pr.end_of(&c.from), pr.end_of(&c.to)) else { continue };
        match crate::pipes::new_pipe(&pr, a, b, &c.system, c.diameter, id) {
            Ok(e) => new.push(e),
            Err(why) => skipped.push(format!("{} {} {}: {why}", c.system, c.from, c.to)),
        }
    }
    (new, skipped)
}
