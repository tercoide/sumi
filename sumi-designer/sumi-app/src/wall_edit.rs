//! The wall editor (`fWallEdit`), something like Gambas': on a working copy, nothing changes until OK. The front
//! seen from side A (start on the left) with its openings, the section seen from the end, the core, the layers of
//! each side, the openings and the numbers (`Walls.Stats`). If other walls share the type, OK asks: this wall only
//! (a new type `<name> (2)`) or all of the type. Layers are saved as a finish (`Walls.FinishFor`).

use egui::{Color32, Pos2, Rect, RichText, Stroke, Vec2};
use glam::DVec3;
use serde_json::Value;
use sumi_file::ElementData;
use sumi_i18n::{t, tf};

use super::App;
use crate::tools;

pub struct WallEdit {
    entity: usize,
    id: String,
    type_orig: String,
    core: String,
    kind: String,
    material: String,
    thickness: f64,
    a: Vec<String>,
    b: Vec<String>,
    exterior: String,
    /// (type, from the start, sill)
    open: Vec<(String, f64, f64)>,
    pieces: Vec<(f64, f64, f64)>,
    lift: f64,
    sel_a: Option<usize>,
    sel_b: Option<usize>,
    sel_open: Option<usize>,
    coat_pick: String,
    open_pick: String,
    placing: bool,
    /// The opening dragged, and where along the wall the drag took it
    dragging: Option<(usize, f64)>,
    /// OK asked whether the other walls of the type change too
    asking: Option<usize>,
    error: Option<String>,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

/// Gambas' `Round(x, -4)` as text: 4 decimals, no trailing zeros.
fn num(x: f64) -> String {
    let r = format!("{:.4}", x);
    let r = r.trim_end_matches('0').trim_end_matches('.');
    if r == "-0" { "0".into() } else { r.into() }
}

impl App {
    /// The selection's wall, when it is one wall alone.
    pub(super) fn selected_wall(&self) -> Option<usize> {
        let d = self.doc.as_ref()?;
        let [i] = self.selection[..] else { return None };
        matches!(d.entities().get(i)?.element(), Some(ElementData::Wall(_))).then_some(i)
    }

    /// Opens the editor on wall i.
    pub(super) fn edit_wall(&mut self, i: usize) {
        let Some(d) = &self.doc else { return };
        let ents = d.entities();
        let Some(e) = ents.get(i) else { return };
        let Some(ElementData::Wall(w)) = e.element() else { return };
        if !d.project.wall_types.iter().any(|x| x.name == w.type_name) {
            self.message = Some(tf("Unknown wall type {0}", &[&w.type_name]));
            return;
        }
        let ctx = sumi_geom::Ctx::with_entities(&d.project, ents);
        self.wall_edit = edit_of(&d.project, &ctx, i, e);
    }

