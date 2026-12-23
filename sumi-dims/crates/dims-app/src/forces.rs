//! The internal forces of an item for every load case: one plot per force with the cases overlapped and the envelope.

use dims_i18n::{t as tl, tr};
use e3d_design::{Case, CaseKind, Diagram};
use eframe::egui::{self, Color32};
use dims_core::bending::Capacity;
use sumi_diagrams::{envelope, palette, plot, Line, Mark, Plot, Series};

/// Which cases are drawn.
#[derive(Default, Clone)]
pub struct State {
    pub shown: Vec<bool>,
    pub envelope: bool,
    /// Also the forces about the minor axis (My, Qz).
    pub minor: bool,
    /// The resisting moment of the bars and the points where they stop, over the bending moment.
    pub capacity: bool,
    /// Draw the ultimate combinations only after the states: false when the cases are a different set.
    pub ncases: usize,
    /// The slab map: which case and which force.
    pub slab_case: usize,
    pub slab_comp: usize,
}

impl State {
    fn fit(&mut self, cases: &[Case]) {
        if self.ncases != cases.len() || self.shown.len() != cases.len() {
            self.ncases = cases.len();
            // by default the factored combinations and the envelope: that is what is designed
            self.shown = cases.iter().map(|c| c.kind == CaseKind::Ultimate).collect();
            self.envelope = true;
        }
    }
}

/// N, Qy, Qz, T, My, Mz: component, title, unit, scale to kN or kN·m, positive downwards.
const PLOTS: [(usize, &str, &str, f64, bool); 6] = [
    (5, "Bending moment Mz", "kN·m", 1e-6, true),
    (1, "Shear Qy", "kN", 1e-3, false),
    (0, "Axial force N (tension +)", "kN", 1e-3, false),
    (3, "Torsion T", "kN·m", 1e-6, false),
    (4, "Bending moment My", "kN·m", 1e-6, true),
    (2, "Shear Qz", "kN", 1e-3, false),
];

pub fn show(ui: &mut egui::Ui, cases: &[Case], d: &Diagram, st: &mut State, cap: Option<&Capacity>) {
    st.fit(cases);
    if d.x.len() < 2 || d.v.len() != cases.len() {
        ui.label(tl("No forces for this item."));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(tl("All")).clicked() {
            st.shown.iter_mut().for_each(|s| *s = true);
        }
        if ui.small_button(tl("None")).clicked() {
            st.shown.iter_mut().for_each(|s| *s = false);
        }
        if ui.small_button(tl("Load states")).clicked() {
            for (s, c) in st.shown.iter_mut().zip(cases) {
                *s = c.kind == CaseKind::State;
            }
        }
        if ui.small_button(tl("Combinations")).clicked() {
            for (s, c) in st.shown.iter_mut().zip(cases) {
                *s = c.kind != CaseKind::State;
            }
        }
        ui.checkbox(&mut st.envelope, tl("envelope of the ultimate combinations"));
        ui.checkbox(&mut st.minor, tl("minor axis too"));
        if cap.is_some() {
            ui.checkbox(&mut st.capacity, tl("resisting moment of the bars"));
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (i, c) in cases.iter().enumerate() {
            let kind = match c.kind {
                CaseKind::State => tl("state"),
                CaseKind::Ultimate => tl("ultimate"),
                CaseKind::Service => tl("service"),
            };
            let label = egui::RichText::new(tr!("{} ({})", c.name, kind)).color(palette(i));
            ui.checkbox(&mut st.shown[i], label);
        }
    });
    let x: Vec<f64> = d.x.iter().map(|v| v / 1000.0).collect();
    let n = if st.minor { PLOTS.len() } else { 4 };
    for &(comp, title, unit, k, flip) in &PLOTS[..n] {
        let scaled: Vec<Vec<f64>> = d.v.iter().map(|c| c[comp].iter().map(|v| v * k).collect()).collect();
        let series: Vec<Series> = cases
            .iter()
            .enumerate()
            .filter(|(i, _)| st.shown[*i])
            .map(|(i, c)| Series { name: &c.name, color: palette(i), y: &scaled[i], width: if c.kind == CaseKind::Ultimate { 1.6 } else { 1.2 } })
            .collect();
        let ult: Vec<&[f64]> = cases.iter().enumerate().filter(|(_, c)| c.kind == CaseKind::Ultimate).map(|(i, _)| scaled[i].as_slice()).collect();
        let env = if st.envelope { envelope(&ult) } else { None };
        // the resisting moment goes over the bending moment about the strong axis only
        let (mut lines, mut marks) = (Vec::new(), Vec::new());
        let cx: Vec<f64>;
        let (cp, cn): (Vec<f64>, Vec<f64>);
        let labels: Vec<String>;
        if let (Some(c), 5, true) = (cap, comp, st.capacity) {
            cx = c.x.iter().map(|v| v / 1000.0).collect();
            cp = c.pos.iter().map(|v| v * k).collect();
            cn = c.neg.iter().map(|v| v * k).collect();
            lines.push(Line { name: tl("φMn bottom bars"), color: Color32::from_rgb(230, 70, 60), x: &cx, y: &cp });
            lines.push(Line { name: tl("φMn top bars"), color: Color32::from_rgb(70, 130, 230), x: &cx, y: &cn });
            labels = c.marks.iter().map(|m| m.label.clone()).collect();
            for (m, l) in c.marks.iter().zip(&labels) {
                marks.push(Mark { x: m.x / 1000.0, label: l, color: Color32::from_rgb(230, 160, 40) });
            }
        }
        plot(ui, 120.0, &Plot { title: tl(title), unit, x: &x, series, envelope: env, flip, lines, marks });
    }
    ui.label(egui::RichText::new(tl("Bending moments are drawn on the tension side. Hover a plot for the value of each case. The grey band is the envelope the design uses. Dashed: the resisting moment of the bars and where they stop.")).small().color(Color32::GRAY));
}

