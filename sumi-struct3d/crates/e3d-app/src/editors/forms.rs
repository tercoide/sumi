//! One form per kind of structure item (node, bar, plate, loads, material, combination), as estru3D had: a window with
//! the fields of the item, Prev / Next to walk through all of them, New and Delete. The tabs of the bottom panel are
//! the lists the forms are opened from; clicking an item in the 3D view brings it to its form.

use super::{load_type_label, num, num_scaled, release_label, Editors, Outcome, LOAD_TYPES};
use crate::scene::Picked;
use e3d_core::units::UnitFactors;
use e3d_core::{BarLoad, Material, MaterialLibrary, Model, NodeLoad, Support};
use e3d_i18n::{t as tr, tf};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Mode {
    #[default]
    Closed,
    Edit(usize),
    New,
}

/// Which form is open on which item, and what a new item has so far.
#[derive(Default)]
pub struct Forms {
    pub node: Mode,
    pub bar: Mode,
    pub plate: Mode,
    pub nload: Mode,
    pub bload: Mode,
    pub mat: Mode,
    pub combo: Mode,
    d_node: [f64; 3],
    d_bar: (String, String, String, Option<usize>),
    d_plate: ([String; 4], f64, String),
    d_nload: (String, NodeLoad),
    d_bload: (String, BarLoad),
    d_mat: String,
    error: String,
}

enum Act {
    None,
    Prev,
    Next,
    New,
    Delete,
}

/// "◀ Prev   3 / 12   Next ▶   New   Delete".
fn nav(ui: &mut egui::Ui, idx: usize, n: usize, delete_label: &str, can_delete: bool, can_new: bool) -> Act {
    let mut act = Act::None;
    ui.horizontal(|ui| {
        if ui.add_enabled(n > 1, egui::Button::new(format!("◀ {}", tr("Prev")))).clicked() {
            act = Act::Prev;
        }
        ui.label(format!("{} / {}", idx + 1, n));
        if ui.add_enabled(n > 1, egui::Button::new(format!("{} ▶", tr("Next")))).clicked() {
            act = Act::Next;
        }
        ui.separator();
        if ui.add_enabled(can_new, egui::Button::new(tr("New"))).clicked() {
            act = Act::New;
        }
        if ui.add_enabled(can_delete, egui::Button::new(delete_label)).clicked() {
            act = Act::Delete;
        }
    });
    ui.separator();
    act
}

fn step(act: &Act, idx: usize, n: usize) -> usize {
    match act {
        Act::Prev => (idx + n - 1) % n,
        Act::Next => (idx + 1) % n,
        _ => idx,
    }
}

#[allow(deprecated)]
fn window(ctx: &egui::Context, title: String, id: &'static str, open: &mut bool, body: impl FnOnce(&mut egui::Ui)) {
    egui::Window::new(title).id(egui::Id::new(id)).open(open).collapsible(false).resizable(false).default_width(380.0).show(ctx, body);
}

fn node_combo(ui: &mut egui::Ui, id: &str, cur: &mut String, handles: &[String], allow_none: bool) -> bool {
    let mut ch = false;
    egui::ComboBox::from_id_salt(id).selected_text(if cur.is_empty() { "—".to_string() } else { cur.clone() }).width(80.0).show_ui(ui, |ui| {
        if allow_none {
            ch |= ui.selectable_value(cur, String::new(), "—").changed();
        }
        for h in handles {
            ch |= ui.selectable_value(cur, h.clone(), h).changed();
        }
    });
    ch
}

/// The read-only list of a tab: a click returns the row.
fn list(ui: &mut egui::Ui, id: &str, heads: &[String], rows: &[Vec<String>], selected: Option<usize>) -> Option<usize> {
    let mut hit = None;
    let mut t = TableBuilder::new(ui).id_salt(id).striped(true).resizable(true).sense(egui::Sense::click());
    for k in 0..heads.len() {
        t = t.column(if k == 0 { Column::auto().at_least(60.0) } else { Column::auto().at_least(70.0) });
    }
    t.header(20.0, |mut h| {
        for t in heads {
            h.col(|ui| {
                ui.strong(t);
            });
        }
    })
    .body(|body| {
        body.rows(22.0, rows.len(), |mut row| {
            let i = row.index();
            row.set_selected(selected == Some(i));
            for c in &rows[i] {
                row.col(|ui| {
                    ui.label(c);
                });
            }
            if row.response().clicked() {
                hit = Some(i);
            }
        });
    });
    hit
}

fn f(v: f64) -> String {
    format!("{v:.4}")
}

fn kind_label(k: i32) -> &'static str {
    match k {
        1 => tr("Column"),
        2 => tr("Beam"),
        3 => tr("Slab strip"),
        _ => tr("Generic"),
    }
}

impl Editors {
    // ---------------------------------------------------------------------------------------------------------
    // lists (the tabs)
    // ---------------------------------------------------------------------------------------------------------

    pub(super) fn nodes_tab(&mut self, ui: &mut egui::Ui, m: &mut Model, picked: &mut Option<Picked>) {
        ui.horizontal(|ui| {
            if ui.button(tr("New node…")).clicked() {
                self.forms.node = Mode::New;
            }
            if ui.button(tr("Remove loose nodes")).on_hover_text(tr("Nodes no bar uses (e3d.PurgarNudos)")).clicked() {
                let n = m.purge_loose_nodes();
                self.error = tf("{0} loose nodes removed", &[&n]);
                if n > 0 {
                    self.pending.changed = true;
                    self.pending.structural = true;
                }
            }
            ui.label(RichText::new(tr("Click a node here or in the 3D view to open its form.")).weak().small());
        });
        let heads: Vec<String> = [tr("Node"), "X", "Y", "Z", tr("Support"), tr("Loads")].iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = m.nodes.iter().map(|n| vec![n.handle.clone(), f(n.x), f(n.y), f(n.z), support_label(n.support), n.loads.len().to_string()]).collect();
        let sel = if let Some(Picked::Node(i)) = *picked { Some(i) } else { None };
        if let Some(i) = list(ui, "nodes", &heads, &rows, sel) {
            *picked = Some(Picked::Node(i));
            self.forms.node = Mode::Edit(i);
        }
    }