    /// The editor's window, while it is open.
    pub(super) fn wall_editor(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.wall_edit.take() else { return };
        let Some(d) = &self.doc else { return };
        let p = &d.project;
        let mut done: Option<bool> = None;
        let screen = ctx.content_rect();
        let size = Vec2::new((screen.width() - 60.0).min(1400.0), (screen.height() - 60.0).min(960.0));
        egui::Modal::new(egui::Id::unique("wall-edit")).show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            ui.vertical_centered(|ui| ui.strong(tf("Wall {0}", &[&w.id])));
            let st = stats(p, &w);
            // the two drawings
            ui.horizontal(|ui| {
                let fw = (size.x * 0.74).floor();
                let (r, resp) = ui.allocate_exact_size(Vec2::new(fw, size.y * 0.46), egui::Sense::click_and_drag());
                front(ui, p, &mut w, r, &resp);
                let (r2, _) = ui.allocate_exact_size(Vec2::new(size.x - fw - 8.0, size.y * 0.46), egui::Sense::hover());
                section(ui, p, &w, r2);
            });
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                // core, exterior, layers
                ui.vertical(|ui| {
                    ui.set_width(size.x * 0.36);
                    egui::Grid::new("we-core").num_columns(2).show(ui, |ui| {
                        ui.label(t("Core"));
                        let cores: Vec<String> = p.core_types.iter().map(|c| s(c, "Name")).collect();
                        let mut core = w.core.clone();
                        egui::ComboBox::from_id_salt("we-core-c")
                            .selected_text(if core.is_empty() { t("(own)").to_string() } else { core.clone() })
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for c in &cores {
                                    ui.selectable_value(&mut core, c.clone(), c);
                                }
                            });
                        if core != w.core {
                            // Walls.ApplyCore: the catalog's kind, material and thickness
                            if let Some(c) = p.core_types.iter().find(|c| s(c, "Name") == core) {
                                w.kind = s(c, "Kind");
                                w.material = s(c, "Material");
                                w.thickness = f(c, "Thickness");
                            }
                            w.core = core;
                        }
                        ui.end_row();
                        ui.label(t("Outside"));
                        egui::ComboBox::from_id_salt("we-ext")
                            .selected_text(t(ext_title(&w.exterior)))
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for k in ["A", "B", "interior"] {
                                    ui.selectable_value(&mut w.exterior, k.to_string(), t(ext_title(k)));
                                }
                            });
                        ui.end_row();
                        ui.label(t("Layer"));
                        egui::ComboBox::from_id_salt("we-coat").selected_text(w.coat_pick.clone()).width(220.0).show_ui(ui, |ui| {
                            for c in &p.coats {
                                let n = s(c, "Name");
                                ui.selectable_value(&mut w.coat_pick, n.clone(), n);
                            }
                        });
                        ui.end_row();
                    });
                    ui.columns(2, |c| {
                        layer_list(&mut c[0], "Side A, from the core outward", &mut w.a, &mut w.sel_a, &w.coat_pick, "we-a");
                        layer_list(&mut c[1], "Side B, from the core outward", &mut w.b, &mut w.sel_b, &w.coat_pick, "we-b");
                    });
                });
                ui.separator();
                // openings
                ui.vertical(|ui| {
                    ui.set_width(size.x * 0.36);
                    ui.label(t("Openings in this wall"));
                    egui::ScrollArea::vertical().id_salt("we-open").max_height(size.y * 0.3).show(ui, |ui| {
                        egui::Grid::new("we-open-g").striped(true).num_columns(6).show(ui, |ui| {
                            for h in ["Type", "From start", "Sill", "Width", "Height", "Problem"] {
                                ui.strong(t(h));
                            }
                            ui.end_row();
                            let probs: Vec<String> = (0..w.open.len()).map(|k| opening_problem(p, &w, k)).collect();
                            for (k, o) in w.open.iter_mut().enumerate() {
                                let sel = w.sel_open == Some(k);
                                if ui.selectable_label(sel, &o.0).clicked() {
                                    w.sel_open = Some(k);
                                }
                                ui.add(egui::DragValue::new(&mut o.1).speed(0.01).max_decimals(3));
                                ui.add(egui::DragValue::new(&mut o.2).speed(0.01).max_decimals(3));
                                let ty = p.opening_types.iter().find(|x| s(x, "Name") == o.0);
                                ui.label(ty.map(|x| format!("{:.2}", f(x, "Width"))).unwrap_or_default());
                                ui.label(ty.map(|x| format!("{:.2}", f(x, "Height"))).unwrap_or_default());
                                ui.label(RichText::new(t(&probs[k])).color(Color32::from_rgb(240, 120, 90)));
                                ui.end_row();
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("we-otype").selected_text(w.open_pick.clone()).width(110.0).show_ui(ui, |ui| {
                            for o in &p.opening_types {
                                let n = s(o, "Name");
                                ui.selectable_value(&mut w.open_pick, n.clone(), n);
                            }
                        });
                        if ui.add(egui::Button::new(t("Place")).selected(w.placing)).on_hover_text(t("Then click on the front view")).clicked() {
                            w.placing = !w.placing;
                        }
                        if ui.add_enabled(w.sel_open.is_some(), egui::Button::new(t("Remove"))).clicked() {
                            if let Some(k) = w.sel_open.take() {
                                w.open.remove(k);
                            }
                        }
                    });
                    ui.small(t("Drag an opening in the front view to move it."));
                });
                ui.separator();
                // the numbers
                ui.vertical(|ui| {
                    egui::Grid::new("we-stats").striped(true).num_columns(2).show(ui, |ui| {
                        for (k, v) in [
                            ("Total width (m)", format!("{:.3}", st.thickness)),
                            ("Length (m)", format!("{:.2}", st.length)),
                            ("Height (m)", format!("{:.2}", st.height)),
                            ("Gross area (m2)", format!("{:.2}", st.gross)),
                            ("Openings (m2)", format!("{:.2}", st.openings)),
                            ("Net area (m2)", format!("{:.2}", st.net)),
                            ("Weight (kg/m2)", format!("{:.0}", st.kg_m2)),
                            ("Total weight (kg)", format!("{:.0}", st.kg)),
                            ("Weight on support (kN/m)", format!("{:.2}", st.kn_m)),
                            ("R total (m2.K/W)", format!("{:.2}", st.r)),
                            ("U wall (W/m2.K)", format!("{:.2}", st.u)),
                            ("U with openings", format!("{:.2}", st.u_mean)),
                        ] {
                            ui.label(t(k));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.monospace(v));
                            ui.end_row();
                        }
                    });
                });
            });
            ui.add_space(8.0);
            if let Some(e) = &w.error {
                ui.colored_label(Color32::from_rgb(240, 120, 90), e);
            }
            if let Some(n) = w.asking {
                ui.label(tf("{0} other wall(s) use the type {1}. Apply this core and layers to:", &[&n, &w.type_orig]));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w.asking.is_some() {
                    if ui.button(t("Cancel")).clicked() {
                        w.asking = None;
                    }
                    if ui.button(t("All walls of this type")).clicked() {
                        done = Some(true);
                    }
                    if ui.button(t("This wall only")).clicked() {
                        done = Some(false);
                    }
                } else {
                    if ui.button(t("Cancel")).clicked() {
                        self.wall_edit = None;
                        w.entity = usize::MAX;
                    }
                    if ui.button(RichText::new(t("OK")).strong()).clicked() {
                        let others = d
                            .entities()
                            .iter()
                            .filter(|e| !e.is_copy() && matches!(e.element(), Some(ElementData::Wall(x)) if x.type_name == w.type_orig))
                            .count()
                            .saturating_sub(1);
                        if type_changed(p, &w) && others > 0 {
                            w.asking = Some(others);
                        } else {
                            done = Some(false);
                        }
                    }
                }
            });
        });
        if w.entity == usize::MAX {
            return; // cancelled
        }
        match done {
            Some(all) => match self.apply_wall_edit(&w, all) {
                Ok(()) => self.mark_all(),
                Err(e) => {
                    w.error = Some(e);
                    w.asking = None;
                    self.wall_edit = Some(w);
                }
            },
            None => self.wall_edit = Some(w),
        }
    }

    /// `fWallEdit.Apply`: the type (in place, or a new one for this wall only), the finishes, then the wall's
    /// openings and outside in one undo step.
    /// The wall editor's changes to wall i given as data (the assistant's): core, kind, material, thickness, the
    /// coats of each side (`layers_a`, `layers_b`), the exterior side and the openings; `all_of_type` changes the
    /// other walls of its type too, else this wall gets a type of its own
    pub(super) fn edit_wall_data(&mut self, i: usize, input: &Value) -> Result<(), String> {
        let d = self.doc.as_ref().ok_or("No design open")?;
        let ents = d.entities();
        let e = ents.get(i).ok_or("No such wall")?;
        let ctx = sumi_geom::Ctx::with_entities(&d.project, ents);
        let mut w = edit_of(&d.project, &ctx, i, e).ok_or("Not a wall with a known type")?;
        let p = &d.project;
        let text = |k: &str| input[k].as_str().map(String::from);
        if let Some(c) = text("core") {
            if !c.is_empty() && !p.core_types.iter().any(|x| s(x, "Name") == c) {
                return Err(format!("Unknown core type {c}"));
            }
            w.core = c;
        }
        if let Some(k) = text("kind") {
            w.kind = k;
        }
        if let Some(m) = text("material") {
            if !p.materials.iter().any(|x| x.name == m) {
                return Err(format!("Unknown material {m}: add it to the design first (set_material)"));
            }
            w.material = m;
        }
        if let Some(t) = input["thickness"].as_f64() {
            if !(0.01..=1.0).contains(&t) {
                return Err("thickness: 0.01 to 1 m".into());
            }
            w.thickness = t;
        }
        for (key, side) in [("layers_a", &mut w.a), ("layers_b", &mut w.b)] {
            if let Some(list) = input[key].as_array() {
                let mut coats = Vec::new();
                for n in list {
                    let n = n.as_str().unwrap_or_default();
                    if !p.coats.iter().any(|c| s(c, "Name") == n) {
                        return Err(format!("Unknown coat {n}: add it to the design first (set_coat)"));
                    }
                    coats.push(n.to_string());
                }
                *side = coats;
            }
        }
        if let Some(x) = text("exterior") {
            if !["A", "B", "interior"].contains(&x.as_str()) {
                return Err("exterior: A, B or interior".into());
            }
            w.exterior = x;
        }
        if let Some(list) = input["openings"].as_array() {
            let mut open = Vec::new();
            for o in list {
                let ty = o["type"].as_str().unwrap_or_default();
                let Some(t) = p.opening_types.iter().find(|t| s(t, "Name") == ty) else { return Err(format!("Unknown opening type {ty}")) };
                let at = o["at"].as_f64().ok_or("Each opening needs at (metres from the wall's start)")?;
                open.push((ty.to_string(), at, o["sill"].as_f64().unwrap_or(f(t, "Sill"))));
            }
            w.open = open;
        }
        let all = input["all_of_type"].as_bool().unwrap_or(false);
        self.apply_wall_edit(&w, all)
    }

    fn apply_wall_edit(&mut self, w: &WallEdit, all: bool) -> Result<(), String> {
        let Some(d) = &mut self.doc else { return Ok(()) };
        if let Some(e) = (0..w.open.len()).map(|k| opening_problem(&d.project, w, k)).find(|e| !e.is_empty()) {
            return Err(t(&e).to_string());
        }
        let mut type_name = w.type_orig.clone();
        if type_changed(&d.project, w) {
            let fa = finish_for(d, &w.a);
            let fb = finish_for(d, &w.b);
            let users = d
                .entities()
                .iter()
                .filter(|e| !e.is_copy() && matches!(e.element(), Some(ElementData::Wall(x)) if x.type_name == w.type_orig))
                .count();
            let p = &mut d.project;
            let Some(k) = p.wall_types.iter().position(|x| x.name == w.type_orig) else {
                return Err(tf("Unknown wall type {0}", &[&w.type_orig]));
            };
            let mut ty = p.wall_types[k].clone();
            ty.kind = w.kind.clone();
            ty.material = w.material.clone();
            ty.thickness = w.thickness;
            ty.finish_a = fa;
            ty.finish_b = fb;
            if w.core.is_empty() {
                ty.extra.remove("Core");
            } else {
                ty.extra.insert("Core".into(), Value::String(w.core.clone()));
            }
            if users > 1 && !all {
                let mut i = 1;
                loop {
                    i += 1;
                    type_name = format!("{} ({i})", w.type_orig);
                    if !p.wall_types.iter().any(|x| x.name == type_name) {
                        break;
                    }
                }
                ty.name = type_name.clone();
                ty.id = new_table_id(p);
                p.wall_types.push(ty);
            } else {
                p.wall_types[k] = ty;
            }
        }
        let Some(old) = d.entities().get(w.entity).cloned() else { return Ok(()) };
        let Some(ElementData::Wall(mut data)) = old.element() else { return Ok(()) };
        data.type_name = type_name;
        data.openings = if w.open.is_empty() {
            "none".into()
        } else {
            w.open.iter().map(|(ty, at, sill)| format!("{ty};{};{}", num(*at), num(*sill))).collect::<Vec<_>>().join("|")
        };
        data.exterior = w.exterior.clone();
        let mut new = old.clone();
        new.set_element(&ElementData::Wall(data));
        let step = vec![tools::Change::Set { at: w.entity, old: Box::new(old), new: Box::new(new) }];
        tools::apply(d, &step);
        // a type changed in place changes every wall of it
        d.rebuild_all();
        self.history.push(step);
        self.status = tf("Wall {0} changed", &[&w.id]);
        Ok(())
    }
}

