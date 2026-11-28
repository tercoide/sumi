//! The Materials tab (`fMaterials`), something like Gambas': a tree of materials, coats and finishes, each "In
//! this design" and "Library", with the chosen one's values edited by section (a design one changes at once; a
//! library one is copied in with Use in design). The library is the suite's `materials.json`, else Gambas'
//! defaults (`Materials.Defaults`, `Coats.DefaultCoats`, `DefaultFinishes`).

use std::path::PathBuf;

use egui::{Color32, RichText, Vec2};
use serde_json::{json, Value};
use sumi_file::model::{Finish, Material};
use sumi_i18n::{t, tf};

use super::App;

/// What is chosen in the tree: (0 materials / 1 coats / 2 finishes, from the library, name).
pub type MatSel = (u8, bool, String);

pub struct Library {
    pub materials: Vec<Material>,
    pub coats: Vec<Value>,
    pub finishes: Vec<Finish>,
}

/// The library: the suite's file (sumi-e's `materials.json`, beside this program's settings folder), else the defaults.
pub fn library() -> Library {
    let file = super::config_dir().and_then(|c| c.parent().map(|p| p.join("sumi-e").join("materials.json")));
    let j: Option<Value> = file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok());
    let mut lib = defaults();
    if let Some(j) = j {
        // its own list, or Gambas' plain list of materials
        let mats = j.get("materials").cloned().or_else(|| j.as_array().map(|a| Value::Array(a.clone())));
        if let Some(Value::Array(a)) = mats {
            let m: Vec<Material> = a.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
            if !m.is_empty() {
                lib.materials = m;
            }
        }
        if let Some(Value::Array(a)) = j.get("coats") {
            lib.coats = a.clone();
        }
        if let Some(Value::Array(a)) = j.get("finishes") {
            let f: Vec<Finish> = a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect();
            if !f.is_empty() {
                lib.finishes = f;
            }
        }
    }
    lib
}