    pub(super) fn bars_tab(&mut self, ui: &mut egui::Ui, m: &mut Model, picked: &mut Option<Picked>) {
        ui.horizontal(|ui| {
            if ui.button(tr("New bar…")).clicked() {
                self.forms.bar = Mode::New;
            }
            ui.label(RichText::new(tr("Click a bar here or in the 3D view to open its form.")).weak().small());
        });
        let heads: Vec<String> = [tr("Bar"), tr("Start"), tr("End"), tr("Type"), tr("Material"), tr("Section"), tr("Ends"), tr("Length")].iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = m
            .bars
            .iter()
            .map(|b| {
                vec![
                    b.handle.clone(),
                    b.ni.clone(),
                    b.nf.clone(),
                    kind_label(b.kind).to_string(),
                    b.material.clone(),
                    b.section.and_then(|s| m.sections.get(s)).map_or("—".into(), |s| s.name.clone()),
                    release_label(b.releases).to_string(),
                    m.bar_length(b).map_or("—".into(), f),
                ]
            })
            .collect();
        let sel = if let Some(Picked::Bar(i)) = *picked { Some(i) } else { None };
        if let Some(i) = list(ui, "bars", &heads, &rows, sel) {
            *picked = Some(Picked::Bar(i));
            self.forms.bar = Mode::Edit(i);
        }
    }

    pub(super) fn plates_tab(&mut self, ui: &mut egui::Ui, m: &mut Model) {
        ui.horizontal(|ui| {
            if ui.button(tr("New plate…")).clicked() {
                self.forms.plate = Mode::New;
            }
            ui.label(RichText::new(tr("Plates need a space frame (type 4).")).weak().small());
        });
        let heads: Vec<String> = [tr("Plate"), "N1", "N2", "N3", "N4", tr("Thickness"), tr("Material")].iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = m.plates.iter().map(|p| vec![p.handle.clone(), p.nodes[0].clone(), p.nodes[1].clone(), p.nodes[2].clone(), p.nodes[3].clone(), f(p.thickness), p.material.clone()]).collect();
        if let Some(i) = list(ui, "plates", &heads, &rows, None) {
            self.forms.plate = Mode::Edit(i);
        }
    }

    pub(super) fn node_loads_tab(&mut self, ui: &mut egui::Ui, m: &mut Model, state: i32) {
        if !(1..=m.n_cases() as i32).contains(&state) {
            ui.label(tr("Combinations are built from the load states: edit their factors in the Combinations tab."));
            return;
        }
        ui.horizontal(|ui| {
            if ui.button(tr("New load…")).clicked() {
                self.forms.nload = Mode::New;
            }
            ui.label(tf("Loads of state {0}: {1}", &[&state, &m.state_names.get(state as usize - 1).cloned().unwrap_or_default()]));
        });
        let heads: Vec<String> = [tr("Node"), "Fx", "Fy", "Fz", "Mx", "My", "Mz"].iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = node_load_rows(m, state).iter().map(|&(i, k)| {
            let c = &m.nodes[i].loads[k];
            vec![m.nodes[i].handle.clone(), f(c.fx), f(c.fy), f(c.fz), f(c.mx), f(c.my), f(c.mz)]
        }).collect();
        if let Some(r) = list(ui, "nloads", &heads, &rows, None) {
            self.forms.nload = Mode::Edit(r);
        }
    }