fn ext_title(k: &str) -> &'static str {
    match k {
        "A" => "Side A is outside",
        "B" => "Side B is outside",
        _ => "Interior wall",
    }
}

/// The ids of the tables: one more than the largest hex id there is.
fn new_table_id(p: &sumi_file::Project) -> String {
    let mut max = 0u64;
    let mut see = |id: &str| {
        if let Ok(v) = u64::from_str_radix(id, 16) {
            max = max.max(v);
        }
    };
    for x in &p.wall_types {
        see(&x.id);
    }
    for x in &p.finishes {
        see(&x.id);
    }
    for m in &p.models {
        for e in &m.entities {
            see(&e.id);
        }
    }
    format!("{:X}", max + 1)
}

/// `Walls.FinishFor`: a finish with exactly those layers, an existing one or a new `Wall finish N`; "" for none.
fn finish_for(d: &mut crate::doc::Doc, layers: &[String]) -> String {
    if layers.is_empty() {
        return String::new();
    }
    let p = &mut d.project;
    if let Some(f) = p.finishes.iter().find(|f| f.layers == layers) {
        return f.name.clone();
    }
    let mut i = 0;
    let name = loop {
        i += 1;
        let n = format!("{} {i}", t("Wall finish"));
        if !p.finishes.iter().any(|f| f.name == n) {
            break n;
        }
    };
    let id = new_table_id(p);
    p.finishes.push(sumi_file::model::Finish { id, name: name.clone(), layers: layers.to_vec(), extra: Default::default() });
    name
}

