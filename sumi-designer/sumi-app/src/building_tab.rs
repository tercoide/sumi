//! The Building tab (`fBuilding`): the floors, their kind, storeys, height and elevation edited in place, and new,
//! renamed or deleted floors (`crate::floors` does the work).

use sumi_file::model::Level;

use crate::floors::{add_floor, delete_floor, move_to, rename_floor, set_kind, set_level_height, set_storeys, KINDS, MAX_STOREYS};

/// The Building tab's state
#[derive(Default)]
pub struct BuildingUi {
    pub selected: Option<String>,
    /// The Add floor form: name, kind, storeys, height, above ("" on top)
    pub adding: Option<(String, String, usize, f64, String)>,
    pub renaming: Option<String>,
}

enum Act {
    Kind(String, String),
    Storeys(String, usize),
    Height(Vec<String>, f64),
    MoveTo(String, f64),
    Add(String, String, usize, f64, String),
    Rename(String, String),
    Delete(String),
    Separate(String),
    ExportStruct,
}

/// A number edited in place, given back when the edit ends (a drag let go, Enter, focus lost)
fn edit_num(ui: &mut egui::Ui, id: egui::Id, value: f64, speed: f64, range: std::ops::RangeInclusive<f64>, decimals: usize, suffix: &str) -> Option<f64> {
    let mut v: f64 = ui.data(|x| x.get_temp(id)).unwrap_or(value);
    let r = ui.add(egui::DragValue::new(&mut v).speed(speed).max_decimals(decimals).range(range).suffix(suffix));
    if r.changed() {
        ui.data_mut(|x| x.insert_temp(id, v));
    }
    let ended = r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus());
    if ended && (v - value).abs() > 1e-9 {
        ui.data_mut(|x| x.remove::<f64>(id));
        return Some(v);
    }
    if ended {
        ui.data_mut(|x| x.remove::<f64>(id));
    }
    None
}

