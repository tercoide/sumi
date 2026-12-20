//! Editing tabs: project data, nodes, bars, loads, sections, combinations.

use crate::scene::Picked;
use e3d_i18n::{t as tr, tf};
use e3d_core::{Material, MaterialLibrary, Model, NUM_STATES};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};

mod forms;

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Project,
    Nodes,
    Bars,
    Plates,
    NodeLoads,
    BarLoads,
    Sections,
    Materials,
    Combinations,
}

const TABS: [(Tab, &str); 9] = [
    (Tab::Project, "Project"),
    (Tab::Nodes, "Nodes"),
    (Tab::Bars, "Bars"),
    (Tab::Plates, "Plates"),
    (Tab::NodeLoads, "Node loads"),
    (Tab::BarLoads, "Bar loads"),
    (Tab::Sections, "Sections"),
    (Tab::Materials, "Materials"),
    (Tab::Combinations, "Combinations"),
];

/// `e3d.extremos`: how Gambas shows bar end releases.
pub fn release_label(r: i32) -> String {
    match r {
        0 => format!("+---+  {}", tr("rigid")),
        1 => format!("o---+  {}", tr("hinge start")),
        2 => format!("+---o  {}", tr("hinge end")),
        3 => format!("o---o  {}", tr("both hinged")),
        4 => format!("<--->  {}", tr("tensor")),
        n => format!("{n}"),
    }
}

/// Bar load types (`tipo`); +20 = components in global axes.
pub fn load_type_label(t: i32) -> String {
    let base = match t % 20 {
        1 => tr("point"),
        2 => tr("uniform"),
        3 => tr("partial uniform"),
        4 => tr("temperature"),
        5 => tr("triangular"),
        6 => tr("triangular (inv.)"),
        _ => "?",
    };
    if t > 20 {
        format!("{t} {base}, {}", tr("global"))
    } else {
        format!("{t} {base}")
    }
}

const LOAD_TYPES: [i32; 12] = [1, 2, 3, 4, 5, 6, 21, 22, 23, 24, 25, 26];

/// Number field: drag to change, click to type.
fn num(ui: &mut egui::Ui, v: &mut f64) -> bool {
    ui.add(egui::DragValue::new(v).speed(0.01).max_decimals(8)).changed()
}

fn del_button(ui: &mut egui::Ui) -> bool {
    ui.small_button("✖").on_hover_text(tr("Delete")).clicked()
}

#[derive(Default)]
pub struct Editors {
    pub tab: Option<Tab>,
    /// Sections tab: profile family and the profile picked from its table
    profile_family: usize,
    profile_pick: String,
    error: String,
    last_picked: Option<Picked>,
    section_form: crate::section_form::SectionForm,
    forms: forms::Forms,
    /// Changes made by a tab's buttons outside the forms.
    pending: Outcome,
}

/// What the tabs did, for the app to react.
#[derive(Default)]
pub struct Outcome {
    pub changed: bool,
    /// Elements were added or removed: indices of picks are no longer valid.
    pub structural: bool,
}

impl Editors {
    /// `mats`: the project's materials; `templates`: the library they can be added from.
    pub fn ui(&mut self, ui: &mut egui::Ui, m: &mut Model, mats: &mut Vec<Material>, templates: &MaterialLibrary, state: i32, picked: &mut Option<Picked>) -> Outcome {
        let tab = *self.tab.get_or_insert(Tab::Nodes);
        ui.horizontal(|ui| {
            for (t, name) in TABS {
                if ui.selectable_label(tab == t, tr(name)).clicked() {
                    self.tab = Some(t);
                    self.error.clear();
                }
            }
            if !self.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &self.error);
            }
        });
        ui.separator();
        self.last_picked = *picked;
        let mut out = Outcome::default();
        match tab {
            Tab::Project => out.changed = project(ui, m),
            Tab::Nodes => self.nodes_tab(ui, m, picked),
            Tab::Bars => self.bars_tab(ui, m, picked),
            Tab::Plates => self.plates_tab(ui, m),
            Tab::NodeLoads => self.node_loads_tab(ui, m, state),
            Tab::BarLoads => self.bar_loads_tab(ui, m, state),
            Tab::Sections => self.sections(ui, m, &mut out),
            Tab::Materials => self.materials_tab(ui, m, mats),
            Tab::Combinations => self.combinations_tab(ui, m),
        }
        self.forms(ui.ctx(), m, mats, templates, state, picked, &mut out);
        out.changed |= self.pending.changed;
        out.structural |= self.pending.structural;
        self.pending = Outcome::default();
        match self.section_form.show(ui.ctx(), &m.sections, &m.units.length) {
            Some(crate::section_form::Done::Add(s)) => {
                m.add_section(s);
                out.changed = true;
            }
            Some(crate::section_form::Done::Replace(i, mut s)) => {
                s.handle = m.sections[i].handle.clone();
                m.sections[i] = s;
                out.changed = true;
            }
            None => {}
        }
        out
    }
}

