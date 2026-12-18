//! La pestaña Materiales (`fMaterials`), algo como la de Gambas: un árbol de materiales, revestimientos y acabados, cada
//! uno "En este diseño" y "Biblioteca", con los valores del elegido editados por sección (uno del diseño cambia
//! enseguida; uno de la biblioteca se copia con Usar en el diseño). La biblioteca es el `materials.json` de la suite, si
//! no los valores por omisión de Gambas (`Materials.Defaults`, `Coats.DefaultCoats`, `DefaultFinishes`). Compartida por
//! sumi-designer y sumi-e: cada uno le da a la pestaña su diseño a través de un [`Host`].

use std::path::PathBuf;

use egui::{Color32, RichText, Vec2};
use serde_json::{json, Value};
use sumi_file::model::{Finish, Material, Project};
use sumi_i18n::{t, tf};

/// Lo que está elegido en el árbol: (0 materiales / 1 revestimientos / 2 acabados, de la biblioteca, nombre).
pub type MatSel = (u8, bool, String);

pub use sumi_file::library::Library;

/// Lo que necesita la pestaña del programa que la muestra.
pub trait Host {
    /// Las tablas del diseño.
    fn project(&mut self) -> &mut Project;
    /// Las texturas del diseño (nombre, el archivo de su mapa de color para la miniatura), las que un material puede nombrar.
    fn textures(&self) -> Vec<(String, Option<PathBuf>)>;
    /// Quién usa un material (0), revestimiento (1) o acabado (2) del diseño: cuántos (no se puede borrar mientras haya
    /// alguno) y lo que dice la hoja de ellos.
    fn users(&self, g: u8, name: &str) -> (usize, String);
    /// Se editó una tabla del diseño: guardar el estado, redibujar.
    fn changed(&mut self);
    /// Una negativa, para mostrar al usuario.
    fn refuse(&mut self, text: String);
    /// Novedades, para la línea de estado.
    fn tell(&mut self, text: String);
    /// Si este programa puede poner el material (0) o acabado (2) elegido en la selección.
    fn can_apply(&self, _g: u8) -> bool {
        false
    }
    /// Pone un material (0) o acabado (2) del diseño en la selección ("" lo quita): lo que se hizo.
    fn apply(&mut self, _g: u8, _name: &str) -> String {
        String::new()
    }
    /// El ícono de un botón de borrar (un botón de texto pequeño si no tiene).
    fn delete_icon(&self) -> Option<egui::ImageSource<'static>> {
        None
    }
}

/// El estado propio de la pestaña: lo que está elegido, la biblioteca (leída una vez) y las miniaturas.
#[derive(Default)]
pub struct MaterialsTab {
    pub sel: Option<MatSel>,
    library: Option<Library>,
    thumbs: Thumbs,
    /// El archivo del que se lee la biblioteca (None: la de fábrica).
    pub library_file: Option<PathBuf>,
    /// Se editó una entrada de la biblioteca y no se guardó.
    pub dirty: bool,
    /// Preguntando antes de borrar de la biblioteca: (parte, nombre).
    ask_delete: Option<(u8, String)>,
}

// Las categorías de material y los tipos de revestimiento que se ofrecen.
const CATEGORIES: [&str; 11] = ["concrete", "masonry", "wood", "metal", "plaster", "insulation", "glass", "plastic", "stone", "soil", "other"];
const COAT_KINDS: [&str; 8] = ["render", "screed", "tiles", "membrane", "paint", "varnish", "cladding", "other"];

// Lee un texto de un valor JSON ("" si falta).
fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

// Lee un número de un valor JSON (0 si falta).
fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

