//! The data tabs (`fWalls`, `fSlabs`, `fRooms`, `fElec`, `fPlumb`, `fSections`, `fMaterials`), something like
//! Gambas' and read only for now: each a table of the design's elements, the same columns; a double click on a
//! row selects that element and shows it in its plan.

use egui::{RichText, Vec2};
use egui_extras::{Column, TableBuilder};
use glam::DVec3;
use sumi_file::ElementData;
use sumi_i18n::t;

use super::{App, View};

/// A table: its rows, each with the entity it is (if any) and its cells.
struct Table {
    headers: Vec<&'static str>,
    rows: Vec<(Option<usize>, Vec<String>)>,
}

fn or<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.is_empty() { b } else { a }
}

fn n2(v: f64) -> String {
    format!("{v:.2}")
}

fn blank(v: f64) -> String {
    if v == 0.0 { String::new() } else { n2(v) }
}

impl App {
    /// The tab's page; false if this tab has none here.
    pub(super) fn data_tab(&mut self, ui: &mut egui::Ui, name: &str) -> bool {
        let Some(d) = &self.doc else { return false };
        let tables: Vec<(&str, Table)> = match name {
            "Walls" => vec![("The walls of this building. Double click one to edit it.", self.walls_table())],
            "Slabs" => vec![
                ("The slabs of this building. Double click one to see it in the model.", self.slabs_table()),
                ("Floor types: what goes on top of a slab and under it.", floor_types_table(d)),
            ],
            "Rooms" => vec![("The rooms: what each one holds.", rooms_table(d))],
            "Electrical" => {
                let (boxes, conduits) = elec_tables(self, false);
                vec![
                    ("Boxes: outlets, switches, light outlets, distribution boxes and boards. Double click one to see it in the model.", boxes),
                    ("Conduits, with what each one needs. Limits are typical values: check them against your code.", conduits),
                ]
            }
            "Low currents" => {
                let (boxes, conduits) = elec_tables(self, true);
                vec![("Devices of the low-current systems.", boxes), ("Their conduits.", conduits)]
            }
            "Plumbing" => {
                let (fix, ducts, pipes) = plumb_tables(self);
                vec![
                    ("Fixtures and equipment. Double click one to see it in the model.", fix),
                    ("Ducts: the vertical shafts the pipes of every storey go through.", ducts),
                    ("Pipes", pipes),
                ]
            }
            "Sections" => vec![("The sections of the columns and beams.", sections_table(d))],
            "Materials" => vec![
                ("Materials", materials_table(d)),
                ("Coats: the layers applied on faces.", coats_table(d)),
            ],
            _ => return false,
        };
        let n = tables.len();
        let each = ((ui.available_height() - 40.0 * n as f32) / n as f32).max(120.0);
        let mut show: Option<usize> = None;
        for (k, (title, table)) in tables.into_iter().enumerate() {
            ui.label(RichText::new(t(title)).strong());
            ui.push_id(k, |ui| {
                ui.allocate_ui(Vec2::new(ui.available_width(), each), |ui| {
                    if let Some(i) = self.table(ui, &table) {
                        show = Some(i);
                    }
                });
            });
            ui.add_space(6.0);
        }
        if let Some(i) = show {
            // a wall opens its editor (fWalls), the rest are shown in the model
            let wall = self.doc.as_ref().and_then(|d| d.entities().get(i)).is_some_and(|e| e.entity == "WALL");
            if wall {
                self.edit_wall(i);
            } else {
                self.show_in_model(i);
            }
        }
        true
    }