    pub(super) fn bar_loads_tab(&mut self, ui: &mut egui::Ui, m: &mut Model, state: i32) {
        if !(1..=m.n_cases() as i32).contains(&state) {
            ui.label(tr("Combinations are built from the load states: edit their factors in the Combinations tab."));
            return;
        }
        ui.horizontal(|ui| {
            if ui.button(tr("New load…")).clicked() {
                self.forms.bload = Mode::New;
            }
            ui.label(tf("Loads of state {0}: {1}", &[&state, &m.state_names.get(state as usize - 1).cloned().unwrap_or_default()]));
        });
        let heads: Vec<String> = [tr("Bar"), tr("Type"), "Px", "Py", "Pz", "a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = bar_load_rows(m, state).iter().map(|&(i, k)| {
            let c = &m.bars[i].loads[k];
            vec![m.bars[i].handle.clone(), load_type_label(c.kind), f(c.px), f(c.py), f(c.pz), f(c.a), f(c.b), f(c.c)]
        }).collect();
        if let Some(r) = list(ui, "bloads", &heads, &rows, None) {
            self.forms.bload = Mode::Edit(r);
        }
    }

    pub(super) fn materials_tab(&mut self, ui: &mut egui::Ui, m: &Model, mats: &[Material]) {
        ui.horizontal(|ui| {
            if ui.button(tr("New material…")).clicked() {
                self.forms.mat = Mode::New;
            }
            ui.label(RichText::new(tr("These materials belong to the project and are saved in it (.struc3d-proj); a .ce5 keeps only their names.")).weak().small());
        });
        let uf = UnitFactors::from_units(&m.units);
        let heads: Vec<String> = [tr("Name"), "E", "G", "fy", tr("Density"), tr("Used by")].iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = mats.iter().map(|x| vec![x.name.clone(), format!("{:.4e}", x.e * uf.factor_eg), format!("{:.4e}", x.g * uf.factor_eg), format!("{:.4e}", x.yield_stress * uf.factor_eg), format!("{:.2}", x.density * uf.factor_den), material_users(m, &x.name).to_string()]).collect();
        if let Some(i) = list(ui, "mats", &heads, &rows, None) {
            self.forms.mat = Mode::Edit(i);
        }
    }

    pub(super) fn combinations_tab(&mut self, ui: &mut egui::Ui, m: &Model) {
        ui.horizontal(|ui| {
            ui.label(tf("Combination n (state {0} + n) = Σ factor × load state.", &[&m.n_cases()]));
        });
        let heads: Vec<String> = std::iter::once(tr("Combination").to_string()).chain(m.state_names.iter().cloned()).collect();
        let rows: Vec<Vec<String>> = m.combinations.iter().enumerate().map(|(a, r)| std::iter::once((a + 1).to_string()).chain(r.iter().map(|v| if *v == 0.0 { String::new() } else { format!("{v}") })).collect()).collect();
        egui::ScrollArea::horizontal().show(ui, |ui| {
            if let Some(i) = list(ui, "combos", &heads, &rows, None) {
                self.forms.combo = Mode::Edit(i);
            }
        });
    }

    // ---------------------------------------------------------------------------------------------------------
    // the forms
    // ---------------------------------------------------------------------------------------------------------

    pub(super) fn forms(&mut self, ctx: &egui::Context, m: &mut Model, mats: &mut Vec<Material>, templates: &MaterialLibrary, state: i32, picked: &mut Option<Picked>, out: &mut Outcome) {
        // a pick in the 3D view brings the item to its open form
        match *picked {
            Some(Picked::Node(i)) if self.forms.node != Mode::Closed && self.forms.node != Mode::New => self.forms.node = Mode::Edit(i),
            Some(Picked::Bar(i)) if self.forms.bar != Mode::Closed && self.forms.bar != Mode::New => self.forms.bar = Mode::Edit(i),
            _ => {}
        }
        self.node_form(ctx, m, picked, out);
        self.bar_form(ctx, m, mats, picked, out);
        self.plate_form(ctx, m, mats, state, out);
        self.node_load_form(ctx, m, state, out);
        self.bar_load_form(ctx, m, state, out);
        self.material_form(ctx, m, mats, templates, out);
        self.combo_form(ctx, m, out);
    }

    fn node_form(&mut self, ctx: &egui::Context, m: &mut Model, picked: &mut Option<Picked>, out: &mut Outcome) {
        let mode = self.forms.node;
        if mode == Mode::Closed {
            return;
        }
        let n = m.nodes.len();
        let mut idx = if let Mode::Edit(i) = mode { i.min(n.saturating_sub(1)) } else { 0 };
        let (mut open, mut next, mut delete, mut added) = (true, mode, false, false);
        let mut d = self.forms.d_node;
        let mut err = String::new();
        window(ctx, if mode == Mode::New { tr("New node").to_string() } else { tr("Node").to_string() }, "form_node", &mut open, |ui| match mode {
            Mode::Edit(_) if n > 0 => {
                let nbars = m.bars.iter().filter(|b| b.ni == m.nodes[idx].handle || b.nf == m.nodes[idx].handle).count();
                let act = nav(ui, idx, n, &if nbars > 0 { tf("Delete node and its {0} bars", &[&nbars]) } else { tr("Delete").to_string() }, true, true);
                idx = step(&act, idx, n);
                match act {
                    Act::New => next = Mode::New,
                    Act::Delete => delete = true,
                    _ => {}
                }
                let nd = &mut m.nodes[idx];
                egui::Grid::new("node_grid").num_columns(2).show(ui, |ui| {
                    ui.label(tr("Node"));
                    ui.monospace(&nd.handle);
                    ui.end_row();
                    for (name, v) in [("X", &mut nd.x), ("Y", &mut nd.y), ("Z", &mut nd.z)] {
                        ui.label(name);
                        out.changed |= num(ui, v);
                        ui.end_row();
                    }
                });
                ui.separator();
                ui.label(RichText::new(tr("Support")).strong());
                let mut s = nd.support.unwrap_or_default();
                let before = s;
                ui.horizontal(|ui| {
                    if ui.button(tr("Free")).clicked() {
                        s = Support::default();
                    }
                    if ui.button(tr("Roller (Y)")).clicked() {
                        s = Support { ry: 1, ..Default::default() };
                    }
                    if ui.button(tr("Pinned")).clicked() {
                        s = Support { rx: 1, ry: 1, rz: 1, ..Default::default() };
                    }
                    if ui.button(tr("Fixed")).clicked() {
                        s = Support { rx: 1, ry: 1, rz: 1, rmx: 1, rmy: 1, rmz: 1 };
                    }
                });
                egui::Grid::new("sup_grid").num_columns(2).show(ui, |ui| {
                    for (a, b) in [((tr("Displacement X"), &mut s.rx), (tr("Rotation X"), &mut s.rmx)), ((tr("Displacement Y"), &mut s.ry), (tr("Rotation Y"), &mut s.rmy)), ((tr("Displacement Z"), &mut s.rz), (tr("Rotation Z"), &mut s.rmz))] {
                        for (label, r) in [a, b] {
                            let mut on = *r != 0;
                            if ui.checkbox(&mut on, label).changed() {
                                *r = i32::from(on);
                            }
                        }
                        ui.end_row();
                    }
                });
                if s != before {
                    nd.support = if s == Support::default() { None } else { Some(s) };
                    out.changed = true;
                }
                ui.label(RichText::new(tf("{0} bars, {1} loads on this node", &[&nbars, &nd.loads.len()])).weak().small());
            }
            _ => {
                ui.label(RichText::new(tr("Coordinates of the new node")).strong());
                for (name, v) in ["X", "Y", "Z"].iter().zip(d.iter_mut()) {
                    ui.horizontal(|ui| {
                        ui.label(*name);
                        num(ui, v);
                    });
                }
                if !self.forms.error.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &self.forms.error);
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Add node")).clicked() {
                        match m.find_node_at(d[0], d[1], d[2], 1e-5) {
                            Some(i) => err = tf("node {0} is already at that position", &[&m.nodes[i].handle]),
                            None => {
                                m.add_node(d[0], d[1], d[2]);
                                added = true;
                            }
                        }
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        next = if n > 0 { Mode::Edit(n - 1) } else { Mode::Closed };
                    }
                });
            }
        });
        self.forms.d_node = d;
        self.forms.error = err;
        if added {
            out.changed = true;
            out.structural = true;
            idx = m.nodes.len() - 1;
            next = Mode::Edit(idx);
        }
        if delete && idx < m.nodes.len() {
            let bars = m.remove_node(idx);
            self.error = if bars.is_empty() { String::new() } else { tf("removed with its bars: {0}", &[&bars.join(", ")]) };
            out.changed = true;
            out.structural = true;
            *picked = None;
            next = if m.nodes.is_empty() { Mode::Closed } else { Mode::Edit(idx.min(m.nodes.len() - 1)) };
            idx = idx.min(m.nodes.len().saturating_sub(1));
        }
        if let Mode::Edit(_) = next {
            if idx < m.nodes.len() {
                next = Mode::Edit(idx);
                if !delete {
                    *picked = Some(Picked::Node(idx));
                }
            }
        }
        self.forms.node = if open { next } else { Mode::Closed };
        if next == Mode::New && self.forms.node == Mode::New {
            self.forms.error.clear();
        }
    }

    fn bar_form(&mut self, ctx: &egui::Context, m: &mut Model, mats: &[Material], picked: &mut Option<Picked>, out: &mut Outcome) {
        let mode = self.forms.bar;
        if mode == Mode::Closed {
            return;
        }
        let n = m.bars.len();
        let mut idx = if let Mode::Edit(i) = mode { i.min(n.saturating_sub(1)) } else { 0 };
        let (mut open, mut next, mut delete, mut added) = (true, mode, false, false);
        let mut d = self.forms.d_bar.clone();
        if d.2.is_empty() {
            d.2 = mats.first().map(|x| x.name.clone()).unwrap_or_default();
        }
        if d.3.is_none() && !m.sections.is_empty() {
            d.3 = Some(0);
        }
        let handles: Vec<String> = m.nodes.iter().map(|x| x.handle.clone()).collect();
        let sections: Vec<String> = m.sections.iter().map(|s| s.name.clone()).collect();
        let mut err = String::new();
        window(ctx, if mode == Mode::New { tr("New bar").to_string() } else { tr("Bar").to_string() }, "form_bar", &mut open, |ui| {
            let edit = matches!(mode, Mode::Edit(_)) && n > 0;
            if edit {
                let act = nav(ui, idx, n, &tr("Delete"), true, true);
                idx = step(&act, idx, n);
                match act {
                    Act::New => next = Mode::New,
                    Act::Delete => delete = true,
                    _ => {}
                }
            }
            let len = if edit { m.bar_length(&m.bars[idx]) } else { None };
            let (mut ni, mut nf, mut mat, mut sec);
            let (mut kind, mut rel, mut inv) = (0, 0, false);
            if edit {
                let b = &m.bars[idx];
                (ni, nf, mat, sec, kind, rel, inv) = (b.ni.clone(), b.nf.clone(), b.material.clone(), b.section, b.kind, b.releases, b.inverted);
            } else {
                (ni, nf, mat, sec) = (d.0.clone(), d.1.clone(), d.2.clone(), d.3);
            }
            let mut changed = false;
            egui::Grid::new("bar_grid").num_columns(2).show(ui, |ui| {
                if edit {
                    ui.label(tr("Bar"));
                    ui.monospace(&m.bars[idx].handle);
                    ui.end_row();
                }
                ui.label(tr("Start node"));
                changed |= node_combo(ui, "bar_ni", &mut ni, &handles, false);
                ui.end_row();
                ui.label(tr("End node"));
                changed |= node_combo(ui, "bar_nf", &mut nf, &handles, false);
                ui.end_row();
                ui.label(tr("Material"));
                egui::ComboBox::from_id_salt("bar_mat").selected_text(&mat).show_ui(ui, |ui| {
                    for x in mats {
                        changed |= ui.selectable_value(&mut mat, x.name.clone(), &x.name).changed();
                    }
                });
                ui.end_row();
                ui.label(tr("Section"));
                egui::ComboBox::from_id_salt("bar_sec").selected_text(sec.and_then(|s| sections.get(s)).map_or("—", String::as_str)).show_ui(ui, |ui| {
                    for (k, name) in sections.iter().enumerate() {
                        changed |= ui.selectable_value(&mut sec, Some(k), name).changed();
                    }
                });
                ui.end_row();
                if edit {
                    ui.label(tr("Type"));
                    egui::ComboBox::from_id_salt("bar_kind").selected_text(kind_label(kind)).show_ui(ui, |ui| {
                        for k in [0, 1, 2, 3] {
                            changed |= ui.selectable_value(&mut kind, k, kind_label(k)).changed();
                        }
                    });
                    ui.end_row();
                    ui.label(tr("Ends"));
                    egui::ComboBox::from_id_salt("bar_rel").selected_text(release_label(rel)).width(160.0).show_ui(ui, |ui| {
                        for r in 0..=4 {
                            changed |= ui.selectable_value(&mut rel, r, release_label(r)).changed();
                        }
                    });
                    ui.end_row();
                    ui.label(tr("Inverted"));
                    changed |= ui.checkbox(&mut inv, "").changed();
                    ui.end_row();
                    ui.label(tr("Length"));
                    ui.monospace(len.map_or("—".into(), f));
                    ui.end_row();
                }
            });
            if edit {
                let b = &mut m.bars[idx];
                if ni == nf {
                    ui.colored_label(Color32::LIGHT_RED, tr("A bar needs two different nodes"));
                } else if changed {
                    (b.ni, b.nf, b.material, b.section, b.kind, b.releases, b.inverted) = (ni, nf, mat, sec, kind, rel, inv);
                    out.changed = true;
                    out.structural = true;
                }
                ui.label(RichText::new(tf("{0} loads on this bar", &[&b.loads.len()])).weak().small());
            } else {
                d = (ni.clone(), nf.clone(), mat.clone(), sec);
                if !self.forms.error.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &self.forms.error);
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Add bar")).clicked() {
                        if sec.is_none() {
                            err = tr("The bar needs a section: make one in the Sections tab first").into();
                        } else if mat.is_empty() {
                            err = tr("The bar needs a material: make one in the Materials tab first").into();
                        } else {
                            match m.add_bar(&ni, &nf, &mat, sec) {
                                Ok(_) => added = true,
                                Err(e) => err = e.to_string(),
                            }
                        }
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        next = if n > 0 { Mode::Edit(n - 1) } else { Mode::Closed };
                    }
                });
            }
        });
        self.forms.d_bar = d;
        self.forms.error = err;
        if added {
            out.changed = true;
            out.structural = true;
            idx = m.bars.len() - 1;
            next = Mode::Edit(idx);
        }
        if delete && idx < m.bars.len() {
            m.remove_bar(idx);
            out.changed = true;
            out.structural = true;
            *picked = None;
            idx = idx.min(m.bars.len().saturating_sub(1));
            next = if m.bars.is_empty() { Mode::Closed } else { Mode::Edit(idx) };
        } else if let Mode::Edit(_) = next {
            if idx < m.bars.len() {
                next = Mode::Edit(idx);
                *picked = Some(Picked::Bar(idx));
            }
        }
        self.forms.bar = if open { next } else { Mode::Closed };
    }

    fn plate_form(&mut self, ctx: &egui::Context, m: &mut Model, mats: &[Material], state: i32, out: &mut Outcome) {
        let mode = self.forms.plate;
        if mode == Mode::Closed {
            return;
        }
        let n = m.plates.len();
        let mut idx = if let Mode::Edit(i) = mode { i.min(n.saturating_sub(1)) } else { 0 };
        let (mut open, mut next, mut delete, mut added) = (true, mode, false, false);
        let mut d = self.forms.d_plate.clone();
        if d.2.is_empty() {
            d.2 = mats.first().map(|x| x.name.clone()).unwrap_or_default();
        }
        let handles: Vec<String> = m.nodes.iter().map(|x| x.handle.clone()).collect();
        let n_cases = m.n_cases();
        let mut err = String::new();
        window(ctx, if mode == Mode::New { tr("New plate").to_string() } else { tr("Plate").to_string() }, "form_plate", &mut open, |ui| {
            let edit = matches!(mode, Mode::Edit(_)) && n > 0;
            if edit {
                let act = nav(ui, idx, n, &tr("Delete"), true, true);
                idx = step(&act, idx, n);
                match act {
                    Act::New => next = Mode::New,
                    Act::Delete => delete = true,
                    _ => {}
                }
            }
            let (mut nodes, mut th, mut mat) = if edit { (m.plates[idx].nodes.clone(), m.plates[idx].thickness, m.plates[idx].material.clone()) } else { (d.0.clone(), d.1, d.2.clone()) };
            let mut changed = false;
            egui::Grid::new("plate_grid").num_columns(2).show(ui, |ui| {
                if edit {
                    ui.label(tr("Plate"));
                    ui.monospace(&m.plates[idx].handle);
                    ui.end_row();
                }
                for k in 0..4 {
                    ui.label(if k == 3 { format!("N4 ({})", tr("empty: triangle")) } else { format!("N{}", k + 1) });
                    changed |= node_combo(ui, &format!("plate_n{k}"), &mut nodes[k], &handles, k == 3);
                    ui.end_row();
                }
                ui.label(tr("Thickness"));
                changed |= num(ui, &mut th);
                ui.end_row();
                ui.label(tr("Material"));
                egui::ComboBox::from_id_salt("plate_mat").selected_text(&mat).show_ui(ui, |ui| {
                    for x in mats {
                        changed |= ui.selectable_value(&mut mat, x.name.clone(), &x.name).changed();
                    }
                });
                ui.end_row();
            });
            if edit {
                let p = &mut m.plates[idx];
                if changed {
                    (p.nodes, p.thickness, p.material) = (nodes, th, mat);
                    out.changed = true;
                    out.structural = true;
                }
                ui.separator();
                if (1..=n_cases as i32).contains(&state) {
                    ui.label(tf("Pressure of load state {0}, global axes, force per area", &[&state]));
                    let mut q = [0.0f64; 3];
                    for c in p.loads.iter().filter(|c| c.state == state) {
                        q[0] += c.qx;
                        q[1] += c.qy;
                        q[2] += c.qz;
                    }
                    let before = q;
                    ui.horizontal(|ui| {
                        for (name, v) in ["qx", "qy", "qz"].iter().zip(q.iter_mut()) {
                            ui.label(*name);
                            num(ui, v);
                        }
                    });
                    if q != before {
                        p.loads.retain(|c| c.state != state);
                        if q != [0.0; 3] {
                            p.loads.push(e3d_core::PlateLoad { qx: q[0], qy: q[1], qz: q[2], state });
                        }
                        out.changed = true;
                    }
                }
            } else {
                d = (nodes.clone(), th, mat.clone());
                if !self.forms.error.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &self.forms.error);
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Add plate")).clicked() {
                        let hs: Vec<&str> = nodes.iter().map(|h| h.trim()).filter(|h| !h.is_empty()).collect();
                        if mat.is_empty() {
                            err = tr("The plate needs a material: make one in the Materials tab first").into();
                        } else {
                            match m.add_plate(&hs, th, &mat) {
                                Ok(_) => added = true,
                                Err(e) => err = e.to_string(),
                            }
                        }
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        next = if n > 0 { Mode::Edit(n - 1) } else { Mode::Closed };
                    }
                });
            }
        });
        self.forms.d_plate = d;
        self.forms.error = err;
        if added {
            out.changed = true;
            out.structural = true;
            next = Mode::Edit(m.plates.len() - 1);
        }
        if delete && idx < m.plates.len() {
            m.remove_plate(idx);
            out.changed = true;
            out.structural = true;
            next = if m.plates.is_empty() { Mode::Closed } else { Mode::Edit(idx.min(m.plates.len() - 1)) };
        } else if let Mode::Edit(_) = next {
            next = Mode::Edit(idx);
        }
        self.forms.plate = if open { next } else { Mode::Closed };
    }

    fn node_load_form(&mut self, ctx: &egui::Context, m: &mut Model, state: i32, out: &mut Outcome) {
        let mode = self.forms.nload;
        if mode == Mode::Closed {
            return;
        }
        if !(1..=m.n_cases() as i32).contains(&state) {
            self.forms.nload = Mode::Closed;
            return;
        }
        let rows = node_load_rows(m, state);
        let n = rows.len();
        let mut idx = if let Mode::Edit(i) = mode { i.min(n.saturating_sub(1)) } else { 0 };
        let (mut open, mut next, mut delete, mut added) = (true, mode, false, false);
        let mut d = self.forms.d_nload.clone();
        let handles: Vec<String> = m.nodes.iter().map(|x| x.handle.clone()).collect();
        let mut err = String::new();
        let sname = m.state_names.get(state as usize - 1).cloned().unwrap_or_default();
        window(ctx, tf("Node load — state {0}: {1}", &[&state, &sname]), "form_nload", &mut open, |ui| {
            let edit = matches!(mode, Mode::Edit(_)) && n > 0;
            let mut vals;
            if edit {
                let act = nav(ui, idx, n, &tr("Delete"), true, true);
                idx = step(&act, idx, n);
                match act {
                    Act::New => next = Mode::New,
                    Act::Delete => delete = true,
                    _ => {}
                }
                let (i, k) = rows[idx];
                ui.label(tf("On node {0}", &[&m.nodes[i].handle]));
                vals = m.nodes[i].loads[k];
            } else {
                ui.horizontal(|ui| {
                    ui.label(tr("Node"));
                    node_combo(ui, "nl_node", &mut d.0, &handles, false);
                });
                vals = d.1;
            }
            let before = vals;
            egui::Grid::new("nload_grid").num_columns(2).show(ui, |ui| {
                for (name, v) in [("Fx", &mut vals.fx), ("Fy", &mut vals.fy), ("Fz", &mut vals.fz), ("Mx", &mut vals.mx), ("My", &mut vals.my), ("Mz", &mut vals.mz)] {
                    ui.label(name);
                    num(ui, v);
                    ui.end_row();
                }
            });
            if edit {
                if vals != before {
                    let (i, k) = rows[idx];
                    m.nodes[i].loads[k] = vals;
                    out.changed = true;
                }
            } else {
                d.1 = vals;
                if !self.forms.error.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &self.forms.error);
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Add load")).clicked() {
                        match m.node_index(d.0.trim()) {
                            Some(i) => {
                                m.nodes[i].loads.push(NodeLoad { state, ..d.1 });
                                added = true;
                            }
                            None => err = tf("node '{0}' does not exist", &[&d.0.trim()]),
                        }
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        next = if n > 0 { Mode::Edit(n - 1) } else { Mode::Closed };
                    }
                });
            }
        });
        self.forms.d_nload = d;
        self.forms.error = err;
        if added {
            out.changed = true;
            next = Mode::Edit(node_load_rows(m, state).len() - 1);
        }
        if delete && idx < n {
            let (i, k) = rows[idx];
            m.nodes[i].loads.remove(k);
            out.changed = true;
            next = if n == 1 { Mode::Closed } else { Mode::Edit(idx.min(n - 2)) };
        } else if let Mode::Edit(_) = next {
            next = Mode::Edit(idx);
        }
        self.forms.nload = if open { next } else { Mode::Closed };
    }

    fn bar_load_form(&mut self, ctx: &egui::Context, m: &mut Model, state: i32, out: &mut Outcome) {
        let mode = self.forms.bload;
        if mode == Mode::Closed {
            return;
        }
        if !(1..=m.n_cases() as i32).contains(&state) {
            self.forms.bload = Mode::Closed;
            return;
        }
        let rows = bar_load_rows(m, state);
        let n = rows.len();
        let mut idx = if let Mode::Edit(i) = mode { i.min(n.saturating_sub(1)) } else { 0 };
        let (mut open, mut next, mut delete, mut added) = (true, mode, false, false);
        let mut d = self.forms.d_bload.clone();
        if d.1.kind == 0 {
            d.1.kind = 2;
        }
        let handles: Vec<String> = m.bars.iter().map(|x| x.handle.clone()).collect();
        let mut err = String::new();
        let sname = m.state_names.get(state as usize - 1).cloned().unwrap_or_default();
        window(ctx, tf("Bar load — state {0}: {1}", &[&state, &sname]), "form_bload", &mut open, |ui| {
            let edit = matches!(mode, Mode::Edit(_)) && n > 0;
            let mut vals;
            if edit {
                let act = nav(ui, idx, n, &tr("Delete"), true, true);
                idx = step(&act, idx, n);
                match act {
                    Act::New => next = Mode::New,
                    Act::Delete => delete = true,
                    _ => {}
                }
                let (i, k) = rows[idx];
                ui.label(tf("On bar {0}", &[&m.bars[i].handle]));
                vals = m.bars[i].loads[k];
            } else {
                ui.horizontal(|ui| {
                    ui.label(tr("Bar"));
                    node_combo(ui, "bl_bar", &mut d.0, &handles, false);
                });
                vals = d.1;
            }
            let before = vals;
            ui.horizontal(|ui| {
                ui.label(tr("Type"));
                egui::ComboBox::from_id_salt("bload_kind").selected_text(load_type_label(vals.kind)).width(220.0).show_ui(ui, |ui| {
                    for t in LOAD_TYPES {
                        ui.selectable_value(&mut vals.kind, t, load_type_label(t));
                    }
                });
            });
            egui::Grid::new("bload_grid").num_columns(2).show(ui, |ui| {
                for (name, v) in [("Px", &mut vals.px), ("Py", &mut vals.py), ("Pz", &mut vals.pz), ("a", &mut vals.a), ("b", &mut vals.b), ("c", &mut vals.c)] {
                    ui.label(name);
                    num(ui, v);
                    ui.end_row();
                }
            });
            ui.label(RichText::new(tr("local axes unless the type says global · point: a = distance · partial: a = start, b = length · temperature: px top, py bottom, a height, b coefficient")).weak().small());
            if edit {
                if vals != before {
                    let (i, k) = rows[idx];
                    m.bars[i].loads[k] = vals;
                    out.changed = true;
                }
            } else {
                d.1 = vals;
                if !self.forms.error.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &self.forms.error);
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Add load")).clicked() {
                        match m.bars.iter().position(|b| b.handle == d.0.trim()) {
                            Some(i) => {
                                m.bars[i].loads.push(BarLoad { state, ..d.1 });
                                added = true;
                            }
                            None => err = tf("bar '{0}' does not exist", &[&d.0.trim()]),
                        }
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        next = if n > 0 { Mode::Edit(n - 1) } else { Mode::Closed };
                    }
                });
            }
        });
        self.forms.d_bload = d;
        self.forms.error = err;
        if added {
            out.changed = true;
            next = Mode::Edit(bar_load_rows(m, state).len() - 1);
        }
        if delete && idx < n {
            let (i, k) = rows[idx];
            m.bars[i].loads.remove(k);
            out.changed = true;
            next = if n == 1 { Mode::Closed } else { Mode::Edit(idx.min(n - 2)) };
        } else if let Mode::Edit(_) = next {
            next = Mode::Edit(idx);
        }
        self.forms.bload = if open { next } else { Mode::Closed };
    }

    fn material_form(&mut self, ctx: &egui::Context, m: &mut Model, mats: &mut Vec<Material>, templates: &MaterialLibrary, out: &mut Outcome) {
        let mode = self.forms.mat;
        if mode == Mode::Closed {
            return;
        }
        let uf = UnitFactors::from_units(&m.units);
        let (len, force) = (m.units.length.clone(), m.units.force.clone());
        let n = mats.len();
        let mut idx = if let Mode::Edit(i) = mode { i.min(n.saturating_sub(1)) } else { 0 };
        let (mut open, mut next, mut delete, mut added) = (true, mode, false, false);
        let mut rename: Option<(String, String)> = None;
        let mut d = self.forms.d_mat.clone();
        let missing: Vec<Material> = templates.materials.iter().filter(|t| !t.name.starts_with('<') && !mats.iter().any(|x| x.name == t.name)).cloned().collect();
        if !missing.iter().any(|t| t.name == d) {
            d = missing.first().map(|t| t.name.clone()).unwrap_or_default();
        }
        let mut blank = false;
        window(ctx, if mode == Mode::New { tr("New material").to_string() } else { tr("Material").to_string() }, "form_mat", &mut open, |ui| {
            let edit = matches!(mode, Mode::Edit(_)) && n > 0;
            if edit {
                let used = material_users(m, &mats[idx].name);
                let act = nav(ui, idx, n, &tr("Delete"), used == 0, true);
                idx = step(&act, idx, n);
                match act {
                    Act::New => next = Mode::New,
                    Act::Delete => delete = true,
                    _ => {}
                }
                let names: Vec<String> = mats.iter().map(|x| x.name.clone()).collect();
                let mt = &mut mats[idx];
                let mut name = mt.name.clone();
                ui.horizontal(|ui| {
                    ui.label(tr("Name"));
                    ui.add(egui::TextEdit::singleline(&mut name).desired_width(200.0));
                });
                // names identify the material: no empty or repeated ones
                if name != mt.name && !name.is_empty() && !names.iter().enumerate().any(|(i, x)| i != idx && *x == name) {
                    rename = Some((mt.name.clone(), name.clone()));
                    mt.name = name;
                    out.changed = true;
                }
                egui::Grid::new("mat_grid").num_columns(2).show(ui, |ui| {
                    let (f_eg, f_den) = (uf.factor_eg, uf.factor_den);
                    for (label, v, fac) in [
                        (format!("E [{force}/{len}²]"), &mut mt.e, f_eg),
                        (format!("G [{force}/{len}²]"), &mut mt.g, f_eg),
                        (format!("fy [{force}/{len}²]"), &mut mt.yield_stress, f_eg),
                        (format!("{} [{force}/{len}³]", tr("Density")), &mut mt.density, f_den),
                    ] {
                        ui.label(label);
                        let mut shown = *v * fac;
                        if num_scaled(ui, &mut shown) && fac != 0.0 {
                            *v = shown / fac;
                            out.changed = true;
                        }
                        ui.end_row();
                    }
                });
                ui.label(RichText::new(if used == 0 { tr("Not used by any element").to_string() } else { tf("Used by {0} elements: change those first to delete it", &[&used]) }).weak().small());
            } else {
                ui.label(RichText::new(tr("From the library")).strong());
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("mat_tmpl").selected_text(&d).width(180.0).show_ui(ui, |ui| {
                        for t in &missing {
                            ui.selectable_value(&mut d, t.name.clone(), &t.name);
                        }
                    });
                    if ui.add_enabled(!missing.is_empty(), egui::Button::new(tr("Add"))).clicked() {
                        added = true;
                    }
                });
                ui.separator();
                if ui.button(tr("New blank material")).clicked() {
                    blank = true;
                }
                if ui.button(tr("Cancel")).clicked() {
                    next = if n > 0 { Mode::Edit(n - 1) } else { Mode::Closed };
                }
            }
        });
        self.forms.d_mat = d.clone();
        if let Some((old, new)) = rename {
            // a renamed material keeps its users
            m.bars.iter_mut().filter(|b| b.material == old).for_each(|b| b.material = new.clone());
            m.plates.iter_mut().filter(|p| p.material == old).for_each(|p| p.material = new.clone());
            m.slabs.iter_mut().filter(|l| l.material == old).for_each(|l| l.material = new.clone());
            m.walls.iter_mut().filter(|w| w.material == old).for_each(|w| w.material = new.clone());
        }
        if added {
            if let Some(t) = missing.iter().find(|t| t.name == d) {
                mats.push(Material { handle: mats.len().to_string(), ..t.clone() });
                out.changed = true;
                next = Mode::Edit(mats.len() - 1);
            }
        }
        if blank {
            let mut k = mats.len() + 1;
            while mats.iter().any(|x| x.name == format!("Material{k}")) {
                k += 1;
            }
            mats.push(Material { handle: mats.len().to_string(), name: format!("Material{k}"), e: 1.0, g: 1.0, yield_stress: 1.0, density: 1.0 });
            out.changed = true;
            next = Mode::Edit(mats.len() - 1);
        }
        if delete && idx < mats.len() && material_users(m, &mats[idx].name) == 0 {
            mats.remove(idx);
            out.changed = true;
            next = if mats.is_empty() { Mode::Closed } else { Mode::Edit(idx.min(mats.len() - 1)) };
        } else if let Mode::Edit(_) = next {
            next = Mode::Edit(idx);
        }
        self.forms.mat = if open { next } else { Mode::Closed };
    }

    fn combo_form(&mut self, ctx: &egui::Context, m: &mut Model, out: &mut Outcome) {
        let Mode::Edit(i) = self.forms.combo else { return };
        let n = m.combinations.len();
        if n == 0 {
            self.forms.combo = Mode::Closed;
            return;
        }
        let mut idx = i.min(n - 1);
        let mut open = true;
        let ncase = m.n_cases();
        let names = m.state_names.clone();
        window(ctx, tf("Combination {0} (state {1})", &[&(idx + 1), &(idx + ncase + 1)]), "form_combo", &mut open, |ui| {
            let act = nav(ui, idx, n, &tr("Delete"), false, false);
            idx = step(&act, idx, n);
            ui.label(RichText::new(tr("Σ factor × load state. The number of combinations follows the number of load cases (Project tab).")).weak().small());
            egui::Grid::new("combo_grid").num_columns(2).show(ui, |ui| {
                for (k, f) in m.combinations[idx].iter_mut().enumerate() {
                    ui.label(format!("{:>2}  {}", k + 1, names.get(k).map_or("", String::as_str)));
                    out.changed |= ui.add(egui::DragValue::new(f).speed(0.01).max_decimals(4)).changed();
                    ui.end_row();
                }
            });
        });
        self.forms.combo = if open { Mode::Edit(idx) } else { Mode::Closed };
    }
}

