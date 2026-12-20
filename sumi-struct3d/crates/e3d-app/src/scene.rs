//! The 3D view: model, loads, supports, deformed shape and diagrams.

use crate::view::{dist_to_segment, fmt_val, Camera, View};
use e3d_i18n::t as tr;
use e3d_core::Model;
use e3d_solver::{elastic, Prepared, StateResult};
use eframe::egui::{self, Color32, Sense, Stroke};
use std::collections::HashMap;

pub const SOLIC: [&str; 6] = ["N", "Qy", "Qz", "T", "My", "Mz"];

/// What is under the pointer (or was clicked).
#[derive(Clone, Copy, Debug, Default)]
pub struct Hit {
    pub node: Option<usize>,
    pub bar: Option<usize>,
    /// Ray through the pointer (origin, direction), for work-plane picking.
    pub ray: ([f64; 3], [f64; 3]),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ViewInput {
    pub hover: Option<Hit>,
    pub click: Option<Hit>,
    /// Right click without dragging (ends a bar chain).
    pub secondary_click: bool,
}

/// Modeler drawings on top of the model.
#[derive(Default)]
pub struct Overlay {
    /// Work plane grid: lines to draw.
    pub grid: Vec<([f64; 3], [f64; 3])>,
    /// Rubber band / slab outline being drawn.
    pub lines: Vec<([f64; 3], [f64; 3])>,
    /// Snapped point under the cursor.
    pub cursor: Option<[f64; 3]>,
    /// Hint text at the cursor.
    pub hint: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Picked {
    Node(usize),
    Bar(usize),
}

pub struct Scene {
    pub cam: Camera,
    pub fit_pending: bool,
    pub show_nodes: bool,
    pub show_numbers: bool,
    pub show_supports: bool,
    pub show_loads: bool,
    pub show_deformed: bool,
    pub deform_mult: f32,
    pub diagram: Option<usize>,
    pub diagram_mult: f32,
    /// Numbers in the drawing: diagram values, reactions, displacements.
    pub show_values: bool,
    pub show_reactions: bool,
    /// Diagram labels (bar, x, value) for a given (results, diagram).
    labels: Option<(LabelKey, Vec<(usize, f64, f64)>)>,
    pub filter: Filter,
    /// Slab results as a colour map instead of diagrams on the grid bars.
    pub slab_map: bool,
    /// Width of the slab strip each bar carries (per bar of the drawn
    /// model, 0 if none): grillage values in the colour map per metre.
    pub strip_width: Vec<f64>,
    /// Fit the view keeping the current orientation (after a view button).
    refit: bool,
}

/// Which bars are shown (large buildings).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter {
    /// Level (Y) of the floor to show; `None`: every floor.
    pub floor: Option<f64>,
    pub columns: bool,
    pub beams: bool,
    pub slabs: bool,
    pub walls: bool,
    pub other: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Filter { floor: None, columns: true, beams: true, slabs: true, walls: true, other: true }
    }
}

impl Filter {
    pub fn is_active(&self) -> bool {
        *self != Filter::default()
    }
}

/// Floor levels: Y of the horizontal bars (rounded to the mm).
pub fn floor_levels(m: &Model) -> Vec<f64> {
    let mut levels: Vec<i64> = Vec::new();
    for b in &m.bars {
        let (Some(a), Some(c)) = (m.node(&b.ni), m.node(&b.nf)) else { continue };
        let l = ((c.x - a.x).powi(2) + (c.y - a.y).powi(2) + (c.z - a.z).powi(2)).sqrt();
        if (c.y - a.y).abs() <= 1e-3 * l.max(1e-9) {
            levels.push((a.y * 1000.0).round() as i64);
        }
    }
    levels.sort_unstable();
    levels.dedup();
    levels.into_iter().map(|v| v as f64 / 1000.0).collect()
}

/// Blue (negative) – light (0) – red (positive), `t` in -1..1.
fn heat(t: f64) -> Color32 {
    let t = t.clamp(-1.0, 1.0) as f32;
    let (lo, mid, hi) = ([40.0, 90.0, 255.0], [235.0, 235.0, 220.0], [235.0, 50.0, 40.0]);
    let (a, b, u) = if t < 0.0 { (mid, lo, -t) } else { (mid, hi, t) };
    let c = |k: usize| (a[k] + (b[k] - a[k]) * u) as u8;
    Color32::from_rgba_unmultiplied(c(0), c(1), c(2), 210)
}

/// Identifies the results a label cache was computed for.
type LabelKey = (usize, i32, usize, usize);