fn type_changed(p: &sumi_file::Project, w: &WallEdit) -> bool {
    let Some(ty) = p.wall_types.iter().find(|x| x.name == w.type_orig) else { return false };
    let layers = |fin: &str| p.finishes.iter().find(|x| x.name == fin).map(|x| x.layers.clone()).unwrap_or_default();
    let core = ty.extra.get("Core").and_then(Value::as_str).unwrap_or("");
    core != w.core
        || ty.kind != w.kind
        || ty.material != w.material
        || (ty.thickness - w.thickness).abs() > 1e-9
        || layers(&ty.finish_a) != w.a
        || layers(&ty.finish_b) != w.b
}

/// `Walls.OpeningProblem`, "" if it fits.
fn opening_problem(p: &sumi_file::Project, w: &WallEdit, i: usize) -> String {
    let (ty, at, sill) = &w.open[i];
    let Some(o) = p.opening_types.iter().find(|x| s(x, "Name") == *ty) else {
        return format!("{} {ty}", t("Unknown opening type"));
    };
    let (wd, ht) = (f(o, "Width"), f(o, "Height"));
    let end = at + wd;
    let (Some(first), Some(last)) = (w.pieces.first(), w.pieces.last()) else {
        return t("The wall has no length").into();
    };
    if *at < first.0 - 1e-6 || end > last.1 + 1e-6 {
        return format!("{ty}: {}", t("falls outside the wall"));
    }
    if *sill < -1e-6 {
        return format!("{ty}: {}", t("starts below the wall"));
    }
    let head = w.pieces.iter().filter(|pc| pc.1 > at + 1e-6 && pc.0 < end - 1e-6).map(|pc| pc.2).fold(f64::INFINITY, f64::min);
    if sill + ht > head + 1e-6 {
        return format!("{ty}: {}", t("is taller than the wall there"));
    }
    for (k, (u, a2, s2)) in w.open.iter().enumerate() {
        if k == i {
            continue;
        }
        let Some(o2) = p.opening_types.iter().find(|x| s(x, "Name") == *u) else { continue };
        if *a2 < end - 1e-6 && a2 + f(o2, "Width") > at + 1e-6 && *s2 < sill + ht - 1e-6 && s2 + f(o2, "Height") > sill + 1e-6 {
            return format!("{ty}: {} {u}", t("overlaps"));
        }
    }
    String::new()
}

