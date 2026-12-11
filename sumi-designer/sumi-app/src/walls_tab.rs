//! The Walls tab (`fWalls`) and its dialogs: the type new walls take and the types' colour in plans, the walls
//! (double click: the wall editor), Wall types (`fWallTypes`: the types and the core catalog) and Openings
//! (`fOpenings`: the opening types and every placed opening). Tables change at once, without undo, as in Gambas.

use egui::{Color32, RichText, Vec2};
use serde_json::{json, Value};
use sumi_file::ElementData;
use sumi_i18n::{t, tf};

use super::{App, PALETTE};

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn combo(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, v: &mut String, list: &[String], none: bool, width: f32) -> bool {
    let mut changed = false;
    let shown = if v.is_empty() { t("(none)").to_string() } else { v.clone() };
    egui::ComboBox::from_id_salt(id).selected_text(shown).width(width).show_ui(ui, |ui| {
        if none {
            changed |= ui.selectable_value(v, String::new(), t("(none)")).changed();
        }
        for n in list {
            changed |= ui.selectable_value(v, n.clone(), n).changed();
        }
    });
    changed
}

fn del_button(ui: &mut egui::Ui) -> bool {
    let img = egui::Image::new(sumi_ui::icons::icon("cad/alter-delete.svg")).fit_to_exact_size(Vec2::splat(14.0));
    ui.add(egui::Button::image(img).frame(true).frame_when_inactive(false)).on_hover_text(t("Delete")).clicked()
}


