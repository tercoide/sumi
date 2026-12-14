//! Simple graphic modeler: nodes, bars, slabs, supports and loads drawn in
//! the 3D view on a work plane with grid snapping.

use crate::scene::{Hit, Overlay};
use e3d_i18n::{t as tr, tf};
use e3d_core::edit::SlabSpec;
use e3d_core::{BarLoad, MaterialLibrary, Model, NodeLoad, Support, NUM_STATES};
use eframe::egui::{self, RichText};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Select,
    Node,
    Bar,
    Slab,
    Plate,
    Support,
    NodeLoad,
    BarLoad,
}

pub const TOOLS: [(Tool, &str, &str); 8] = [
    (Tool::Select, "Select", "Click a node or a bar; Del deletes it"),
    (Tool::Node, "Node", "Click on the work plane"),
    (Tool::Bar, "Bar", "Click points one after another; right click or Esc ends the chain"),
    (Tool::Slab, "Slab", "Click the 4 corners in order around the slab"),
    (Tool::Plate, "Plate", "Click 3 or 4 corners in order; for a triangle click the first corner again after the third"),
    (Tool::Support, "Support", "Click a node"),
    (Tool::NodeLoad, "Node load", "Click a node: adds the load to the current load state"),
    (Tool::BarLoad, "Bar load", "Click a bar: adds the load to the current load state"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Plane {
    /// XY for plane structures, horizontal (XZ) at `level` otherwise.
    Auto,
    /// Z = level
    XY,
    /// Y = level (floors)
    XZ,
    /// X = level
    YZ,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SupportKind {
    Fixed,
    Pinned,
    RollerY,
    Free,
}

/// A point the user clicked: an existing node or a free position.
#[derive(Clone, Debug)]
enum Pt {
    Node(String),
    Free([f64; 3]),
}

pub struct Modeler {
    pub tool: Tool,
    pub plane: Plane,
    pub level: f64,
    pub grid: f64,
    pending: Vec<Pt>,
    // bar options
    material: String,
    sec_a: f64,
    sec_b: f64,
    releases: i32,
    // support / loads
    support: SupportKind,
    nload: NodeLoad,
    bload: BarLoad,
    // slab
    slab_spacing: f64,
    slab_thickness: f64,
    slab_g: f64,
    slab_p: f64,
}

impl Default for Modeler {
    fn default() -> Self {
        Modeler {
            tool: Tool::Select,
            plane: Plane::Auto,
            level: 0.0,
            grid: 1.0,
            pending: Vec::new(),
            material: "Hormigon_H21".into(),
            sec_a: 0.20,
            sec_b: 0.40,
            releases: 0,
            support: SupportKind::Fixed,
            nload: NodeLoad { fy: -1.0, ..Default::default() },
            bload: BarLoad { kind: 22, py: -1.0, ..Default::default() },
            slab_spacing: 0.5,
            slab_thickness: 0.12,
            slab_g: 0.15,
            slab_p: 0.2,
        }
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Modeler {
    pub fn cancel(&mut self) {
        self.pending.clear();
    }

    /// Plane actually used: (normal axis index, coordinate).
    fn plane_axis(&self, m: &Model) -> usize {
        match self.plane {
            Plane::XY => 2,
            Plane::XZ => 1,
            Plane::YZ => 0,
            Plane::Auto => {
                if matches!(m.structure_type, 1 | 3) || m.structure_type <= 0 {
                    2
                } else {
                    1
                }
            }
        }
    }

    /// Point under the pointer: an existing node, or the work plane snapped
    /// to the grid.
    fn snap(&self, m: &Model, hit: &Hit) -> Option<Pt> {
        if let Some(i) = hit.node {
            return Some(Pt::Node(m.nodes[i].handle.clone()));
        }
        let axis = self.plane_axis(m);
        let (o, d) = hit.ray;
        if d[axis].abs() < 1e-9 {
            return None; // looking along the plane
        }
        let t = (self.level - o[axis]) / d[axis];
        let mut p = [0, 1, 2].map(|k| o[k] + d[k] * t);
        p[axis] = self.level;
        if self.grid > 0.0 {
            for (k, c) in p.iter_mut().enumerate() {
                if k != axis {
                    *c = (*c / self.grid).round() * self.grid;
                }
            }
        }
        Some(Pt::Free(p))
    }

    fn pos(m: &Model, p: &Pt) -> [f64; 3] {
        match p {
            Pt::Node(h) => m.node(h).map(|n| [n.x, n.y, n.z]).unwrap_or_default(),
            Pt::Free(x) => *x,
        }
    }

    /// Node handle for a point, creating the node if needed.
    fn node_for(m: &mut Model, p: &Pt) -> String {
        match p {
            Pt::Node(h) => h.clone(),
            Pt::Free(x) => match m.find_node_at(x[0], x[1], x[2], 0.0005) {
                Some(i) => m.nodes[i].handle.clone(),
                None => m.add_node(x[0], x[1], x[2]),
            },
        }
    }

    /// Grid lines and previews for the view.
    pub fn overlay(&self, m: &Model, hover: Option<&Hit>) -> Overlay {
        let mut o = Overlay::default();
        if self.tool == Tool::Select {
            return o;
        }
        let axis = self.plane_axis(m);
        // grid around the model (or a 10 m area)
        let (mut min, mut max) = ([0.0f64, 0.0, 0.0], [10.0f64, 5.0, 10.0]);
        if !m.nodes.is_empty() {
            min = [f64::MAX; 3];
            max = [f64::MIN; 3];
            for n in &m.nodes {
                for (k, v) in [n.x, n.y, n.z].into_iter().enumerate() {
                    min[k] = min[k].min(v);
                    max[k] = max[k].max(v);
                }
            }
        }
        let step = if self.grid > 0.0 { self.grid } else { 1.0 };
        let (u, w) = match axis {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        let margin = 2.0 * step;
        let lo = |k: usize| ((min[k] - margin) / step).floor() * step;
        let hi = |k: usize| ((max[k] + margin) / step).ceil() * step;
        let lines_u = ((hi(u) - lo(u)) / step) as usize;
        let lines_w = ((hi(w) - lo(w)) / step) as usize;
        if lines_u + lines_w < 400 {
            let pt = |a: f64, b: f64| {
                let mut p = [0.0; 3];
                p[axis] = self.level;
                p[u] = a;
                p[w] = b;
                p
            };
            for i in 0..=lines_u {
                let a = lo(u) + i as f64 * step;
                o.grid.push((pt(a, lo(w)), pt(a, hi(w))));
            }
            for j in 0..=lines_w {
                let b = lo(w) + j as f64 * step;
                o.grid.push((pt(lo(u), b), pt(hi(u), b)));
            }
        }
        let cursor = hover.and_then(|h| self.snap(m, h));
        let cpos = cursor.as_ref().map(|p| Self::pos(m, p));
        o.cursor = cpos;
        if let Some(c) = cpos {
            o.hint = match self.tool {
                Tool::Node | Tool::Bar | Tool::Slab | Tool::Plate => format!("{:.2}, {:.2}, {:.2}", c[0], c[1], c[2]),
                _ => String::new(),
            };
        }
        if matches!(self.tool, Tool::Support | Tool::NodeLoad | Tool::BarLoad) {
            o.cursor = None; // these act on existing elements
        }
        let pts: Vec<[f64; 3]> = self.pending.iter().map(|p| Self::pos(m, p)).collect();
        for w in pts.windows(2) {
            o.lines.push((w[0], w[1]));
        }
        if let (Some(last), Some(c)) = (pts.last(), cpos) {
            o.lines.push((*last, c));
            if matches!(self.tool, Tool::Slab | Tool::Plate) && pts.len() == 3 {
                o.lines.push((c, pts[0]));
            }
        }
        o
    }

    /// Applies a click. Returns a status message when the model changed.
    pub fn click(&mut self, m: &mut Model, hit: &Hit, state: i32) -> Option<String> {
        match self.tool {
            Tool::Select => None,
            Tool::Node => {
                let p = self.snap(m, hit)?;
                match p {
                    Pt::Node(_) => None,
                    Pt::Free(x) => {
                        let h = Self::node_for(m, &Pt::Free(x));
                        m.split_bars_at(std::slice::from_ref(&h), 0.0005);
                        Some(tf("Node {0} at ({1}, {2}, {3})", &[&h, &format!("{:.3}", x[0]), &format!("{:.3}", x[1]), &format!("{:.3}", x[2])]))
                    }
                }
            }
            Tool::Bar => {
                let p = self.snap(m, hit)?;
                let Some(prev) = self.pending.last().cloned() else {
                    self.pending.push(p);
                    return None;
                };
                let (a, b) = (Self::node_for(m, &prev), Self::node_for(m, &p));
                if a == b {
                    return None;
                }
                m.split_bars_at(&[a.clone(), b.clone()], 0.0005);
                let sec = m.rect_section(self.sec_a, self.sec_b);
                let r = m.add_bar(&a, &b, &self.material, Some(sec));
                self.pending = vec![Pt::Node(b.clone())];
                match r {
                    Ok(h) => {
                        let (pa, pb) = (Self::pos(m, &Pt::Node(a.clone())), Self::pos(m, &Pt::Node(b.clone())));
                        let d = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
                        let l = dot(d, d).sqrt();
                        let bar = m.bars.last_mut().unwrap();
                        bar.releases = self.releases;
                        // type from direction: column if vertical, beam if horizontal
                        bar.kind = if d[1].abs() > 0.99 * l { 1 } else if d[1].abs() < 0.01 * l { 2 } else { 0 };
                        Some(tf("Bar {0}: {1} → {2}, L = {3}", &[&h, &a, &b, &format!("{l:.3}")]))
                    }
                    Err(e) => Some(e.to_string()),
                }
            }
            Tool::Slab => {
                let p = self.snap(m, hit)?;
                self.pending.push(p);
                if self.pending.len() < 4 {
                    return None;
                }
                let corners: Vec<[f64; 3]> = self.pending.iter().map(|q| Self::pos(m, q)).collect();
                self.pending.clear();
                let spec = SlabSpec {
                    corners: [corners[0], corners[1], corners[2], corners[3]],
                    spacing: self.slab_spacing,
                    thickness: self.slab_thickness,
                    material: self.material.clone(),
                    lightening: 1.0,
                    g: self.slab_g,
                    g_state: 2,
                    p: self.slab_p,
                    p_state: 3,
                };
                let r = m.add_slab(&spec);
                let mut msg = tf("Slab {0}: {1} new nodes, {2} grid bars; g on state 2, p on state 3", &[&r.handle, &r.nodes, &r.bars]);
                if !r.not_split.is_empty() {
                    msg += &tf(" — could not split bars {0} (triangular loads)", &[&r.not_split.join(", ")]);
                }
                Some(msg)
            }
            Tool::Plate => {
                let p = self.snap(m, hit)?;
                // the first corner again, after the third: a triangle
                let closes = self.pending.len() == 3 && Self::pos(m, &p).iter().zip(Self::pos(m, &self.pending[0])).all(|(a, b)| (a - b).abs() < 0.0005);
                if !closes {
                    self.pending.push(p);
                    if self.pending.len() < 4 {
                        return None;
                    }
                }
                let pts = std::mem::take(&mut self.pending);
                let hs: Vec<String> = pts.iter().map(|q| Self::node_for(m, q)).collect();
                let refs: Vec<&str> = hs.iter().map(|h| h.as_str()).collect();
                match m.add_plate(&refs, self.slab_thickness, &self.material) {
                    Ok(h) => Some(tf("Plate {0}: nodes {1}, thickness {2}", &[&h, &hs.join(" "), &self.slab_thickness])),
                    Err(e) => Some(e.to_string()),
                }
            }
            Tool::Support => {
                let i = hit.node?;
                let s = match self.support {
                    SupportKind::Fixed => Some(Support { rx: 1, ry: 1, rz: 1, rmx: 1, rmy: 1, rmz: 1 }),
                    SupportKind::Pinned => Some(Support { rx: 1, ry: 1, rz: 1, ..Default::default() }),
                    SupportKind::RollerY => Some(Support { ry: 1, ..Default::default() }),
                    SupportKind::Free => None,
                };
                m.nodes[i].support = s;
                let kind = match self.support {
                    SupportKind::Fixed => tr("fixed"),
                    SupportKind::Pinned => tr("pinned"),
                    SupportKind::RollerY => tr("roller (y)"),
                    SupportKind::Free => tr("free"),
                };
                Some(tf("Node {0}: support {1}", &[&m.nodes[i].handle, &kind]))
            }
            Tool::NodeLoad => {
                let i = hit.node?;
                if !(1..=NUM_STATES as i32).contains(&state) {
                    return Some(tr("Choose a load state 1..10 (combinations are generated)").into());
                }
                m.nodes[i].loads.push(NodeLoad { state, ..self.nload });
                Some(tf("Load added to node {0} (state {1})", &[&m.nodes[i].handle, &state]))
            }
            Tool::BarLoad => {
                let i = hit.bar?;
                if !(1..=NUM_STATES as i32).contains(&state) {
                    return Some(tr("Choose a load state 1..10 (combinations are generated)").into());
                }
                m.bars[i].loads.push(BarLoad { state, ..self.bload });
                Some(tf("Load added to bar {0} (state {1})", &[&m.bars[i].handle, &state]))
            }
        }
    }

    /// Tool bar + options of the current tool.
    pub fn ui(&mut self, ui: &mut egui::Ui, lib: &MaterialLibrary) {
        ui.label(RichText::new(tr("Modeler")).strong());
        ui.horizontal_wrapped(|ui| {
            for (t, name, tip) in TOOLS {
                if ui.selectable_label(self.tool == t, tr(name)).on_hover_text(tr(tip)).clicked() {
                    self.tool = t;
                    self.pending.clear();
                }
            }
        });
        if let Some((_, _, tip)) = TOOLS.iter().find(|(t, _, _)| *t == self.tool) {
            ui.label(RichText::new(tr(tip)).weak().small());
        }
        let num = |ui: &mut egui::Ui, v: &mut f64| {
            ui.add(egui::DragValue::new(v).speed(0.01).max_decimals(4));
        };
        if matches!(self.tool, Tool::Node | Tool::Bar | Tool::Slab | Tool::Plate) {
            ui.horizontal(|ui| {
                ui.label(tr("Plane"));
                egui::ComboBox::from_id_salt("plane")
                    .selected_text(match self.plane {
                        Plane::Auto => tr("auto"),
                        Plane::XY => "XY (z =)",
                        Plane::XZ => "XZ (y =)",
                        Plane::YZ => "YZ (x =)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.plane, Plane::Auto, tr("auto"));
                        ui.selectable_value(&mut self.plane, Plane::XY, "XY (z =)");
                        ui.selectable_value(&mut self.plane, Plane::XZ, tr("XZ (y =)  floors"));
                        ui.selectable_value(&mut self.plane, Plane::YZ, "YZ (x =)");
                    });
                ui.label(tr("at"));
                num(ui, &mut self.level);
            });
            ui.horizontal(|ui| {
                ui.label(tr("Grid"));
                num(ui, &mut self.grid);
            });
        }
        if matches!(self.tool, Tool::Bar | Tool::Slab | Tool::Plate) {
            ui.horizontal(|ui| {
                ui.label(tr("Material"));
                egui::ComboBox::from_id_salt("mmat").selected_text(&self.material).show_ui(ui, |ui| {
                    for m in &lib.materials {
                        ui.selectable_value(&mut self.material, m.name.clone(), &m.name);
                    }
                });
            });
        }
        match self.tool {
            Tool::Bar => {
                ui.horizontal(|ui| {
                    ui.label(tr("Section a × b"));
                    num(ui, &mut self.sec_a);
                    ui.label("×");
                    num(ui, &mut self.sec_b);
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Ends"));
                    egui::ComboBox::from_id_salt("mrel").selected_text(crate::editors::release_label(self.releases)).show_ui(ui, |ui| {
                        for r in 0..=3 {
                            ui.selectable_value(&mut self.releases, r, crate::editors::release_label(r));
                        }
                    });
                });
            }
            Tool::Plate => {
                ui.horizontal(|ui| {
                    ui.label(tr("Thickness"));
                    num(ui, &mut self.slab_thickness);
                });
            }
            Tool::Slab => {
                egui::Grid::new("slabopt").num_columns(2).show(ui, |ui| {
                    ui.label(tr("Grid spacing"));
                    num(ui, &mut self.slab_spacing);
                    ui.end_row();
                    ui.label(tr("Thickness"));
                    num(ui, &mut self.slab_thickness);
                    ui.end_row();
                    ui.label(tr("g (state 2) / area"));
                    num(ui, &mut self.slab_g);
                    ui.end_row();
                    ui.label(tr("p (state 3) / area"));
                    num(ui, &mut self.slab_p);
                    ui.end_row();
                });
            }
            Tool::Support => {
                ui.horizontal_wrapped(|ui| {
                    for (k, n) in [(SupportKind::Fixed, tr("fixed")), (SupportKind::Pinned, tr("pinned")), (SupportKind::RollerY, tr("roller (y)")), (SupportKind::Free, tr("free"))] {
                        ui.selectable_value(&mut self.support, k, n);
                    }
                });
            }
            Tool::NodeLoad => {
                egui::Grid::new("nlopt").num_columns(4).show(ui, |ui| {
                    for (name, v) in [("Fx", &mut self.nload.fx), ("Fy", &mut self.nload.fy), ("Fz", &mut self.nload.fz)] {
                        ui.label(name);
                        num(ui, v);
                    }
                    ui.end_row();
                    for (name, v) in [("Mx", &mut self.nload.mx), ("My", &mut self.nload.my), ("Mz", &mut self.nload.mz)] {
                        ui.label(name);
                        num(ui, v);
                    }
                    ui.end_row();
                });
            }
            Tool::BarLoad => {
                egui::ComboBox::from_id_salt("bltype").selected_text(crate::editors::load_type_label(self.bload.kind)).show_ui(ui, |ui| {
                    for t in [1, 2, 3, 5, 6, 21, 22, 23, 25, 26] {
                        ui.selectable_value(&mut self.bload.kind, t, crate::editors::load_type_label(t));
                    }
                });
                egui::Grid::new("blopt").num_columns(4).show(ui, |ui| {
                    for (name, v) in [("Px", &mut self.bload.px), ("Py", &mut self.bload.py), ("Pz", &mut self.bload.pz)] {
                        ui.label(name);
                        num(ui, v);
                    }
                    ui.end_row();
                    for (name, v) in [("a", &mut self.bload.a), ("b", &mut self.bload.b)] {
                        ui.label(name);
                        num(ui, v);
                    }
                    ui.end_row();
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Click at model (x, y) looking down -Z (front view of the XY plane).
    fn at(x: f64, y: f64) -> Hit {
        Hit { node: None, bar: None, ray: ([x, y, 1e6], [0.0, 0.0, -1.0]) }
    }

    #[test]
    fn draw_portal_frame_and_calculate() {
        let lib = MaterialLibrary::builtin();
        let mut m = Model { structure_type: 3, ..Model::default() };
        let mut t = Modeler { tool: Tool::Bar, grid: 0.5, ..Modeler::default() };
        // column, beam, column; clicks are snapped to the 0.5 grid
        for (x, y) in [(0.1, 0.0), (0.0, 3.1), (5.9, 2.9), (6.0, 0.2)] {
            t.click(&mut m, &at(x, y), 1);
        }
        t.cancel();
        assert_eq!(m.nodes.len(), 4);
        assert_eq!(m.bars.len(), 3);
        assert_eq!(m.bars.iter().map(|b| b.kind).collect::<Vec<_>>(), vec![1, 2, 1]);
        assert_eq!((m.nodes[1].x, m.nodes[1].y), (0.0, 3.0));

        // supports at the feet: click on the nodes
        t.tool = Tool::Support;
        for i in [0, 3] {
            t.click(&mut m, &Hit { node: Some(i), ..at(0.0, 0.0) }, 1);
        }
        // a horizontal load at the top left corner
        t.tool = Tool::NodeLoad;
        t.nload = NodeLoad { fx: 2.0, ..Default::default() };
        t.click(&mut m, &Hit { node: Some(1), ..at(0.0, 0.0) }, 1);

        let opts = e3d_solver::Options::default();
        let p = e3d_solver::prepare(&m, &lib, &opts).unwrap();
        let r = e3d_solver::solve(&p, 1, &opts).unwrap();
        let rx: f64 = r.reactions.iter().map(|(_, f)| f[0]).sum();
        assert!((rx + 2.0).abs() < 1e-9, "{rx}");
        assert!(r.displacements[1][0] > 0.0);

        // a node in the middle of the beam splits it
        t.tool = Tool::Node;
        t.click(&mut m, &at(3.0, 3.0), 1);
        assert_eq!(m.bars.len(), 4);
    }

    #[test]
    fn draw_plates_quad_and_triangle() {
        let mut m = Model::default();
        let mut t = Modeler { tool: Tool::Plate, level: 3.0, grid: 1.0, slab_thickness: 0.15, material: "H".into(), ..Modeler::default() };
        let down = |x: f64, z: f64| Hit { node: None, bar: None, ray: ([x, 1e6, z], [0.0, -1.0, 0.0]) };
        for (x, z) in [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)] {
            t.click(&mut m, &down(x, z), 1);
        }
        assert_eq!(m.plates.len(), 1);
        assert_eq!(m.nodes.len(), 4);
        assert_eq!(m.plates[0].thickness, 0.15);
        // a triangle on two of those nodes and a new one: close with the first corner
        for (x, z) in [(0.0, 0.0), (4.0, 0.0), (2.0, -3.0), (0.0, 0.0)] {
            t.click(&mut m, &down(x, z), 1);
        }
        assert_eq!(m.plates.len(), 2);
        assert_eq!(m.nodes.len(), 5, "shared corners are reused");
        assert_eq!(m.plates[1].nodes[2], m.plates[1].nodes[3]);
    }

    #[test]
    fn draw_slab_on_floor_plane() {
        let mut m = Model::default(); // space frame: auto plane = floor at level
        let mut t = Modeler { tool: Tool::Slab, level: 3.0, grid: 1.0, slab_spacing: 1.0, ..Modeler::default() };
        // looking down -Y onto the floor
        let down = |x: f64, z: f64| Hit { node: None, bar: None, ray: ([x, 1e6, z], [0.0, -1.0, 0.0]) };
        for (x, z) in [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)] {
            t.click(&mut m, &down(x, z), 2);
        }
        assert_eq!(m.slabs.len(), 1);
        assert_eq!(m.nodes.len(), 20);
        assert!(m.nodes.iter().all(|n| n.y == 3.0));
    }
}