fn defaults() -> Library {
    let m = |name: &str, tex: &str, cat: &str, dens: f64, lambda: f64, heat: f64, col: i64, e: f64, g: f64, st: f64| -> Material {
        serde_json::from_value(json!({"Name": name, "Texture": tex, "Category": cat, "Density": dens, "Conductivity": lambda,
            "SpecificHeat": heat, "Colour": col, "E": e, "G": g, "Strength": st}))
        .unwrap()
    };
    let materials = vec![
        m("H21", "Concrete", "concrete", 2400.0, 1.63, 1000.0, 0xA8A8A0, 26500.0, 11000.0, 21.0),
        m("H30", "Concrete", "concrete", 2400.0, 1.63, 1000.0, 0xB0B0A8, 28000.0, 11700.0, 30.0),
        m("F24", "Steel", "metal", 7850.0, 50.0, 450.0, 0x70757A, 210000.0, 81000.0, 235.0),
        m("Aluminum", "Aluminum", "metal", 2700.0, 160.0, 880.0, 0xC8CCD0, 70000.0, 26000.0, 150.0),
        m("Solid brick", "Brick", "masonry", 1600.0, 0.81, 840.0, 0xB0583A, 0.0, 0.0, 0.0),
        m("Hollow ceramic block", "Ceramic block", "masonry", 1000.0, 0.42, 840.0, 0xC0704A, 0.0, 0.0, 0.0),
        m("Concrete block", "Concrete block", "masonry", 1200.0, 0.9, 1000.0, 0x9A9A94, 0.0, 0.0, 0.0),
        m("Pine", "Wood", "wood", 500.0, 0.13, 1600.0, 0xD8B07A, 9000.0, 560.0, 10.0),
        m("Eucalyptus", "Dark wood", "wood", 750.0, 0.16, 1600.0, 0xA86A44, 13000.0, 800.0, 15.0),
        m("Plywood", "Plywood", "wood", 500.0, 0.13, 1600.0, 0xD4B48A, 0.0, 0.0, 0.0),
        m("Cement plaster", "Plaster", "plaster", 2000.0, 1.16, 1000.0, 0xC8C4BC, 0.0, 0.0, 0.0),
        m("Gypsum plaster", "White plaster", "plaster", 1200.0, 0.49, 1000.0, 0xEEEDE8, 0.0, 0.0, 0.0),
        m("Gypsum board", "White plaster", "plaster", 750.0, 0.25, 1000.0, 0xF2F0EA, 0.0, 0.0, 0.0),
        m("EPS", "", "insulation", 20.0, 0.035, 1450.0, 0xF4F4F0, 0.0, 0.0, 0.0),
        m("Mineral wool", "", "insulation", 40.0, 0.04, 1030.0, 0xE0C860, 0.0, 0.0, 0.0),
        m("Glass", "Glass", "glass", 2500.0, 1.0, 750.0, 0xA8C8C8, 70000.0, 29000.0, 0.0),
        m("PVC", "", "plastic", 1390.0, 0.17, 900.0, 0xF0F0F0, 0.0, 0.0, 0.0),
        m("Granite", "Granite", "stone", 2700.0, 2.8, 790.0, 0x8A8480, 0.0, 0.0, 0.0),
        m("Compacted soil", "Soil", "soil", 1800.0, 1.5, 1180.0, 0x8A6A48, 0.0, 0.0, 0.0),
    ];
    let c = |name: &str, kind: &str, mat: &str, th: f64, tex: &str, col: i64| {
        json!({"Name": name, "Kind": kind, "Material": mat, "Thickness": th, "Texture": tex, "Colour": col})
    };
    let coats = vec![
        c("Coarse plaster", "render", "Cement plaster", 0.02, "Plaster", 0xC8C4BC),
        c("Fine plaster", "render", "Cement plaster", 0.005, "White plaster", 0xEAE8E2),
        c("Gypsum plaster", "render", "Gypsum plaster", 0.01, "White plaster", 0xF0EEE8),
        c("Cement screed", "screed", "Cement plaster", 0.03, "Concrete", 0xB8B6B0),
        c("Waterproofing membrane", "membrane", "", 0.004, "", 0x303030),
        c("Ceramic tile", "tiles", "", 0.008, "Ceramic tile", 0xE8E4DC),
        c("Primer", "paint", "", 0.0, "", 0xF4F4F4),
        c("White latex paint", "paint", "", 0.0, "White paint", 0xF2F2EE),
        c("Exterior acrylic paint", "paint", "", 0.0, "Beige paint", 0xE0D2B4),
        c("Varnish", "varnish", "", 0.0, "", 0xE8D8B0),
    ];
    let f = |name: &str, layers: &[&str]| Finish {
        id: String::new(),
        name: name.into(),
        layers: layers.iter().map(|s| s.to_string()).collect(),
        extra: Default::default(),
    };
    let finishes = vec![
        f("Interior plaster and paint", &["Coarse plaster", "Fine plaster", "Primer", "White latex paint"]),
        f("Gypsum plaster and paint", &["Gypsum plaster", "Primer", "White latex paint"]),
        f("Exterior render and paint", &["Coarse plaster", "Fine plaster", "Primer", "Exterior acrylic paint"]),
        f("Plastered", &["Coarse plaster", "Fine plaster"]),
        f("Wall tiling", &["Coarse plaster", "Ceramic tile"]),
        f("Floor tiling", &["Cement screed", "Ceramic tile"]),
        f("Painted", &["Primer", "White latex paint"]),
        f("Varnished", &["Varnish"]),
    ];
    Library { materials, coats, finishes }
}

const CATEGORIES: [&str; 11] = ["concrete", "masonry", "wood", "metal", "plaster", "insulation", "glass", "plastic", "stone", "soil", "other"];
const COAT_KINDS: [&str; 8] = ["render", "screed", "tiles", "membrane", "paint", "varnish", "cladding", "other"];

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn colour32(c: i64) -> Color32 {
    let c = c.max(0) as u32;
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn swatch(ui: &mut egui::Ui, c: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    ui.painter().rect_filled(r, 2.0, c);
    ui.painter().rect_stroke(r, 2.0, egui::Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Inside);
}

/// A property row: its name and help on the left, its editor on the right (`fMaterials` from `Schema`).
fn prop(ui: &mut egui::Ui, name: &str, help: &str, edit: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(t(name));
            ui.label(RichText::new(t(help)).small().weak());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(40.0);
            edit(ui);
        });
    });
    ui.add_space(6.0);
}