#[derive(Default)]
struct Stats {
    thickness: f64,
    kg_m2: f64,
    length: f64,
    height: f64,
    gross: f64,
    openings: f64,
    net: f64,
    kg: f64,
    kn_m: f64,
    r: f64,
    u: f64,
    u_mean: f64,
}

/// A coat's kg/m2 (`Coats.MassOf`): its own, else its material's, else typical of its kind.
fn coat_mass(p: &sumi_file::Project, c: &Value) -> f64 {
    if f(c, "Mass") > 0.0 {
        return f(c, "Mass");
    }
    let th = f(c, "Thickness");
    if let Some(m) = p.materials.iter().find(|m| m.name == s(c, "Material")) {
        if m.density > 0.0 && th > 0.0 {
            return m.density * th;
        }
    }
    match s(c, "Kind").as_str() {
        "render" => 30.0,
        "screed" => 60.0,
        "tiles" => 18.0,
        "membrane" => 4.0,
        "insulation" => 2.0,
        "paint" => 0.3,
        "primer" => 0.2,
        "varnish" => 0.15,
        "paper" => 0.4,
        "cladding" => 15.0,
        _ => 1.0,
    }
}

fn conductivity(m: &sumi_file::model::Material) -> f64 {
    m.extra.get("Conductivity").and_then(Value::as_f64).unwrap_or(0.0)
}

/// A wall as the editor (and `Walls.StatsOf`) sees it: its type's core and layers, its openings, its pieces and lift.
fn edit_of(p: &sumi_file::Project, ctx: &sumi_geom::Ctx, i: usize, e: &sumi_file::Entity) -> Option<WallEdit> {
    let Some(ElementData::Wall(w)) = e.element() else { return None };
    let ty = p.wall_types.iter().find(|x| x.name == w.type_name)?;
    let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
    if pts.len() < 2 {
        return None;
    }
    let an = sumi_geom::walls::analyze(ctx, &e.id, pts[0], pts[1], &w);
    let lift = sumi_geom::walls::lift(ctx, &w, &an);
    let layers = |fin: &str| p.finishes.iter().find(|x| x.name == fin).map(|x| x.layers.clone()).unwrap_or_default();
    let open = w
        .openings
        .split('|')
        .filter_map(|o| {
            let v: Vec<&str> = o.split(';').collect();
            (v.len() >= 3).then(|| (v[0].to_string(), v[1].parse().unwrap_or(0.0), v[2].parse().unwrap_or(0.0)))
        })
        .collect();
    Some(WallEdit {
        entity: i,
        id: e.id.clone(),
        type_orig: ty.name.clone(),
        core: ty.extra.get("Core").and_then(Value::as_str).unwrap_or("").to_string(),
        kind: ty.kind.clone(),
        material: ty.material.clone(),
        thickness: ty.thickness,
        a: layers(&ty.finish_a),
        b: layers(&ty.finish_b),
        exterior: if w.exterior == "A" || w.exterior == "B" { w.exterior.clone() } else { "interior".into() },
        open,
        pieces: an.pieces,
        lift,
        sel_a: None,
        sel_b: None,
        sel_open: None,
        coat_pick: p.coats.first().map(|c| s(c, "Name")).unwrap_or_default(),
        open_pick: p.opening_types.first().map(|c| s(c, "Name")).unwrap_or_default(),
        placing: false,
        dragging: None,
        asking: None,
        error: None,
    })
}

/// What a wall weighs, kg, and its pieces (from, to, head) (`Walls.StatsOf`): None without a known type.
#[allow(dead_code)] // for the slab plates (slab-plates.md, stage 3)
pub(crate) fn wall_weight(p: &sumi_file::Project, ctx: &sumi_geom::Ctx, e: &sumi_file::Entity) -> Option<(f64, Vec<(f64, f64, f64)>)> {
    let w = edit_of(p, ctx, 0, e)?;
    let kg = stats(p, &w).kg;
    Some((kg, w.pieces))
}

