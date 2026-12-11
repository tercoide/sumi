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
pub struct Table {
    headers: Vec<&'static str>,
    rows: Vec<(Option<usize>, Vec<String>)>,
}

/// A text box over a value kept elsewhere (a section's name, a room's apartment): what is typed stays in egui's
/// memory while it has the focus, and comes back changed when it loses it (Enter, Tab or a click away); Escape
/// drops it. A box over a copy made each frame loses each key typed.
pub(crate) fn commit_edit(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, value: &str, width: f32) -> Option<String> {
    let id = ui.make_persistent_id(id);
    let mut buf = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.to_string());
    let r = ui.add_sized([width, ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut buf).id(id.with("box")));
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, buf));
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(id));
    (r.lost_focus() && buf != value && !ui.input(|i| i.key_pressed(egui::Key::Escape))).then_some(buf)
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
        let _ = d;
        let tables: Vec<(&str, Table)> = match name {
            "Quantities" => {
                self.quantities_tab(ui);
                return true;
            }
            "Walls" => {
                self.walls_tab(ui);
                return true;
            }
            "Issues" => {
                self.issues_tab(ui);
                return true;
            }
            "Iron profiles" => {
                self.profiles_tab(ui);
                return true;
            }
            "Terrain" => {
                self.terrain_tab(ui);
                return true;
            }
            "Slabs" => {
                self.slabs_tab(ui);
                return true;
            }
            "Rooms" => {
                self.rooms_tab(ui);
                return true;
            }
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
                self.plumbing_tab(ui);
                return true;
            }
            "HVAC" => {
                let (units, lines) = hvac_tables(self);
                vec![
                    ("Units: double click one to see it in the model.", units),
                    ("Lines and air ducts.", lines),
                ]
            }
            "Wiring" => {
                self.wiring_tab(ui);
                return true;
            }
            "Sections" => {
                self.sections_tab(ui);
                return true;
            }
            "Materials" => {
                self.materials_tab(ui);
                return true;
            }
            _ => return false,
        };
        if matches!(name, "Electrical" | "Low currents" | "Plumbing" | "HVAC") {
            self.place_controls(ui, name);
        }
        if matches!(name, "Electrical" | "HVAC" | "Low currents") {
            self.missing_list(ui, name);
        }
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
        if matches!(name, "Electrical" | "Low currents" | "HVAC") {
            self.row_editor(ui, name);
        }
        if name == "HVAC" {
            self.fixture_models_ui(ui, true);
        }
        self.pick_clicked(ui, name);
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
    pub(super) fn table(&self, ui: &mut egui::Ui, table: &Table) -> Option<usize> {
        let mut hit = None;
        let cols = table.headers.len();
        let room = (ui.available_height() - 26.0).max(40.0);
        TableBuilder::new(ui)
            .max_scroll_height(room)
            .min_scrolled_height(room)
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
                    } else if row.response().clicked() {
                        self.tab_click.set(*e);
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

    pub(super) fn level_of(&self, i: usize) -> String {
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

    pub(super) fn walls_table(&self) -> Table {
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
                    {
                        let ft = d.project.floor_types.iter().find(|f| f.get("Name").and_then(|v| v.as_str()) == Some(s.floor_type.as_str()));
                        let fin = |k: &str| ft.and_then(|f| f.get(k)).and_then(|v| v.as_str()).map(|x| finish_build_up(&d.project, x).0).unwrap_or(0.0);
                        format!("{:.3}", s.thickness + fin("FinishTop") + fin("FinishBottom"))
                    },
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
                    if b.power > 0.0 { format!("{:.0}", b.power) } else { String::new() },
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
            Some(ElementData::PlumbFix(f)) if !is_hvac_kind(&f.kind) => fix.push((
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

/// A section's area and second moments about its centroid (`Section.Update`): exact for rectangles, circles and
/// tubes, the others from their outline. Ix about the section's x axis, Iy about y, J = Ix + Iy (as Gambas).
pub fn section_props(ctx: &sumi_geom::Ctx, s: &sumi_file::model::Section) -> (f64, f64, f64, f64) {
    let (b, h, tw) = (s.b, s.h, s.tw);
    let rect = |b: f64, h: f64| (b * h, b * h.powi(3) / 12.0, h * b.powi(3) / 12.0);
    let circ = |r: f64| (std::f64::consts::PI * r * r, std::f64::consts::PI * r.powi(4) / 4.0, std::f64::consts::PI * r.powi(4) / 4.0);
    let (a, ix, iy) = match s.shape.as_str() {
        "circle" => circ(b / 2.0),
        "CHS" => {
            let (o, i) = (circ(b / 2.0), circ((b / 2.0 - tw).max(0.0)));
            (o.0 - i.0, o.1 - i.1, o.2 - i.2)
        }
        "RHS" => {
            let (o, i) = (rect(b, h), rect((b - 2.0 * tw).max(0.0), (h - 2.0 * tw).max(0.0)));
            (o.0 - i.0, o.1 - i.1, o.2 - i.2)
        }
        "rect" | "" => rect(b, h),
        _ => {
            // a polygon's area and moments (about the centroid)
            let _ = ctx;
            let p = sumi_geom::elements::outline_of(s);
            let n = p.len();
            let (mut a, mut cx, mut cy, mut sxx, mut syy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for i in 0..n {
                let (q, r) = (p[i], p[(i + 1) % n]);
                let c = q.x * r.y - r.x * q.y;
                a += c;
                cx += (q.x + r.x) * c;
                cy += (q.y + r.y) * c;
                sxx += (q.y * q.y + q.y * r.y + r.y * r.y) * c;
                syy += (q.x * q.x + q.x * r.x + r.x * r.x) * c;
            }
            a /= 2.0;
            if a.abs() < 1e-12 {
                (0.0, 0.0, 0.0)
            } else {
                let (cx, cy) = (cx / (6.0 * a), cy / (6.0 * a));
                let (ix, iy) = (sxx / 12.0 - a * cy * cy, syy / 12.0 - a * cx * cx);
                (a.abs(), ix.abs(), iy.abs())
            }
        }
    };
    (a, ix, iy, ix + iy)
}

const SHAPES: [&str; 9] = ["rect", "circle", "I", "T", "L", "C", "RHS", "CHS", "poly"];

impl App {
    /// The Sections tab (`fSections`): the current section and material for new columns and beams, the table (a
    /// cell edits it; a section is only geometry, each member has its own material), Add section, Delete (refused
    /// while used).
    pub(super) fn sections_tab(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.doc else { return };
        let names: Vec<String> = d.project.sections.iter().map(|s| s.name.clone()).collect();
        // the structural ones, for new members
        let mats: Vec<String> = d.project.materials.iter().filter(|m| m.e > 0.0).map(|m| m.name.clone()).collect();
        let mut changed = false;
        ui.horizontal(|ui| {
            let cur = &mut d.project.current;
            for (label, v, id) in [("New columns", &mut cur.section, "sc"), ("New beams", &mut cur.beam_section, "sb")] {
                ui.label(t(label));
                egui::ComboBox::from_id_salt(id).selected_text(v.clone()).width(160.0).show_ui(ui, |ui| {
                    for n in &names {
                        changed |= ui.selectable_value(v, n.clone(), n).changed();
                    }
                });
                ui.add_space(12.0);
            }
        });
        ui.horizontal(|ui| {
            let cur = &mut d.project.current;
            for (v, id, tip) in [
                (&mut cur.column_material, "scm", "Material of the new columns: a section is only its shape and sizes"),
                (&mut cur.beam_material, "sbm", "Material of the new beams: a section is only its shape and sizes"),
            ] {
                ui.label(t("Their material"));
                egui::ComboBox::from_id_salt(id).selected_text(v.clone()).width(160.0).show_ui(ui, |ui| {
                    for n in &mats {
                        changed |= ui.selectable_value(v, n.clone(), n).changed();
                    }
                }).response.on_hover_text(t(tip));
                ui.add_space(12.0);
            }
        });
        ui.label(t("Click a cell to change it. Sizes in meters. A section is only geometry: each column and beam has its own material."));
        let props: Vec<(f64, f64, f64, f64)> = {
            let ctx = sumi_geom::Ctx::new(&d.project);
            d.project.sections.iter().map(|s| section_props(&ctx, s)).collect()
        };
        let mut delete = None;
        let mut renamed: Option<(String, String)> = None;
        egui::ScrollArea::vertical().max_height(ui.available_height() - 40.0).show(ui, |ui| {
            egui::Grid::new("sections").striped(true).num_columns(11).show(ui, |ui| {
                for h in ["Name", "Shape", "B (m)", "H (m)", "Tw (m)", "Tf (m)", "Area (m2)", "Ix (m4)", "Iy (m4)", "J (m4)", ""] {
                    ui.strong(t(h));
                }
                ui.end_row();
                for (k, s) in d.project.sections.iter_mut().enumerate() {
                    if let Some(name) = commit_edit(ui, ("section-name", k), &s.name, 110.0).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
                        renamed = Some((s.name.clone(), name));
                    }
                    egui::ComboBox::from_id_salt(("shape", k)).selected_text(s.shape.clone()).width(70.0).show_ui(ui, |ui| {
                        for sh in SHAPES {
                            changed |= ui.selectable_value(&mut s.shape, sh.to_string(), sh).changed();
                        }
                    });
                    for v in [&mut s.b, &mut s.h, &mut s.tw, &mut s.tf] {
                        changed |= ui.add(egui::DragValue::new(v).speed(0.005).max_decimals(4).range(0.0..=5.0)).changed();
                    }
                    let (a, ix, iy, j) = props[k];
                    ui.monospace(format!("{a:.5}"));
                    for v in [ix, iy, j] {
                        ui.monospace(format!("{v:.3e}"));
                    }
                    let del = egui::Image::new(sumi_ui::icons::icon("cad/alter-delete.svg")).fit_to_exact_size(Vec2::splat(14.0));
                    if ui.add(egui::Button::image(del).frame(true).frame_when_inactive(false)).on_hover_text(t("Delete")).clicked() {
                        delete = Some(k);
                    }
                    ui.end_row();
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.button(t("Add section")).clicked() {
                let mut i = 1;
                let name = loop {
                    let n = format!("{} {i}", t("Section"));
                    if !names.contains(&n) {
                        break n;
                    }
                    i += 1;
                };
                let mut s: sumi_file::model::Section = serde_json::from_value(serde_json::json!({"Shape": "rect", "B": 0.2, "H": 0.3})).unwrap();
                s.name = name;
                d.project.sections.push(s);
                changed = true;
            }
        });
        if let Some(k) = delete {
            let name = d.project.sections[k].name.clone();
            let used = d.entities().iter().filter(|e| matches!(e.element(), Some(ElementData::Member(m)) if m.section == name)).count();
            if used > 0 {
                self.message = Some(sumi_i18n::tf("{0} is used by {1} element(s) or table(s): it can't be deleted", &[&name, &used]));
            } else {
                d.project.sections.remove(k);
                changed = true;
            }
        }
        if let Some((old, new)) = renamed {
            if names.contains(&new) {
                self.message = Some(sumi_i18n::tf("There is already a section {0}", &[&new]));
            } else {
                // its members and the current ones follow it (Cmd SECTION rename)
                for s in d.project.sections.iter_mut().filter(|s| s.name == old) {
                    s.name = new.clone();
                }
                for e in d.entities_mut().iter_mut() {
                    if let Some(ElementData::Member(mut m)) = e.element() {
                        if m.section == old {
                            m.section = new.clone();
                            e.set_element(&ElementData::Member(m));
                        }
                    }
                }
                let cur = &mut d.project.current;
                for v in [&mut cur.section, &mut cur.beam_section] {
                    if *v == old {
                        *v = new.clone();
                    }
                }
                changed = true;
            }
        }
        if changed {
            if let Some(d) = &mut self.doc {
                d.dirty = true;
                d.rebuild_all();
            }
            self.scene_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::section_props;

    /// The values Gambas' STRUCTURE gives for the base project's sections.
    #[test]
    fn sections_as_gambas() {
        let p: sumi_file::Project = serde_json::from_value(serde_json::json!({"sections": [
            {"Name": "R30x30", "Shape": "rect", "B": 0.3, "H": 0.3},
            {"Name": "IPE200", "Shape": "I", "B": 0.1, "H": 0.2, "Tw": 0.0056, "Tf": 0.0085},
            {"Name": "V20x50", "Shape": "rect", "B": 0.2, "H": 0.5}]}))
        .unwrap();
        let ctx = sumi_geom::Ctx::new(&p);
        let want = [(0.09, 0.000675, 0.000675), (0.0027248, 1.84559022666667e-05, 1.41934481066667e-06), (0.1, 0.002083333333333, 0.000333333333333)];
        for (s, w) in p.sections.iter().zip(want) {
            let (a, ix, iy, j) = section_props(&ctx, s);
            for (x, y) in [(a, w.0), (ix, w.1), (iy, w.2), (j, w.1 + w.2)] {
                assert!((x - y).abs() <= 1e-9 + 1e-6 * y.abs(), "{}: {x} / {y}", s.name);
            }
        }
    }
}

/// A finish's total thickness and kg/m2 (its coats').
fn finish_build_up(p: &sumi_file::Project, finish: &str) -> (f64, f64) {
    let Some(f) = p.finishes.iter().find(|x| x.name == finish) else { return (0.0, 0.0) };
    let mut out = (0.0, 0.0);
    for l in &f.layers {
        if let Some(c) = p.coats.iter().find(|c| c.get("Name").and_then(|v| v.as_str()) == Some(l.as_str())) {
            let th = c.get("Thickness").and_then(|v| v.as_f64()).unwrap_or(0.0);
            out.0 += th;
            let mass = c.get("Mass").and_then(|v| v.as_f64()).filter(|m| *m > 0.0).or_else(|| {
                let m = c.get("Material").and_then(|v| v.as_str())?;
                let m = p.materials.iter().find(|x| x.name == m)?;
                (m.density > 0.0 && th > 0.0).then(|| m.density * th)
            });
            out.1 += mass.unwrap_or(0.0);
        }
    }
    out
}

impl App {
    /// The Slabs tab (`fSlabs`): the floor and destination new slabs take, the slabs, the floor types and the
    /// destinations (a cell edits them; Add, Delete refused while used).
    pub(super) fn slabs_tab(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.doc else { return };
        let s = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let types: Vec<String> = d.project.floor_types.iter().map(|f| s(f, "Name")).collect();
        let dests: Vec<String> = d.project.destinations.iter().map(|f| s(f, "Name")).collect();
        let finishes: Vec<String> = d.project.finishes.iter().map(|f| f.name.clone()).collect();
        let mut changed = false;
        ui.horizontal(|ui| {
            let cur = &mut d.project.current.extra;
            for (label, key, list, id) in [("New slabs: floor", "floor_type", &types, "nst"), ("destination", "destination", &dests, "nsd")] {
                ui.label(t(label));
                let mut v = cur.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string();
                egui::ComboBox::from_id_salt(id).selected_text(v.clone()).width(180.0).show_ui(ui, |ui| {
                    for n in list {
                        if ui.selectable_value(&mut v, n.clone(), n).changed() {
                            changed = true;
                        }
                    }
                });
                cur.insert(key.into(), serde_json::Value::String(v));
                ui.add_space(12.0);
            }
        });
        // the slabs
        ui.label(RichText::new(t("The slabs of this building. Double click one to see it in the model.")).strong());
        let table = self.slabs_table();
        let mut show = None;
        ui.allocate_ui(Vec2::new(ui.available_width(), (ui.available_height() * 0.38).max(120.0)), |ui| {
            show = self.table(ui, &table);
        });
        let Some(d) = &mut self.doc else { return };
        ui.add_space(6.0);
        ui.label(RichText::new(t("Floor types: what goes on top of a slab and under it.")).strong());
        let used_type = |n: &str| d.entities_ro_count(|e| matches!(e.element(), Some(ElementData::Slab(x)) if x.floor_type == n));
        let used_dest = |n: &str| d.entities_ro_count(|e| matches!(e.element(), Some(ElementData::Slab(x)) if x.destination == n));
        let type_used: Vec<usize> = types.iter().map(|n| used_type(n)).collect();
        let dest_used: Vec<usize> = dests.iter().map(|n| used_dest(n)).collect();
        let p = &mut d.project;
        let build: Vec<(f64, f64)> = p
            .floor_types
            .iter()
            .map(|f| {
                let (a, b) = (finish_build_up(p, &s(f, "FinishTop")), finish_build_up(p, &s(f, "FinishBottom")));
                (a.0 + b.0, a.1 + b.1)
            })
            .collect();
        let mut del_type = None;
        egui::Grid::new("floor-types").striped(true).num_columns(7).show(ui, |ui| {
            for h in ["Type", "Finish on top", "Finish below", "Build-up (m)", "kg/m2", "Used", ""] {
                ui.strong(t(h));
            }
            ui.end_row();
            for (k, f) in p.floor_types.iter_mut().enumerate() {
                ui.label(s(f, "Name"));
                for (key, id) in [("FinishTop", "ft"), ("FinishBottom", "fb")] {
                    let mut v = s(f, key);
                    egui::ComboBox::from_id_salt((id, k)).selected_text(if v.is_empty() { t("(none)").to_string() } else { v.clone() }).width(200.0).show_ui(ui, |ui| {
                        changed |= ui.selectable_value(&mut v, String::new(), t("(none)")).changed();
                        for n in &finishes {
                            changed |= ui.selectable_value(&mut v, n.clone(), n).changed();
                        }
                    });
                    f[key] = if v.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(v) };
                }
                ui.label(format!("{:.3}", build[k].0));
                ui.label(format!("{:.0}", build[k].1));
                ui.label(type_used[k].to_string());
                if ui.add(egui::Button::image(egui::Image::new(sumi_ui::icons::icon("cad/alter-delete.svg")).fit_to_exact_size(Vec2::splat(14.0))).frame(true).frame_when_inactive(false)).on_hover_text(t("Delete")).clicked() {
                    del_type = Some(k);
                }
                ui.end_row();
            }
        });
        if ui.button(t("Add type")).clicked() {
            let mut i = 1;
            while types.contains(&format!("{} {i}", t("Floor type"))) {
                i += 1;
            }
            p.floor_types.push(serde_json::json!({"Name": format!("{} {i}", t("Floor type"))}));
            changed = true;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(t("Destinations: the live load each kind of room carries. Typical values, check them against your code.")).strong());
        let mut del_dest = None;
        egui::Grid::new("dests").striped(true).num_columns(4).show(ui, |ui| {
            for h in ["Destination", "p (kN/m2)", "Used", ""] {
                ui.strong(t(h));
            }
            ui.end_row();
            for (k, f) in p.destinations.iter_mut().enumerate() {
                ui.label(t(&s(f, "Name")));
                let mut v = f.get("P").and_then(|x| x.as_f64()).unwrap_or(0.0);
                if ui.add(egui::DragValue::new(&mut v).speed(0.1).max_decimals(2).range(0.0..=100.0)).changed() {
                    f["P"] = serde_json::json!(v);
                    changed = true;
                }
                ui.label(dest_used[k].to_string());
                if ui.add(egui::Button::image(egui::Image::new(sumi_ui::icons::icon("cad/alter-delete.svg")).fit_to_exact_size(Vec2::splat(14.0))).frame(true).frame_when_inactive(false)).on_hover_text(t("Delete")).clicked() {
                    del_dest = Some(k);
                }
                ui.end_row();
            }
        });
        if ui.button(t("Add")).clicked() {
            let mut i = 1;
            while dests.contains(&format!("{} {i}", t("Destination"))) {
                i += 1;
            }
            p.destinations.push(serde_json::json!({"Name": format!("{} {i}", t("Destination")), "P": 2.0}));
            changed = true;
        }
        for (k, used, list) in [(del_type, &type_used, 0), (del_dest, &dest_used, 1)] {
            let Some(k) = k else { continue };
            if used[k] > 0 {
                self.message = Some(sumi_i18n::tf("{0} is used by {1} element(s) or table(s): it can't be deleted", &[&[&types, &dests][list][k], &used[k]]));
            } else {
                if list == 0 {
                    p.floor_types.remove(k);
                } else {
                    p.destinations.remove(k);
                }
                changed = true;
            }
        }
        if changed {
            d.dirty = true;
            d.rebuild_all();
            self.scene_dirty = true;
        }
        if let Some(i) = show {
            self.show_in_model(i);
        }
    }
}

impl App {
    /// The Rooms tab (`fRooms`): the rooms, and what the chosen one holds (double click: see it in the model).
    pub(super) fn rooms_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(d) = &self.doc {
            if self.loads.as_ref().is_none_or(|l| l.0 != d.revision) {
                self.loads = Some((d.revision, std::rc::Rc::new(crate::loads::info(&d.project, d.entities()))));
            }
        }
        let loads = self.loads.as_ref().map(|l| l.1.clone());
        let Some(d) = &self.doc else { return };
        let ents = d.entities();
        let index: std::collections::HashMap<&str, usize> = ents.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
        let level_name = |i: usize| self.level_of(i);
        let level_index = |i: usize| d.by_entity.get(i).copied().flatten().and_then(|k| d.items[k].level);
        let mut rooms = Vec::new();
        for r in &d.project.rooms {
            let members: Vec<usize> = r.members.iter().filter_map(|id| index.get(id.as_str()).copied()).collect();
            let low = members.iter().filter_map(|&i| level_index(i)).min();
            // its copies on a repeated floor: the storeys its first member was copied to
            let copies = r
                .members
                .first()
                .map(|m| ents.iter().filter(|e| e.id.strip_prefix(m.as_str()).is_some_and(|x| x.starts_with('~'))).count())
                .unwrap_or(0);
            let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
            for &i in &members {
                *kinds.entry(gender_title(&ents[i].entity).to_string()).or_default() += 1;
            }
            let holds = kinds.iter().map(|(k, n)| format!("{n} {k}")).collect::<Vec<_>>().join(", ");
            rooms.push((
                None::<usize>,
                vec![
                    r.name.clone(),
                    use_title(&r.usage),
                    r.area.clone(),
                    low.and_then(|l| d.levels.get(l)).map(|l| l.name.clone()).unwrap_or_default(),
                    copies.to_string(),
                    members.len().to_string(),
                    loads.as_ref().and_then(|l| l.rooms.iter().find(|x| x.room == r.name)).map(|x| format!("{:.0}", x.power_with_copies)).unwrap_or_default(),
                    loads.as_ref().and_then(|l| l.rooms.iter().find(|x| x.room == r.name)).map(|x| x.missing.len().to_string()).unwrap_or_default(),
                    holds,
                ],
            ));
        }
        let names: Vec<String> = d.project.rooms.iter().map(|r| r.name.clone()).collect();
        let chosen = self.room_sel.clone().filter(|n| names.contains(n)).or_else(|| names.first().cloned());
        let mut members = Vec::new();
        if let Some(r) = d.project.rooms.iter().find(|r| Some(&r.name) == chosen.as_ref()) {
            for id in &r.members {
                let Some(&i) = index.get(id.as_str()) else { continue };
                let also: Vec<&str> = d
                    .project
                    .rooms
                    .iter()
                    .filter(|o| o.name != r.name && o.members.contains(id))
                    .map(|o| o.name.as_str())
                    .collect();
                members.push((Some(i), vec![id.clone(), gender_title(&ents[i].entity).to_string(), level_name(i), also.join(", ")]));
            }
        }
        ui.label(RichText::new(t("The rooms: what each one holds.")).strong());
        // what the user does with them (fRooms): create from the selection, add or remove it, use, apartment, rename,
        // delete, through Cmd ROOM
        let mut run: Option<serde_json::Value> = None;
        let chosen_now = self.room_sel.clone().or_else(|| d.project.rooms.first().map(|r| r.name.clone()));
        let current = d.project.rooms.iter().find(|r| Some(&r.name) == chosen_now.as_ref()).map(|r| (r.name.clone(), r.usage.clone(), r.area.clone()));
        let nsel = self.selection.len();
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Name"));
            ui.add(egui::TextEdit::singleline(&mut self.room_name).desired_width(140.0));
            if ui.add_enabled(!self.room_name.trim().is_empty(), egui::Button::new(t("Create from selection"))).clicked() {
                run = Some(serde_json::json!({"name": self.room_name.trim(), "create": true, "add": "selection"}));
            }
            if let Some((name, usage, area)) = &current {
                ui.separator();
                if ui.add_enabled(nsel > 0, egui::Button::new(t("Add selection"))).clicked() {
                    run = Some(serde_json::json!({"name": name, "add": "selection"}));
                }
                if ui.add_enabled(nsel > 0, egui::Button::new(t("Remove selection"))).clicked() {
                    run = Some(serde_json::json!({"name": name, "remove": "selection"}));
                }
                ui.label(t("Use"));
                let uses = ["bedroom", "living", "dining", "kitchen", "bathroom", "toilet", "laundry", "office", "meeting", "corridor", "hall", "stairs", "garage", "storage", "balcony", "terrace", "shop", "plant", "other"];
                let mut u = usage.clone();
                egui::ComboBox::from_id_salt("room-use").selected_text(use_title(&u)).show_ui(ui, |ui| {
                    for x in uses {
                        ui.selectable_value(&mut u, x.to_string(), use_title(x));
                    }
                });
                if u != *usage {
                    run = Some(serde_json::json!({"name": name, "use": u}));
                }
                ui.label(t("Apartment"));
                if let Some(a) = commit_edit(ui, ("room-area", &name), area, 60.0) {
                    run = Some(serde_json::json!({"name": name, "area": if a.trim().is_empty() { "none".to_string() } else { a.trim().to_string() }}));
                }
                if ui.add_enabled(!self.room_name.trim().is_empty(), egui::Button::new(t("Rename"))).clicked() {
                    run = Some(serde_json::json!({"name": name, "rename": self.room_name.trim()}));
                }
                if ui.button(t("Delete")).clicked() {
                    run = Some(serde_json::json!({"name": name, "delete": true}));
                }
            }
        });
        if let Some(l) = &loads {
            let areas: Vec<String> = l.areas.iter().map(|(a, w)| format!("{}: {:.0} W", if a == "none" { t("no apartment").to_string() } else { a.clone() }, w)).collect();
            ui.label(sumi_i18n::tf(
                "Loads of the building: {0} W ({1} W in no room). {2}",
                &[&format!("{:.0}", l.power), &format!("{:.0}", l.loose_power), &areas.join(", ")],
            ));
        }
        // the rooms: a click chooses one
        let mut pick = None;
        ui.allocate_ui(Vec2::new(ui.available_width(), (ui.available_height() * 0.45).max(120.0)), |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .auto_shrink([false, false])
                .sense(egui::Sense::click())
                .columns(Column::initial(100.0).clip(true), 8)
                .column(Column::remainder())
                .header(22.0, |mut h| {
                    for c in ["Room", "Use", "Apartment", "Level", "Copies", "Entities", "Loads W", "Lacks", "Holds"] {
                        h.col(|ui| {
                            ui.strong(t(c));
                        });
                    }
                })
                .body(|body| {
                    body.rows(20.0, rooms.len(), |mut row| {
                        let k = row.index();
                        row.set_selected(chosen.as_deref() == Some(names[k].as_str()));
                        for c in &rooms[k].1 {
                            row.col(|ui| {
                                ui.add(egui::Label::new(c).truncate().selectable(false));
                            });
                        }
                        if row.response().clicked() {
                            pick = Some(names[k].clone());
                        }
                    });
                });
        });
        if let Some(n) = pick {
            self.room_sel = Some(n);
        }
        if let Some(args) = run {
            let r = self.cmd("ROOM", &args);
            if r["ok"] == serde_json::json!(true) {
                if let Some(n) = r["room"]["name"].as_str() {
                    self.room_sel = Some(n.to_string());
                }
                self.loads = None;
                self.status = t("Done").to_string();
            } else {
                self.status = r["error"].as_str().unwrap_or("").to_string();
            }
            return;
        }
        let mut place = false;
        if let Some(name) = chosen.clone() {
            // its loads and what it lacks of its use's typical outlets (Loads.RoomInfo)
            let info = self.doc.as_ref().and_then(|d| {
                let (p, ents) = (&d.project, d.entities());
                let index: std::collections::HashMap<&str, usize> = ents.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
                let r = p.rooms.iter().find(|r| r.name == name)?;
                let ms: Vec<&sumi_file::Entity> = r.members.iter().filter_map(|id| index.get(id.as_str()).map(|&i| &ents[i])).collect();
                let power: f64 = ms.iter().filter(|e| crate::loads::is_load(e)).map(|e| crate::loads::power_of(e)).sum();
                Some((power, crate::loads::missing_of(&ms, &r.usage)))
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("View from inside")).on_hover_text(t("The room seen from where you'd stand in it: drag to look around, the wheel or the arrows to walk, Esc to leave")).clicked() {
                    self.room_view(&name);
                }
                if let Some((power, missing)) = &info {
                    ui.separator();
                    ui.label(sumi_i18n::tf("Loads: {0} W", &[&format!("{power:.0}")]));
                    ui.separator();
                    if missing.is_empty() {
                        ui.label(t("It has the typical outlets of its use"));
                    } else {
                        let names: Vec<String> = missing.iter().map(|m| t(crate::loads::device_title(m)).to_string()).collect();
                        ui.label(sumi_i18n::tf("It lacks: {0}", &[&names.join(", ")]));
                        place = ui.button(t("Place typical outlets")).on_hover_text(t("Puts the outlets it lacks on its walls, on its side, where they fit (typical values: check them)")).clicked();
                    }
                }
            });
        }
        if place {
            if let (Some(name), Some(d)) = (chosen.clone(), self.doc.as_mut()) {
                let (new, skipped) = crate::loads::place(d, &name);
                let ids: Vec<String> = new.iter().map(|e| e.id.clone()).collect();
                let n = new.len();
                if n > 0 {
                    crate::tools::append(d, &mut self.history, new);
                    // the room holds them (LOADS place)
                    if let Some(r) = d.project.rooms.iter_mut().find(|r| r.name == name) {
                        r.members.extend(ids);
                    }
                    self.mark_all();
                }
                self.status = if skipped.is_empty() {
                    sumi_i18n::tf("{0} outlets placed", &[&n.to_string()])
                } else {
                    sumi_i18n::tf("{0} outlets placed; {1}", &[&n.to_string(), &skipped.join("; ")])
                };
            }
            return;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(tf_room(chosen.as_deref())).strong());
        let table = Table { headers: vec!["Entity", "What", "Level", "Also in"], rows: members };
        if let Some(i) = self.table(ui, &table) {
            self.show_in_model(i);
        }
    }
}

/// An entity type's title (the Gambas class's name), translated.
pub fn gender_title(g: &str) -> &'static str {
    t(match g {
        "WALL" => "Wall",
        "COLUMN" => "Column",
        "BEAM" => "Beam",
        "SLAB" => "Slab",
        "NODE" => "Node",
        "FOOTING" => "Footing",
        "SHEARWALL" => "Shear wall",
        "STRIPFOOTING" => "Strip footing",
        "STAIR" => "Stair",
        "LIFT" => "Lift",
        "TERRAIN" => "Terrain",
        "PLUMBFIX" => "Fixture",
        "DUCT" => "Duct",
        "PIPE" => "Pipe",
        "CONDUIT" => "Conduit",
        "ELECBOX" => "Box",
        "AIRDUCT" => "Air duct",
        "LINE" => "Line",
        "POLYLINE" | "LWPOLYLINE" => "Polyline",
        "CIRCLE" => "Circle",
        "MESH" => "Mesh",
        _ => "Entity",
    })
}

/// A room use's title: the key capitalized, translated (`Rooms.Uses`).
fn use_title(u: &str) -> String {
    let mut c = u.chars();
    let cap = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    t(&cap).to_string()
}

fn tf_room(name: Option<&str>) -> String {
    match name {
        Some(n) => sumi_i18n::tf("What {0} holds. Double click one to see it in the model.", &[&n]),
        None => t("No rooms yet").to_string(),
    }
}

/// A diameter (mm) among the usual ones
fn diameter(ui: &mut egui::Ui, id: &str, v: &mut f64, list: &[f64]) {
    if !list.iter().any(|x| (x - *v).abs() < 1e-9) {
        *v = list[list.len() / 2];
    }
    egui::ComboBox::from_id_salt(id).selected_text(format!("{} mm", *v)).width(70.0).show_ui(ui, |ui| {
        for &x in list {
            ui.selectable_value(v, x, format!("{x} mm"));
        }
    });
}

/// The HVAC kinds of a PLUMBFIX (`Hvac.Kinds`): units, not fixtures.
pub fn is_hvac_kind(k: &str) -> bool {
    matches!(k, "condenser" | "chiller" | "heatboiler" | "split" | "cassette" | "ducted" | "fancoil" | "radiator" | "manifold" | "extractor" | "ahu" | "grille" | "diffuser")
}

/// `fPlumb.Titles`: how the system's choices are shown.
fn setup_title(v: &str) -> &'static str {
    t(match v {
        "top" => "Tank on top",
        "bottom" => "Cistern with pumps",
        "combined" => "Cistern, pumps and top tank",
        "individual" => "A heater per apartment",
        "central" => "Central boiler",
        "none" => "None",
        "network" => "Sewer network",
        "biodigester" => "Biodigester and bed",
        "ceiling" => "Under the roof",
        "roof" => "Over the roof",
        _ => "",
    })
}

impl App {
    /// The Plumbing tab (`fPlumb`): how the system is (`PlumbSetup`), the fixtures, ducts and pipes, and the
    /// consumption table (a cell edits it) with the reserve against what the tanks hold (`Plumbing.Reserve`).
    pub(super) fn plumbing_tab(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.doc else { return };
        let mut changed = false;
        let setup = d.project.plumbing.get_or_insert_with(|| serde_json::json!({"supply": "top", "hot_water": "individual", "sewage": "network", "distribution": "ceiling", "bidet": false}));
        ui.horizontal(|ui| {
            ui.strong(t("System"));
            for (label, key, values) in [
                ("water", "supply", &["top", "bottom", "combined"][..]),
                ("hot", "hot_water", &["individual", "central", "none"][..]),
                ("sewage", "sewage", &["network", "biodigester"][..]),
                ("pipes", "distribution", &["ceiling", "roof"][..]),
            ] {
                ui.label(t(label));
                let mut v = setup.get(key).and_then(|x| x.as_str()).unwrap_or(values[0]).to_string();
                egui::ComboBox::from_id_salt(key).selected_text(setup_title(&v)).width(180.0).show_ui(ui, |ui| {
                    for o in values {
                        changed |= ui.selectable_value(&mut v, o.to_string(), setup_title(o)).changed();
                    }
                });
                setup[key] = serde_json::Value::String(v);
            }
            let mut bidet = setup.get("bidet").and_then(|x| x.as_bool()).unwrap_or(false);
            if ui.checkbox(&mut bidet, t("Bidets")).changed() {
                setup["bidet"] = serde_json::Value::Bool(bidet);
                changed = true;
            }
        });
        if changed {
            d.dirty = true;
        }
        self.place_controls(ui, "Plumbing");
        self.missing_list(ui, "Plumbing");
        let (fix, ducts, pipes) = plumb_tables(self);
        // the consumption below takes about 230 px
        let h = ((ui.available_height() - 230.0 - 3.0 * 26.0) / 3.0).max(70.0);
        let mut show = None;
        for (k, (title, table)) in [
            ("Fixtures and equipment. Double click one to see it in the model.", fix),
            ("Ducts: the vertical shafts the pipes of every storey go through.", ducts),
            ("Pipes", pipes),
        ]
        .into_iter()
        .enumerate()
        {
            ui.label(RichText::new(t(title)).strong());
            ui.push_id(("pl", k), |ui| {
                ui.allocate_ui(Vec2::new(ui.available_width(), h), |ui| {
                    if let Some(i) = self.table(ui, &table) {
                        show = Some(i);
                    }
                });
            });
        }
        self.row_editor(ui, "Plumbing");
        self.pick_clicked(ui, "Plumbing");
        self.fixture_models_ui(ui, false);
        self.consumption(ui);
        if let Some(i) = show {
            self.show_in_model(i);
        }
    }

    /// The consumption table and the reserve (`Plumbing.Reserve`, `Held`).
    fn consumption(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        // the consumption
        let Some(d) = &mut self.doc else { return };
        let held = |kind: &str, default: f64| -> f64 {
            d.entities()
                .iter()
                .filter_map(|e| match e.element() {
                    Some(ElementData::PlumbFix(f)) if f.kind == kind => Some(if f.liters > 0.0 { f.liters } else { default }),
                    _ => None,
                })
                .sum()
        };
        // + 0.0: an empty sum is -0.0
        let (held_top, held_bottom) = (held("tank", 1000.0) + 0.0, held("cistern", 1500.0) + 0.0);
        let setup = d.project.plumbing.as_mut().unwrap();
        ui.label(RichText::new(t("Water consumption: click a count or its liters to change it. Typical values, check them against your code.")).strong());
        let mut daily = 0.0;
        egui::ScrollArea::vertical().id_salt("cons").max_height(160.0).show(ui, |ui| {
            egui::Grid::new("consumption").striped(true).num_columns(5).show(ui, |ui| {
                for c in ["Use", "Counted by", "Liters a day each", "How many", "Liters a day"] {
                    ui.strong(t(c));
                }
                ui.end_row();
                if let Some(rows) = setup.get_mut("consumption").and_then(|c| c.as_array_mut()) {
                    for r in rows.iter_mut() {
                        let s = |k: &str| r.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                        ui.label(t(&s("use")));
                        ui.label(t(&s("unit")));
                        let mut liters = r.get("liters").and_then(|x| x.as_f64()).unwrap_or(0.0);
                        let mut count = r.get("count").and_then(|x| x.as_f64()).unwrap_or(0.0);
                        changed |= ui.add(egui::DragValue::new(&mut liters).speed(1.0).range(0.0..=10000.0)).changed();
                        changed |= ui.add(egui::DragValue::new(&mut count).speed(0.2).range(0.0..=100000.0).max_decimals(0)).changed();
                        ui.label(format!("{:.0}", liters * count));
                        daily += liters * count;
                        r["liters"] = serde_json::json!(liters);
                        r["count"] = serde_json::json!(count);
                        ui.end_row();
                    }
                }
            });
        });
        // Plumbing.Reserve: one day; with a cistern, a third on top and two below
        let (top, bottom) = match setup.get("supply").and_then(|x| x.as_str()) {
            Some("bottom") => (0.0, daily),
            Some("combined") => (daily / 3.0, daily * 2.0 / 3.0),
            _ => (daily, 0.0),
        };
        let r10 = |x: f64| (x / 10.0).round() * 10.0;
        ui.label(sumi_i18n::tf(
            "{0} L a day. Reserve: {1} L on top, {2} L at the bottom. The tanks hold {3} L on top and {4} L at the bottom.",
            &[&format!("{daily:.0}"), &format!("{:.0}", r10(top)), &format!("{:.0}", r10(bottom)), &format!("{held_top:.0}"), &format!("{held_bottom:.0}")],
        ));
        if changed {
            d.dirty = true;
        }
    }
}

/// The HVAC tab (`fHvac`): the units, then the lines and air ducts.
fn hvac_tables(app: &App) -> (Table, Table) {
    let d = app.doc.as_ref().unwrap();
    let ents = d.entities();
    let label = |id: &str| -> String {
        match ents.iter().find(|e| e.id == id).and_then(|e| e.element()) {
            Some(ElementData::PlumbFix(f)) => format!("{} {id}", t(or(kind_title(&f.kind, ""), &f.kind))),
            _ => id.to_string(),
        }
    };
    let room_of = |id: &str| d.project.rooms.iter().filter(|r| r.members.iter().any(|m| m == id)).map(|r| r.name.clone()).collect::<Vec<_>>().join(", ");
    let (mut units, mut lines) = (Vec::new(), Vec::new());
    for (i, e) in ents.iter().enumerate() {
        if e.is_copy() {
            continue;
        }
        match e.element() {
            Some(ElementData::PlumbFix(f)) if is_hvac_kind(&f.kind) => units.push((
                Some(i),
                vec![
                    e.id.clone(),
                    t(or(kind_title(&f.kind, ""), &f.kind)).to_string(),
                    f.label.clone(),
                    room_of(&e.id),
                    app.level_of(i),
                    if f.power > 0.0 { format!("{:.0}", f.power) } else { String::new() },
                    if f.phases > 0 { f.phases.to_string() } else { String::new() },
                    blank(f.cooling),
                    blank(f.heating),
                    f.outdoor.clone(),
                    f.problem.clone(),
                ],
            )),
            Some(ElementData::Conduit(c)) if matches!(c.system.as_str(), "refrigerant" | "condensate" | "heating") => lines.push((
                Some(i),
                vec![
                    e.id.clone(),
                    t(match c.system.as_str() {
                        "refrigerant" => "Refrigerant line",
                        "condensate" => "Condensate drain",
                        _ => "Heating line",
                    })
                    .to_string(),
                    label(&c.from_id),
                    label(&c.to_id),
                    format!("{} {}", c.tube, c.diameter),
                    n2(c.length),
                    c.curves.to_string(),
                    String::new(),
                    c.problem.clone(),
                ],
            )),
            Some(ElementData::AirDuct(a)) => lines.push((
                Some(i),
                vec![
                    e.id.clone(),
                    format!("{}: {}", t("Air duct"), t(&a.system)),
                    label(&a.from_id),
                    label(&a.to_id),
                    if a.shape == "round" { format!("Ø {:.2}", a.width) } else { format!("{:.2} x {:.2}", a.width, a.height) },
                    n2(a.length),
                    a.elbows.to_string(),
                    a.cuts.clone(),
                    a.problem.clone(),
                ],
            )),
            _ => {}
        }
    }
    (
        Table { headers: vec!["Unit", "Kind", "Label", "Room", "Level", "W", "Phases", "Cool kW", "Heat kW", "Outdoor", "Problem"], rows: units },
        Table { headers: vec!["Id", "What", "From", "To", "Size", "Length", "Elbows", "Cuts", "Problem"], rows: lines },
    )
}

/// The Wiring tab (`fWiring`): the circuits, as `Wiring.Build` and the user left them.
impl App {
    /// The tab's row to place things (fElec, fLowCurr, fPlumb, fHvac): what new ones take, and the tools, which go
    /// to the current level's plan.
    fn place_controls(&mut self, ui: &mut egui::Ui, name: &str) {
        use crate::tools::Tool;
        let combo = |ui: &mut egui::Ui, id: &str, v: &mut String, list: &[&str], title: &dyn Fn(&str) -> String| {
            egui::ComboBox::from_id_salt(id).selected_text(title(v)).show_ui(ui, |ui| {
                for k in list {
                    ui.selectable_value(v, k.to_string(), title(k));
                }
            });
        };
        let mut start: Option<Tool> = None;
        let mut connect = false;
        let pl = &mut self.place;
        ui.horizontal_wrapped(|ui| match name {
            "Electrical" => {
                ui.label(t("New boxes"));
                let kinds = super::ELEC_KINDS;
                if !kinds.contains(&pl.box_kind.as_str()) {
                    pl.box_kind = "outlet".into();
                }
                combo(ui, "ebox", &mut pl.box_kind, &kinds, &|k| t(kind_title(k, "power")).to_string());
                if ui.button(t("Place boxes")).clicked() {
                    pl.system = "power".into();
                    start = Some(Tool::Box);
                }
                ui.separator();
                ui.label(t("Conduits"));
                combo(ui, "etube", &mut pl.tube, &["pvc", "corrugated", "steel"], &|k| t(k).to_string());
                diameter(ui, "edia", &mut pl.diameter, &[16.0, 20.0, 25.0, 32.0, 40.0, 50.0]);
                if ui.button(t("Draw conduit")).clicked() {
                    pl.line_system = "power".into();
                    start = Some(Tool::Conduit);
                }
            }
            "Low currents" => {
                let systems = super::LOW_SYSTEMS;
                if !systems.contains(&pl.system.as_str()) {
                    pl.system = "alarm".into();
                }
                ui.label(t("System"));
                combo(ui, "lsys", &mut pl.system, &systems, &|k| t(k).to_string());
                let kinds = crate::tools::low_kinds(&pl.system);
                if !kinds.contains(&pl.box_kind.as_str()) {
                    pl.box_kind = kinds[0].to_string();
                }
                let sys = pl.system.clone();
                combo(ui, "lkind", &mut pl.box_kind, kinds, &|k| t(kind_title(k, &sys)).to_string());
                if ui.button(t("Place devices")).clicked() {
                    start = Some(Tool::Box);
                }
                ui.separator();
                diameter(ui, "ldia", &mut pl.diameter, &[16.0, 20.0, 25.0, 32.0]);
                if ui.button(t("Draw conduit")).clicked() {
                    pl.line_system = pl.system.clone();
                    pl.tube = "pvc".into();
                    start = Some(Tool::Conduit);
                }
            }
            "Plumbing" => {
                let kinds = super::PLUMB_KINDS;
                if !kinds.contains(&pl.fixture_kind.as_str()) {
                    pl.fixture_kind = "toilet".into();
                }
                ui.label(t("New fixtures"));
                combo(ui, "pkind", &mut pl.fixture_kind, &kinds, &|k| t(kind_title(k, "")).to_string());
                if ui.button(t("Place fixture")).clicked() {
                    start = Some(Tool::Fixture);
                }
                ui.separator();
                ui.label(t("Pipes"));
                combo(ui, "psys", &mut pl.pipe_system, &crate::pipes::SYSTEMS, &|k| t(crate::pipes::system_title(k)).to_string());
                let ds = crate::pipes::diameters(&pl.pipe_system);
                if pl.pipe_diameter != 0.0 && !ds.contains(&pl.pipe_diameter) {
                    pl.pipe_diameter = 0.0;
                }
                let shown = |v: f64| if v == 0.0 { t("Usual").to_string() } else { format!("{v:.0} mm") };
                egui::ComboBox::from_id_salt("pdia").selected_text(shown(pl.pipe_diameter)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pl.pipe_diameter, 0.0, shown(0.0));
                    for &v in ds {
                        ui.selectable_value(&mut pl.pipe_diameter, v, shown(v));
                    }
                });
                if ui.button(t("Draw pipe")).clicked() {
                    start = Some(Tool::Pipe);
                }
                if ui.button(t("Connect all")).on_hover_text(t("Lays every pipe the installation still needs for the system chosen, in one undo step")).clicked() {
                    connect = true;
                }
            }
            _ => {
                let kinds = super::HVAC_KINDS;
                if !kinds.contains(&pl.fixture_kind.as_str()) {
                    pl.fixture_kind = "split".into();
                }
                ui.label(t("New units"));
                combo(ui, "hkind", &mut pl.fixture_kind, &kinds, &|k| t(kind_title(k, "")).to_string());
                if ui.button(t("Place unit")).clicked() {
                    start = Some(Tool::Fixture);
                }
                ui.separator();
                ui.label(t("Lines"));
                if !matches!(pl.line_system.as_str(), "refrigerant" | "condensate" | "heating") {
                    pl.line_system = "refrigerant".into();
                }
                combo(ui, "hline", &mut pl.line_system, &["refrigerant", "condensate", "heating"], &|k| t(k).to_string());
                if !["copper", "pvc", "pex", "steel"].contains(&pl.tube.as_str()) {
                    pl.tube = "copper".into();
                }
                combo(ui, "htube", &mut pl.tube, &["copper", "pvc", "pex", "steel"], &|k| t(k).to_string());
                let ds: &[f64] = match pl.line_system.as_str() {
                    "condensate" => &[16.0, 20.0, 25.0, 32.0],
                    "heating" => &[16.0, 20.0, 25.0, 32.0, 40.0],
                    _ => &[6.0, 10.0, 12.0, 16.0, 19.0, 22.0, 28.0],
                };
                diameter(ui, "hdia", &mut pl.diameter, ds);
                if ui.button(t("Draw line")).clicked() {
                    start = Some(Tool::Conduit);
                }
            }
        });
        ui.add_space(4.0);
        if let Some(tool) = start {
            self.start_in_plan(tool);
        }
        if connect {
            self.connect_plumbing();
        }
    }

    /// Lays every pipe the installation still needs (Cmd `PIPES`), one undo step
    pub(crate) fn connect_plumbing(&mut self) {
        let Some(d) = &mut self.doc else { return };
        let (new, skipped) = crate::tools::connect_plumbing(d);
        let n = new.len();
        if n > 0 {
            crate::tools::append(d, &mut self.history, new);
            self.mark_all();
        }
        self.status = if skipped.is_empty() {
            sumi_i18n::tf("{0} pipes laid", &[&n.to_string()])
        } else {
            sumi_i18n::tf("{0} pipes laid; skipped: {1}", &[&n.to_string(), &skipped.join("; ")])
        };
    }

    /// What an installation still lacks and what is wrong with it (`Plumbing.Check`, `Hvac.Check`,
    /// `Electrical.Missing`), as a short list; an id at its start is a link to the element.
    /// The real models (Cmd FIXTUREMODEL): each kind in the design with its model or the standard shape; Choose…
    /// (a .glb, .gltf or .obj, copied into the project), Standard; and a model for the picked fixtures only
    fn fixture_models_ui(&mut self, ui: &mut egui::Ui, hvac: bool) {
        let Some(d) = &self.doc else { return };
        let mut kinds: Vec<String> = d
            .entities()
            .iter()
            .filter_map(|e| match e.element() {
                Some(sumi_file::data::ElementData::PlumbFix(f)) if sumi_geom::fixtures::is_hvac(&f.kind) == hvac => Some(f.kind),
                _ => None,
            })
            .collect();
        kinds.sort();
        kinds.dedup();
        let table: Vec<(String, Option<(String, f64)>)> = {
            let ctx = sumi_geom::Ctx::new(&d.project);
            kinds.iter().map(|k| (k.clone(), ctx.fixture_models.get(k).cloned())).collect()
        };
        let picked: Vec<String> = self.selection.iter().filter_map(|&i| d.entities().get(i)).filter(|e| e.entity == "PLUMBFIX").map(|e| e.id.clone()).collect();
        let choose = || rfd::FileDialog::new().add_filter("glTF, OBJ", &["glb", "gltf", "obj"]).pick_file();
        let mut run: Option<serde_json::Value> = None;
        egui::CollapsingHeader::new(RichText::new(t("Real models")).strong()).default_open(true).show(ui, |ui| {
            ui.label(t("Each kind's product model (glTF or OBJ, in meters, Y up, front +Z): the fixtures take its real size; the file is kept in the project's assets folder."));
            egui::Grid::new(("fixture-models", hvac)).striped(true).show(ui, |ui| {
                for (k, m) in &table {
                    ui.label(t(kind_title(k, "")));
                    ui.label(m.as_ref().map(|x| x.0.clone()).unwrap_or_else(|| t("Standard shape").to_string()));
                    if ui.button(t("Choose…")).clicked() {
                        if let Some(f) = choose() {
                            run = Some(serde_json::json!({"kind": k, "file": f.display().to_string()}));
                        }
                    }
                    if ui.add_enabled(m.is_some(), egui::Button::new(t("Standard"))).clicked() {
                        run = Some(serde_json::json!({"kind": k, "file": "none"}));
                    }
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                ui.label(sumi_i18n::tf("Picked fixtures: {0}", &[&picked.len()]));
                let on = !picked.is_empty();
                if ui.add_enabled(on, egui::Button::new(t("Their own model…"))).clicked() {
                    if let Some(f) = choose() {
                        run = Some(serde_json::json!({"ids": picked, "file": f.display().to_string()}));
                    }
                }
                if ui.add_enabled(on, egui::Button::new(t("Their kind's"))).clicked() {
                    run = Some(serde_json::json!({"ids": picked, "file": "kind"}));
                }
                if ui.add_enabled(on, egui::Button::new(t("Standard shape"))).clicked() {
                    run = Some(serde_json::json!({"ids": picked, "file": "none"}));
                }
            });
        });
        if let Some(a) = run {
            let r = self.cmd("FIXTUREMODEL", &a);
            self.status = if r["ok"] == serde_json::json!(true) { t("Done").to_string() } else { r["error"].as_str().unwrap_or("").to_string() };
        }
    }

    /// A row clicked in a table: picked into the selection (Shift adds), the tab stays; the edit bar takes its values
    fn pick_clicked(&mut self, ui: &egui::Ui, name: &str) {
        let Some(i) = self.tab_click.take() else { return };
        if ui.input(|i| i.modifiers.shift) {
            if !self.selection.contains(&i) {
                self.selection.push(i);
            }
        } else {
            self.selection = vec![i];
        }
        self.selection_dirty = true;
        if let Some(e) = self.doc.as_ref().and_then(|d| d.entities().get(i)) {
            let get = |k: &str| crate::props::get(e, k).map(|v| super::show_full(&v)).unwrap_or_default();
            self.row_edit = if name == "HVAC" { [get("label"), get("power"), get("cooling"), get("heating")] } else { [get("label"), get("area"), get("height"), String::new()] };
        }
    }

    /// Under the tables (`fElec`, `fHvac`): the picked rows' values, Apply (Cmd SET, one undo step), Show, Delete
    fn row_editor(&mut self, ui: &mut egui::Ui, name: &str) {
        let n = self.selection.len();
        ui.horizontal(|ui| {
            ui.label(sumi_i18n::tf("{0} picked", &[&n]));
            let fields: [&str; 4] = match name {
                "HVAC" => ["Label", "W", "Cooling kW", "Heating kW"],
                "Plumbing" => ["Label", "Apartment", "", ""],
                _ => ["Label", "Apartment", "Height", ""],
            };
            for (k, f) in fields.iter().enumerate() {
                if f.is_empty() {
                    continue;
                }
                ui.label(t(f));
                ui.add(egui::TextEdit::singleline(&mut self.row_edit[k]).desired_width(if k == 0 { 90.0 } else { 70.0 }));
            }
            let ok = n > 0;
            if ui.add_enabled(ok, egui::Button::new(t("Apply"))).clicked() {
                let d = self.doc.as_ref().unwrap();
                let ids: Vec<String> = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
                let keys: [&str; 4] = match name {
                    "HVAC" => ["label", "power", "cooling", "heating"],
                    "Plumbing" => ["label", "area", "", ""],
                    _ => ["label", "area", "height", ""],
                };
                let mut props = serde_json::Map::new();
                for (k, key) in keys.iter().enumerate() {
                    let v = self.row_edit[k].trim();
                    // empty leaves it as it is (several picked keep their own)
                    if key.is_empty() || v.is_empty() {
                        continue;
                    }
                    props.insert(key.to_string(), v.parse::<f64>().map(serde_json::Value::from).unwrap_or_else(|_| serde_json::Value::from(v)));
                }
                if !props.is_empty() {
                    let r = self.cmd("SET", &serde_json::json!({"ids": ids, "props": props}));
                    self.status = if r["ok"] == serde_json::json!(true) { t("Done").to_string() } else { r["error"].as_str().unwrap_or("").to_string() };
                }
            }
            if ui.add_enabled(n == 1, egui::Button::new(t("Show in model"))).clicked() {
                let i = self.selection[0];
                self.show_in_model(i);
            }
            if ui.add_enabled(ok, egui::Button::new(t("Delete"))).clicked() {
                self.delete_selection();
            }
        });
    }

    fn missing_list(&mut self, ui: &mut egui::Ui, name: &str) {
        let Some(d) = &self.doc else { return };
        if self.checks.as_ref().is_none_or(|c| c.0 != d.revision) {
            let (p, ents) = (&d.project, d.entities());
            let low: Vec<String> = crate::checks::low_report(ents)
                .into_iter()
                .flat_map(|x| {
                    let mut v: Vec<String> = Vec::new();
                    if !x.missing.is_empty() {
                        v.push(x.missing.clone());
                    }
                    v.extend(x.not_reached.iter().map(|id| format!("{id}: {}", "it doesn't reach its head end by conduits")));
                    v
                })
                .collect();
            self.checks = Some((d.revision, crate::checks::plumbing(p, ents), crate::checks::hvac(ents), crate::checks::electrical(p, ents), low));
        }
        let c = self.checks.as_ref().unwrap();
        let list: Vec<String> = match name {
            "Plumbing" => c.1.clone(),
            "HVAC" => c.2.clone(),
            "Low currents" => c.4.clone(),
            _ => c.3.iter().filter(|x| !x.2.is_empty()).map(|x| x.2.clone()).collect::<Vec<_>>().into_iter().fold(Vec::new(), |mut v, s| {
                if !v.contains(&s) {
                    v.push(s);
                }
                v
            }),
        };
        let title = if list.is_empty() { t("Nothing is missing").to_string() } else { sumi_i18n::tf("What is missing ({0})", &[&list.len().to_string()]) };
        let mut show = None;
        egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt(("missing", name)).default_open(!list.is_empty() && list.len() <= 6).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(("missing-scroll", name)).max_height(120.0).show(ui, |ui| {
                for s in &list {
                    // "<id>: problem" or a sentence naming an element
                    let target = self.doc.as_ref().and_then(|d| {
                        s.split([':', ' ', '(', ')', ','])
                            .filter(|w| w.len() >= 3 && w.chars().all(|c| c.is_ascii_hexdigit() || c == '~'))
                            .find_map(|w| d.entities().iter().position(|e| e.id == w))
                    });
                    if let Some(i) = target {
                        if ui.link(s).on_hover_text(t("Double click to see it in the model")).double_clicked() {
                            show = Some(i);
                        }
                    } else {
                        ui.label(s);
                    }
                }
            });
        });
        if let Some(i) = show {
            self.show_in_model(i);
        }
    }

    /// A tool started from a tab: the Models tab, the current level's plan
    fn start_in_plan(&mut self, tool: crate::tools::Tool) {
        let Some(d) = &self.doc else { return };
        let cur = d.project.current.level.clone();
        let level = d.levels.iter().position(|l| l.name == cur).or_else(|| d.plans.first().map(|p| p.1)).unwrap_or(0);
        self.main_tab = 0;
        self.set_view(View::Plan(level));
        self.tool = tool;
        self.tool_points.clear();
        self.place.from = None;
        self.status = t(tool.prompt(0)).to_string();
    }

    /// The room seen from inside (`fModels.ShowRoom`): the eye at `Rooms.Eye` (the median of its walls' midpoints,
    /// which a long shared facade wall doesn't pull out of the room; its level + 1.6 m) looking at `EyeTarget` (its
    /// farthest wall's midpoint).
    pub(super) fn room_view(&mut self, name: &str) {
        let Some(d) = &self.doc else { return };
        let Some(room) = d.project.rooms.iter().find(|r| r.name == name) else { return };
        let ents = d.entities();
        let index: std::collections::HashMap<&str, usize> = ents.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
        let members: Vec<usize> = room.members.iter().filter_map(|m| index.get(m.as_str()).copied()).collect();
        let mids: Vec<glam::DVec3> = members
            .iter()
            .filter(|&&i| ents[i].entity == "WALL")
            .filter_map(|&i| {
                let p: Vec<glam::DVec3> = ents[i].points().map(glam::DVec3::from).collect();
                (p.len() >= 2).then(|| (p[0] + p[1]) / 2.0)
            })
            .collect();
        let level = members
            .iter()
            .filter_map(|&i| d.by_entity.get(i).copied().flatten().and_then(|k| d.items[k].level))
            .min()
            .and_then(|l| d.levels.get(l))
            .map(|l| l.elevation)
            .unwrap_or(0.0);
        let median = |mut v: Vec<f64>| -> f64 {
            v.sort_by(f64::total_cmp);
            let n = v.len();
            if n == 0 { 0.0 } else if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
        };
        let eye = if mids.is_empty() {
            // no walls: the middle of what it holds
            let (lo, hi) = members
                .iter()
                .filter_map(|&i| d.by_entity.get(i).copied().flatten().map(|k| (d.items[k].lo, d.items[k].hi)))
                .fold((glam::DVec3::MAX, glam::DVec3::MIN), |(a, b), (l, h)| (a.min(l), b.max(h)));
            if lo.x > hi.x {
                return;
            }
            glam::DVec3::new((lo.x + hi.x) / 2.0, level + 1.6, (lo.z + hi.z) / 2.0)
        } else {
            glam::DVec3::new(median(mids.iter().map(|p| p.x).collect()), level + 1.6, median(mids.iter().map(|p| p.z).collect()))
        };
        let target = mids
            .iter()
            .map(|m| glam::DVec3::new(m.x, eye.y, m.z))
            .max_by(|a, b| a.distance_squared(eye).total_cmp(&b.distance_squared(eye)))
            .filter(|t| t.distance_squared(eye) >= 0.01)
            .unwrap_or(eye + glam::DVec3::NEG_Z);
        self.main_tab = 0;
        self.set_view(View::Model);
        self.walk = Some((crate::camera::Walk::looking(eye, target), name.to_string()));
        self.scene_dirty = true;
    }
}