impl App {
    /// The Materials tab.
    pub(super) fn materials_tab(&mut self, ui: &mut egui::Ui) {
        if self.doc.is_none() {
            return;
        }
        let lib = self.library.get_or_insert_with(library);
        let lib_names: [Vec<(String, Color32)>; 3] = [
            lib.materials.iter().map(|m| (m.name.clone(), colour32(m.colour))).collect(),
            lib.coats.iter().map(|c| (s(c, "Name"), colour32(c.get("Colour").and_then(Value::as_i64).unwrap_or(0x808080)))).collect(),
            lib.finishes.iter().map(|x| (x.name.clone(), Color32::from_gray(140))).collect(),
        ];
        egui::Panel::left("mat-tree").resizable(true).default_size(330.0).show(ui, |ui| {
            let d = self.doc.as_ref().unwrap();
            let p = &d.project;
            let design: [Vec<(String, Color32)>; 3] = [
                p.materials.iter().map(|m| (m.name.clone(), colour32(m.colour))).collect(),
                p.coats.iter().map(|c| (s(c, "Name"), colour32(c.get("Colour").and_then(Value::as_i64).unwrap_or(0x808080)))).collect(),
                p.finishes.iter().map(|x| (x.name.clone(), Color32::from_gray(140))).collect(),
            ];
            egui::Panel::bottom("mat-buttons").show(ui, |ui| self.material_buttons(ui));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (g, title) in ["Materials", "Coats", "Finishes"].iter().enumerate() {
                    egui::CollapsingHeader::new(t(title)).id_salt(("mg", g)).default_open(g == 0).show(ui, |ui| {
                        for (from_lib, sub, list) in [(false, "In this design", &design[g]), (true, "Library", &lib_names[g])] {
                            egui::CollapsingHeader::new(t(sub)).id_salt(("ms", g, from_lib)).default_open(true).show(ui, |ui| {
                                for (name, col) in list {
                                    ui.horizontal(|ui| {
                                        swatch(ui, *col, 14.0);
                                        let on = self.mat_sel.as_ref() == Some(&(g as u8, from_lib, name.clone()));
                                        if ui.selectable_label(on, name).clicked() {
                                            self.mat_sel = Some((g as u8, from_lib, name.clone()));
                                        }
                                    });
                                }
                            });
                        }
                    });
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| self.material_sheet(ui));
    }

    fn material_buttons(&mut self, ui: &mut egui::Ui) {
        let sel = self.mat_sel.clone();
        let design = sel.as_ref().is_some_and(|x| !x.1);
        let from_lib = sel.as_ref().is_some_and(|x| x.1);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("New")).clicked() {
                self.new_material(sel.as_ref().map(|x| x.0).unwrap_or(0), None);
            }
            if ui.add_enabled(sel.is_some(), egui::Button::new(t("Duplicate"))).clicked() {
                let (g, l, n) = sel.clone().unwrap();
                self.new_material(g, Some((l, n)));
            }
            if ui.add_enabled(design, egui::Button::new(t("Delete"))).clicked() {
                let (g, _, n) = sel.clone().unwrap();
                self.delete_material(g, &n);
            }
            if ui.add_enabled(from_lib, egui::Button::new(t("Use in design"))).clicked() {
                let (g, _, n) = sel.clone().unwrap();
                self.use_in_design(g, &n);
            }
        });
    }

    /// A new one (or a copy of the chosen one) in the design, named so no other has its name.
    fn new_material(&mut self, g: u8, from: Option<(bool, String)>) {
        let lib = self.library.get_or_insert_with(library);
        let Some(d) = &mut self.doc else { return };
        let p = &mut d.project;
        let taken = |n: &str| match g {
            0 => p.materials.iter().any(|m| m.name == n),
            1 => p.coats.iter().any(|c| s(c, "Name") == n),
            _ => p.finishes.iter().any(|x| x.name == n),
        };
        let base = match &from {
            Some((_, n)) => format!("{n} ({})", t("copy")),
            None => t(["New material", "New coat", "New finish"][g as usize]).to_string(),
        };
        let mut name = base.clone();
        let mut k = 1;
        while taken(&name) {
            k += 1;
            name = format!("{base} {k}");
        }
        match g {
            0 => {
                let mut m = from
                    .and_then(|(l, n)| if l { lib.materials.iter().find(|m| m.name == n) } else { p.materials.iter().find(|m| m.name == n) }.cloned())
                    .unwrap_or_else(|| serde_json::from_value(json!({"Category": "other", "Colour": 0x808080})).unwrap());
                m.name = name.clone();
                m.id = String::new();
                p.materials.push(m);
            }
            1 => {
                let mut c = from
                    .and_then(|(l, n)| if l { lib.coats.iter().find(|c| s(c, "Name") == n) } else { p.coats.iter().find(|c| s(c, "Name") == n) }.cloned())
                    .unwrap_or_else(|| json!({"Kind": "other", "Thickness": 0.01, "Colour": 0x808080}));
                c["Name"] = Value::String(name.clone());
                p.coats.push(c);
            }
            _ => {
                let mut x = from
                    .and_then(|(l, n)| if l { lib.finishes.iter().find(|x| x.name == n) } else { p.finishes.iter().find(|x| x.name == n) }.cloned())
                    .unwrap_or(Finish { id: String::new(), name: String::new(), layers: vec![], extra: Default::default() });
                x.name = name.clone();
                x.id = String::new();
                p.finishes.push(x);
            }
        }
        d.dirty = true;
        self.mat_sel = Some((g, false, name));
    }

    /// Refused while something uses it (as Gambas).
    fn delete_material(&mut self, g: u8, name: &str) {
        let Some(d) = &mut self.doc else { return };
        let users = uses(d, g, name);
        if users > 0 {
            self.message = Some(tf("{0} is used by {1} element(s) or table(s): it can't be deleted", &[&name, &users]));
            return;
        }
        let p = &mut d.project;
        match g {
            0 => p.materials.retain(|m| m.name != name),
            1 => p.coats.retain(|c| s(c, "Name") != name),
            _ => p.finishes.retain(|x| x.name != name),
        }
        d.dirty = true;
        self.mat_sel = None;
    }

    /// A library one into the design (one with that name is updated in place), with what it names.
    fn use_in_design(&mut self, g: u8, name: &str) {
        let lib = self.library.get_or_insert_with(library);
        let Some(d) = &mut self.doc else { return };
        let p = &mut d.project;
        let mut coats_needed: Vec<String> = Vec::new();
        let mut mats_needed: Vec<String> = Vec::new();
        match g {
            0 => mats_needed.push(name.into()),
            1 => coats_needed.push(name.into()),
            _ => {
                if let Some(x) = lib.finishes.iter().find(|x| x.name == name) {
                    coats_needed.extend(x.layers.iter().cloned());
                    let mut x = x.clone();
                    match p.finishes.iter_mut().find(|y| y.name == name) {
                        Some(y) => y.layers = x.layers,
                        None => {
                            x.id = String::new();
                            p.finishes.push(x)
                        }
                    }
                }
            }
        }
        for c in coats_needed {
            if let Some(v) = lib.coats.iter().find(|x| s(x, "Name") == c) {
                let m = s(v, "Material");
                if !m.is_empty() {
                    mats_needed.push(m);
                }
                match p.coats.iter_mut().find(|x| s(x, "Name") == c) {
                    Some(x) if g == 1 => *x = v.clone(),
                    Some(_) => {}
                    None => p.coats.push(v.clone()),
                }
            }
        }
        for m in mats_needed {
            if let Some(v) = lib.materials.iter().find(|x| x.name == m) {
                match p.materials.iter_mut().find(|x| x.name == m) {
                    Some(x) if g == 0 => {
                        let id = x.id.clone();
                        *x = v.clone();
                        x.id = id;
                    }
                    Some(_) => {}
                    None => p.materials.push(v.clone()),
                }
            }
        }
        d.dirty = true;
        d.rebuild_all();
        self.scene_dirty = true;
        self.mat_sel = Some((g, false, name.to_string()));
        self.status = tf("{0} is in the design", &[&name]);
    }

    /// The chosen one's values.
    fn material_sheet(&mut self, ui: &mut egui::Ui) {
        let Some((g, from_lib, name)) = self.mat_sel.clone() else {
            ui.label(t("Choose a material, a coat or a finish on the left."));
            return;
        };
        let lib = self.library.get_or_insert_with(library);
        let Some(d) = &mut self.doc else { return };
        let looks: Vec<String> = d.looks.iter().map(|l| l.name.clone()).collect();
        let mat_names: Vec<String> = d.project.materials.iter().map(|m| m.name.clone()).collect();
        let coat_names: Vec<String> = d.project.coats.iter().map(|c| s(c, "Name")).collect();
        let texture_of = |tex: &str| d.looks.iter().find(|l| l.name == tex).and_then(|l| l.base_color.clone());
        let mut changed = false;
        // the header: thumbnail, name, where it is, who uses it
        let (tex, colour) = match g {
            0 => {
                let m = if from_lib { lib.materials.iter().find(|m| m.name == name) } else { d.project.materials.iter().find(|m| m.name == name) };
                (m.map(|m| m.texture.clone()).unwrap_or_default(), m.map(|m| m.colour).unwrap_or(0x808080))
            }
            1 => {
                let c = if from_lib { lib.coats.iter().find(|c| s(c, "Name") == name) } else { d.project.coats.iter().find(|c| s(c, "Name") == name) };
                (c.map(|c| s(c, "Texture")).unwrap_or_default(), c.and_then(|c| c.get("Colour").and_then(Value::as_i64)).unwrap_or(0x808080))
            }
            _ => (String::new(), 0x8c8c8c),
        };
        let thumb: Option<PathBuf> = texture_of(&tex);
        ui.horizontal(|ui| {
            match thumb.and_then(|p| self.thumbs.get_or_load(&p)) {
                Some(src) => {
                    ui.add(egui::Image::new(src).fit_to_exact_size(Vec2::splat(90.0)));
                }
                None => swatch(ui, colour32(colour), 90.0),
            }
            ui.vertical(|ui| {
                ui.heading(&name);
                let what = [t("Material"), t("Coat"), t("Finish")][g as usize];
                ui.label(RichText::new(format!("{what}, {}", if from_lib { t("in the library") } else { t("in this design") })).weak());
                if !from_lib {
                    ui.label(RichText::new(users_text(d, g, &name)).weak());
                } else {
                    ui.label(RichText::new(t("Use in design to change it here.")).weak());
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_enabled_ui(!from_lib, |ui| {
                match g {
                    0 => {
                        let m: &mut Material = if from_lib {
                            match lib.materials.iter_mut().find(|m| m.name == name) {
                                Some(m) => m,
                                None => return,
                            }
                        } else {
                            match d.project.materials.iter_mut().find(|m| m.name == name) {
                                Some(m) => m,
                                None => return,
                            }
                        };
                        ui.strong(t("General"));
                        prop(ui, "Category", "What kind of material it is", |ui| {
                            egui::ComboBox::from_id_salt("m-cat").selected_text(t(&m.category)).width(170.0).show_ui(ui, |ui| {
                                for c in CATEGORIES {
                                    changed |= ui.selectable_value(&mut m.category, c.to_string(), t(c)).changed();
                                }
                            });
                        });
                        prop(ui, "Density", "Density, kg/m3: with the volume of a solid, its mass", |ui| {
                            changed |= ui.add(egui::DragValue::new(&mut m.density).speed(10.0).max_decimals(1)).changed();
                        });
                        ui.strong(t("Thermal"));
                        let mut ex = |ui: &mut egui::Ui, key: &str, name: &str, help: &str, speed: f64| {
                            let mut v = m.extra.get(key).and_then(Value::as_f64).unwrap_or(0.0);
                            prop(ui, name, help, |ui| {
                                if ui.add(egui::DragValue::new(&mut v).speed(speed).max_decimals(3)).changed() {
                                    m.extra.insert(key.into(), json!(v));
                                    changed = true;
                                }
                            });
                        };
                        ex(ui, "Conductivity", "Conductivity", "Thermal conductivity λ, W/(m·K): with a thickness d, its resistance d / λ", 0.01);
                        ex(ui, "SpecificHeat", "Specific heat", "Specific heat, J/(kg·K)", 10.0);
                        ui.strong(t("Look"));
                        prop(ui, "Texture", "The texture it is drawn with (its name: textures of the design or the library)", |ui| {
                            egui::ComboBox::from_id_salt("m-tex").selected_text(if m.texture.is_empty() { t("(none)").to_string() } else { m.texture.clone() }).width(170.0).show_ui(ui, |ui| {
                                changed |= ui.selectable_value(&mut m.texture, String::new(), t("(none)")).changed();
                                for l in &looks {
                                    changed |= ui.selectable_value(&mut m.texture, l.clone(), l).changed();
                                }
                            });
                        });
                        prop(ui, "Color", "Its flat color, while it has no texture", |ui| {
                            let mut c = colour32(m.colour);
                            if ui.color_edit_button_srgba(&mut c).changed() {
                                m.colour = ((c.r() as i64) << 16) | ((c.g() as i64) << 8) | c.b() as i64;
                                changed = true;
                            }
                        });
                        ui.strong(t("Structure"));
                        prop(ui, "E", "Elastic modulus E, MPa (0 = the calculation does not use it)", |ui| {
                            changed |= ui.add(egui::DragValue::new(&mut m.e).speed(100.0).max_decimals(1)).changed();
                        });
                        prop(ui, "G", "Shear modulus G, MPa", |ui| {
                            changed |= ui.add(egui::DragValue::new(&mut m.g).speed(100.0).max_decimals(1)).changed();
                        });
                        prop(ui, "Strength", "Strength: f'c of concrete, yield fy of steel, MPa", |ui| {
                            changed |= ui.add(egui::DragValue::new(&mut m.strength).speed(0.5).max_decimals(1)).changed();
                        });
                    }
                    1 => {
                        let c: &mut Value = if from_lib {
                            match lib.coats.iter_mut().find(|c| s(c, "Name") == name) {
                                Some(c) => c,
                                None => return,
                            }
                        } else {
                            match d.project.coats.iter_mut().find(|c| s(c, "Name") == name) {
                                Some(c) => c,
                                None => return,
                            }
                        };
                        let mut kind = s(c, "Kind");
                        prop(ui, "Kind", "What kind of layer it is", |ui| {
                            egui::ComboBox::from_id_salt("c-kind").selected_text(t(&kind)).width(170.0).show_ui(ui, |ui| {
                                for k in COAT_KINDS {
                                    if ui.selectable_value(&mut kind, k.to_string(), t(k)).changed() {
                                        changed = true;
                                    }
                                }
                            });
                        });
                        c["Kind"] = Value::String(kind);
                        let mut mat = s(c, "Material");
                        prop(ui, "Material", "What it is made of (optional)", |ui| {
                            egui::ComboBox::from_id_salt("c-mat").selected_text(if mat.is_empty() { t("(none)").to_string() } else { mat.clone() }).width(170.0).show_ui(ui, |ui| {
                                changed |= ui.selectable_value(&mut mat, String::new(), t("(none)")).changed();
                                for n in &mat_names {
                                    changed |= ui.selectable_value(&mut mat, n.clone(), n).changed();
                                }
                            });
                        });
                        c["Material"] = Value::String(mat);
                        let mut th = f(c, "Thickness");
                        prop(ui, "Thickness", "Thickness, m (0 for paint)", |ui| {
                            changed |= ui.add(egui::DragValue::new(&mut th).speed(0.001).max_decimals(4).range(0.0..=1.0)).changed();
                        });
                        c["Thickness"] = json!(th);
                        let mut tex = s(c, "Texture");
                        prop(ui, "Texture", "Its texture; none lets the layer below show", |ui| {
                            egui::ComboBox::from_id_salt("c-tex").selected_text(if tex.is_empty() { t("(none)").to_string() } else { tex.clone() }).width(170.0).show_ui(ui, |ui| {
                                changed |= ui.selectable_value(&mut tex, String::new(), t("(none)")).changed();
                                for l in &looks {
                                    changed |= ui.selectable_value(&mut tex, l.clone(), l).changed();
                                }
                            });
                        });
                        c["Texture"] = Value::String(tex);
                        let mut col = colour32(c.get("Colour").and_then(Value::as_i64).unwrap_or(0x808080));
                        prop(ui, "Color", "Its flat color, while it has no texture", |ui| {
                            changed |= ui.color_edit_button_srgba(&mut col).changed();
                        });
                        c["Colour"] = json!(((col.r() as i64) << 16) | ((col.g() as i64) << 8) | col.b() as i64);
                    }
                    _ => {
                        let x: &mut Finish = if from_lib {
                            match lib.finishes.iter_mut().find(|x| x.name == name) {
                                Some(x) => x,
                                None => return,
                            }
                        } else {
                            match d.project.finishes.iter_mut().find(|x| x.name == name) {
                                Some(x) => x,
                                None => return,
                            }
                        };
                        ui.label(t("Its layers, from the face outward:"));
                        let mut remove = None;
                        let mut swap = None;
                        for (i, l) in x.layers.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("{}. {l}", i + 1));
                                if ui.add(egui::Button::image(egui::Image::new(crate::icons::icon("cad/alter-delete.svg")).fit_to_exact_size(Vec2::splat(14.0))).frame(false)).clicked() {
                                    remove = Some(i);
                                }
                                if i > 0 && ui.small_button(t("In")).clicked() {
                                    swap = Some(i);
                                }
                            });
                        }
                        if let Some(i) = remove {
                            x.layers.remove(i);
                            changed = true;
                        }
                        if let Some(i) = swap {
                            x.layers.swap(i, i - 1);
                            changed = true;
                        }
                        let id = egui::Id::unique("fin-add");
                        let mut pick: String = ui.data(|dd| dd.get_temp(id)).unwrap_or_else(|| coat_names.first().cloned().unwrap_or_default());
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("f-add").selected_text(pick.clone()).width(200.0).show_ui(ui, |ui| {
                                for n in &coat_names {
                                    ui.selectable_value(&mut pick, n.clone(), n);
                                }
                            });
                            if ui.button(t("Add")).clicked() && !pick.is_empty() {
                                x.layers.push(pick.clone());
                                changed = true;
                            }
                        });
                        ui.data_mut(|dd| dd.insert_temp(id, pick));
                    }
                }
            });
        });
        if changed && !from_lib {
            d.dirty = true;
            d.rebuild_all();
            self.scene_dirty = true;
        }
    }
}