    /// A table; the entity of the row double clicked, if any.
    fn table(&self, ui: &mut egui::Ui, table: &Table) -> Option<usize> {
        let mut hit = None;
        let cols = table.headers.len();
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .auto_shrink([false, false])
            .sense(egui::Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .columns(Column::initial(95.0).at_least(40.0).clip(true), cols.saturating_sub(1))
            .column(Column::remainder().at_least(80.0).clip(true))
            .header(22.0, |mut h| {
                for c in &table.headers {
                    h.col(|ui| {
                        ui.strong(t(c));
                    });
                }
            })
            .body(|body| {
                body.rows(20.0, table.rows.len(), |mut row| {
                    let (e, cells) = &table.rows[row.index()];
                    row.set_selected(e.is_some_and(|e| self.selection.contains(&e)));
                    for c in cells {
                        row.col(|ui| {
                            ui.add(egui::Label::new(c).truncate().selectable(false));
                        });
                    }
                    if row.response().double_clicked() {
                        hit = *e;
                    }
                });
            });
        hit
    }

    /// Selects an entity and goes to it: its plan if it has one, else the 3D, looking at it.
    fn show_in_model(&mut self, i: usize) {
        self.main_tab = 0;
        self.selection = vec![i];
        self.selection_dirty = true;
        let Some(d) = &self.doc else { return };
        let Some(it) = d.by_entity.get(i).copied().flatten().map(|k| &d.items[k]) else { return };
        let (c, size) = ((it.lo + it.hi) / 2.0, (it.hi - it.lo).length().max(2.0));
        match it.level {
            Some(l) => {
                self.set_view(View::Plan(l));
                let p = self.plans.entry(l).or_default();
                p.center = DVec3::new(c.x, p.center.y, c.z);
                p.half = (size * 3.0).max(4.0);
                self.needs_fit = false;
            }
            None => {
                self.set_view(View::Model);
                self.orbit.target = c;
                self.orbit.distance = size * 4.0;
            }
        }
    }

    fn level_of(&self, i: usize) -> String {
        let Some(d) = &self.doc else { return String::new() };
        d.by_entity
            .get(i)
            .copied()
            .flatten()
            .and_then(|k| d.items[k].level)
            .and_then(|l| d.levels.get(l))
            .map(|l| l.name.clone())
            .unwrap_or_default()
    }

    fn walls_table(&self) -> Table {
        let d = self.doc.as_ref().unwrap();
        let p = &d.project;
        let ents = d.entities();
        let ctx = sumi_geom::Ctx::with_entities(p, ents);
        let mut rows = Vec::new();
        for (i, e) in ents.iter().enumerate() {
            // the copies of a repeated floor are not listed (fWalls)
            if e.is_copy() {
                continue;
            }
            let Some(ElementData::Wall(w)) = e.element() else { continue };
            let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
            if pts.len() < 2 {
                continue;
            }
            let a = sumi_geom::walls::analyze(&ctx, &e.id, pts[0], pts[1], &w);
            let len = DVec3::new(pts[1].x - pts[0].x, 0.0, pts[1].z - pts[0].z).length();
            let height = a.pieces.iter().map(|p| p.2).fold(0.0, f64::max);
            let width = sumi_geom::walls::type_thickness(&ctx, &w.type_name).map(|(c, x, y)| c + x + y).unwrap_or(0.0);
            let openings: Vec<(f64, f64, f64, f64)> = w
                .openings
                .split('|')
                .filter(|s| !s.is_empty() && *s != "none")
                .filter_map(|o| {
                    let f: Vec<&str> = o.split(';').collect();
                    let ty = p.opening_types.iter().find(|x| x.get("Name").and_then(|v| v.as_str()) == f.first().copied())?;
                    let g = |k: &str| ty.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let from: f64 = f.get(1)?.parse().ok()?;
                    let sill = f.get(2).and_then(|x| x.parse().ok()).unwrap_or(g("Sill"));
                    Some((from, from + g("Width"), sill, sill + g("Height")))
                })
                .collect();
            let net = sumi_geom::walls::Grid::build(&a.pieces, &openings, 0.0).area();
            let outside = match w.exterior.as_str() {
                "A" => "A",
                "B" => "B",
                _ => "",
            };
            rows.push((
                Some(i),
                vec![
                    e.id.clone(),
                    self.level_of(i),
                    w.type_name.clone(),
                    n2(len),
                    n2(height),
                    format!("{width:.3}"),
                    n2(net),
                    openings.len().to_string(),
                    outside.into(),
                    String::new(),
                ],
            ));
        }
        Table {
            headers: vec!["Wall", "Level", "Type", "Length", "Height", "Width", "Net m2", "Openings", "Outside", "Problems"],
            rows,
        }
    }

    fn slabs_table(&self) -> Table {
        let d = self.doc.as_ref().unwrap();
        let mut rows = Vec::new();
        for (i, e) in d.entities().iter().enumerate() {
            if e.is_copy() {
                continue;
            }
            let Some(ElementData::Slab(s)) = e.element() else { continue };
            let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
            if q.len() < 4 {
                continue;
            }
            let area = ((q[1] - q[0]).cross(q[2] - q[0]).length() + (q[2] - q[0]).cross(q[3] - q[0]).length()) / 2.0;
            rows.push((
                Some(i),
                vec![
                    e.id.clone(),
                    self.level_of(i),
                    s.floor_type.clone(),
                    n2(area),
                    format!("{:.3}", s.thickness),
                    String::new(),
                    n2(s.g),
                    n2(s.p),
                    s.destination.clone(),
                ],
            ));
        }
        Table {
            headers: vec!["Slab", "Level", "Floor type", "Area m2", "Slab (m)", "Total (m)", "g (kN/m2)", "p (kN/m2)", "Destination"],
            rows,
        }
    }
}

fn floor_types_table(d: &crate::doc::Doc) -> Table {
    let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Table {
        headers: vec!["Type", "Finish on top", "Finish below"],
        rows: d.project.floor_types.iter().map(|f| (None, vec![s(f, "Name"), s(f, "FinishTop"), s(f, "FinishBottom")])).collect(),
    }
}

fn rooms_table(d: &crate::doc::Doc) -> Table {
    Table {
        headers: vec!["Room", "Use", "Apartment", "Entities"],
        rows: d
            .project
            .rooms
            .iter()
            .map(|r| (None, vec![r.name.clone(), t(&r.usage).to_string(), r.area.clone(), r.members.len().to_string()]))
            .collect(),
    }
}

/// Boxes and conduits of power (or of the low-current systems).
fn elec_tables(app: &App, low: bool) -> (Table, Table) {
    let d = app.doc.as_ref().unwrap();
    let ents = d.entities();
    let is_low = |sys: &str| !sys.is_empty() && sys != "power";
    let label_of = |id: &str| -> String {
        match ents.iter().find(|e| e.id == id).and_then(|e| e.element()) {
            Some(ElementData::ElecBox(b)) if !b.label.is_empty() => format!("{} ({id})", b.label),
            _ => id.to_string(),
        }
    };
    let mut boxes = Vec::new();
    let mut conduits = Vec::new();
    for (i, e) in ents.iter().enumerate() {
        if e.is_copy() {
            continue;
        }
        match e.element() {
            Some(ElementData::ElecBox(b)) if is_low(&b.system) == low => boxes.push((
                Some(i),
                vec![
                    e.id.clone(),
                    t(or(kind_title(&b.kind, &b.system), &b.kind)).to_string(),
                    b.label.clone(),
                    b.area.clone(),
                    app.level_of(i),
                    b.host.clone(),
                    b.side.clone(),
                    blank(b.along),
                    blank(b.height),
                    b.problem.clone(),
                    b.device.clone(),
                    blank(b.power),
                ],
            )),
            Some(ElementData::Conduit(c)) if is_low(&c.system) == low && !matches!(c.system.as_str(), "refrigerant" | "condensate" | "heating") => conduits.push((
                Some(i),
                vec![
                    e.id.clone(),
                    label_of(&c.from_id),
                    label_of(&c.to_id),
                    c.tube.clone(),
                    format!("{}", c.diameter),
                    n2(c.length),
                    c.curves.to_string(),
                    c.connectors.to_string(),
                    c.couplings.to_string(),
                    if c.auto != 0 { t("automatic").to_string() } else { t("by points").to_string() },
                    c.problem.clone(),
                ],
            )),
            _ => {}
        }
    }
    (
        Table {
            headers: vec!["Box", "Kind", "Label", "Apartment", "Level", "On", "Side", "Along", "Height", "Problem", "Device", "W"],
            rows: boxes,
        },
        Table {
            headers: vec!["Conduit", "From", "To", "Tube", "Diameter", "Length", "Curves", "Connectors", "Couplings", "Path", "Problem"],
            rows: conduits,
        },
    )
}

fn plumb_tables(app: &App) -> (Table, Table, Table) {
    let d = app.doc.as_ref().unwrap();
    let ents = d.entities();
    let names: std::collections::HashMap<&str, String> = ents
        .iter()
        .filter_map(|e| match e.element() {
            Some(ElementData::PlumbFix(f)) => Some((e.id.as_str(), format!("{} {}", t(or(kind_title(&f.kind, ""), &f.kind)), e.id))),
            Some(ElementData::Duct(_)) => Some((e.id.as_str(), format!("{} {}", t("Duct"), e.id))),
            _ => None,
        })
        .collect();
    let (mut fix, mut ducts, mut pipes) = (Vec::new(), Vec::new(), Vec::new());
    for (i, e) in ents.iter().enumerate() {
        if e.is_copy() {
            continue;
        }
        let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
        match e.element() {
            Some(ElementData::PlumbFix(f)) => fix.push((
                Some(i),
                vec![
                    e.id.clone(),
                    t(or(kind_title(&f.kind, ""), &f.kind)).to_string(),
                    f.label.clone(),
                    f.area.clone(),
                    app.level_of(i),
                    f.wall.clone(),
                    f.side.clone(),
                    blank(f.along),
                    blank(f.liters),
                    f.problem.clone(),
                ],
            )),
            Some(ElementData::Duct(u)) if u.usage == "plumbing" => {
                let p = pts.first().copied().unwrap_or_default();
                ducts.push((
                    Some(i),
                    vec![
                        e.id.clone(),
                        u.label.clone(),
                        n2(p.x),
                        n2(p.z),
                        n2(u.width),
                        n2(u.depth),
                        // Plumbing.DuctRange: empty ends are the lowest and the highest level
                        {
                            let names: Vec<&str> = d.levels.iter().map(|l| l.name.as_str()).collect();
                            let a = names.iter().position(|n| *n == u.bottom).unwrap_or(0);
                            let b = names.iter().position(|n| *n == u.top).unwrap_or(names.len().saturating_sub(1));
                            names.get(a..=b).map(|x| x.join(", ")).unwrap_or_default()
                        },
                        u.accesses.to_string(),
                        u.problem.clone(),
                    ],
                ))
            }
            Some(ElementData::Pipe(p)) => pipes.push((
                Some(i),
                vec![
                    e.id.clone(),
                    t(match p.system.as_str() {
                        "cold" => "Cold water",
                        "hot" => "Hot water",
                        "drain" => "Drain",
                        x => x,
                    })
                    .to_string(),
                    names.get(p.from_id.as_str()).cloned().unwrap_or(p.from_id.clone()),
                    names.get(p.to_id.as_str()).cloned().unwrap_or(p.to_id.clone()),
                    format!("{}", p.diameter),
                    p.way.clone(),
                    n2(p.length),
                    p.elbows.to_string(),
                    p.problem.clone(),
                ],
            )),
            _ => {}
        }
    }
    (
        Table {
            headers: vec!["Fixture", "Kind", "Label", "Apartment", "Level", "Wall", "Side", "Along", "Liters", "Problem"],
            rows: fix,
        },
        Table {
            headers: vec!["Duct", "Label", "X", "Z", "Width", "Depth", "Levels", "Access pieces", "Problem"],
            rows: ducts,
        },
        Table {
            headers: vec!["Pipe", "System", "From", "To", "Diameter", "Way", "Length", "Elbows", "Problem"],
            rows: pipes,
        },
    )
}

fn sections_table(d: &crate::doc::Doc) -> Table {
    Table {
        headers: vec!["Name", "Shape", "B", "H", "Tw", "Tf", "Material"],
        rows: d
            .project
            .sections
            .iter()
            .map(|s| (None, vec![s.name.clone(), s.shape.clone(), blank(s.b), blank(s.h), blank(s.tw), blank(s.tf), s.material.clone()]))
            .collect(),
    }
}

fn materials_table(d: &crate::doc::Doc) -> Table {
    Table {
        headers: vec!["Name", "Category", "Density", "Texture", "E", "Strength"],
        rows: d
            .project
            .materials
            .iter()
            .map(|m| {
                let density = m.density;
                (
                    None,
                    vec![m.name.clone(), t(&m.category).to_string(), blank(density), m.texture.clone(), blank(m.e), blank(m.strength)],
                )
            })
            .collect(),
    }
}

fn coats_table(d: &crate::doc::Doc) -> Table {
    let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let f = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
    Table {
        headers: vec!["Name", "Kind", "Material", "Thickness", "Texture"],
        rows: d
            .project
            .coats
            .iter()
            .map(|c| (None, vec![s(c, "Name"), t(&s(c, "Kind")).to_string(), s(c, "Material"), format!("{:.3}", f(c, "Thickness")), s(c, "Texture")]))
            .collect(),
    }
}

/// A kind's title (`Electrical.KindTitle`, `Plumbing.KindTitle`, `LowCurrent.KindTitle`, `Hvac.KindTitle`).
pub fn kind_title(kind: &str, system: &str) -> &'static str {
    match (kind, system) {
        ("panel", "fire") => "Fire alarm panel",
        ("outlet", "tv") => "TV outlet",
        ("outlet", s) if !s.is_empty() && s != "power" => "Data outlet",
        ("storey", s) if !s.is_empty() && s != "power" => "Storey box",
        ("outlet", _) => "Power outlet",
        ("special", _) => "Special-use outlet",
        ("single", _) => "Single-load feed",
        ("switch", _) => "Switch box",
        ("light", _) => "Light outlet box",
        ("junction", _) => "Distribution box",
        ("secondary", _) => "Secondary board",
        ("main", _) => "Main board",
        ("storey", _) => "Storey distribution box",
        ("meter", _) => "Meter",
        ("toilet", _) => "Toilet",
        ("bidet", _) => "Bidet",
        ("basin", _) => "Washbasin",
        ("shower", _) => "Shower",
        ("bathtub", _) => "Bathtub",
        ("sink", _) => "Kitchen sink",
        ("laundry", _) => "Laundry sink",
        ("washer", _) => "Washing machine",
        ("heater", _) => "Water heater",
        ("boiler", _) => "Central boiler",
        ("tank", _) => "Top tank",
        ("cistern", _) => "Cistern",
        ("pump", _) => "Pump",
        ("biodigester", _) => "Biodigester",
        ("bed", _) => "Nitrifying bed",
        ("network", _) => "Sewer connection",
        ("chamber", _) => "Inspection chamber",
        ("bathroom", _) => "Bathroom (a set)",
        ("panel", _) => "Alarm panel",
        ("keypad", _) => "Keypad",
        ("motion", _) => "Motion sensor",
        ("contact", _) => "Door / window contact",
        ("siren", _) => "Siren",
        ("smoke", _) => "Smoke detector",
        ("heat", _) => "Heat detector",
        ("callpoint", _) => "Manual call point",
        ("sounder", _) => "Sounder",
        ("pass", _) => "Pass box",
        ("recorder", _) => "Recorder",
        ("camera", _) => "Camera",
        ("monitor", _) => "Monitor",
        ("rack", _) => "Rack",
        ("accesspoint", _) => "Access point",
        ("entry", _) => "Entry panel",
        ("handset", _) => "Handset",
        ("splitter", _) => "Splitter / amplifier",
        ("amplifier", _) => "Amplifier",
        ("speaker", _) => "Speaker",
        ("control", _) => "Volume control",
        ("controller", _) => "Controller",
        ("reader", _) => "Reader",
        ("lock", _) => "Electric lock",
        ("button", _) => "Exit button",
        ("sensor", _) => "Sensor",
        ("actuator", _) => "Actuator",
        ("touch", _) => "Touch panel",
        ("condenser", _) => "Outdoor unit",
        ("chiller", _) => "Chiller",
        ("heatboiler", _) => "Heating boiler",
        ("split", _) => "Wall split",
        ("cassette", _) => "Cassette",
        ("ducted", _) => "Ducted unit",
        ("fancoil", _) => "Fan coil",
        ("radiator", _) => "Radiator",
        ("manifold", _) => "Underfloor manifold",
        ("extractor", _) => "Extraction fan",
        ("ahu", _) => "Air handler",
        ("grille", _) => "Grille",
        ("diffuser", _) => "Diffuser",
        _ => "",
    }
}