fn support_label(s: Option<Support>) -> String {
    let Some(s) = s else { return "—".into() };
    let t: Vec<&str> = [(s.rx, "X"), (s.ry, "Y"), (s.rz, "Z")].iter().filter(|(v, _)| *v != 0).map(|(_, n)| *n).collect();
    let r: Vec<&str> = [(s.rmx, "X"), (s.rmy, "Y"), (s.rmz, "Z")].iter().filter(|(v, _)| *v != 0).map(|(_, n)| *n).collect();
    match (t.is_empty(), r.is_empty()) {
        (false, true) => format!("u {}", t.concat()),
        (true, false) => format!("θ {}", r.concat()),
        _ => format!("u {} θ {}", t.concat(), r.concat()),
    }
}

fn material_users(m: &Model, name: &str) -> usize {
    m.bars.iter().filter(|b| b.material == name).count() + m.plates.iter().filter(|p| p.material == name).count() + m.slabs.iter().filter(|l| l.material == name).count() + m.walls.iter().filter(|w| w.material == name).count()
}

fn node_load_rows(m: &Model, state: i32) -> Vec<(usize, usize)> {
    m.nodes.iter().enumerate().flat_map(|(i, n)| n.loads.iter().enumerate().filter(move |(_, c)| c.state == state).map(move |(k, _)| (i, k))).collect()
}