const SLAB: [(&str, f64); 5] = [("muu (bending along u)", 1e-3), ("mww (bending along w)", 1e-3), ("muw (twisting)", 1e-3), ("qu (shear along u)", 1.0), ("qw (shear along w)", 1.0)];

/// The slab's plates coloured by a moment or a shear of a case (per metre of width: kN·m/m, kN/m).
pub fn slab_map(ui: &mut egui::Ui, cases: &[Case], plates: &[e3d_design::PlateForces], st: &mut State) {
    st.fit(cases);
    if plates.is_empty() || cases.is_empty() {
        ui.label(tl("This slab has no plates: its forces are those of the beams that carry it."));
        return;
    }
    st.slab_case = st.slab_case.min(cases.len() - 1);
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("slabcase").selected_text(&cases[st.slab_case].name).show_ui(ui, |ui| {
            for (i, c) in cases.iter().enumerate() {
                ui.selectable_value(&mut st.slab_case, i, &c.name);
            }
        });
        egui::ComboBox::from_id_salt("slabcomp").selected_text(tl(SLAB[st.slab_comp].0)).show_ui(ui, |ui| {
            for (i, (n, _)) in SLAB.iter().enumerate() {
                ui.selectable_value(&mut st.slab_comp, i, tl(n));
            }
        });
    });
    // N·mm per mm of width is N: 1e-3 gives kN·m/m; N/mm is kN/m
    let k = SLAB[st.slab_comp].1;
    let vals: Vec<f64> = plates.iter().map(|p| p.v[st.slab_case][st.slab_comp] * k).collect();
    let top = vals.iter().fold(1e-9f64, |m, v| m.max(v.abs()));
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 300.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let area = rect.shrink(10.0);
    let side = area.width().min(area.height());
    let o = egui::pos2(area.center().x - side / 2.0, area.center().y - side / 2.0);
    let pt = |c: (f64, f64)| egui::pos2(o.x + c.0 as f32 * side, o.y + side - c.1 as f32 * side);
    let mut hover = None;
    for (p, v) in plates.iter().zip(&vals) {
        // red positive, blue negative
        let t = (v.abs() / top) as f32;
        let col = if *v >= 0.0 { Color32::from_rgb(255, (255.0 - 185.0 * t) as u8, (255.0 - 195.0 * t) as u8) } else { Color32::from_rgb((255.0 - 195.0 * t) as u8, (255.0 - 125.0 * t) as u8, 255) };
        let pts: Vec<egui::Pos2> = p.corners.iter().map(|c| pt(*c)).collect();
        painter.add(egui::Shape::convex_polygon(pts.clone(), col, egui::Stroke::new(0.5, Color32::from_gray(120))));
        if let Some(h) = resp.hover_pos() {
            let (lo, hi) = pts.iter().fold((egui::pos2(f32::MAX, f32::MAX), egui::pos2(f32::MIN, f32::MIN)), |(a, b), q| (egui::pos2(a.x.min(q.x), a.y.min(q.y)), egui::pos2(b.x.max(q.x), b.y.max(q.y))));
            if egui::Rect::from_min_max(lo, hi).contains(h) {
                hover = Some(*v);
            }
        }
    }
    if let Some(v) = hover {
        resp.on_hover_text(format!("{v:.2}"));
    }
    ui.label(tr!("maximum |value| {:.2}; red positive (bottom in tension), blue negative; axes u and w are the slab's first and second edges", top));
}