impl App {
    pub(super) fn walls_tab(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.doc else { return };
        let types: Vec<String> = d.project.wall_types.iter().map(|w| w.name.clone()).collect();
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(t("New walls"));
            combo(ui, "nw", &mut d.project.current.wall_type, &types, false, 200.0);
            ui.add_space(16.0);
            ui.label(t("Colour in plans"));
            let id = egui::Id::unique("colour-type");
            let mut pick: String = ui.data(|x| x.get_temp(id)).unwrap_or_else(|| d.project.current.wall_type.clone());
            combo(ui, "ct", &mut pick, &types, false, 200.0);
            if let Some(k) = d.project.wall_types.iter().position(|w| w.name == pick) {
                let w = &mut d.project.wall_types[k];
                let own = w.extra.get("Colour").and_then(Value::as_i64).unwrap_or(-1);
                let c = if own >= 0 { own } else { PALETTE[k % PALETTE.len()] };
                let mut col = Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
                if ui.color_edit_button_srgba(&mut col).changed() {
                    w.extra.insert("Colour".into(), json!(((col.r() as i64) << 16) | ((col.g() as i64) << 8) | col.b() as i64));
                    changed = true;
                }
                if ui.add_enabled(own >= 0, egui::Button::new(t("Automatic"))).clicked() {
                    w.extra.insert("Colour".into(), json!(-1));
                    changed = true;
                }
            }
            ui.data_mut(|x| x.insert_temp(id, pick));
        });
        ui.label(t("The walls of this building. Double click one to edit its layers and openings."));
        let table = self.walls_table();
        let mut edit = None;
        ui.allocate_ui(Vec2::new(ui.available_width(), ui.available_height() - 36.0), |ui| {
            edit = self.table(ui, &table);
        });
        ui.horizontal(|ui| {
            let sel = self.selection.first().copied().filter(|&i| self.doc.as_ref().is_some_and(|d| d.entities().get(i).is_some_and(|e| e.entity == "WALL")));
            if ui.add_enabled(sel.is_some(), egui::Button::new(t("Edit wall"))).clicked() {
                edit = sel;
            }
            if ui.button(t("Wall types")).clicked() {
                self.walls_dialog = 1;
            }
            if ui.button(t("Openings")).clicked() {
                self.walls_dialog = 2;
            }
        });
        if changed {
            if let Some(d) = &mut self.doc {
                d.dirty = true;
            }
            self.scene_dirty = true;
        }
        if let Some(i) = edit {
            self.edit_wall(i);
        }
    }

    /// The Wall types and Openings dialogs, while one is open.
    pub(super) fn walls_dialogs(&mut self, ctx: &egui::Context) {
        if self.walls_dialog == 0 {
            return;
        }
        let mut close = false;
        let mut changed = false;
        let size = ctx.content_rect().size() - Vec2::splat(80.0);
        egui::Modal::new(egui::Id::unique("walls-dialog")).show(ctx, |ui| {
            ui.set_width(size.x.min(1300.0));
            ui.set_max_height(size.y);
            egui::ScrollArea::vertical().max_height(size.y - 50.0).show(ui, |ui| {
                changed = if self.walls_dialog == 1 { self.wall_types_dialog(ui) } else { self.openings_dialog(ui) };
            });
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Close")).clicked() {
                    close = true;
                }
            });
        });
        if changed {
            if let Some(d) = &mut self.doc {
                d.dirty = true;
                d.rebuild_all();
            }
            self.scene_dirty = true;
        }
        if close {
            self.walls_dialog = 0;
        }
    }

    /// `fWallTypes`: the types (a core from the catalog, or its own kind, material and thickness; a finish each
    /// side) and the core catalog.
    fn wall_types_dialog(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(d) = &mut self.doc else { return false };
        let users = |name: &str| d.entities().iter().filter(|e| matches!(e.element(), Some(ElementData::Wall(w)) if w.type_name == name)).count();
        let used: Vec<usize> = d.project.wall_types.iter().map(|w| users(&w.name)).collect();
        let p = &mut d.project;
        let cores: Vec<String> = p.core_types.iter().map(|c| s(c, "Name")).collect();
        let mats: Vec<String> = p.materials.iter().map(|m| m.name.clone()).collect();
        let fins: Vec<String> = p.finishes.iter().map(|x| x.name.clone()).collect();
        let side = |p: &sumi_file::Project, fin: &str| -> f64 {
            p.finishes
                .iter()
                .find(|x| x.name == fin)
                .map(|x| x.layers.iter().filter_map(|l| p.coats.iter().find(|c| s(c, "Name") == *l)).map(|c| f(c, "Thickness")).sum())
                .unwrap_or(0.0)
        };
        let totals: Vec<f64> = p.wall_types.iter().map(|w| w.thickness + side(p, &w.finish_a) + side(p, &w.finish_b)).collect();
        let mut changed = false;
        ui.heading(t("Wall types"));
        let mut delete = None;
        egui::Grid::new("wtypes").striped(true).num_columns(10).show(ui, |ui| {
            for h in ["Type", "Core", "Kind", "Core material", "Core (m)", "Finish, side A", "Finish, side B", "Total (m)", "Used", ""] {
                ui.strong(t(h));
            }
            ui.end_row();
            for (k, w) in p.wall_types.iter_mut().enumerate() {
                ui.label(&w.name);
                let mut core = w.extra.get("Core").and_then(Value::as_str).unwrap_or("").to_string();
                if combo(ui, ("core", k), &mut core, &cores, true, 150.0) {
                    // Walls.ApplyCore: the catalog's kind, material and thickness
                    if let Some(c) = p.core_types.iter().find(|c| s(c, "Name") == core) {
                        w.kind = s(c, "Kind");
                        w.material = s(c, "Material");
                        w.thickness = f(c, "Thickness");
                    }
                    w.extra.insert("Core".into(), Value::String(core));
                    changed = true;
                }
                // changing these by hand leaves the catalog
                let mut kind = w.kind.clone();
                if combo(ui, ("kind", k), &mut kind, &["bricks".into(), "steelframe".into(), "panels".into()], false, 80.0) {
                    w.kind = kind;
                    w.extra.insert("Core".into(), Value::String(String::new()));
                    changed = true;
                }
                if combo(ui, ("mat", k), &mut w.material, &mats, false, 130.0) {
                    w.extra.insert("Core".into(), Value::String(String::new()));
                    changed = true;
                }
                if ui.add(egui::DragValue::new(&mut w.thickness).speed(0.005).max_decimals(3).range(0.01..=1.0)).changed() {
                    w.extra.insert("Core".into(), Value::String(String::new()));
                    changed = true;
                }
                changed |= combo(ui, ("fa", k), &mut w.finish_a, &fins, true, 190.0);
                changed |= combo(ui, ("fb", k), &mut w.finish_b, &fins, true, 190.0);
                ui.monospace(format!("{:.3}", totals[k]));
                ui.label(used[k].to_string());
                if del_button(ui) {
                    delete = Some(k);
                }
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            if ui.button(t("New type")).clicked() {
                let mut i = 1;
                while p.wall_types.iter().any(|w| w.name == format!("{} {i}", t("Wall type"))) {
                    i += 1;
                }
                let mut w = p.wall_types.first().cloned().unwrap_or_default();
                w.name = format!("{} {i}", t("Wall type"));
                w.id = String::new();
                p.wall_types.push(w);
                changed = true;
            }
        });
        if let Some(k) = delete {
            if used[k] > 0 {
                self.message = Some(tf("{0} is used by {1} element(s) or table(s): it can't be deleted", &[&p.wall_types[k].name, &used[k]]));
            } else {
                p.wall_types.remove(k);
                changed = true;
            }
        }
        ui.add_space(10.0);
        ui.heading(t("Cores"));
        ui.label(RichText::new(t("The catalog gives kg/m2 and R directly: thickness x density and thickness / λ don't hold for holed bricks or steel frame. Typical values, check them.")).weak());
        let mut del_core = None;
        egui::Grid::new("cores").striped(true).num_columns(7).show(ui, |ui| {
            for h in ["Core", "Kind", "Material", "Thickness (m)", "kg/m2", "R (m2.K/W)", ""] {
                ui.strong(t(h));
            }
            ui.end_row();
            for (k, c) in p.core_types.iter_mut().enumerate() {
                ui.label(s(c, "Name"));
                let mut kind = s(c, "Kind");
                if combo(ui, ("ck", k), &mut kind, &["bricks".into(), "steelframe".into(), "panels".into()], false, 80.0) {
                    c["Kind"] = Value::String(kind);
                    changed = true;
                }
                let mut m = s(c, "Material");
                if combo(ui, ("cm", k), &mut m, &mats, false, 130.0) {
                    c["Material"] = Value::String(m);
                    changed = true;
                }
                for (key, speed) in [("Thickness", 0.005), ("Mass", 1.0), ("Resistance", 0.01)] {
                    let mut v = f(c, key);
                    if ui.add(egui::DragValue::new(&mut v).speed(speed).max_decimals(3).range(0.0..=10000.0)).changed() {
                        c[key] = json!(v);
                        changed = true;
                    }
                }
                if del_button(ui) {
                    del_core = Some(k);
                }
                ui.end_row();
            }
        });
        if ui.button(t("New core")).clicked() {
            let mut i = 1;
            while cores.contains(&format!("{} {i}", t("Core"))) {
                i += 1;
            }
            p.core_types.push(json!({"Name": format!("{} {i}", t("Core")), "Kind": "bricks", "Material": mats.first().cloned().unwrap_or_default(), "Thickness": 0.12, "Mass": 0, "Resistance": 0}));
            changed = true;
        }
        if let Some(k) = del_core {
            let name = s(&p.core_types[k], "Name");
            let n = p.wall_types.iter().filter(|w| w.extra.get("Core").and_then(Value::as_str) == Some(name.as_str())).count();
            if n > 0 {
                self.message = Some(tf("{0} is used by {1} element(s) or table(s): it can't be deleted", &[&name, &n]));
            } else {
                p.core_types.remove(k);
                changed = true;
            }
        }
        changed
    }

    /// `fOpenings`: the schedule of opening types, and every opening placed in a wall.
    fn openings_dialog(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(d) = &mut self.doc else { return false };
        let mut placed: Vec<(usize, String, String, f64, f64)> = Vec::new();
        for (i, e) in d.entities().iter().enumerate() {
            if e.is_copy() {
                continue;
            }
            if let Some(ElementData::Wall(w)) = e.element() {
                for o in w.openings.split('|').filter(|o| !o.is_empty() && *o != "none") {
                    let v: Vec<&str> = o.split(';').collect();
                    if v.len() >= 3 {
                        placed.push((i, e.id.clone(), v[0].into(), v[1].parse().unwrap_or(0.0), v[2].parse().unwrap_or(0.0)));
                    }
                }
            }
        }
        let p = &mut d.project;
        let mats: Vec<String> = p.materials.iter().map(|m| m.name.clone()).collect();
        let mut changed = false;
        ui.heading(t("Openings"));
        let mut delete = None;
        egui::Grid::new("otypes").striped(true).num_columns(10).show(ui, |ui| {
            for h in ["Type", "Kind", "Width", "Height", "Sill", "Frame material", "U (W/m2.K)", "kg/m2", "Used", ""] {
                ui.strong(t(h));
            }
            ui.end_row();
            for (k, o) in p.opening_types.iter_mut().enumerate() {
                let name = s(o, "Name");
                ui.label(&name);
                let mut kind = s(o, "Kind");
                if combo(ui, ("ok", k), &mut kind, &["window".into(), "door".into(), "hole".into()], false, 90.0) {
                    o["Kind"] = Value::String(kind);
                    changed = true;
                }
                for (key, speed) in [("Width", 0.01), ("Height", 0.01), ("Sill", 0.01)] {
                    let mut v = f(o, key);
                    if ui.add(egui::DragValue::new(&mut v).speed(speed).max_decimals(3).range(0.0..=10.0)).changed() {
                        o[key] = json!(v);
                        changed = true;
                    }
                }
                let mut m = s(o, "Material");
                if combo(ui, ("om", k), &mut m, &mats, true, 120.0) {
                    o["Material"] = Value::String(m);
                    changed = true;
                }
                for (key, speed) in [("UValue", 0.05), ("Mass", 0.5)] {
                    let mut v = f(o, key);
                    if ui.add(egui::DragValue::new(&mut v).speed(speed).max_decimals(2).range(0.0..=1000.0)).changed() {
                        o[key] = json!(v);
                        changed = true;
                    }
                }
                let n = placed.iter().filter(|x| x.2 == name).count();
                ui.label(n.to_string());
                if del_button(ui) {
                    delete = Some((k, name, n));
                }
                ui.end_row();
            }
        });
        if ui.button(t("New opening type")).clicked() {
            let mut i = 1;
            while p.opening_types.iter().any(|o| s(o, "Name") == format!("V{i}")) {
                i += 1;
            }
            p.opening_types.push(json!({"Name": format!("V{i}"), "Kind": "window", "Width": 1.2, "Height": 1.1, "Sill": 0.95, "UValue": 5.8, "Mass": 25}));
            changed = true;
        }
        if let Some((k, name, n)) = delete {
            if n > 0 {
                self.message = Some(tf("{0} is used by {1} element(s) or table(s): it can't be deleted", &[&name, &n]));
            } else {
                p.opening_types.remove(k);
                changed = true;
            }
        }
        ui.add_space(10.0);
        ui.heading(t("Placed openings"));
        let mut show = None;
        egui::Grid::new("placed").striped(true).num_columns(7).show(ui, |ui| {
            for h in ["Wall", "Type", "From start", "Sill", "Width", "Height", ""] {
                ui.strong(t(h));
            }
            ui.end_row();
            for (i, wall, ty, at, sill) in &placed {
                let o = p.opening_types.iter().find(|o| s(o, "Name") == *ty);
                ui.label(wall);
                ui.label(ty);
                ui.label(format!("{at:.2}"));
                ui.label(format!("{sill:.2}"));
                ui.label(o.map(|o| format!("{:.2}", f(o, "Width"))).unwrap_or_default());
                ui.label(o.map(|o| format!("{:.2}", f(o, "Height"))).unwrap_or_default());
                if ui.small_button(t("Edit wall")).clicked() {
                    show = Some(*i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = show {
            self.walls_dialog = 0;
            self.edit_wall(i);
        }
        changed
    }
}
