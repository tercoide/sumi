//! Editing tabs: project data, nodes, bars, loads, sections, combinations.

use crate::scene::Picked;
use e3d_i18n::{t as tr, tf};
use e3d_core::{BarLoad, MaterialLibrary, Model, NodeLoad, Section, Support, NUM_STATES};
use eframe::egui::{self, Color32, RichText};
use egui_extras::{Column, TableBuilder};

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Project,
    Nodes,
    Bars,
    NodeLoads,
    BarLoads,
    Sections,
    Combinations,
}

const TABS: [(Tab, &str); 7] = [
    (Tab::Project, "Project"),
    (Tab::Nodes, "Nodes"),
    (Tab::Bars, "Bars"),
    (Tab::NodeLoads, "Node loads"),
    (Tab::BarLoads, "Bar loads"),
    (Tab::Sections, "Sections"),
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
    new_nload_node: String,
    new_bload_bar: String,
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
    pub fn ui(&mut self, ui: &mut egui::Ui, m: &mut Model, lib: &MaterialLibrary, state: i32, picked: &mut Option<Picked>) -> Outcome {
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
            Tab::Bars => self.bars(ui, m, lib, picked, scroll_to, &mut out),
            Tab::NodeLoads => self.node_loads(ui, m, state, &mut out),
            Tab::BarLoads => self.bar_loads(ui, m, state, &mut out),
            Tab::Sections => sections(ui, m, &mut out),
            Tab::Combinations => out.changed = combinations(ui, m),
        }
        out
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

    fn bars(&mut self, ui: &mut egui::Ui, m: &mut Model, lib: &MaterialLibrary, picked: &mut Option<Picked>, scroll_to: Option<Picked>, out: &mut Outcome) {
        ui.horizontal(|ui| {
            ui.label(tr("New bar  from node"));
            ui.add(egui::TextEdit::singleline(&mut self.new_bar.0).desired_width(60.0));
            ui.label(tr("to node"));
            ui.add(egui::TextEdit::singleline(&mut self.new_bar.1).desired_width(60.0));
            if ui.button(tr("Add bar")).clicked() {
                let mat = lib.materials.get(1).map(|x| x.name.clone()).unwrap_or_default();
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
                            for mt in &lib.materials {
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
        if !(1..=NUM_STATES as i32).contains(&state) {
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
        if !(1..=NUM_STATES as i32).contains(&state) {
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
        ui.label(tr("Load states"));
        ui.vertical(|ui| {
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

fn sections(ui: &mut egui::Ui, m: &mut Model, out: &mut Outcome) {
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
        .header(20.0, |mut h| {
            for t in [tr("Name"), tr("Type"), tr("Area"), "Ip", "Iy", "Iz", "Wp", "Wy", "Wz", "a / b", tr("Bars"), ""] {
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

fn combinations(ui: &mut egui::Ui, m: &mut Model) -> bool {
    let mut changed = false;
    ui.label(tr("Combination n (state 10 + n) = Σ factor × load state. Rows: combinations; columns: load states."));
    egui::ScrollArea::both().show(ui, |ui| {
        egui::Grid::new("comb").striped(true).show(ui, |ui| {
            ui.label("");
            for name in &m.state_names {
                ui.label(RichText::new(name).small());
            }
            ui.end_row();
            for (a, row) in m.combinations.iter_mut().enumerate() {
                ui.label(tf("{0} (state {1})", &[&(a + 1), &(a + 11)]));
                for f in row.iter_mut() {
                    changed |= ui.add(egui::DragValue::new(f).speed(0.01).max_decimals(4)).changed();
                }
                ui.end_row();
            }
        });
    });
    changed
}