fn project(ui: &mut egui::Ui, m: &mut Model) -> bool {
    let mut changed = false;
    egui::Grid::new("project").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Description"));
        changed |= ui.add(egui::TextEdit::singleline(&mut m.description).desired_width(400.0)).changed();
        ui.end_row();
        ui.label(tr("Structure type"));
        let types = [(1, tr("plane truss")), (2, tr("space truss")), (3, tr("plane frame")), (4, tr("space frame"))];
        let cur = types.iter().find(|(t, _)| *t == m.structure_type).map(|(_, n)| *n).unwrap_or("?");
        egui::ComboBox::from_id_salt("type").selected_text(cur).show_ui(ui, |ui| {
            for (t, n) in types {
                changed |= ui.selectable_value(&mut m.structure_type, t, n).changed();
            }
        });
        ui.end_row();
        ui.label(tr("Units"));
        ui.horizontal(|ui| {
            for (id, field, opts) in [
                ("len", &mut m.units.length, ["metr", "cent", "inch", "feet"]),
                ("force", &mut m.units.force, ["kilo", "tons", "pndf", "knwt"]),
            ] {
                egui::ComboBox::from_id_salt(id).selected_text(field.clone()).show_ui(ui, |ui| {
                    for o in opts {
                        changed |= ui.selectable_value(field, o.to_string(), o).changed();
                    }
                });
            }
            egui::ComboBox::from_id_salt("ang").selected_text(m.units.angle.clone()).show_ui(ui, |ui| {
                for o in ["rads", "grad"] {
                    changed |= ui.selectable_value(&mut m.units.angle, o.to_string(), o).changed();
                }
            });
        });
        ui.end_row();
        ui.label(tr("Load cases"));
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let mut n = m.n_cases();
                if ui.add(egui::DragValue::new(&mut n).range(NUM_STATES..=e3d_core::MAX_CASES)).on_hover_text(tr("Number of load cases (at least 10; a .ce5 keeps only the first 10)")).changed() {
                    m.set_case_count(n);
                    changed = true;
                }
                ui.label(tr("cases; the combinations follow them"));
            });
            for (k, name) in m.state_names.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("{:>2}", k + 1));
                    changed |= ui.add(egui::TextEdit::singleline(name).desired_width(200.0)).changed();
                });
            }
        });
        ui.end_row();
    });
    changed
}

/// Number field that scales its drag speed with the value (E is 10^7, a Poisson ratio is 0.2).
fn num_scaled(ui: &mut egui::Ui, v: &mut f64) -> bool {
    let speed = (v.abs() * 1e-3).max(1e-6);
    ui.add(egui::DragValue::new(v).speed(speed).max_decimals(8)).changed()
}