/// `Walls.Stats`: Rsi 0.13 and Rse 0.04 (IRAM 11601, horizontal flow), or 0.13 both sides for an interior wall.
fn stats(p: &sumi_file::Project, w: &WallEdit) -> Stats {
    let mut st = Stats::default();
    let (mut th, mut kg, mut r) = (w.thickness, 0.0, 0.0);
    // the core: the catalog's, or its material's
    if let Some(c) = p.core_types.iter().find(|c| !w.core.is_empty() && s(c, "Name") == w.core) {
        kg = f(c, "Mass");
        r = f(c, "Resistance");
    } else if let Some(m) = p.materials.iter().find(|m| m.name == w.material) {
        kg = m.density * w.thickness;
        if conductivity(m) > 0.0 {
            r = w.thickness / conductivity(m);
        }
    }
    for name in w.a.iter().chain(&w.b) {
        let Some(c) = p.coats.iter().find(|c| s(c, "Name") == *name) else { continue };
        th += f(c, "Thickness");
        kg += coat_mass(p, c);
        if let Some(m) = p.materials.iter().find(|m| m.name == s(c, "Material")) {
            if conductivity(m) > 0.0 {
                r += f(c, "Thickness") / conductivity(m);
            }
        }
    }
    for pc in &w.pieces {
        st.length += pc.1 - pc.0;
        st.gross += (pc.1 - pc.0) * (pc.2 - w.lift).max(0.0);
        st.height = st.height.max(pc.2);
    }
    let holes: Vec<(f64, f64, f64, f64)> = w
        .open
        .iter()
        .filter_map(|(ty, at, sill)| {
            let o = p.opening_types.iter().find(|x| s(x, "Name") == *ty)?;
            Some((*at, at + f(o, "Width"), *sill, sill + f(o, "Height")))
        })
        .collect();
    st.net = sumi_geom::walls::Grid::build(&w.pieces, &holes, w.lift).area();
    st.openings = st.gross - st.net;
    st.thickness = th;
    st.kg_m2 = kg;
    st.r = r + 0.13 + if w.exterior == "A" || w.exterior == "B" { 0.04 } else { 0.13 };
    st.u = 1.0 / st.r;
    st.kg = st.net * kg;
    let mut ua = st.net * st.u;
    for (ty, _, _) in &w.open {
        if let Some(o) = p.opening_types.iter().find(|x| s(x, "Name") == *ty) {
            let a = f(o, "Width") * f(o, "Height");
            st.kg += a * f(o, "Mass");
            ua += a * f(o, "UValue");
        }
    }
    st.kn_m = if st.length > 0.0 { st.kg * 0.00981 / st.length } else { 0.0 };
    st.u_mean = if st.net + st.openings > 0.0 { ua / (st.net + st.openings) } else { 0.0 };
    st
}

fn colour_of(p: &sumi_file::Project, material: &str, fallback: Color32) -> Color32 {
    match p.materials.iter().find(|m| m.name == material) {
        Some(m) if m.colour != 0x80_8080 => {
            let c = sumi_geom::builder::rgb(m.colour);
            Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
        }
        _ => fallback,
    }
}

const BRICK: Color32 = Color32::from_rgb(176, 88, 60);
const INK: Color32 = Color32::from_rgb(40, 48, 70);
const DIM: Color32 = Color32::from_rgb(70, 90, 140);