/// Colour scale of a heat map, at the top right of the view.
fn legend(v: &View, vmax: f64, title: &str) {
    let r = v.rect;
    let (x0, y0, w, h) = (r.right() - 40.0, r.top() + 40.0, 14.0, 160.0);
    for k in 0..40 {
        let t = 1.0 - 2.0 * k as f64 / 39.0;
        let yy = y0 + h * k as f32 / 40.0;
        v.painter.rect_filled(egui::Rect::from_min_size(egui::pos2(x0, yy), egui::vec2(w, h / 40.0 + 1.0)), 0.0, heat(t).to_opaque());
    }
    let font = egui::FontId::proportional(11.0);
    let col = Color32::from_gray(220);
    v.painter.text(egui::pos2(x0 - 4.0, y0), egui::Align2::RIGHT_TOP, fmt_val(vmax), font.clone(), col);
    v.painter.text(egui::pos2(x0 - 4.0, y0 + h / 2.0), egui::Align2::RIGHT_CENTER, "0", font.clone(), col);
    v.painter.text(egui::pos2(x0 - 4.0, y0 + h), egui::Align2::RIGHT_BOTTOM, fmt_val(-vmax), font.clone(), col);
    v.painter.text(egui::pos2(x0 + w, y0 - 6.0), egui::Align2::RIGHT_BOTTOM, title, font, col);
}

/// Plate values in the colour map.
pub struct PlateView;

impl PlateView {
    /// Value shown for a diagram: Mz -> moment along global X (mX), My ->
    /// along Z (mZ), T -> twisting mXZ, Qy -> shear qX, Qz -> qZ; per unit
    /// width, moments positive with the bottom in tension. `e1`, `e2`: the
    /// element's local axes.
    pub fn value(e1: [f64; 3], e2: [f64; 3], f: &[f64; 5], d: usize) -> Option<f64> {
        let [mx, my, mxy, qx, qy] = *f;
        // direction cosines of global X and Z in the element's local axes
        let (cx, sx) = (e1[0], e2[0]);
        let (cz, sz) = (e1[2], e2[2]);
        match d {
            5 => Some(mx * cx * cx + my * sx * sx + 2.0 * mxy * cx * sx),
            4 => Some(mx * cz * cz + my * sz * sz + 2.0 * mxy * cz * sz),
            3 => Some(mx * cx * cz + my * sx * sz + mxy * (cx * sz + sx * cz)),
            1 => Some(qx * cx + qy * sx),
            2 => Some(qx * cz + qy * sz),
            _ => None,
        }
    }

    pub fn label(d: usize) -> &'static str {
        match d {
            5 => "mX",
            4 => "mZ",
            3 => "mXZ",
            1 => "qX",
            2 => "qZ",
            _ => "",
        }
    }
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            cam: Camera::default(),
            fit_pending: true,
            show_nodes: true,
            show_numbers: false,
            show_supports: true,
            show_loads: true,
            show_deformed: true,
            deform_mult: 1.0,
            diagram: None,
            diagram_mult: 1.0,
            show_values: true,
            show_reactions: true,
            labels: None,
            filter: Filter::default(),
            slab_map: true,
            strip_width: Vec::new(),
            refit: false,
        }
    }
}

impl Scene {
    /// Fit keeping the current orientation.
    pub fn refit_now(&mut self) {
        self.refit = true;
    }

    /// Standard views: (yaw, pitch).
    pub fn set_view(&mut self, yaw: f32, pitch: f32) {
        self.cam.yaw = yaw;
        self.cam.pitch = pitch;
        self.refit = true;
    }

    /// Draws the view and handles the camera; returns hover / click hits
    /// for the selection and modeling tools.
    pub fn ui(&mut self, ui: &mut egui::Ui, m: &Model, results: Option<(&Prepared, &StateResult)>, state: i32, picked: Option<Picked>, overlay: &Overlay) -> ViewInput {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = response.rect;
        painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);

        let mut min = [f64::MAX; 3];
        let mut max = [f64::MIN; 3];
        for n in &m.nodes {
            for (k, v) in [n.x, n.y, n.z].into_iter().enumerate() {
                min[k] = min[k].min(v);
                max[k] = max[k].max(v);
            }
        }
        if m.nodes.is_empty() {
            // empty model: a 10 x 5 m area to start drawing in
            min = [0.0, 0.0, 0.0];
            max = [10.0, 5.0, 0.0];
            painter.text(rect.left_top() + egui::vec2(10.0, 10.0), egui::Align2::LEFT_TOP, tr("Empty structure: choose a tool (Node, Bar, Slab…) and click in the view"), egui::FontId::proportional(13.0), ui.visuals().weak_text_color());
        }
        let size = (0..3).map(|k| max[k] - min[k]).fold(0.0, f64::max).max(1e-9);
        if self.fit_pending {
            // plane structures (all z equal): front view
            if max[2] - min[2] <= 1e-9 * size && !self.refit {
                self.cam.yaw = 0.0;
                self.cam.pitch = 0.0;
            }
            self.cam.fit(rect, min, max);
            self.fit_pending = false;
        }
        if self.refit {
            self.cam.fit(rect, min, max);
            self.refit = false;
        }