// Un color entero 0xRRGGBB de Gambas como color de egui.
fn colour32(c: i64) -> Color32 {
    let c = c.max(0) as u32;
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

// Una muestra de color cuadrada.
fn swatch(ui: &mut egui::Ui, c: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    ui.painter().rect_filled(r, 2.0, c);
    ui.painter().rect_stroke(r, 2.0, egui::Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Inside);
}

/// Una fila de propiedad: su nombre y ayuda a la izquierda, su editor a la derecha (`fMaterials` desde `Schema`).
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

impl MaterialsTab {
    pub fn new(library_file: Option<PathBuf>) -> Self {
        MaterialsTab { library_file, ..Default::default() }
    }

    // La biblioteca, leída la primera vez que se necesita.
    fn lib(&mut self) -> &mut Library {
        let file = self.library_file.clone();
        self.library.get_or_insert_with(|| sumi_file::library::load(file.as_deref()))
    }

    /// Un material (0), revestimiento (1) o acabado (2) del diseño a la biblioteca del usuario, como lo hace el botón de la
    /// pestaña (para el asistente de un programa): si el diseño lo tiene
    pub fn save_named(&mut self, host: &mut dyn Host, g: u8, name: &str) -> bool {
        let p = host.project();
        let have = match g {
            0 => p.materials.iter().any(|m| m.name == name),
            1 => p.coats.iter().any(|c| s(c, "Name") == name),
            _ => p.finishes.iter().any(|x| x.name == name),
        };
        if have {
            let was = self.sel.replace((g, false, name.to_string()));
            self.save_to_library(host);
            self.sel = was;
        }
        have
    }

    /// Saca uno de la biblioteca del usuario: si estaba allí
    pub fn delete_named(&mut self, host: &mut dyn Host, g: u8, name: &str) -> bool {
        let lib = self.lib();
        let have = match g {
            0 => lib.materials.iter().any(|m| m.name == name),
            1 => lib.coats.iter().any(|c| s(c, "Name") == name),
            _ => lib.finishes.iter().any(|x| x.name == name),
        };
        if have {
            self.delete_from_library(host, g, name);
        }
        have
    }

    /// La pestaña Materiales.
    pub fn show(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let lib = self.lib();
        let lib_names: [Vec<(String, Color32)>; 3] = [
            lib.materials.iter().map(|m| (m.name.clone(), colour32(m.colour))).collect(),
            lib.coats.iter().map(|c| (s(c, "Name"), colour32(c.get("Colour").and_then(Value::as_i64).unwrap_or(0x808080)))).collect(),
            lib.finishes.iter().map(|x| (x.name.clone(), Color32::from_gray(140))).collect(),
        ];
        egui::Panel::left("mat-tree").resizable(true).default_size(330.0).show(ui, |ui| {
            let p = host.project();
            let design: [Vec<(String, Color32)>; 3] = [
                p.materials.iter().map(|m| (m.name.clone(), colour32(m.colour))).collect(),
                p.coats.iter().map(|c| (s(c, "Name"), colour32(c.get("Colour").and_then(Value::as_i64).unwrap_or(0x808080)))).collect(),
                p.finishes.iter().map(|x| (x.name.clone(), Color32::from_gray(140))).collect(),
            ];
            egui::Panel::bottom("mat-buttons").show(ui, |ui| self.buttons(ui, host));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (g, title) in ["Materials", "Coats", "Finishes"].iter().enumerate() {
                    egui::CollapsingHeader::new(t(title)).id_salt(("mg", g)).default_open(g == 0).show(ui, |ui| {
                        for (from_lib, sub, list) in [(false, "In this design", &design[g]), (true, "Library", &lib_names[g])] {
                            egui::CollapsingHeader::new(t(sub)).id_salt(("ms", g, from_lib)).default_open(true).show(ui, |ui| {
                                for (name, col) in list {
                                    ui.horizontal(|ui| {
                                        swatch(ui, *col, 14.0);
                                        let on = self.sel.as_ref() == Some(&(g as u8, from_lib, name.clone()));
                                        if ui.selectable_label(on, name).clicked() {
                                            self.sel = Some((g as u8, from_lib, name.clone()));
                                        }
                                    });
                                }
                            });
                        }
                    });
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| self.sheet(ui, host));
    }

    // Los botones de la parte elegida: nuevo, copiar, usar en el diseño, guardar en la biblioteca, borrar.
    fn buttons(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let sel = self.sel.clone();
        let from_lib = sel.as_ref().is_some_and(|x| x.1);
        let can_apply = sel.as_ref().is_some_and(|x| host.can_apply(x.0));
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("New")).clicked() {
                self.new_one(host, sel.as_ref().map(|x| x.0).unwrap_or(0), None);
            }
            if ui.add_enabled(sel.is_some(), egui::Button::new(t("Duplicate"))).clicked() {
                let (g, l, n) = sel.clone().unwrap();
                self.new_one(host, g, Some((l, n)));
            }
            if ui.add_enabled(sel.is_some(), egui::Button::new(t("Delete"))).clicked() {
                let (g, l, n) = sel.clone().unwrap();
                if l {
                    self.ask_delete = Some((g, n));
                } else {
                    self.delete(host, g, &n);
                }
            }
            if ui.add_enabled(from_lib, egui::Button::new(t("Use in design"))).clicked() {
                let (g, _, n) = sel.clone().unwrap();
                self.use_in_design(host, g, &n);
            }
            let save = sel.is_some() && self.library_file.is_some();
            let label = if self.dirty { t("Save to library *") } else { t("Save to library") };
            if ui.add_enabled(save, egui::Button::new(label)).clicked() {
                self.save_to_library(host);
            }
            if can_apply {
                if ui.add_enabled(sel.is_some(), egui::Button::new(t("Apply to selection"))).clicked() {
                    let (g, l, n) = sel.clone().unwrap();
                    if l {
                        self.use_in_design(host, g, &n);
                    }
                    let said = host.apply(g, &n);
                    host.tell(said);
                }
                if ui.add_enabled(sel.is_some(), egui::Button::new(t("Clear from selection"))).clicked() {
                    let said = host.apply(sel.as_ref().unwrap().0, "");
                    host.tell(said);
                }
            }
        });
        if let Some((g, name)) = self.ask_delete.clone() {
            egui::Window::new(t("Delete")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ui.ctx(), |ui| {
                ui.label(tf("Delete {0} from your library?", &[&name]));
                ui.horizontal(|ui| {
                    if ui.button(t("Delete")).clicked() {
                        self.delete_from_library(host, g, &name);
                        self.ask_delete = None;
                    }
                    if ui.button(t("Cancel")).clicked() {
                        self.ask_delete = None;
                    }
                });
            });
        }
    }

    /// La biblioteca escrita en su archivo, la parte `g`.
    fn write_library(&mut self, g: u8) -> Result<(), String> {
        let Some(file) = self.library_file.clone() else { return Err(t("There is no library file").to_string()) };
        let rows = self.lib().rows(g);
        sumi_file::library::save_part(&file, Library::key(g), rows)
    }

    /// `SaveLibrary`: el elegido en la biblioteca del usuario (uno del diseño reemplaza al de la biblioteca con su nombre).
    fn save_to_library(&mut self, host: &mut dyn Host) {
        let Some((g, from_lib, name)) = self.sel.clone() else { return };
        if !from_lib {
            let p = host.project().clone();
            let lib = self.lib();
            match g {
                0 => {
                    if let Some(m) = p.materials.iter().find(|m| m.name == name) {
                        match lib.materials.iter_mut().find(|x| x.name == name) {
                            Some(x) => *x = m.clone(),
                            None => lib.materials.push(m.clone()),
                        }
                    }
                }
                1 => {
                    if let Some(c) = p.coats.iter().find(|c| s(c, "Name") == name) {
                        match lib.coats.iter_mut().find(|x| s(x, "Name") == name) {
                            Some(x) => *x = c.clone(),
                            None => lib.coats.push(c.clone()),
                        }
                    }
                }
                _ => {
                    if let Some(f) = p.finishes.iter().find(|f| f.name == name) {
                        match lib.finishes.iter_mut().find(|x| x.name == name) {
                            Some(x) => *x = f.clone(),
                            None => lib.finishes.push(f.clone()),
                        }
                    }
                }
            }
        }
        match self.write_library(g) {
            Ok(()) => {
                self.dirty = false;
                host.tell(tf("{0} saved to the library", &[&name]));
            }
            Err(e) => host.tell(format!("{}: {e}", t("Could not save the library"))),
        }
    }

    // Borra de la biblioteca (después de preguntar).
    fn delete_from_library(&mut self, host: &mut dyn Host, g: u8, name: &str) {
        let lib = self.lib();
        match g {
            0 => lib.materials.retain(|m| m.name != name),
            1 => lib.coats.retain(|c| s(c, "Name") != name),
            _ => lib.finishes.retain(|f| f.name != name),
        }
        if let Err(e) = self.write_library(g) {
            host.tell(format!("{}: {e}", t("Could not save the library")));
        }
        self.dirty = false;
        self.sel = None;
    }

    /// Uno nuevo (o una copia del elegido) en el diseño, con un nombre que ningún otro tiene.
    fn new_one(&mut self, host: &mut dyn Host, g: u8, from: Option<(bool, String)>) {
        let lib = self.lib().clone();
        let p = host.project();
        let taken = |p: &Project, n: &str| match g {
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
        while taken(p, &name) {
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
        host.changed();
        self.sel = Some((g, false, name));
    }

    /// Rechazado mientras algo lo use (como Gambas).
    fn delete(&mut self, host: &mut dyn Host, g: u8, name: &str) {
        let (users, _) = host.users(g, name);
        if users > 0 {
            host.refuse(tf("{0} is used by {1} element(s) or table(s): it can't be deleted", &[&name, &users]));
            return;
        }
        let p = host.project();
        match g {
            0 => p.materials.retain(|m| m.name != name),
            1 => p.coats.retain(|c| s(c, "Name") != name),
            _ => p.finishes.retain(|x| x.name != name),
        }
        host.changed();
        self.sel = None;
    }

    /// Uno de la biblioteca al diseño (uno con ese nombre se actualiza en su lugar), con lo que nombra.
    fn use_in_design(&mut self, host: &mut dyn Host, g: u8, name: &str) {
        let lib = self.lib().clone();
        let p = host.project();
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
        host.changed();
        self.sel = Some((g, false, name.to_string()));
        host.tell(tf("{0} is in the design", &[&name]));
    }

    /// Los valores del elegido.
    fn sheet(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let Some((g, from_lib, name)) = self.sel.clone() else {
            ui.label(t("Choose a material, a coat or a finish on the left."));
            return;
        };
        let textures = host.textures();
        let looks: Vec<String> = textures.iter().map(|l| l.0.clone()).collect();
        let (_, users) = host.users(g, &name);
        let delete_icon = host.delete_icon();
        let p = host.project();
        let mat_names: Vec<String> = p.materials.iter().map(|m| m.name.clone()).collect();
        let coat_names: Vec<String> = p.coats.iter().map(|c| s(c, "Name")).collect();
        let texture_of = |tex: &str| textures.iter().find(|l| l.0 == tex).and_then(|l| l.1.clone());
        let lib = self.library.get_or_insert_with(|| sumi_file::library::load(self.library_file.as_deref()));
        let mut changed = false;
        // el encabezado: miniatura, nombre, dónde está, quién lo usa
        let (tex, colour) = match g {
            0 => {
                let m = if from_lib { lib.materials.iter().find(|m| m.name == name) } else { p.materials.iter().find(|m| m.name == name) };
                (m.map(|m| m.texture.clone()).unwrap_or_default(), m.map(|m| m.colour).unwrap_or(0x808080))
            }
            1 => {
                let c = if from_lib { lib.coats.iter().find(|c| s(c, "Name") == name) } else { p.coats.iter().find(|c| s(c, "Name") == name) };
                (c.map(|c| s(c, "Texture")).unwrap_or_default(), c.and_then(|c| c.get("Colour").and_then(Value::as_i64)).unwrap_or(0x808080))
            }
            _ => (String::new(), 0x8c8c8c),
        };
        let thumb: Option<PathBuf> = texture_of(&tex);
        ui.horizontal(|ui| {
            match thumb.and_then(|p| self.thumbs.get_or_load(ui.ctx(), &p)) {
                Some(tex) => {
                    ui.add(egui::Image::new(&tex).fit_to_exact_size(Vec2::splat(90.0)));
                }
                None => swatch(ui, colour32(colour), 90.0),
            }
            ui.vertical(|ui| {
                ui.heading(&name);
                let what = [t("Material"), t("Coat"), t("Finish")][g as usize];
                ui.label(RichText::new(format!("{what}, {}", if from_lib { t("in the library") } else { t("in this design") })).weak());
                if !from_lib {
                    ui.label(RichText::new(users).weak());
                } else {
                    ui.label(RichText::new(t("Edit it here and Save to library, or Use in design.")).weak());
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_enabled_ui(true, |ui| {
                match g {
                    0 => {
                        let m: &mut Material = if from_lib {
                            match lib.materials.iter_mut().find(|m| m.name == name) {
                                Some(m) => m,
                                None => return,
                            }
                        } else {
                            match p.materials.iter_mut().find(|m| m.name == name) {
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
                            match p.coats.iter_mut().find(|c| s(c, "Name") == name) {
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
                            match p.finishes.iter_mut().find(|x| x.name == name) {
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
                                let del = match delete_icon.clone() {
                                    Some(src) => ui.add(egui::Button::image(egui::Image::new(src).fit_to_exact_size(Vec2::splat(14.0))).frame(true).frame_when_inactive(false)),
                                    None => ui.small_button("x"),
                                };
                                if del.clicked() {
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
            host.changed();
        }
        if changed && from_lib {
            self.dirty = true;
        }
    }
}

/// Miniaturas de texturas, leídas una vez cada una (decodificadas aquí, para que un programa no necesite cargadores de imágenes instalados).
#[derive(Default)]
pub struct Thumbs(std::collections::HashMap<PathBuf, Option<egui::TextureHandle>>);

impl Thumbs {
    // La miniatura de una textura, cargada la primera vez.
    fn get_or_load(&mut self, ctx: &egui::Context, p: &PathBuf) -> Option<egui::TextureHandle> {
        self.0
            .entry(p.clone())
            .or_insert_with(|| {
                let img = image::open(p).ok()?.thumbnail(128, 128).to_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                Some(ctx.load_texture(p.display().to_string(), ci, Default::default()))
            })
            .clone()
    }
}