/// How many elements and tables use it (a material: elements, sections, coats, wall types; a coat: finishes; a
/// finish: wall and floor types).
fn uses(d: &crate::doc::Doc, g: u8, name: &str) -> usize {
    use sumi_file::ElementData as D;
    let p = &d.project;
    match g {
        0 => {
            let sections: Vec<&str> = p.sections.iter().filter(|x| x.material == name).map(|x| x.name.as_str()).collect();
            let els = d
                .entities()
                .iter()
                .filter(|e| match e.element() {
                    Some(D::Slab(x)) => x.material == name,
                    Some(D::Footing(x)) => x.material == name,
                    Some(D::ShearWall(x)) => x.material == name,
                    Some(D::StripFooting(x)) => x.material == name,
                    Some(D::Stair(x)) => x.material == name,
                    Some(D::Lift(x)) => x.material == name,
                    Some(D::Member(x)) => sections.contains(&x.section.as_str()),
                    _ => false,
                })
                .count();
            els + sections.len() + p.coats.iter().filter(|c| s(c, "Material") == name).count() + p.wall_types.iter().filter(|w| w.material == name).count()
        }
        1 => p.finishes.iter().filter(|x| x.layers.iter().any(|l| l == name)).count(),
        _ => {
            p.wall_types.iter().filter(|w| w.finish_a == name || w.finish_b == name).count()
                + p.floor_types.iter().filter(|x| s(x, "FinishTop") == name || s(x, "FinishBottom") == name).count()
        }
    }
}