/// The front seen from side A, the start on the left: the wall, the openings (a door with its swing), the
/// dimensions; Place, and dragging an opening, happen here.
fn front(ui: &mut egui::Ui, p: &sumi_file::Project, w: &mut WallEdit, r: Rect, resp: &egui::Response) {
    let paint = ui.painter_at(r);
    paint.rect_filled(r, 0.0, Color32::WHITE);
    paint.text(r.left_top() + Vec2::new(6.0, 4.0), egui::Align2::LEFT_TOP, t("Seen from side A. Start of the wall on the left"), egui::FontId::proportional(11.0), DIM);
    let (Some(first), Some(last)) = (w.pieces.first().copied(), w.pieces.last().copied()) else { return };
    let (s0, s1) = (first.0.min(0.0), last.1.max(first.0 + 0.01));
    let head = w.pieces.iter().map(|x| x.2).fold(0.0, f64::max).max(0.5);
    let k = ((r.width() as f64 - 120.0) / (s1 - s0)).min((r.height() as f64 - 110.0) / head);
    let o = Pos2::new(r.center().x - ((s1 + s0) / 2.0 * k) as f32, r.bottom() - 60.0);
    let at = |s: f64, y: f64| Pos2::new(o.x + (s * k) as f32, o.y - (y * k) as f32);
    // the storey (beams and slabs over, columns at the ends) in grey, the wall over it
    let storey = w.pieces.iter().map(|x| x.2).fold(0.0, f64::max);
    paint.rect_filled(Rect::from_two_pos(at(s0 - 0.12, -0.12), at(s1 + 0.12, storey + 0.12)), 0.0, Color32::from_gray(205));
    let core = colour_of(p, &w.material, BRICK);
    for pc in &w.pieces {
        paint.rect_filled(Rect::from_two_pos(at(pc.0, w.lift), at(pc.1, pc.2)), 0.0, core);
    }
    // the openings
    let mut boxes = Vec::new();
    for (i, (ty, a, sill)) in w.open.iter().enumerate() {
        let Some(t) = p.opening_types.iter().find(|x| s(x, "Name") == *ty) else { continue };
        let (wd, ht) = (f(t, "Width"), f(t, "Height"));
        let b = Rect::from_two_pos(at(*a, *sill), at(a + wd, sill + ht));
        paint.rect_filled(b, 0.0, Color32::from_rgb(240, 228, 205));
        let sel = w.sel_open == Some(i);
        paint.rect_stroke(b, 0.0, Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { super::ORANGE } else { INK }), egui::StrokeKind::Inside);
        if s(t, "Kind") == "door" {
            paint.line_segment([b.left_top(), b.right_center()], Stroke::new(1.0, INK));
            paint.line_segment([b.left_bottom(), b.right_center()], Stroke::new(1.0, INK));
        }
        paint.text(b.center(), egui::Align2::CENTER_CENTER, ty, egui::FontId::proportional(11.0), INK);
        boxes.push((i, b, *a));
    }
    // dimensions: the height on the left, the stretches between openings and the length below
    let d = Stroke::new(1.0, INK);
    let x = at(s0, 0.0).x - 24.0;
    paint.line_segment([Pos2::new(x, at(0.0, w.lift).y), Pos2::new(x, at(0.0, head).y)], d);
    paint.text(Pos2::new(x - 4.0, at(0.0, head / 2.0).y), egui::Align2::RIGHT_CENTER, format!("{head:.2}"), egui::FontId::proportional(11.0), INK);
    let mut marks = vec![first.0, last.1];
    for (ty, a, _) in &w.open {
        if let Some(t) = p.opening_types.iter().find(|x| s(x, "Name") == *ty) {
            marks.push(*a);
            marks.push(a + f(t, "Width"));
        }
    }
    marks.sort_by(f64::total_cmp);
    marks.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let y1 = o.y + 20.0;
    for m in marks.windows(2) {
        paint.line_segment([Pos2::new(at(m[0], 0.0).x, y1), Pos2::new(at(m[1], 0.0).x, y1)], d);
        paint.line_segment([Pos2::new(at(m[0], 0.0).x, y1 - 4.0), Pos2::new(at(m[0], 0.0).x, y1 + 4.0)], d);
        paint.text(Pos2::new(at((m[0] + m[1]) / 2.0, 0.0).x, y1 - 3.0), egui::Align2::CENTER_BOTTOM, format!("{:.2}", m[1] - m[0]), egui::FontId::proportional(11.0), INK);
    }
    let y2 = o.y + 42.0;
    paint.line_segment([Pos2::new(at(first.0, 0.0).x, y2), Pos2::new(at(last.1, 0.0).x, y2)], d);
    paint.text(Pos2::new(at((first.0 + last.1) / 2.0, 0.0).x, y2 + 2.0), egui::Align2::CENTER_TOP, format!("{:.2}", last.1 - first.0), egui::FontId::proportional(11.0), INK);
    // interaction
    let along = |pos: Pos2| (pos.x - o.x) as f64 / k;
    if let Some(pos) = resp.interact_pointer_pos() {
        if resp.drag_started() {
            if let Some((i, _, a)) = boxes.iter().find(|b| b.1.contains(pos)) {
                w.sel_open = Some(*i);
                w.dragging = Some((*i, a - along(pos)));
            }
        }
        if let (true, Some((i, off))) = (resp.dragged(), w.dragging) {
            // to the cm
            w.open[i].1 = ((along(pos) + off) * 100.0).round() / 100.0;
        }
    }
    if resp.drag_stopped() {
        w.dragging = None;
    }
    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if w.placing {
                if let Some(t) = p.opening_types.iter().find(|x| s(x, "Name") == w.open_pick) {
                    let a = ((along(pos) - f(t, "Width") / 2.0) * 100.0).round() / 100.0;
                    w.open.push((w.open_pick.clone(), a, f(t, "Sill")));
                    w.sel_open = Some(w.open.len() - 1);
                }
                w.placing = false;
            } else {
                w.sel_open = boxes.iter().find(|b| b.1.contains(pos)).map(|b| b.0);
            }
        }
    }
}