impl super::App {
    pub(super) fn building_tab(&mut self, ui: &mut egui::Ui) {
        use sumi_i18n::{t, tf};
        let Some(d) = &self.doc else { return };
        let fmt = |v: f64| super::quantities::gstr((v * 1000.0).round() / 1000.0);
        let mut act: Option<Act> = None;
        ui.label(t("The floors of the building, the highest first. Each one goes from its elevation to the top of its columns, which hold the beams and the slab above. Click a cell to change it."));
        ui.add_space(6.0);
        // (name, kind, storeys, height, elevation, levels)
        let mut floors: Vec<(String, String, usize, f64, f64, Vec<String>)> = Vec::new();
        for f in &d.project.floors {
            let lv: Vec<&Level> = d.project.levels.iter().filter(|l| f.levels.contains(&l.name)).collect();
            if let Some(first) = lv.iter().min_by(|a, b| a.elevation.total_cmp(&b.elevation)) {
                floors.push((f.name.clone(), f.kind.clone(), lv.len(), first.height, first.elevation, lv.iter().map(|l| l.name.clone()).collect()));
            }
        }
        floors.sort_by(|a, b| b.4.total_cmp(&a.4));
        let bu = &mut self.building_ui;
        egui::Frame::new().stroke(ui.visuals().widgets.noninteractive.bg_stroke).show(ui, |ui| {
            egui::Grid::new("floors").striped(true).min_col_width(110.0).show(ui, |ui| {
                for h in ["Floor", "Kind", "Storeys", "Height, down (m)", "Elevation (m)", "Its columns start at (m)"] {
                    ui.strong(t(h));
                }
                ui.end_row();
                for (name, kind, n, h, e, levels) in &floors {
                    let sel = bu.selected.as_deref() == Some(name.as_str());
                    if ui.selectable_label(sel, name).clicked() {
                        bu.selected = Some(name.clone());
                    }
                    let mut k = kind.clone();
                    egui::ComboBox::from_id_salt(("kind", name)).selected_text(t(&k)).width(100.0).show_ui(ui, |ui| {
                        for x in KINDS {
                            ui.selectable_value(&mut k, x.to_string(), t(x));
                        }
                    });
                    if k != *kind {
                        act = Some(Act::Kind(name.clone(), k));
                    }
                    if let Some(v) = edit_num(ui, egui::Id::unique(("storeys", name)), *n as f64, 0.05, 1.0..=MAX_STOREYS as f64, 0, "") {
                        act = Some(Act::Storeys(name.clone(), v.round() as usize));
                    }
                    if let Some(v) = edit_num(ui, egui::Id::unique(("height", name)), *h, 0.01, 0.05..=100.0, 3, " m") {
                        act = Some(Act::Height(levels.clone(), v));
                    }
                    if let Some(v) = edit_num(ui, egui::Id::unique(("elev", name)), *e, 0.01, -1000.0..=1000.0, 3, " m") {
                        act = Some(Act::MoveTo(name.clone(), v));
                    }
                    ui.label(fmt(e - h));
                    ui.end_row();
                }
            });
        });
        ui.add_space(8.0);
        let icon = |p: &str| egui::Image::new(sumi_ui::icons::icon(p)).fit_to_exact_size(egui::Vec2::splat(16.0));
        ui.horizontal(|ui| {
            if ui.add(egui::Button::image_and_text(icon("actions/list-add.svg"), t("Add floor"))).clicked() {
                let top = floors.first().map(|f| f.0.clone()).unwrap_or_default();
                bu.adding = Some((t("New floor").to_string(), "floor".into(), 1, 3.0, top));
            }
            let sel = bu.selected.clone();
            if ui.add_enabled(sel.is_some(), egui::Button::new(t("Rename"))).clicked() {
                bu.renaming = sel.clone();
            }
            if ui.add_enabled(sel.is_some(), egui::Button::image_and_text(icon("cad/alter-delete.svg"), t("Delete"))).on_hover_text(t("Only a floor with nothing of its own: what is above comes down")).clicked() {
                act = Some(Act::Delete(sel.clone().unwrap()));
            }
            let repeated = sel.as_ref().is_some_and(|n| floors.iter().any(|f| &f.0 == n && f.2 > 1));
            if ui.add_enabled(repeated, egui::Button::new(t("Separate storeys"))).on_hover_text(t("A floor of repeated storeys becomes single floors: its copies become elements of their own")).clicked() {
                act = Some(Act::Separate(sel.clone().unwrap()));
            }
            if ui.add(egui::Button::image_and_text(icon("cad/bim-column.svg"), t("Export to sumi-struct3d"))).on_hover_text(t("Columns, beams, supports and slabs as a .struc3d-proj")).clicked() {
                act = Some(Act::ExportStruct);
            }
        });
        if let Some((name, kind, n, h, above)) = &mut bu.adding {
            ui.add_space(6.0);
            let mut close = false;
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t("Name"));
                    ui.add(egui::TextEdit::singleline(name).desired_width(140.0));
                    ui.label(t("Kind"));
                    egui::ComboBox::from_id_salt("new kind").selected_text(t(kind)).show_ui(ui, |ui| {
                        for x in KINDS {
                            ui.selectable_value(kind, x.to_string(), t(x));
                        }
                    });
                    ui.label(t("Storeys"));
                    ui.add(egui::DragValue::new(n).range(1..=MAX_STOREYS));
                    ui.label(t("Height"));
                    ui.add(egui::DragValue::new(h).speed(0.01).range(0.05..=100.0).suffix(" m"));
                    ui.label(t("Above"));
                    egui::ComboBox::from_id_salt("new above").selected_text(if above.is_empty() { t("on top").to_string() } else { above.clone() }).show_ui(ui, |ui| {
                        ui.selectable_value(above, String::new(), t("on top"));
                        for f in &floors {
                            ui.selectable_value(above, f.0.clone(), &f.0);
                        }
                    });
                    if ui.button(t("Add")).clicked() {
                        act = Some(Act::Add(name.trim().to_string(), kind.clone(), *n, *h, above.clone()));
                        close = true;
                    }
                    if ui.button(t("Cancel")).clicked() {
                        close = true;
                    }
                });
            });
            if close {
                bu.adding = None;
            }
        }
        if let Some(old) = bu.renaming.clone() {
            let id = egui::Id::unique("rename floor");
            let mut s: String = ui.data(|x| x.get_temp(id)).unwrap_or(old.clone());
            let mut close = false;
            ui.horizontal(|ui| {
                ui.label(tf("Rename {0} to", &[&old]));
                let r = ui.add(egui::TextEdit::singleline(&mut s).desired_width(160.0));
                ui.data_mut(|x| x.insert_temp(id, s.clone()));
                if ui.button(t("OK")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    act = Some(Act::Rename(old.clone(), s.trim().to_string()));
                    close = true;
                }
                if ui.button(t("Cancel")).clicked() {
                    close = true;
                }
            });
            if close {
                bu.renaming = None;
                ui.data_mut(|x| x.remove::<String>(id));
            }
        }
        let Some(a) = act else { return };
        if matches!(a, Act::ExportStruct) {
            self.export_struct3d();
            return;
        }
        let Some(d) = &mut self.doc else { return };
        let r = match a {
            Act::Kind(f, k) => set_kind(d, &f, &k),
            Act::Storeys(f, n) => set_storeys(d, &f, n),
            Act::Height(levels, v) => levels.iter().try_for_each(|l| set_level_height(d, l, v)),
            Act::MoveTo(f, v) => move_to(d, &f, v),
            Act::Add(n, k, s, h, above) => add_floor(d, &n, &k, s, h, if above.is_empty() { None } else { Some(&above) }),
            Act::Rename(o, n) => {
                let r = rename_floor(d, &o, &n);
                if r.is_ok() {
                    self.building_ui.selected = Some(n);
                }
                r
            }
            Act::Separate(f) => crate::copies::explode_floor(d, &f).map(|_| ()),
            Act::ExportStruct => return,
            Act::Delete(f) => {
                let r = delete_floor(d, &f);
                if r.is_ok() {
                    self.building_ui.selected = None;
                }
                r
            }
        };
        match r {
            Ok(()) => {
                self.scene_dirty = true;
                self.selection_dirty = true;
                self.status = t("The floors changed").to_string();
            }
            Err(e) => self.message = Some(t(&e).to_string()),
        }
    }
}