        if response.dragged_by(egui::PointerButton::Primary) {
            let d = response.drag_delta();
            self.cam.yaw += d.x * 0.01;
            self.cam.pitch = (self.cam.pitch + d.y * 0.01).clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
        }
        if response.dragged_by(egui::PointerButton::Secondary) || response.dragged_by(egui::PointerButton::Middle) {
            self.cam.pan(response.drag_delta());
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.cam.scale *= (scroll * 0.002).exp();
            }
        }

        let v = View { painter: &painter, rect, cam: &self.cam };
        let xyz = |i: usize| [m.nodes[i].x, m.nodes[i].y, m.nodes[i].z];
        let node_idx: HashMap<&str, usize> = m.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
        let bar_ends: Vec<Option<(usize, usize)>> = m.bars.iter().map(|b| Some((*node_idx.get(b.ni.as_str())?, *node_idx.get(b.nf.as_str())?))).collect();
        // results are only valid if they belong to this exact model
        let results = results.filter(|(p, r)| p.nodes.len() == m.nodes.len() && p.bars.len() == m.bars.len() && r.displacements.len() == m.nodes.len());

        // filter: visible bars and nodes
        let f = self.filter;
        let vis_bar: Vec<bool> = m
            .bars
            .iter()
            .zip(&bar_ends)
            .map(|(b, e)| {
                let Some((a, c)) = *e else { return false };
                let type_ok = match b.kind {
                    1 => f.columns,
                    2 => f.beams,
                    3 => f.slabs,
                    4 => f.walls,
                    _ => f.other,
                };
                let floor_ok = match f.floor {
                    None => true,
                    Some(level) => {
                        let (ya, yc) = (m.nodes[a].y, m.nodes[c].y);
                        let at = |y: f64| (y - level).abs() < 1e-3;
                        // horizontal at the level, or reaching it from below
                        (at(ya) && at(yc)) || (ya.max(yc) - level).abs() < 1e-3 && (ya - yc).abs() > 1e-3
                    }
                };
                type_ok && floor_ok
            })
            .collect();
        let mut vis_node = vec![!f.is_active(); m.nodes.len()];
        if f.is_active() {
            for (i, e) in bar_ends.iter().enumerate() {
                if let (true, Some((a, c))) = (vis_bar[i], e) {
                    vis_node[*a] = true;
                    vis_node[*c] = true;
                }
            }
        }
        // slab grid bars (drawn as a colour map when a diagram is shown)
        // (membership is geometric: older files give every grid bar group 1)
        let is_slab_bar: Vec<bool> = m.bars.iter().map(|b| b.kind == 3 && !m.slabs.is_empty()).collect();
        let map_slabs = self.slab_map && self.diagram.is_some();

        // axes
        let ax = size * 0.1;
        let o = min;
        v.arrow([o[0] + ax, o[1], o[2]], [ax, 0.0, 0.0], Stroke::new(1.5, Color32::from_rgb(220, 80, 80)));
        v.arrow([o[0], o[1] + ax, o[2]], [0.0, ax, 0.0], Stroke::new(1.5, Color32::from_rgb(80, 200, 80)));
        v.arrow([o[0], o[1], o[2] + ax], [0.0, 0.0, ax], Stroke::new(1.5, Color32::from_rgb(90, 140, 255)));

        let bar_color = ui.visuals().strong_text_color();
        for (i, b) in m.bars.iter().enumerate() {
            let Some((a, c)) = bar_ends[i] else { continue };
            if !vis_bar[i] {
                continue;
            }
            let sel = picked == Some(Picked::Bar(i));
            let stroke = if sel { Stroke::new(3.0, Color32::GOLD) } else { Stroke::new(1.5, bar_color) };
            v.line(xyz(a), xyz(c), stroke);
            if self.show_numbers {
                let mid = [0, 1, 2].map(|k| (xyz(a)[k] + xyz(c)[k]) / 2.0);
                v.text(mid, &b.handle, Color32::LIGHT_BLUE);
            }
        }

        if let (Some(d), Some((p, r))) = (self.diagram, results) {
            let vmax = r.sections.iter().flat_map(|s| s[d].iter()).fold(0.0f64, |acc, x| acc.max(x.abs()));
            if vmax > 0.0 {
                let k = 0.15 * size / vmax * self.diagram_mult as f64;
                for (i, b) in p.bars.iter().enumerate() {
                    if !vis_bar[i] || (map_slabs && is_slab_bar[i]) {
                        continue;
                    }
                    let (pa, pb) = ([p.nodes[b.ni].x, p.nodes[b.ni].y, p.nodes[b.ni].z], [p.nodes[b.nf].x, p.nodes[b.nf].y, p.nodes[b.nf].z]);
                    let lm = elastic::local_matrix(pa, pb);
                    // N, Qy, T, Mz along local y; Qz, My along local z.
                    // Moments on the tension side, i.e. the side the bar bends
                    // towards (clc.generar_elastica): positive Mz (sagging) at
                    // -y; positive My at +z (ez = -ElasticaMom(My)).
                    let (axis, sign) = match d {
                        5 => (lm[1], -1.0),
                        4 => (lm[2], 1.0),
                        2 => (lm[2], 1.0),
                        _ => (lm[1], 1.0),
                    };
                    let dir = axis.map(|c| c * sign);
                    let vals = &r.sections[i][d];
                    let nseg = vals.len() - 1;
                    let at = |j: usize, val: f64| {
                        let t = j as f64 / nseg as f64;
                        let base = [0, 1, 2].map(|q| pa[q] + (pb[q] - pa[q]) * t);
                        (base, [0, 1, 2].map(|q| base[q] + dir[q] * val * k))
                    };
                    for j in 0..nseg {
                        let (b0, t0) = at(j, vals[j]);
                        let (b1, t1) = at(j + 1, vals[j + 1]);
                        let fill = if vals[j] + vals[j + 1] >= 0.0 { Color32::from_rgba_unmultiplied(80, 140, 255, 70) } else { Color32::from_rgba_unmultiplied(255, 90, 90, 70) };
                        v.quad([b0, t0, t1, b1], fill);
                        v.line(t0, t1, Stroke::new(1.0, Color32::from_rgb(120, 170, 255)));
                    }
                }
                if self.show_values {
                    let key: LabelKey = (r as *const StateResult as usize, r.state, d, p.bars.len());
                    if self.labels.as_ref().is_none_or(|(k, _)| *k != key) {
                        self.labels = Some((key, diagram_labels(p, r, d)));
                    }
                    for &(i, x, val) in &self.labels.as_ref().unwrap().1 {
                        if !vis_bar[i] || (map_slabs && is_slab_bar[i]) {
                            continue;
                        }
                        let b = &p.bars[i];
                        let (pa, pb) = ([p.nodes[b.ni].x, p.nodes[b.ni].y, p.nodes[b.ni].z], [p.nodes[b.nf].x, p.nodes[b.nf].y, p.nodes[b.nf].z]);
                        let lm = elastic::local_matrix(pa, pb);
                        let (axis, sign) = match d {
                            5 => (lm[1], -1.0),
                            4 | 2 => (lm[2], 1.0),
                            _ => (lm[1], 1.0),
                        };
                        let t = x / b.l;
                        let pt = [0, 1, 2].map(|q| pa[q] + (pb[q] - pa[q]) * t + axis[q] * sign * val * k);
                        v.value(pt, &fmt_val(val), Color32::from_rgb(170, 200, 255));
                    }
                }
            }
        }

        // plates (slabs as finite elements): their mesh, unless the colour map covers them
        if !m.plates.is_empty() && !(map_slabs && results.is_some()) && m.plates.len() <= 20_000 {
            let idx: HashMap<&str, usize> = m.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
            let st = Stroke::new(0.6, Color32::from_rgb(150, 90, 170));
            for p in &m.plates {
                let ns: Vec<usize> = p.nodes.iter().filter_map(|h| idx.get(h.as_str()).copied()).collect();
                if ns.len() != 4 || !self.filter.slabs || self.filter.floor.is_some_and(|y| (m.nodes[ns[0]].y - y).abs() > 1e-3) {
                    continue;
                }
                for k in 0..4 {
                    if ns[k] != ns[(k + 1) % 4] {
                        v.line(xyz(ns[k]), xyz(ns[(k + 1) % 4]), st);
                    }
                }
            }
        }
        if let (true, Some(d), Some((_, r))) = (map_slabs, self.diagram, results) {
            self.slab_heat_map(&v, m, r, d, &bar_ends, &vis_bar, &is_slab_bar);
        }

        // reactions: force arrows towards the support, moments as text
        if let (true, Some((_, r))) = (self.show_reactions, results) {
            let fmax = r.reactions.iter().map(|(_, f)| (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt()).fold(0.0, f64::max);
            let green = Color32::from_rgb(110, 230, 140);
            for (a, f) in &r.reactions {
                if !vis_node[*a] {
                    continue;
                }
                let p = xyz(*a);
                let mut text = Vec::new();
                for (k, name) in ["Rx", "Ry", "Rz"].iter().enumerate() {
                    if fmax > 0.0 && f[k].abs() > 1e-9 * fmax {
                        let mut dir = [0.0; 3];
                        dir[k] = f[k] / fmax * 0.15 * size;
                        // arrow pointing at the node, in the direction of the reaction
                        v.arrow(p, dir, Stroke::new(2.0, green));
                        text.push(format!("{name}={}", fmt_val(f[k])));
                    }
                }
                for (k, name) in ["Mx", "My", "Mz"].iter().enumerate() {
                    if f[3 + k].abs() > 1e-9 * fmax.max(1e-30) {
                        text.push(format!("{name}={}", fmt_val(f[3 + k])));
                    }
                }
                if self.show_values && !text.is_empty() {
                    let below = [p[0], p[1] - 0.04 * size, p[2]];
                    v.value(below, &text.join("  "), green);
                }
            }
        }

        if let (true, Some((p, r))) = (self.show_deformed, results) {
            // the largest displacement of any point drawn, not only of the nodes: a beam between stiff columns
            // barely moves at its nodes but sags in the span, and scaling by the nodes alone exaggerates it
            let nmax = r.displacements.iter().map(|d| (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()).fold(0.0, f64::max);
            let mut dmax = nmax;
            for i in 0..p.bars.len() {
                let (a, b) = (elastic::deflected_polyline(p, r, i, 20, 0.0), elastic::deflected_polyline(p, r, i, 20, 1.0));
                for (q0, q1) in a.iter().zip(&b) {
                    let d = [q1[0] - q0[0], q1[1] - q0[1], q1[2] - q0[2]];
                    dmax = dmax.max((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt());
                }
            }
            if dmax > 0.0 {
                // Gambas: FactorFlecha = longest bar * 0.05 / max displacement
                let longest = p.bars.iter().map(|b| b.l).fold(0.0, f64::max);
                let factor = longest * 0.05 / dmax * self.deform_mult as f64;
                for i in 0..p.bars.len() {
                    if vis_bar[i] && !(map_slabs && is_slab_bar[i]) {
                        v.polyline(&elastic::deflected_polyline(p, r, i, 20, factor), Stroke::new(1.5, Color32::from_rgb(220, 60, 220)));
                    }
                }
                if self.show_values {
                    let pink = Color32::from_rgb(240, 140, 240);
                    let few = m.nodes.len() <= 150;
                    for (i, d) in r.displacements.iter().enumerate() {
                        let mag = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                        let is_max = mag == nmax;
                        if !vis_node[i] || mag <= 1e-9 * nmax || !(few || is_max) {
                            continue;
                        }
                        let at = [m.nodes[i].x + factor * d[0], m.nodes[i].y + factor * d[1], m.nodes[i].z + factor * d[2]];
                        let parts: Vec<String> = ["dx", "dy", "dz"].iter().enumerate().filter(|(k, _)| d[*k].abs() > 1e-9 * nmax).map(|(k, n)| format!("{n}={}", fmt_val(d[k]))).collect();
                        let text = if is_max { format!("máx {}", parts.join(" ")) } else { parts.join(" ") };
                        v.value(at, &text, pink);
                    }
                }
            }
        }

        if self.show_supports {
            for (i, n) in m.nodes.iter().enumerate() {
                let Some(s) = n.support else { continue };
                if !vis_node[i] {
                    continue;
                }
                let p = v.p(xyz(i));
                let c = Color32::from_rgb(90, 200, 120);
                if s.rmx != 0 || s.rmy != 0 || s.rmz != 0 {
                    painter.rect_filled(egui::Rect::from_center_size(p + egui::vec2(0.0, 8.0), egui::vec2(16.0, 8.0)), 0.0, c);
                } else {
                    painter.add(egui::Shape::convex_polygon(vec![p, p + egui::vec2(-8.0, 12.0), p + egui::vec2(8.0, 12.0)], c, Stroke::NONE));
                }
            }
        }

        // loads: hidden while a diagram is shown (as Gambas OcultarCargas);
        // slab grid loads are never drawn as arrows (hundreds of them)
        if self.show_loads && self.diagram.is_none() {
            let vis_load_bar: Vec<bool> = vis_bar.iter().zip(&is_slab_bar).map(|(v, s)| *v && !*s).collect();
            self.draw_loads(&v, m, &bar_ends, state, size, &vis_load_bar, &vis_node);
        }

        let visible_nodes = vis_node.iter().filter(|v| **v).count();
        if self.show_nodes && (visible_nodes <= 300 || self.show_numbers) {
            for (i, n) in m.nodes.iter().enumerate() {
                if !vis_node[i] {
                    continue;
                }
                let sel = picked == Some(Picked::Node(i));
                v.dot(xyz(i), if sel { 5.0 } else { 2.5 }, if sel { Color32::GOLD } else { bar_color });
                if self.show_numbers {
                    v.text(xyz(i), &n.handle, Color32::LIGHT_GREEN);
                }
            }
        }

        // modeler overlay
        let grid_c = Color32::from_rgba_unmultiplied(120, 120, 140, 50);
        for (a, b) in &overlay.grid {
            v.line(*a, *b, Stroke::new(1.0, grid_c));
        }
        for (a, b) in &overlay.lines {
            v.line(*a, *b, Stroke::new(2.0, Color32::from_rgb(90, 220, 255)));
        }
        if let Some(c) = overlay.cursor {
            let p = v.p(c);
            painter.circle_stroke(p, 6.0, Stroke::new(1.5, Color32::from_rgb(90, 220, 255)));
            if !overlay.hint.is_empty() {
                v.value(c, &overlay.hint, Color32::from_rgb(90, 220, 255));
            }
        }

        // hits
        let hit_at = |pos: egui::Pos2| {
            let mut node = None;
            let mut best = 8.0f32;
            for i in 0..m.nodes.len() {
                if !vis_node[i] {
                    continue;
                }
                let d = v.p(xyz(i)).distance(pos);
                if d < best {
                    best = d;
                    node = Some(i);
                }
            }
            let mut bar = None;
            let mut best = 6.0f32;
            if node.is_none() {
                for (i, e) in bar_ends.iter().enumerate() {
                    let Some((a, c)) = e else { continue };
                    if !vis_bar[i] {
                        continue;
                    }
                    let d = dist_to_segment(pos, v.p(xyz(*a)), v.p(xyz(*c)));
                    if d < best {
                        best = d;
                        bar = Some(i);
                    }
                }
            }
            Hit { node, bar, ray: self.cam.ray(rect, pos) }
        };
        let mut input = ViewInput::default();
        if let Some(pos) = response.hover_pos() {
            input.hover = Some(hit_at(pos));
        }
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                input.click = Some(hit_at(pos));
            }
        }
        input.secondary_click = response.secondary_clicked();
        input
    }

    /// Slabs filled with a colour map of the selected section force of their
    /// grid bars (as Gambas `DibujarEsfuerzosLosas`): the value at each grid
    /// node is the average of the bar ends that meet there.
    #[allow(clippy::too_many_arguments)]
    fn slab_heat_map(&self, v: &View, m: &Model, r: &StateResult, d: usize, bar_ends: &[Option<(usize, usize)>], vis_bar: &[bool], is_slab_bar: &[bool]) {
        if !m.plates.is_empty() && r.plates.len() == m.plates.len() {
            self.plate_heat_map(v, m, r, d);
            return;
        }
        let per_m = self.strip_width.len() == m.bars.len();
        let mut sum: HashMap<usize, (f64, u32)> = HashMap::new();
        for (i, e) in bar_ends.iter().enumerate() {
            let (true, true, Some((a, c))) = (is_slab_bar[i], vis_bar[i], e) else { continue };
            let vals = &r.sections[i][d];
            let w = if per_m && self.strip_width[i] > 0.0 { self.strip_width[i] } else { 1.0 };
            for (n, val) in [(*a, vals[0] / w), (*c, vals[vals.len() - 1] / w)] {
                let e = sum.entry(n).or_insert((0.0, 0));
                e.0 += val;
                e.1 += 1;
            }
        }
        let value: HashMap<usize, f64> = sum.into_iter().map(|(n, (s, c))| (n, s / c as f64)).collect();
        let vmax = value.values().fold(0.0f64, |a, x| a.max(x.abs()));
        if vmax == 0.0 {
            return;
        }
        let xyz = |i: usize| [m.nodes[i].x, m.nodes[i].y, m.nodes[i].z];
        let node_idx: HashMap<&str, usize> = m.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
        let mut mesh = egui::Mesh::default();
        let (mut best_pos, mut best_neg): (Option<(usize, f64)>, Option<(usize, f64)>) = (None, None);
        for slab in &m.slabs {
            // nodes of this slab's grid, in slab coordinates (u along 1-2, w along 1-3)
            let corner = |k: usize| node_idx.get(slab.nodes[k].as_str()).map(|&i| xyz(i));
            let (Some(c1), Some(c2), Some(c3)) = (corner(0), corner(1), corner(2)) else { continue };
            let u = [c2[0] - c1[0], c2[1] - c1[1], c2[2] - c1[2]];
            let w = [c3[0] - c1[0], c3[1] - c1[1], c3[2] - c1[2]];
            let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let (uu, uw, ww) = (dot(u, u), dot(u, w), dot(w, w));
            let det = uu * ww - uw * uw;
            if det.abs() < 1e-12 {
                continue;
            }
            // grid nodes of this slab: in its plane and inside its outline
            let nrm = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let nlen = dot(nrm, nrm).sqrt();
            let tol = 1e-3 * uu.sqrt().max(ww.sqrt());
            let param = |n: usize| -> Option<(f64, f64)> {
                let p = xyz(n);
                let q = [p[0] - c1[0], p[1] - c1[1], p[2] - c1[2]];
                if (dot(q, nrm) / nlen).abs() > tol {
                    return None;
                }
                let (qu, qw) = (dot(q, u), dot(q, w));
                let (a, b) = ((ww * qu - uw * qw) / det, (uu * qw - uw * qu) / det);
                ((-1e-6..=1.0 + 1e-6).contains(&a) && (-1e-6..=1.0 + 1e-6).contains(&b)).then_some((a, b))
            };
            let mut pts: Vec<(f64, f64, usize)> = Vec::new();
            for (i, e) in bar_ends.iter().enumerate() {
                if !is_slab_bar[i] {
                    continue;
                }
                if let Some((a, c)) = e {
                    if let (Some(pa), Some(pc)) = (param(*a), param(*c)) {
                        for (n, (pu, pw)) in [(*a, pa), (*c, pc)] {
                            if value.contains_key(&n) {
                                pts.push((pu, pw, n));
                            }
                        }
                    }
                }
            }
            if pts.is_empty() {
                continue;
            }
            // cluster the parameters into grid lines
            let lines = |sel: &dyn Fn(&(f64, f64, usize)) -> f64| {
                let mut vals: Vec<f64> = pts.iter().map(sel).collect();
                vals.sort_by(f64::total_cmp);
                vals.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                vals
            };
            let us = lines(&|p| p.0);
            let ws = lines(&|p| p.1);
            let find = |vals: &[f64], x: f64| vals.iter().position(|v| (v - x).abs() < 1e-6);
            let mut grid: HashMap<(usize, usize), usize> = HashMap::new();
            for &(pu, pw, n) in &pts {
                if let (Some(i), Some(j)) = (find(&us, pu), find(&ws, pw)) {
                    grid.insert((i, j), n);
                }
            }
            for i in 0..us.len().saturating_sub(1) {
                for j in 0..ws.len().saturating_sub(1) {
                    let quad = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|k| grid.get(&k).copied());
                    let [Some(a), Some(b), Some(c), Some(e)] = quad else { continue };
                    let base = mesh.vertices.len() as u32;
                    for n in [a, b, c, e] {
                        mesh.colored_vertex(v.p(xyz(n)), heat(value[&n] / vmax));
                    }
                    mesh.add_triangle(base, base + 1, base + 2);
                    mesh.add_triangle(base, base + 2, base + 3);
                }
            }
            for &(_, _, n) in &pts {
                let val = value[&n];
                if val > 0.0 && best_pos.is_none_or(|(_, b)| val > b) {
                    best_pos = Some((n, val));
                }
                if val < 0.0 && best_neg.is_none_or(|(_, b)| val < b) {
                    best_neg = Some((n, val));
                }
            }
        }
        v.painter.add(egui::Shape::mesh(mesh));
        if self.show_values {
            for (n, val) in best_pos.into_iter().chain(best_neg) {
                v.value(xyz(n), &fmt_val(val), heat(val / vmax).to_opaque());
            }
        }
        let title = if per_m { format!("{} {} ({})", tr("Slabs"), SOLIC[d], tr("per m")) } else { format!("{} {}", tr("Slabs"), SOLIC[d]) };
        legend(v, vmax, &title);
    }

    /// Plates (slabs as finite elements): each element coloured with the
    /// average of the elements around its nodes.
    fn plate_heat_map(&self, v: &View, m: &Model, r: &StateResult, d: usize) {
        let idx: HashMap<&str, usize> = m.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
        let xyz = |i: usize| [m.nodes[i].x, m.nodes[i].y, m.nodes[i].z];
        let f = &self.filter;
        let mut elems: Vec<([usize; 4], f64)> = Vec::new();
        for (i, p) in m.plates.iter().enumerate() {
            let Some(ns) = p.nodes.iter().map(|h| idx.get(h.as_str()).copied()).collect::<Option<Vec<usize>>>() else { continue };
            let ns = [ns[0], ns[1], ns[2], ns[3]];
            if !f.slabs || f.floor.is_some_and(|y| (m.nodes[ns[0]].y - y).abs() > 1e-3) {
                continue;
            }
            let (rot, _, _) = e3d_solver::plates::local_frame(&ns.map(xyz));
            if let Some(val) = PlateView::value(rot[0], rot[1], &r.plates[i], d) {
                elems.push((ns, val));
            }
        }
        let mut sum: HashMap<usize, (f64, u32)> = HashMap::new();
        for (ns, val) in &elems {
            let mut seen = Vec::new();
            for &n in ns {
                if !seen.contains(&n) {
                    seen.push(n);
                    let e = sum.entry(n).or_insert((0.0, 0));
                    e.0 += val;
                    e.1 += 1;
                }
            }
        }
        let value: HashMap<usize, f64> = sum.into_iter().map(|(n, (s, c))| (n, s / c as f64)).collect();
        let vmax = value.values().fold(0.0f64, |a, x| a.max(x.abs()));
        if vmax == 0.0 {
            // nothing to colour (diagram N has no plate value, or no load): keep the mesh visible
            let st = Stroke::new(0.6, Color32::from_rgb(150, 90, 170));
            for p in &m.plates {
                let Some(ns) = p.nodes.iter().map(|h| idx.get(h.as_str()).copied()).collect::<Option<Vec<usize>>>() else { continue };
                if ns.len() != 4 || !f.slabs || f.floor.is_some_and(|y| (m.nodes[ns[0]].y - y).abs() > 1e-3) {
                    continue;
                }
                for k in 0..4 {
                    if ns[k] != ns[(k + 1) % 4] {
                        v.line(xyz(ns[k]), xyz(ns[(k + 1) % 4]), st);
                    }
                }
            }
            return;
        }
        let mut mesh = egui::Mesh::default();
        for (ns, _) in &elems {
            let base = mesh.vertices.len() as u32;
            for &n in ns {
                mesh.colored_vertex(v.p(xyz(n)), heat(value[&n] / vmax));
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
        v.painter.add(egui::Shape::mesh(mesh));
        // element edges, faint
        if elems.len() <= 20_000 {
            let st = Stroke::new(0.5, Color32::from_rgba_unmultiplied(0, 0, 0, 40));
            for (ns, _) in &elems {
                for k in 0..4 {
                    let (a, b) = (ns[k], ns[(k + 1) % 4]);
                    if a != b {
                        v.line(xyz(a), xyz(b), st);
                    }
                }
            }
        }
        if self.show_values {
            let best_pos = value.iter().filter(|e| *e.1 > 0.0).max_by(|a, b| a.1.total_cmp(b.1));
            let best_neg = value.iter().filter(|e| *e.1 < 0.0).min_by(|a, b| a.1.total_cmp(b.1));
            for (&n, &val) in best_pos.into_iter().chain(best_neg) {
                v.value(xyz(n), &fmt_val(val), heat(val / vmax).to_opaque());
            }
        }
        legend(v, vmax, &format!("{} {} ({})", tr("Plates"), PlateView::label(d), tr("per m")));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_loads(&self, v: &View, m: &Model, bar_ends: &[Option<(usize, usize)>], state: i32, size: f64, vis_bar: &[bool], vis_node: &[bool]) {
        let orange = Color32::from_rgb(255, 160, 40);
        let xyz = |i: usize| [m.nodes[i].x, m.nodes[i].y, m.nodes[i].z];
        // nodal forces
        let fmax = m.nodes.iter().flat_map(|n| n.loads.iter()).filter(|c| c.state == state).map(|c| (c.fx * c.fx + c.fy * c.fy + c.fz * c.fz).sqrt()).fold(0.0, f64::max);
        if fmax > 0.0 {
            let k = 0.12 * size / fmax;
            for (i, n) in m.nodes.iter().enumerate() {
                if !vis_node[i] {
                    continue;
                }
                for c in n.loads.iter().filter(|c| c.state == state) {
                    let dir = [c.fx * k, c.fy * k, c.fz * k];
                    if dir.iter().any(|x| *x != 0.0) {
                        v.arrow(xyz(i), dir, Stroke::new(2.0, orange));
                    }
                }
            }
        }
        // bar loads: arrows along the bar in local y/z (global for types > 20)
        let pmax = m.bars.iter().flat_map(|b| b.loads.iter()).filter(|c| c.state == state).map(|c| (c.py * c.py + c.pz * c.pz + c.px * c.px).sqrt()).fold(0.0, f64::max);
        if pmax <= 0.0 {
            return;
        }
        let k = 0.08 * size / pmax;
        for (i, b) in m.bars.iter().enumerate() {
            let Some((a, c)) = bar_ends[i] else { continue };
            if !vis_bar[i] {
                continue;
            }
            let (pa, pb) = (xyz(a), xyz(c));
            let lm = elastic::local_matrix(pa, pb);
            let l = ((pb[0] - pa[0]).powi(2) + (pb[1] - pa[1]).powi(2) + (pb[2] - pa[2]).powi(2)).sqrt();
            for ld in b.loads.iter().filter(|c| c.state == state) {
                // load vector in global axes
                let g = if ld.kind > 20 {
                    [ld.px, ld.py, ld.pz]
                } else {
                    [0, 1, 2].map(|q| lm[0][q] * ld.px + lm[1][q] * ld.py + lm[2][q] * ld.pz)
                };
                let dir = g.map(|x| x * k);
                let at = |t: f64| [0, 1, 2].map(|q| pa[q] + (pb[q] - pa[q]) * t);
                let (positions, scale): (Vec<f64>, Box<dyn Fn(f64) -> f64>) = match ld.kind % 20 {
                    1 => (vec![(ld.a / l).clamp(0.0, 1.0)], Box::new(|_| 1.0)),
                    3 => {
                        let (s, e) = ((ld.a / l).clamp(0.0, 1.0), ((ld.a + ld.b) / l).clamp(0.0, 1.0));
                        ((0..=4).map(|j| s + (e - s) * j as f64 / 4.0).collect(), Box::new(|_| 0.6))
                    }
                    5 => ((0..=6).map(|j| j as f64 / 6.0).collect(), Box::new(|t| 0.6 * (1.0 - t))),
                    6 => ((0..=6).map(|j| j as f64 / 6.0).collect(), Box::new(|t| 0.6 * t)),
                    4 => continue, // temperature: nothing to draw
                    _ => ((0..=6).map(|j| j as f64 / 6.0).collect(), Box::new(|_| 0.6)),
                };
                for t in positions {
                    let s = scale(t);
                    if s > 0.0 {
                        v.arrow(at(t), dir.map(|x| x * s), Stroke::new(1.5, orange));
                    }
                }
            }
        }
    }
}

/// Labels for a diagram: per bar the end values and the largest positive and
/// negative values (exact position, not only the stored sections). On big
/// models only the overall largest positive and negative values.
fn diagram_labels(p: &Prepared, r: &StateResult, d: usize) -> Vec<(usize, f64, f64)> {
    let mut out = Vec::new();
    if p.bars.len() > 300 {
        let mut best_pos: Option<(usize, usize, f64)> = None;
        let mut best_neg: Option<(usize, usize, f64)> = None;
        for (i, s) in r.sections.iter().enumerate() {
            for (j, &v) in s[d].iter().enumerate() {
                if v > 0.0 && best_pos.is_none_or(|b| v > b.2) {
                    best_pos = Some((i, j, v));
                }
                if v < 0.0 && best_neg.is_none_or(|b| v < b.2) {
                    best_neg = Some((i, j, v));
                }
            }
        }
        for (i, j, v) in best_pos.into_iter().chain(best_neg) {
            let n = r.sections[i][d].len() - 1;
            out.push((i, p.bars[i].l * j as f64 / n as f64, v));
        }
        return out;
    }
    let vmax = r.sections.iter().flat_map(|s| s[d].iter()).fold(0.0f64, |a, x| a.max(x.abs()));
    for (i, b) in p.bars.iter().enumerate() {
        let l = b.l;
        let ends = [(0.0, e3d_solver::section_force_at(p, r, i, d, 0.0)), (l, e3d_solver::section_force_at(p, r, i, d, l))];
        let mut marks: Vec<(f64, f64)> = ends.iter().copied().filter(|(_, v)| v.abs() > 1e-6 * vmax).collect();
        let (pos, neg) = e3d_solver::section_extremes(p, r, i, d, 400);
        for (x, v) in pos.into_iter().chain(neg) {
            // skip when it is an end value (already labelled)
            let at_end = ends.iter().any(|(xe, ve)| (x - xe).abs() <= 0.01 * l && (v - ve).abs() <= 1e-6 * vmax.max(1e-30));
            if !at_end && v.abs() > 1e-6 * vmax {
                marks.push((x, v));
            }
        }
        out.extend(marks.into_iter().map(|(x, v)| (i, x, v)));
    }
    out
}