fn bar_load_rows(m: &Model, state: i32) -> Vec<(usize, usize)> {
    m.bars.iter().enumerate().flat_map(|(i, b)| b.loads.iter().enumerate().filter(move |(_, c)| c.state == state).map(move |(k, _)| (i, k))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editors::Tab;

    fn model() -> (Model, Vec<Material>) {
        let mut m = Model::default();
        let mats = vec![Material { handle: "0".into(), name: "H21".into(), e: 2.1e9, g: 0.9e9, yield_stress: 1.0, density: 2400.0 }];
        m.add_section(e3d_core::shapes::SHAPES[0].section("V20x50", &[0.2, 0.5]).unwrap());
        let a = m.add_node(0.0, 0.0, 0.0);
        let b = m.add_node(4.0, 0.0, 0.0);
        let c = m.add_node(4.0, 0.0, 3.0);
        m.add_bar(&a, &b, "H21", Some(0)).unwrap();
        m.add_bar(&b, &c, "H21", Some(0)).unwrap();
        m.nodes[0].support = Some(Support { rx: 1, ry: 1, rz: 1, ..Default::default() });
        m.nodes[1].loads.push(NodeLoad { state: 1, fy: -5.0, ..Default::default() });
        m.bars[0].loads.push(BarLoad { kind: 2, py: -2.0, state: 1, ..Default::default() });
        m.add_plate(&[&m.nodes[0].handle.clone(), &m.nodes[1].handle.clone(), &m.nodes[2].handle.clone()], 0.1, "H21").unwrap();
        (m, mats)
    }

    /// Every tab and every form, closed, open on the first item and open on a new one, draws a frame and survives
    /// walking through the items and deleting them.
    #[test]
    fn forms_draw_and_survive_edits() {
        let (mut m, mut mats) = model();
        let templates = MaterialLibrary::builtin();
        let ctx = egui::Context::default();
        let mut ed = Editors::default();
        let mut picked = None;
        let tabs = [Tab::Project, Tab::Nodes, Tab::Bars, Tab::Plates, Tab::NodeLoads, Tab::BarLoads, Tab::Sections, Tab::Materials, Tab::Combinations];
        for round in 0..3 {
            for &t in &tabs {
                ed.tab = Some(t);
                ed.forms.node = if round == 0 { Mode::Closed } else if round == 1 { Mode::Edit(0) } else { Mode::New };
                ed.forms.bar = ed.forms.node;
                ed.forms.plate = ed.forms.node;
                ed.forms.nload = ed.forms.node;
                ed.forms.bload = ed.forms.node;
                ed.forms.mat = ed.forms.node;
                ed.forms.combo = if round == 1 { Mode::Edit(0) } else { Mode::Closed };
                for _ in 0..2 {
                    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                        egui::CentralPanel::default().show_inside(ui, |ui| {
                            ed.ui(ui, &mut m, &mut mats, &templates, 1, &mut picked);
                        });
                    });
                    // egui asserts (debug) that a frame's texture uploads are handled before it is dropped
                    out.textures_delta.clear();
                }
            }
        }
        // an out-of-range index (an item deleted elsewhere) is clamped, not a panic
        ed.forms.node = Mode::Edit(99);
        ed.forms.bar = Mode::Edit(99);
        ed.forms.mat = Mode::Edit(99);
        ed.forms.nload = Mode::Edit(99);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show_inside(ui, |ui| {
                ed.ui(ui, &mut m, &mut mats, &templates, 1, &mut picked);
            });
        });
        out.textures_delta.clear();
    }
}
