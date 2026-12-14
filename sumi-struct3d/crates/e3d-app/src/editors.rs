//! Editing tabs: project data, nodes, bars, loads, sections, combinations.

use crate::scene::Picked;
use e3d_i18n::{t as tr, tf};
use e3d_core::units::UnitFactors;
use e3d_core::{BarLoad, Material, MaterialLibrary, Model, NodeLoad, Section, Support, NUM_STATES};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};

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
    new_node: [f64; 3],
    new_bar: (String, String),
    /// plate being added: corner handles (the 4th may stay empty: a triangle), thickness
    new_plate: ([String; 4], f64),
    new_nload_node: String,
    new_bload_bar: String,
    /// "Add from library": the template picked
    new_material: String,
    /// Sections tab: profile family and the profile picked from its table
    profile_family: usize,
    profile_pick: String,
    error: String,
    last_picked: Option<Picked>,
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
        let scroll_to = if *picked != self.last_picked { *picked } else { None };
        self.last_picked = *picked;
        let mut out = Outcome::default();
        match tab {
            Tab::Project => out.changed = project(ui, m),
            Tab::Nodes => self.nodes(ui, m, picked, scroll_to, &mut out),
            Tab::Bars => self.bars(ui, m, mats, picked, scroll_to, &mut out),
            Tab::Plates => self.plates(ui, m, mats, state, &mut out),
            Tab::NodeLoads => self.node_loads(ui, m, state, &mut out),
            Tab::BarLoads => self.bar_loads(ui, m, state, &mut out),
            Tab::Sections => self.sections(ui, m, &mut out),
            Tab::Materials => self.materials(ui, m, mats, templates, &mut out),
            Tab::Combinations => out.changed = combinations(ui, m),
        }
        out
    }

    /// Plates (shell elements): corners, thickness, material, and the pressure of the current load state.
    fn plates(&mut self, ui: &mut egui::Ui, m: &mut Model, mats: &[Material], state: i32, out: &mut Outcome) {
        ui.horizontal(|ui| {
            ui.label(tr("New plate, nodes"));
            for (k, h) in self.new_plate.0.iter_mut().enumerate() {
                let hint = if k == 3 { tr("(empty: triangle)") } else { "" };
                ui.add(egui::TextEdit::singleline(h).desired_width(50.0).hint_text(hint));
            }
            ui.label(tr("Thickness"));
            num(ui, &mut self.new_plate.1);
            if ui.button(tr("Add plate")).clicked() {
                let hs: Vec<&str> = self.new_plate.0.iter().map(|h| h.trim()).filter(|h| !h.is_empty()).collect();
                let material = mats.first().map(|x| x.name.clone()).unwrap_or_default();
                match m.add_plate(&hs, self.new_plate.1, &material) {
                    Ok(_) => {
                        out.changed = true;
                        out.structural = true;
                        self.error.clear();
                    }
                    Err(e) => self.error = e.to_string(),
                }
            }
        });
        if !m.plates.is_empty() {
            ui.label(tr("Plates need a space frame (type 4). The pressure is in global axes, force per area, for the current load state."));
        }
        let mut delete = None;
        let st = state;
        let n_cases = m.n_cases();
        TableBuilder::new(ui)
            .striped(true)
            .column(Column::auto())
            .columns(Column::initial(60.0), 4)
            .column(Column::initial(70.0))
            .column(Column::initial(130.0))
            .columns(Column::auto(), 3)
            .column(Column::auto())
            .header(20.0, |mut h| {
                for t in [tr("Plate"), "N1", "N2", "N3", "N4", &tr("Thickness"), &tr("Material"), "qx", "qy", "qz", ""] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(22.0, m.plates.len(), |mut row| {
                    let i = row.index();
                    let p = &mut m.plates[i];
                    row.col(|ui| {
                        ui.label(&p.handle);
                    });
                    for k in 0..4 {
                        row.col(|ui| {
                            // corners are references: shown, not typed (a wrong handle would break the plate)
                            ui.label(&p.nodes[k]);
                        });
                    }
                    row.col(|ui| out.changed |= num(ui, &mut p.thickness));
                    row.col(|ui| {
                        egui::ComboBox::from_id_salt(("plmat", i)).selected_text(&p.material).show_ui(ui, |ui| {
                            for x in mats {
                                if ui.selectable_value(&mut p.material, x.name.clone(), &x.name).changed() {
                                    out.changed = true;
                                }
                            }
                        });
                    });
                    // the pressure of the current state: the sum of its loads, edited as one
                    let mut q = [0.0f64; 3];
                    for c in p.loads.iter().filter(|c| c.state == st) {
                        q[0] += c.qx;
                        q[1] += c.qy;
                        q[2] += c.qz;
                    }
                    let before = q;
                    for v in q.iter_mut() {
                        row.col(|ui| {
                            num(ui, v);
                        });
                    }
                    if q != before && (1..=n_cases as i32).contains(&st) {
                        p.loads.retain(|c| c.state != st);
                        if q != [0.0; 3] {
                            p.loads.push(e3d_core::PlateLoad { qx: q[0], qy: q[1], qz: q[2], state: st });
                        }
                        out.changed = true;
                    }
                    row.col(|ui| {
                        if del_button(ui) {
                            delete = Some(i);
                        }
                    });
                });
            });
        if let Some(i) = delete {
            m.remove_plate(i);
            out.changed = true;
            out.structural = true;
        }
    }

    fn nodes(&mut self, ui: &mut egui::Ui, m: &mut Model, picked: &mut Option<Picked>, scroll_to: Option<Picked>, out: &mut Outcome) {
        ui.horizontal(|ui| {
            ui.label(tr("New node  x"));
            num(ui, &mut self.new_node[0]);
            ui.label("y");
            num(ui, &mut self.new_node[1]);
            ui.label("z");
            num(ui, &mut self.new_node[2]);
            if ui.button(tr("Add node")).clicked() {
                let [x, y, z] = self.new_node;
                if let Some(i) = m.find_node_at(x, y, z, 1e-5) {
                    self.error = tf("node {0} is already at that position", &[&m.nodes[i].handle]);
                } else {
                    m.add_node(x, y, z);
                    *picked = Some(Picked::Node(m.nodes.len() - 1));
                    out.changed = true;
                    out.structural = true;
                    self.error.clear();
                }
            }
            if ui.button(tr("Remove loose nodes")).on_hover_text(tr("Nodes no bar uses (e3d.PurgarNudos)")).clicked() {
                let n = m.purge_loose_nodes();
                self.error = tf("{0} loose nodes removed", &[&n]);
                if n > 0 {
                    out.changed = true;
                    out.structural = true;
                }
            }
        });
        let mut delete = None;
        let mut table = TableBuilder::new(ui).striped(true).resizable(true).sense(egui::Sense::click()).column(Column::auto()).columns(Column::initial(90.0), 3).columns(Column::auto(), 7);
        if let Some(Picked::Node(i)) = scroll_to {
            table = table.scroll_to_row(i, Some(egui::Align::Center));
        }
        table
            .header(20.0, |mut h| {
                for t in [tr("Node"), "X", "Y", "Z", "rx", "ry", "rz", "rmx", "rmy", "rmz", ""] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(22.0, m.nodes.len(), |mut row| {
                    let i = row.index();
                    row.set_selected(*picked == Some(Picked::Node(i)));
                    let n = &mut m.nodes[i];
                    row.col(|ui| {
                        ui.label(&n.handle);
                    });
                    for v in [&mut n.x, &mut n.y, &mut n.z] {
                        row.col(|ui| out.changed |= num(ui, v));
                    }
                    let mut s = n.support.unwrap_or_default();
                    let mut sc = false;
                    for r in [&mut s.rx, &mut s.ry, &mut s.rz, &mut s.rmx, &mut s.rmy, &mut s.rmz] {
                        row.col(|ui| {
                            let mut b = *r != 0;
                            if ui.checkbox(&mut b, "").changed() {
                                *r = i32::from(b);
                                sc = true;
                            }
                        });
                    }
                    if sc {
                        n.support = if s == Support::default() { None } else { Some(s) };
                        out.changed = true;
                    }
                    row.col(|ui| {
                        if del_button(ui) {
                            delete = Some(i);
                        }
                    });
                    if row.response().clicked() {
                        *picked = Some(Picked::Node(i));
                    }
                });
            });
        if let Some(i) = delete {
            let bars = m.remove_node(i);
            self.error = if bars.is_empty() { String::new() } else { tf("removed with its bars: {0}", &[&bars.join(", ")]) };
            *picked = None;
            out.changed = true;
            out.structural = true;
        }
    }

    fn bars(&mut self, ui: &mut egui::Ui, m: &mut Model, mats: &[Material], picked: &mut Option<Picked>, scroll_to: Option<Picked>, out: &mut Outcome) {
        ui.horizontal(|ui| {
            ui.label(tr("New bar  from node"));
            ui.add(egui::TextEdit::singleline(&mut self.new_bar.0).desired_width(60.0));
            ui.label(tr("to node"));
            ui.add(egui::TextEdit::singleline(&mut self.new_bar.1).desired_width(60.0));
            if ui.button(tr("Add bar")).clicked() {
                let mat = mats.first().map(|x| x.name.clone()).unwrap_or_default();
                match m.add_bar(self.new_bar.0.trim(), self.new_bar.1.trim(), &mat, None) {
                    Ok(_) => {
                        *picked = Some(Picked::Bar(m.bars.len() - 1));
                        out.changed = true;
                        out.structural = true;
                        self.error.clear();
                    }
                    Err(e) => self.error = e.to_string(),
                }
            }
        });
        let section_names: Vec<String> = m.sections.iter().map(|s| s.name.clone()).collect();
        let mut delete = None;
        let mut table = TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .column(Column::auto())
            .columns(Column::initial(60.0), 2)
            .column(Column::initial(130.0))
            .column(Column::initial(130.0))
            .column(Column::initial(150.0))
            .column(Column::auto())
            .column(Column::auto());
        if let Some(Picked::Bar(i)) = scroll_to {
            table = table.scroll_to_row(i, Some(egui::Align::Center));
        }
        // lengths need node positions: compute before borrowing bars mutably
        let lengths: Vec<Option<f64>> = m.bars.iter().map(|b| m.bar_length(b)).collect();
        let exists: Vec<(bool, bool)> = m.bars.iter().map(|b| (m.node(&b.ni).is_some(), m.node(&b.nf).is_some())).collect();
        table
            .header(20.0, |mut h| {
                for t in [tr("Bar"), tr("Start"), tr("End"), tr("Material"), tr("Section"), tr("Ends"), tr("Length"), ""] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(24.0, m.bars.len(), |mut row| {
                    let i = row.index();
                    row.set_selected(*picked == Some(Picked::Bar(i)));
                    let b = &mut m.bars[i];
                    row.col(|ui| {
                        ui.label(&b.handle);
                    });
                    for (h, ok) in [(&mut b.ni, exists[i].0), (&mut b.nf, exists[i].1)] {
                        row.col(|ui| {
                            let te = egui::TextEdit::singleline(h).desired_width(55.0).text_color_opt((!ok).then_some(Color32::LIGHT_RED));
                            out.changed |= ui.add(te).changed();
                        });
                    }
                    row.col(|ui| {
                        egui::ComboBox::from_id_salt(("mat", i)).selected_text(&b.material).width(120.0).show_ui(ui, |ui| {
                            for mt in mats {
                                out.changed |= ui.selectable_value(&mut b.material, mt.name.clone(), &mt.name).changed();
                            }
                        });
                    });
                    row.col(|ui| {
                        let cur = b.section.and_then(|s| section_names.get(s)).map(String::as_str).unwrap_or("-");
                        egui::ComboBox::from_id_salt(("sec", i)).selected_text(cur).width(120.0).show_ui(ui, |ui| {
                            for (k, name) in section_names.iter().enumerate() {
                                out.changed |= ui.selectable_value(&mut b.section, Some(k), name).changed();
                            }
                        });
                    });
                    row.col(|ui| {
                        egui::ComboBox::from_id_salt(("rel", i)).selected_text(release_label(b.releases)).width(140.0).show_ui(ui, |ui| {
                            for r in 0..=4 {
                                out.changed |= ui.selectable_value(&mut b.releases, r, release_label(r)).changed();
                            }
                        });
                    });
                    row.col(|ui| {
                        ui.label(lengths[i].map(|l| format!("{l:.4}")).unwrap_or_else(|| "-".into()));
                    });
                    row.col(|ui| {
                        if del_button(ui) {
                            delete = Some(i);
                        }
                    });
                    if row.response().clicked() {
                        *picked = Some(Picked::Bar(i));
                    }
                });
            });
        if let Some(i) = delete {
            m.remove_bar(i);
            *picked = None;
            out.changed = true;
            out.structural = true;
        }
    }

    fn node_loads(&mut self, ui: &mut egui::Ui, m: &mut Model, state: i32, out: &mut Outcome) {
        if !(1..=m.n_cases() as i32).contains(&state) {
            ui.label(tr("Combinations are built from the load states: edit their factors in the Combinations tab."));
            return;
        }
        ui.horizontal(|ui| {
            ui.label(tf("State {0}: new load on node", &[&state]));
            ui.add(egui::TextEdit::singleline(&mut self.new_nload_node).desired_width(60.0));
            if ui.button(tr("Add load")).clicked() {
                match m.node_index(self.new_nload_node.trim()) {
                    Some(i) => {
                        m.nodes[i].loads.push(NodeLoad { state, ..Default::default() });
                        out.changed = true;
                        self.error.clear();
                    }
                    None => self.error = tf("node '{0}' does not exist", &[&self.new_nload_node.trim()]),
                }
            }
        });
        let rows: Vec<(usize, usize)> = m.nodes.iter().enumerate().flat_map(|(i, n)| n.loads.iter().enumerate().filter(|(_, c)| c.state == state).map(move |(k, _)| (i, k))).collect();
        let mut delete = None;
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .column(Column::auto())
            .columns(Column::initial(90.0), 6)
            .column(Column::auto())
            .header(20.0, |mut h| {
                for t in [tr("Node"), "Fx", "Fy", "Fz", "Mx", "My", "Mz", ""] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(22.0, rows.len(), |mut row| {
                    let (i, k) = rows[row.index()];
                    let n = &mut m.nodes[i];
                    row.col(|ui| {
                        ui.label(&n.handle);
                    });
                    let c = &mut n.loads[k];
                    for v in [&mut c.fx, &mut c.fy, &mut c.fz, &mut c.mx, &mut c.my, &mut c.mz] {
                        row.col(|ui| out.changed |= num(ui, v));
                    }
                    row.col(|ui| {
                        if del_button(ui) {
                            delete = Some((i, k));
                        }
                    });
                });
            });
        if let Some((i, k)) = delete {
            m.nodes[i].loads.remove(k);
            out.changed = true;
        }
    }

    fn bar_loads(&mut self, ui: &mut egui::Ui, m: &mut Model, state: i32, out: &mut Outcome) {
        if !(1..=m.n_cases() as i32).contains(&state) {
            ui.label(tr("Combinations are built from the load states: edit their factors in the Combinations tab."));
            return;
        }
        ui.horizontal(|ui| {
            ui.label(tf("State {0}: new load on bar", &[&state]));
            ui.add(egui::TextEdit::singleline(&mut self.new_bload_bar).desired_width(60.0));
            if ui.button(tr("Add load")).clicked() {
                match m.bars.iter().position(|b| b.handle == self.new_bload_bar.trim()) {
                    Some(i) => {
                        m.bars[i].loads.push(BarLoad { kind: 2, state, ..Default::default() });
                        out.changed = true;
                        self.error.clear();
                    }
                    None => self.error = tf("bar '{0}' does not exist", &[&self.new_bload_bar.trim()]),
                }
            }
            ui.label(RichText::new(tr("local axes unless the type says global · point: a = distance · partial: a = start, b = length · temperature: px top, py bottom, a height, b coefficient")).weak().small());
        });
        let rows: Vec<(usize, usize)> = m.bars.iter().enumerate().flat_map(|(i, b)| b.loads.iter().enumerate().filter(|(_, c)| c.state == state).map(move |(k, _)| (i, k))).collect();
        let mut delete = None;
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .column(Column::auto())
            .column(Column::initial(170.0))
            .columns(Column::initial(80.0), 6)
            .column(Column::auto())
            .header(20.0, |mut h| {
                for t in [tr("Bar"), tr("Type"), "Px", "Py", "Pz", "a", "b", "c", ""] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(24.0, rows.len(), |mut row| {
                    let (i, k) = rows[row.index()];
                    let b = &mut m.bars[i];
                    row.col(|ui| {
                        ui.label(&b.handle);
                    });
                    let c = &mut b.loads[k];
                    row.col(|ui| {
                        egui::ComboBox::from_id_salt(("bl", i, k)).selected_text(load_type_label(c.kind)).width(160.0).show_ui(ui, |ui| {
                            for t in LOAD_TYPES {
                                out.changed |= ui.selectable_value(&mut c.kind, t, load_type_label(t)).changed();
                            }
                        });
                    });
                    for v in [&mut c.px, &mut c.py, &mut c.pz, &mut c.a, &mut c.b, &mut c.c] {
                        row.col(|ui| out.changed |= num(ui, v));
                    }
                    row.col(|ui| {
                        if del_button(ui) {
                            delete = Some((i, k));
                        }
                    });
                });
            });
        if let Some((i, k)) = delete {
            m.bars[i].loads.remove(k);
            out.changed = true;
        }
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
    /// The project's materials. Values are shown in the project's units (E, G, fy: force/length²;
    /// density: force/length³) and kept in library units (kilo/cm², kg/m³).
    fn materials(&mut self, ui: &mut egui::Ui, m: &mut Model, mats: &mut Vec<Material>, templates: &MaterialLibrary, out: &mut Outcome) {
        let uf = UnitFactors::from_units(&m.units);
        let (len, force) = (m.units.length.clone(), m.units.force.clone());
        let used: Vec<usize> = mats
            .iter()
            .map(|x| {
                m.bars.iter().filter(|b| b.material == x.name).count()
                    + m.plates.iter().filter(|p| p.material == x.name).count()
                    + m.slabs.iter().filter(|l| l.material == x.name).count()
                    + m.walls.iter().filter(|w| w.material == x.name).count()
            })
            .collect();
        ui.horizontal(|ui| {
            // from the library: the templates this project does not have yet
            let missing: Vec<&Material> = templates.materials.iter().filter(|t| !t.name.starts_with('<') && !mats.iter().any(|x| x.name == t.name)).collect();
            if self.new_material.is_empty() || !missing.iter().any(|t| t.name == self.new_material) {
                self.new_material = missing.first().map(|t| t.name.clone()).unwrap_or_default();
            }
            ui.label(tr("From the library"));
            egui::ComboBox::from_id_salt("tmpl").selected_text(&self.new_material).width(160.0).show_ui(ui, |ui| {
                for t in &missing {
                    ui.selectable_value(&mut self.new_material, t.name.clone(), &t.name);
                }
            });
            if ui.add_enabled(!missing.is_empty(), egui::Button::new(tr("Add"))).clicked() {
                if let Some(t) = missing.iter().find(|t| t.name == self.new_material) {
                    mats.push(Material { handle: mats.len().to_string(), ..(*t).clone() });
                    out.changed = true;
                }
            }
            ui.separator();
            if ui.button(tr("New material")).clicked() {
                let mut n = mats.len() + 1;
                while mats.iter().any(|x| x.name == format!("Material{n}")) {
                    n += 1;
                }
                mats.push(Material { handle: mats.len().to_string(), name: format!("Material{n}"), e: 1.0, g: 1.0, yield_stress: 1.0, density: 1.0 });
                out.changed = true;
            }
        });
        ui.label(RichText::new(tr("These materials belong to the project and are saved in it (.struc3d-proj); a .ce5 keeps only their names.")).weak().small());
        let heads = [
            tr("Name").to_string(),
            format!("E [{force}/{len}²]"),
            format!("G [{force}/{len}²]"),
            format!("fy [{force}/{len}²]"),
            format!("{} [{force}/{len}³]", tr("Density")),
            tr("Used by").to_string(),
            String::new(),
        ];
        let mut delete = None;
        let mut renames: Vec<(String, String)> = Vec::new();
        let names: Vec<String> = mats.iter().map(|x| x.name.clone()).collect();
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .column(Column::initial(160.0))
            .columns(Column::initial(110.0), 4)
            .column(Column::auto())
            .column(Column::auto())
            .header(20.0, |mut h| {
                for t in &heads {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(22.0, mats.len(), |mut row| {
                    let k = row.index();
                    let mt = &mut mats[k];
                    row.col(|ui| {
                        let old = mt.name.clone();
                        if ui.add(egui::TextEdit::singleline(&mut mt.name).desired_width(150.0)).changed() {
                            let dup = names.iter().enumerate().any(|(i, n)| i != k && *n == mt.name);
                            if mt.name.is_empty() || dup {
                                mt.name = old; // names identify the material: no empty or repeated ones
                            } else {
                                renames.push((old, mt.name.clone()));
                                out.changed = true;
                            }
                        }
                    });
                    let (f_eg, f_den) = (uf.factor_eg, uf.factor_den);
                    for (v, f) in [(&mut mt.e, f_eg), (&mut mt.g, f_eg), (&mut mt.yield_stress, f_eg), (&mut mt.density, f_den)] {
                        row.col(|ui| {
                            let mut shown = *v * f;
                            if num_scaled(ui, &mut shown) && f != 0.0 {
                                *v = shown / f;
                                out.changed = true;
                            }
                        });
                    }
                    row.col(|ui| {
                        ui.label(used[k].to_string());
                    });
                    row.col(|ui| {
                        if ui.add_enabled(used[k] == 0, egui::Button::new("✖").small()).on_hover_text(if used[k] == 0 { tr("Delete") } else { tr("In use: change those elements first") }).clicked() {
                            delete = Some(k);
                        }
                    });
                });
            });
        // a renamed material keeps its users
        for (old, new) in renames {
            for b in m.bars.iter_mut().filter(|b| b.material == old) {
                b.material = new.clone();
            }
            for p in m.plates.iter_mut().filter(|p| p.material == old) {
                p.material = new.clone();
            }
            for l in m.slabs.iter_mut().filter(|l| l.material == old) {
                l.material = new.clone();
            }
            for w in m.walls.iter_mut().filter(|w| w.material == old) {
                w.material = new.clone();
            }
        }
        if let Some(k) = delete {
            mats.remove(k);
            out.changed = true;
        }
    }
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
        if ui.button(tr("Add section")).clicked() {
            let n = m.sections.len();
            m.add_section(Section { name: format!("S{n}"), kind: "G-Rectangular".into(), area: 1.0, ip: 1.0, iy: 1.0, iz: 1.0, ..Default::default() });
            out.changed = true;
        }
        ui.label(RichText::new(tr("The first section is the fallback for bars without one.")).weak().small());
    });
    let used: Vec<usize> = (0..m.sections.len()).map(|k| m.bars.iter().filter(|b| b.section == Some(k)).count()).collect();
    let mut delete = None;
    TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .column(Column::initial(140.0))
        .column(Column::initial(110.0))
        .columns(Column::initial(85.0), 8)
        .column(Column::auto())
        .column(Column::auto())
        .column(Column::auto())
        .header(20.0, |mut h| {
            for t in [tr("Name"), tr("Type"), tr("Area"), "Ip", "Iy", "Iz", "Wp", "Wy", "Wz", "a / b", tr("Bars"), "", ""] {
                h.col(|ui| {
                    ui.strong(t);
                });
            }
        })
        .body(|body| {
            body.rows(22.0, m.sections.len(), |mut row| {
                let k = row.index();
                let s = &mut m.sections[k];
                row.col(|ui| out.changed |= ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(130.0)).changed());
                row.col(|ui| out.changed |= ui.add(egui::TextEdit::singleline(&mut s.kind).desired_width(100.0)).changed());
                for v in [&mut s.area, &mut s.ip, &mut s.iy, &mut s.iz, &mut s.wp, &mut s.wy, &mut s.wz] {
                    row.col(|ui| out.changed |= num(ui, v));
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
                    if m.sections.len() > 1 && del_button(ui) {
                        delete = Some(k);
                    }
                });
            });
        });
    if let Some(k) = delete {
        m.remove_section(k);
        out.changed = true;
    }
}
}

fn combinations(ui: &mut egui::Ui, m: &mut Model) -> bool {
    let mut changed = false;
    ui.label(tf("Combination n (state {0} + n) = Σ factor × load state. Rows: combinations; columns: load states.", &[&m.n_cases()]));
    let ncase = m.n_cases();
    egui::ScrollArea::both().show(ui, |ui| {
        egui::Grid::new("comb").striped(true).show(ui, |ui| {
            ui.label("");
            for name in &m.state_names {
                ui.label(RichText::new(name).small());
            }
            ui.end_row();
            for (a, row) in m.combinations.iter_mut().enumerate() {
                ui.label(tf("{0} (state {1})", &[&(a + 1), &(a + ncase + 1)]));
                for f in row.iter_mut() {
                    changed |= ui.add(egui::DragValue::new(f).speed(0.01).max_decimals(4)).changed();
                }
                ui.end_row();
            }
        });
    });
    changed
}