/// The section seen from the end: side A on the left, its layers outward, the core hatched, side B; a legend.
fn section(ui: &mut egui::Ui, p: &sumi_file::Project, w: &WallEdit, r: Rect) {
    let paint = ui.painter_at(r);
    paint.rect_filled(r, 0.0, Color32::WHITE);
    paint.text(r.left_top() + Vec2::new(6.0, 4.0), egui::Align2::LEFT_TOP, t("Section, seen from the end"), egui::FontId::proportional(11.0), DIM);
    let side = |k: &str| if w.exterior == k { format!("{} {} ({})", t("Side"), k, t("outside")) } else { format!("{} {k}", t("Side")) };
    paint.text(r.left_top() + Vec2::new(6.0, 18.0), egui::Align2::LEFT_TOP, side("A"), egui::FontId::proportional(11.0), INK);
    paint.text(r.right_top() + Vec2::new(-6.0, 18.0), egui::Align2::RIGHT_TOP, side("B"), egui::FontId::proportional(11.0), INK);
    let coat = |n: &str| p.coats.iter().find(|c| s(c, "Name") == n);
    // (label, name, thickness, colour), from side A's outermost to side B's
    let mut layers: Vec<(String, String, f64, Color32)> = Vec::new();
    for (i, n) in w.a.iter().enumerate().rev() {
        let c = coat(n);
        let col = c.map(|c| colour_of(p, &s(c, "Material"), Color32::from_gray(200))).unwrap_or(Color32::from_gray(200));
        layers.push((format!("A{}", i + 1), n.clone(), c.map(|c| f(c, "Thickness")).unwrap_or(0.0), col));
    }
    layers.push(("C".into(), if w.core.is_empty() { w.material.clone() } else { w.core.clone() }, w.thickness, colour_of(p, &w.material, BRICK)));
    for (i, n) in w.b.iter().enumerate() {
        let c = coat(n);
        let col = c.map(|c| colour_of(p, &s(c, "Material"), Color32::from_gray(200))).unwrap_or(Color32::from_gray(200));
        layers.push((format!("B{}", i + 1), n.clone(), c.map(|c| f(c, "Thickness")).unwrap_or(0.0), col));
    }
    let total: f64 = layers.iter().map(|l| l.2.max(0.0)).sum::<f64>().max(0.01);
    let band = Rect::from_min_max(r.left_top() + Vec2::new(24.0, 52.0), Pos2::new(r.right() - 24.0, r.top() + r.height() * 0.55));
    let k = band.width() as f64 / total;
    let mut x = band.left();
    for (label, _, th, col) in &layers {
        let wpx = ((th * k) as f32).max(if *th > 0.0 { 2.0 } else { 1.0 });
        let b = Rect::from_min_size(Pos2::new(x, band.top()), Vec2::new(wpx, band.height()));
        paint.rect_filled(b, 0.0, *col);
        paint.rect_stroke(b, 0.0, Stroke::new(1.0, INK), egui::StrokeKind::Inside);
        if label == "C" {
            // hatched
            let mut hx = b.left() - b.height();
            while hx < b.right() {
                let a = Pos2::new(hx.max(b.left()), b.bottom() - (hx.max(b.left()) - hx));
                let e = Pos2::new((hx + b.height()).min(b.right()), b.bottom() - ((hx + b.height()).min(b.right()) - hx));
                paint.line_segment([a, e], Stroke::new(0.7, INK));
                hx += 8.0;
            }
        }
        if *th > 0.004 || label == "C" {
            paint.text(Pos2::new(b.center().x, band.top() - 3.0), egui::Align2::CENTER_BOTTOM, label, egui::FontId::proportional(10.0), INK);
        }
        x += wpx;
    }
    paint.line_segment([Pos2::new(band.left(), band.bottom() + 10.0), Pos2::new(x, band.bottom() + 10.0)], Stroke::new(1.0, INK));
    paint.text(Pos2::new((band.left() + x) / 2.0, band.bottom() + 12.0), egui::Align2::CENTER_TOP, format!("{total:.3} m"), egui::FontId::proportional(11.0), INK);
    // the legend
    let mut y = band.bottom() + 34.0;
    for (label, name, th, col) in &layers {
        paint.rect_filled(Rect::from_min_size(Pos2::new(r.left() + 8.0, y), Vec2::splat(9.0)), 0.0, *col);
        paint.text(Pos2::new(r.left() + 22.0, y - 1.0), egui::Align2::LEFT_TOP, format!("{label}   {name}"), egui::FontId::proportional(10.5), INK);
        paint.text(Pos2::new(r.right() - 8.0, y - 1.0), egui::Align2::RIGHT_TOP, format!("{} cm", num(th * 100.0)), egui::FontId::proportional(10.5), INK);
        y += 15.0;
        if y > r.bottom() - 10.0 {
            break;
        }
    }
}

/// A side's layers with Add, Remove, In (toward the core) and Out.
fn layer_list(ui: &mut egui::Ui, title: &str, list: &mut Vec<String>, sel: &mut Option<usize>, pick: &str, id: &str) {
    ui.label(t(title));
    egui::Frame::new().stroke(ui.visuals().widgets.noninteractive.bg_stroke).inner_margin(4.0).show(ui, |ui| {
        ui.set_min_height(150.0);
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt(id).max_height(150.0).show(ui, |ui| {
            for (i, n) in list.iter().enumerate() {
                if ui.selectable_label(*sel == Some(i), n).clicked() {
                    *sel = Some(i);
                }
            }
        });
    });
    ui.horizontal(|ui| {
        if ui.small_button(t("Add")).clicked() && !pick.is_empty() {
            let at = sel.map(|i| i + 1).unwrap_or(list.len());
            list.insert(at, pick.to_string());
            *sel = Some(at);
        }
        let has = sel.is_some_and(|i| i < list.len());
        if ui.add_enabled(has, egui::Button::new(t("Remove")).small()).clicked() {
            if let Some(i) = sel.take() {
                list.remove(i);
            }
        }
        if ui.add_enabled(has && sel.unwrap_or(0) > 0, egui::Button::new(t("In")).small()).clicked() {
            let i = sel.unwrap();
            list.swap(i, i - 1);
            *sel = Some(i - 1);
        }
        if ui.add_enabled(has && sel.unwrap_or(0) + 1 < list.len(), egui::Button::new(t("Out")).small()).clicked() {
            let i = sel.unwrap();
            list.swap(i, i + 1);
            *sel = Some(i + 1);
        }
    });
}