impl Editors {
fn sections(&mut self, ui: &mut egui::Ui, m: &mut Model, out: &mut Outcome) {
    let cm = e3d_core::profiles::cm_per_unit(&m.units.length);
    ui.horizontal(|ui| {
        ui.label(tr("Profile table"));
        let fam = e3d_core::profiles::FAMILIES[self.profile_family.min(e3d_core::profiles::FAMILIES.len() - 1)];
        egui::ComboBox::from_id_salt("proffam").width(70.0).selected_text(fam).show_ui(ui, |ui| {
            for (i, f) in e3d_core::profiles::FAMILIES.iter().enumerate() {
                if ui.selectable_value(&mut self.profile_family, i, *f).changed() {
                    self.profile_pick.clear();
                }
            }
        });
        if !e3d_core::profiles::family(fam).any(|p| p.name == self.profile_pick) {
            self.profile_pick = e3d_core::profiles::family(fam).next().map(|p| p.name.clone()).unwrap_or_default();
        }
        egui::ComboBox::from_id_salt("profpick").width(110.0).selected_text(&self.profile_pick).show_ui(ui, |ui| {
            for p in e3d_core::profiles::family(fam) {
                ui.selectable_value(&mut self.profile_pick, p.name.clone(), format!("{}  (A {} cm²)", p.name, p.area));
            }
        });
        if ui.button(tr("Add profile")).on_hover_text(tr("Adds the section of this profile (tables in cm, converted to the model's length unit)")).clicked() {
            if let Some(p) = e3d_core::profiles::exact(&self.profile_pick) {
                if m.sections.iter().any(|s| s.name == p.name) {
                    self.error = tf("a section named {0} already exists", &[&p.name]);
                } else {
                    m.add_section(p.section(cm, false));
                    out.changed = true;
                    self.error.clear();
                }
            }
        }
    });
    ui.horizontal(|ui| {
        if ui.button(tr("New section…")).on_hover_text(tr("Pick a shape, type its dimensions: the area, inertias and moduli come from the formulas")).clicked() {
            let taken: Vec<String> = m.sections.iter().map(|s| s.name.clone()).collect();
            self.section_form.add(&taken);
        }
        ui.label(RichText::new(tr("Sections are made and changed in their form (✎). The first section is the fallback for bars without one.")).weak().small());
    });
    let used: Vec<usize> = (0..m.sections.len()).map(|k| m.bars.iter().filter(|b| b.section == Some(k)).count()).collect();
    let mut delete = None;
    let mut edit = None;
    TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .column(Column::initial(140.0))
        .column(Column::initial(110.0))
        .columns(Column::initial(85.0), 8)
        .column(Column::auto())
        .column(Column::auto())
        .column(Column::auto())
        .column(Column::auto())
        .header(20.0, |mut h| {
            for t in [tr("Name"), tr("Type"), tr("Area"), "Ip", "Iy", "Iz", "Wp", "Wy", "Wz", "a / b", tr("Bars"), "", "", ""] {
                h.col(|ui| {
                    ui.strong(t);
                });
            }
        })
        .body(|body| {
            body.rows(22.0, m.sections.len(), |mut row| {
                let k = row.index();
                let s = &mut m.sections[k];
                row.col(|ui| {
                    ui.label(&s.name);
                });
                row.col(|ui| {
                    ui.label(e3d_core::shapes::of_kind(&s.kind).map_or(s.kind.clone(), |sh| tr(sh.name).to_string()));
                });
                for v in [s.area, s.ip, s.iy, s.iz, s.wp, s.wy, s.wz] {
                    row.col(|ui| {
                        ui.label(format!("{v:.5e}"));
                    });
                }
                row.col(|ui| {
                    ui.label(format!("{} / {}", s.a, s.b));
                });
                row.col(|ui| {
                    ui.label(used[k].to_string());
                });
                row.col(|ui| {
                    // nearest table profile by area and depth (b = depth of a profile; others: the bigger side)
                    let depth = if s.kind == "Perfil" { s.b } else { s.a.max(s.b) };
                    if s.area > 0.0 && depth > 0.0 && ui.small_button("≈").on_hover_text(tr("Replace by the nearest profile of the tables (area and depth)")).clicked() {
                        if let Some(p) = e3d_core::profiles::nearest(s.area * cm * cm, depth * cm) {
                            let keep = s.handle.clone();
                            *s = p.section(cm, false);
                            s.handle = keep;
                            out.changed = true;
                        }
                    }
                });
                row.col(|ui| {
                    if ui.small_button("✎").on_hover_text(tr("Edit in its form")).clicked() {
                        edit = Some(k);
                    }
                });
                row.col(|ui| {
                    if used[k] > 0 {
                        ui.add_enabled(false, egui::Button::new("✖").small()).on_disabled_hover_text(tr("Bars use this section: give them another first"));
                    } else if del_button(ui) {
                        delete = Some(k);
                    }
                });
            });
        });
    if let Some(k) = edit {
        let s = m.sections[k].clone();
        self.section_form.edit(k, &s);
    }
    if let Some(k) = delete {
        m.remove_section(k);
        out.changed = true;
    }
}
}