/// What `fMaterials` says of who uses it (`Structure.Users`: the elements naming it, apart from the sections; a
/// coat's finishes; a finish's types).
fn users_text(d: &crate::doc::Doc, g: u8, name: &str) -> String {
    use sumi_file::ElementData as D;
    let p = &d.project;
    match g {
        0 => {
            let sections = p.sections.iter().filter(|x| x.material == name).count();
            let els = d
                .entities()
                .iter()
                .filter(|e| match e.element() {
                    Some(D::Slab(x)) => x.material == name,
                    Some(D::Footing(x)) => x.material == name,
                    Some(D::ShearWall(x)) => x.material == name,
                    Some(D::StripFooting(x)) => x.material == name,
                    Some(D::Stair(x)) => x.material == name,
                    Some(D::Lift(x)) => x.material == name,
                    _ => false,
                })
                .count();
            tf("Used by {0} elements and {1} sections", &[&els, &sections])
        }
        1 => {
            let f: Vec<&str> = p.finishes.iter().filter(|x| x.layers.iter().any(|l| l == name)).map(|x| x.name.as_str()).collect();
            if f.is_empty() { t("In no finish").to_string() } else { format!("{} {}", t("In the finishes"), f.join(", ")) }
        }
        _ => tf("Used by {0} types", &[&uses(d, 2, name)]),
    }
}

/// Texture thumbnails, read once each.
#[derive(Default)]
pub struct Thumbs(std::collections::HashMap<PathBuf, Option<egui::load::Bytes>>);

impl Thumbs {
    fn get_or_load(&mut self, p: &PathBuf) -> Option<egui::ImageSource<'static>> {
        let b = self
            .0
            .entry(p.clone())
            .or_insert_with(|| std::fs::read(p).ok().map(|v| egui::load::Bytes::Shared(v.into())))
            .clone()?;
        Some(egui::ImageSource::Bytes { uri: format!("bytes://{}", p.display()).into(), bytes: b })
    }
}
