//! The Textures tab, Gambas sumi-e's `fTextures`: on the left the design's textures (`Design.Textures`) and the
//! libraries' (`Config.TextureFolders`, a folder each); on the right the chosen one's properties, by the sections of
//! `Texture.Schema` (Base and Placement open, the extensions closed unless the texture uses them). A change to one of
//! the design is made at once (the Models tab shows it); one of a library waits for "Save to library", and leaving
//! it changed asks first.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{Color32, RichText};
use se_core::texture::{self, from_rgb8, to_rgb8, TexMap, Texture, Val, SCHEMA};
use se_core::Design;
use sumi_file::pack::Places;

use crate::edit::Editor;

/// Which texture: of the design, or of the libraries, by name.
#[derive(Debug, Clone, PartialEq)]
pub enum Chosen {
    Design(String),
    Library(String),
}

/// What waits for the question about a changed library texture.
#[derive(Debug, Clone, PartialEq)]
enum Then {
    Choose(Option<Chosen>),
    New,
    Leave(usize),
}

/// A question on the screen.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// `AskSaveLibrary`: save, discard or cancel, then go on.
    SaveLibrary(Then),
    DeleteLibrary,
    /// Entities and faces use it.
    DeleteUsed(usize),
    /// `UseInDesign` over one of the same name; then apply it to the selection or not.
    Update(bool),
    /// Save to library over another texture's folder.
    Replace,
}

/// What the tab did that the window needs to know.
#[derive(Default)]
pub struct Output {
    /// The design's textures changed: find them again and redraw.
    pub changed: bool,
    /// Go to this tab (after the question on leaving).
    pub leave: Option<usize>,
}

#[derive(Default)]
pub struct TexturesTab {
    library: Vec<Texture>,
    chosen: Option<Chosen>,
    /// The one edited (a copy: one of the design is written back at each change).
    current: Option<Texture>,
    /// One of a library changed and not saved.
    dirty: bool,
    /// Sections opened or closed by the user.
    open: HashMap<String, bool>,
    name: String,
    pub status: String,
    ask: Option<Ask>,
    thumbs: HashMap<PathBuf, Option<egui::TextureHandle>>,
}

fn project_dir(path: Option<&Path>) -> Option<&Path> {
    path.and_then(Path::parent)
}

impl TexturesTab {
    /// `Activate`: on showing the tab, the libraries read again (unless one changed) and the chosen one kept.
    pub fn activate(&mut self, d: Option<&Design>, path: Option<&Path>, places: &Places) {
        if !self.dirty {
            self.library = texture::library(places);
        }
        let keep = match &self.chosen {
            Some(Chosen::Design(n)) => d.is_some_and(|d| d.texture_names().contains(n)),
            Some(Chosen::Library(n)) => self.library.iter().any(|t| t.name == *n),
            None => false,
        };
        if keep {
            if !self.dirty {
                let c = self.chosen.clone();
                self.load(c, d, path, places);
            }
        } else {
            let first = d.and_then(|d| d.texture_names().first().cloned()).map(Chosen::Design);
            self.load(first, d, path, places);
        }
    }

    /// `Leave`: false if a changed library texture must be asked about first (the question then goes to `to`).
    pub fn leave(&mut self, to: usize) -> bool {
        if self.dirty && self.current.is_some() {
            self.ask = Some(Ask::SaveLibrary(Then::Leave(to)));
            return false;
        }
        true
    }

    fn load(&mut self, c: Option<Chosen>, d: Option<&Design>, path: Option<&Path>, places: &Places) {
        self.current = match &c {
            Some(Chosen::Design(n)) => d.and_then(|d| d.texture(n, project_dir(path), places)),
            Some(Chosen::Library(n)) => self.library.iter().find(|t| t.name == *n).cloned(),
            None => None,
        };
        self.chosen = if self.current.is_some() { c } else { None };
        self.name = self.current.as_ref().map(|t| t.name.clone()).unwrap_or_default();
        self.dirty = false;
    }

    fn is_library(&self) -> bool {
        matches!(self.chosen, Some(Chosen::Library(_)))
    }

    /// A small picture of an image, read once.
    fn thumb(&mut self, ctx: &egui::Context, p: &Path) -> Option<egui::TextureHandle> {
        self.thumbs
            .entry(p.to_path_buf())
            .or_insert_with(|| {
                let img = image::open(p).ok()?.thumbnail(64, 64).to_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                Some(ctx.load_texture(p.display().to_string(), ci, Default::default()))
            })
            .clone()
    }

    /// The texture's swatch: its colour map, or its colour.
    fn swatch(&mut self, ui: &mut egui::Ui, t: &Texture, size: f32) {
        let map = t.base_color_texture.as_ref().and_then(|m| m.path.clone());
        let tex = map.and_then(|p| self.thumb(ui.ctx(), &p));
        match tex {
            Some(h) => {
                ui.add(egui::Image::new(&h).fit_to_exact_size(egui::vec2(size, size)));
            }
            None => {
                let [r, g, b] = t.display_color();
                let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
                ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(r, g, b));
            }
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, design: &mut Option<Design>, editor: &mut Editor, path: Option<&Path>, places: &Places) -> Output {
        let mut out = Output::default();
        let Some(d) = design.as_mut() else {
            ui.label("File > Open a sumi-e project (.sumi-proj)");
            return out;
        };
        self.questions(ui.ctx(), d, editor, path, places, &mut out);
        egui::Panel::left("tex-list").resizable(true).default_size(260.0).show(ui, |ui| self.list(ui, d, path, places, &mut out));
        egui::CentralPanel::default().show(ui, |ui| self.properties(ui, d, editor, path, places, &mut out));
        out
    }

    fn list(&mut self, ui: &mut egui::Ui, d: &mut Design, path: Option<&Path>, places: &Places, out: &mut Output) {
        let mut pick = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            let design: Vec<Texture> = d.texture_names().iter().filter_map(|n| d.texture(n, project_dir(path), places)).collect();
            let lib = self.library.clone();
            for (title, items, lib_side) in [("In this design", design, false), ("Library", lib, true)] {
                egui::CollapsingHeader::new(RichText::new(title).strong()).default_open(true).show(ui, |ui| {
                    for t in &items {
                        let key = if lib_side { Chosen::Library(t.name.clone()) } else { Chosen::Design(t.name.clone()) };
                        ui.horizontal(|ui| {
                            self.swatch(ui, t, 16.0);
                            if ui.selectable_label(self.chosen.as_ref() == Some(&key), &t.name).clicked() && self.chosen.as_ref() != Some(&key) {
                                pick = Some(key.clone());
                            }
                        });
                    }
                });
            }
        });
        if let Some(k) = pick {
            self.choose(Some(k), d, path, places, out);
        }
    }

    /// `tvTextures_Select`, after asking about a changed library texture.
    fn choose(&mut self, k: Option<Chosen>, d: &Design, path: Option<&Path>, places: &Places, _out: &mut Output) {
        if self.dirty {
            self.ask = Some(Ask::SaveLibrary(Then::Choose(k)));
            return;
        }
        self.load(k, Some(d), path, places);
    }

    fn properties(&mut self, ui: &mut egui::Ui, d: &mut Design, editor: &mut Editor, path: Option<&Path>, places: &Places, out: &mut Output) {
        let has = self.current.is_some();
        let lib = self.is_library();
        ui.horizontal_wrapped(|ui| {
            if ui.button("New").clicked() {
                if self.dirty {
                    self.ask = Some(Ask::SaveLibrary(Then::New));
                } else {
                    self.new_texture(d, path, places, out);
                }
            }
            if ui.add_enabled(has, egui::Button::new("Duplicate")).clicked() {
                if let Some(t) = &self.current {
                    let n = d.duplicate_texture(t);
                    out.changed = true;
                    self.load(Some(Chosen::Design(n)), Some(d), path, places);
                }
            }
            if ui.add_enabled(has, egui::Button::new("Delete")).clicked() {
                self.delete(d, out);
            }
            ui.menu_button("Import…", |ui| {
                let mut picked = None;
                if ui.button("A file (zip, glTF, glb, mtl, image)…").clicked() {
                    picked = rfd::FileDialog::new().add_filter("Materials", &["zip", "gltf", "glb", "mtl", "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"]).pick_file();
                }
                if ui.button("A folder of maps…").clicked() {
                    picked = rfd::FileDialog::new().pick_folder();
                }
                if let Some(f) = picked {
                    ui.close();
                    match places.textures.first() {
                        None => self.status = "There is no texture folder (config.json: TextureFolders)".into(),
                        Some(lib) => match se_core::texture_import::import(&f, lib) {
                            Ok(v) => {
                                self.library = texture::library(places);
                                self.status = format!("Imported {} material(s): {}", v.len(), v.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "));
                            }
                            Err(e) => self.status = e,
                        },
                    }
                }
            });
            if ui.add_enabled(has, egui::Button::new("Save to library")).clicked() {
                self.save_library(d, places, false, out);
            }
            if ui.add_enabled(lib, egui::Button::new("Use in design")).clicked() {
                self.use_in_design(d, editor, path, places, false, false, out);
            }
            ui.separator();
            if ui
                .add_enabled(has, egui::Button::new("Apply to selection"))
                .on_hover_text("The selected entities with surfaces take it (not those with a material)")
                .clicked()
            {
                if lib {
                    self.use_in_design(d, editor, path, places, true, false, out);
                } else {
                    self.apply(d, editor, out);
                }
            }
            if ui.button("Clear from selection").clicked() {
                let n = d.set_texture_on(&mut editor.history, &editor.selection, None);
                self.status = format!("{n} entities back to their color");
                out.changed |= n > 0;
            }
        });
        ui.separator();
        let Some(t) = self.current.clone() else {
            ui.label("Choose a texture, or make a new one");
            self.status_line(ui);
            return;
        };
        ui.horizontal(|ui| {
            self.swatch(ui, &t, 32.0);
            ui.label("Name");
            let r = ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(240.0));
            if r.lost_focus() {
                self.rename(d, path, places, out);
            }
        });
        let mut where_ = match (&self.chosen, &t.folder) {
            (Some(Chosen::Library(_)), f) => format!("Library: {}", f.as_deref().map(|f| f.display().to_string()).unwrap_or_default()),
            (_, Some(f)) => format!("In this design, maps from {}", f.display()),
            _ => "In this design".to_string(),
        };
        let missing = t.missing_maps();
        if !missing.is_empty() {
            where_ += &format!("   Missing maps: {}", missing.join(", "));
        }
        ui.label(RichText::new(where_).color(Color32::GRAY));
        self.status_line(ui);
        ui.separator();
        let mut edited = t.clone();
        let mut changed = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            let mut sections: Vec<&str> = SCHEMA.iter().map(|s| s.0).collect();
            sections.dedup();
            for section in sections {
                let open = self.section_open(section, &edited);
                let r = egui::CollapsingHeader::new(RichText::new(section).strong()).id_salt(section).open(Some(open)).show(ui, |ui| {
                    for &(_, key, kind, _, help) in SCHEMA.iter().filter(|s| s.0 == section) {
                        changed |= self.row(ui, &mut edited, key, kind, help);
                    }
                });
                if r.header_response.clicked() {
                    self.open.insert(section.to_string(), !open);
                }
            }
        });
        if changed {
            self.changed(edited, d, out);
        }
    }

    fn status_line(&self, ui: &mut egui::Ui) {
        if !self.status.is_empty() {
            ui.colored_label(Color32::from_rgb(240, 180, 90), &self.status);
        }
    }

    /// `SectionOpen`: as the user left it; else Base and Placement, and the extensions the texture uses.
    fn section_open(&self, section: &str, t: &Texture) -> bool {
        if let Some(&o) = self.open.get(section) {
            return o;
        }
        if section == "Base" || section == "Placement" {
            return true;
        }
        SCHEMA.iter().filter(|s| s.0 == section).any(|s| {
            let ext = s.1.split_once('.').map(|x| x.0).unwrap_or(s.1);
            (s.1.contains('.') || s.2 == "flag") && t.extensions.iter().any(|e| e.0 == ext)
        })
    }

    /// `Title`: "KHR_materials_clearcoat.clearcoatRoughnessFactor" -> "Clearcoat roughness".
    pub fn title(key: &str) -> String {
        let mut s = key.split_once('.').map(|x| x.1).unwrap_or(key);
        s = s.strip_prefix("KHR_materials_").unwrap_or(s);
        s = s.strip_suffix("Factor").unwrap_or(s);
        let mut o = String::new();
        for c in s.chars() {
            if c.is_ascii_uppercase() {
                o.push(' ');
                o.push(c.to_ascii_lowercase());
            } else {
                o.push(c);
            }
        }
        let o = o.replace('_', " ");
        let mut cs = o.chars();
        cs.next().map(|c| c.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
    }

    /// `AddRow`: the title and its help, and the editor of its kind. True if it changed.
    fn row(&mut self, ui: &mut egui::Ui, t: &mut Texture, key: &str, kind: &str, help: &str) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(320.0);
                ui.label(Self::title(key));
                ui.label(RichText::new(help).small().color(Color32::GRAY));
            });
            let v = t.get(key);
            match kind {
                "color4" | "color3" => {
                    let a = v.nums();
                    let [r, g, b] = to_rgb8(&a);
                    let mut c = [r, g, b];
                    if ui.color_edit_button_srgb(&mut c).changed() {
                        let mut n = from_rgb8(c);
                        if kind == "color4" {
                            n.push(a.get(3).copied().unwrap_or(1.0));
                        }
                        t.set(key, Val::Nums(n));
                        changed = true;
                    }
                    if kind == "color4" {
                        let mut alpha = a.get(3).copied().unwrap_or(1.0);
                        if ui.add(egui::DragValue::new(&mut alpha).range(0.0..=1.0).speed(0.01).max_decimals(2)).on_hover_text("Opacity (alpha)").changed() {
                            let mut n = a.clone();
                            n.resize(4, 1.0);
                            n[3] = alpha;
                            t.set(key, Val::Nums(n));
                            changed = true;
                        }
                    }
                }
                "unit" => {
                    let mut x = v.num();
                    if ui.add(egui::Slider::new(&mut x, 0.0..=1.0).max_decimals(3)).changed() {
                        t.set(key, Val::Num(x));
                        changed = true;
                    }
                }
                "float" | "meters" | "degrees" | "radians" => {
                    let mut x = v.num();
                    let (lo, hi, speed, dec) = match kind {
                        "degrees" => (-360.0, 360.0, 1.0, 1),
                        "radians" => (-6.2832, 6.2832, 0.01, 3),
                        "meters" => (if key == "tileSize" { 0.001 } else { 0.0 }, 10000.0, 0.01, 3),
                        _ => (0.0, 100000.0, 0.1, 3),
                    };
                    if ui.add(egui::DragValue::new(&mut x).range(lo..=hi).speed(speed).max_decimals(dec)).changed() {
                        t.set(key, Val::Num(x));
                        changed = true;
                    }
                }
                "meters2" => {
                    let mut a = v.nums();
                    a.resize(2, 0.0);
                    let c0 = ui.add(egui::DragValue::new(&mut a[0]).range(-10000.0..=10000.0).speed(0.01).max_decimals(3)).on_hover_text("x").changed();
                    let c1 = ui.add(egui::DragValue::new(&mut a[1]).range(-10000.0..=10000.0).speed(0.01).max_decimals(3)).on_hover_text("y").changed();
                    if c0 || c1 {
                        t.set(key, Val::Nums(a));
                        changed = true;
                    }
                }
                "bool" | "flag" => {
                    let mut b = v.flag();
                    if ui.checkbox(&mut b, "").changed() {
                        t.set(key, Val::Bool(b));
                        changed = true;
                    }
                }
                "texture" => changed |= self.map_editor(ui, t, key, v.map().cloned()),
                k if k.starts_with("enum:") => {
                    let mut s = v.text();
                    egui::ComboBox::from_id_salt(key).selected_text(&s).show_ui(ui, |ui| {
                        for c in k[5..].split('|') {
                            if ui.selectable_value(&mut s, c.to_string(), c).changed() {
                                changed = true;
                            }
                        }
                    });
                    if changed {
                        t.set(key, Val::Text(s));
                    }
                }
                _ => {}
            }
        });
        changed
    }

    /// `AddTexture`: the map's picture, its file (red if not found), choose, take away; the normals' and the
    /// occlusion's strength.
    fn map_editor(&mut self, ui: &mut egui::Ui, t: &mut Texture, key: &str, m: Option<TexMap>) -> bool {
        let mut changed = false;
        let pic = m.as_ref().and_then(|m| m.path.clone()).and_then(|p| self.thumb(ui.ctx(), &p));
        match pic {
            Some(h) => {
                ui.add(egui::Image::new(&h).fit_to_exact_size(egui::vec2(32.0, 32.0)));
            }
            None => {
                ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
            }
        }
        match &m {
            Some(m) => {
                let name = Path::new(&m.file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                match &m.path {
                    Some(p) => ui.label(name).on_hover_text(p.display().to_string()),
                    None => ui.colored_label(Color32::RED, name).on_hover_text(format!("Not found: {}", m.file)),
                };
            }
            None => {
                ui.colored_label(Color32::GRAY, "(none)");
            }
        }
        if ui.button("…").on_hover_text("Choose the image").clicked() {
            if let Some(p) = rfd::FileDialog::new().set_title("Choose a map").add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"]).pick_file() {
                let mut n = m.clone().unwrap_or_default();
                n.file = p.display().to_string();
                n.path = Some(p);
                t.set(key, Val::Map(Some(n)));
                changed = true;
            }
        }
        if ui.add_enabled(m.is_some(), egui::Button::new("×")).on_hover_text("Remove the map").clicked() {
            t.set(key, Val::Map(None));
            changed = true;
        }
        if let Some(mut mm) = m {
            if key == "normalTexture" || key == "occlusionTexture" || key.ends_with("clearcoatNormalTexture") {
                let tip = if key == "occlusionTexture" { "Strength" } else { "Scale (bump strength)" };
                if ui.add(egui::DragValue::new(&mut mm.scale).range(0.0..=10.0).speed(0.1).max_decimals(2)).on_hover_text(tip).changed() {
                    t.set(key, Val::Map(Some(mm)));
                    changed = true;
                }
            }
        }
        changed
    }

    /// `Changed`: one of the design is written back (the Models tab redraws), one of a library waits.
    fn changed(&mut self, t: Texture, d: &mut Design, out: &mut Output) {
        if self.is_library() {
            self.dirty = true;
            self.status = "Changed: Save to library keeps it".into();
            if let Some(l) = self.library.iter_mut().find(|l| l.name == t.name) {
                *l = t.clone();
            }
        } else {
            d.put_texture(&t);
            out.changed = true;
        }
        self.current = Some(t);
    }

    fn rename(&mut self, d: &mut Design, path: Option<&Path>, places: &Places, out: &mut Output) {
        let Some(t) = self.current.clone() else { return };
        let new = self.name.trim().to_string();
        if new == t.name {
            return;
        }
        if new.is_empty() {
            self.name = t.name.clone();
            return;
        }
        if self.is_library() {
            if self.library.iter().any(|l| l.name == new) {
                self.status = "There is already a texture with that name".into();
                self.name = t.name.clone();
                return;
            }
            let mut n = t.clone();
            n.name = new.clone();
            if let Some(l) = self.library.iter_mut().find(|l| l.name == t.name) {
                *l = n.clone();
            }
            self.current = Some(n);
            self.chosen = Some(Chosen::Library(new));
            self.dirty = true;
        } else {
            if !d.rename_texture(&t.name, &new) {
                self.status = "There is already a texture with that name".into();
                self.name = t.name.clone();
                return;
            }
            out.changed = true;
            self.load(Some(Chosen::Design(new)), Some(d), path, places);
        }
    }

    fn new_texture(&mut self, d: &mut Design, path: Option<&Path>, places: &Places, out: &mut Output) {
        let n = d.new_texture();
        out.changed = true;
        self.load(Some(Chosen::Design(n)), Some(d), path, places);
    }

    fn delete(&mut self, d: &mut Design, out: &mut Output) {
        let Some(t) = &self.current else { return };
        if self.is_library() {
            self.ask = Some(Ask::DeleteLibrary);
            return;
        }
        match d.texture_users(&t.name) {
            0 => self.delete_now(d, out),
            n => self.ask = Some(Ask::DeleteUsed(n)),
        }
    }

    fn delete_now(&mut self, d: &mut Design, out: &mut Output) {
        let Some(t) = self.current.take() else { return };
        if self.is_library() {
            let left = t.delete_from_library();
            if !left.is_empty() {
                self.status = format!("Other files were left in its folder: {}", left.join(", "));
            }
            self.library.retain(|l| l.name != t.name);
        } else {
            d.delete_texture(&t.name);
            out.changed = true;
        }
        self.chosen = None;
        self.dirty = false;
        self.name.clear();
    }

    /// `SaveLibraryTexture`: one of a library in its folder; one of the design in the first library.
    fn save_library(&mut self, d: &mut Design, places: &Places, replace: bool, out: &mut Output) {
        let Some(mut t) = self.current.clone() else { return };
        let lib = if let (true, Some(f)) = (self.is_library(), t.folder.as_ref()) {
            f.parent().map(Path::to_path_buf).unwrap_or_default()
        } else {
            let Some(l) = places.textures.first() else {
                self.status = "There is no texture folder (config.json: TextureFolders)".into();
                return;
            };
            let target = l.join(t.folder_name());
            if !replace && texture::file_in(&target).is_some() && t.folder.as_ref() != Some(&target) {
                self.ask = Some(Ask::Replace);
                return;
            }
            l.clone()
        };
        match t.save_to_library(&lib) {
            Ok(dir) => {
                self.status = format!("Saved in {}", dir.display());
                self.dirty = false;
                if !self.is_library() {
                    // its maps are now the library's
                    d.put_texture(&t);
                    out.changed = true;
                }
                self.library = texture::library(places);
                if self.is_library() {
                    t = self.library.iter().find(|l| l.name == t.name).cloned().unwrap_or(t);
                }
                self.current = Some(t);
            }
            Err(e) => self.status = format!("Could not save the texture: {e}"),
        }
    }

    /// `UseInDesign` (and then `btnApply`, with `apply`): over one of the same name only after asking.
    #[allow(clippy::too_many_arguments)]
    fn use_in_design(&mut self, d: &mut Design, editor: &mut Editor, path: Option<&Path>, places: &Places, apply: bool, sure: bool, out: &mut Output) {
        let Some(t) = self.current.clone() else { return };
        if self.dirty {
            self.status = "Save the library texture first".into();
            return;
        }
        if !sure && d.texture_names().contains(&t.name) {
            self.ask = Some(Ask::Update(apply));
            return;
        }
        d.use_texture(&t);
        out.changed = true;
        self.load(Some(Chosen::Design(t.name.clone())), Some(d), path, places);
        if apply {
            self.apply(d, editor, out);
        }
    }

    fn apply(&mut self, d: &mut Design, editor: &mut Editor, out: &mut Output) {
        let Some(t) = &self.current else { return };
        let n = d.set_texture_on(&mut editor.history, &editor.selection, Some(&t.name));
        self.status = format!("{n} entities got {}", t.name);
        out.changed |= n > 0;
    }

    /// The questions (Gambas' message boxes).
    #[allow(clippy::too_many_arguments)]
    fn questions(&mut self, ctx: &egui::Context, d: &mut Design, editor: &mut Editor, path: Option<&Path>, places: &Places, out: &mut Output) {
        let Some(ask) = self.ask.clone() else { return };
        let name = self.current.as_ref().map(|t| t.name.clone()).unwrap_or_default();
        let (text, buttons): (String, &[&str]) = match &ask {
            Ask::SaveLibrary(_) => (format!("The library texture {name} was changed. Save it?"), &["Save", "Discard", "Cancel"]),
            Ask::DeleteLibrary => {
                let f = self.current.as_ref().and_then(|t| t.folder.as_ref()).map(|f| f.display().to_string()).unwrap_or_default();
                (format!("Delete the library texture {name} and its maps?\n{f}"), &["Delete", "Cancel"])
            }
            Ask::DeleteUsed(n) => (format!("{n} entities or faces use {name}. Delete it? They go back to their color."), &["Delete", "Cancel"]),
            Ask::Update(_) => (format!("The design already has {name}. Update it with the library's?"), &["Update", "Cancel"]),
            Ask::Replace => {
                let f = self.current.as_ref().map(|t| t.folder_name()).unwrap_or_default();
                (format!("The library already has {f}. Replace it?"), &["Replace", "Cancel"])
            }
        };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("textures-ask")).show(ctx, |ui| {
            ui.label(text);
            ui.horizontal(|ui| {
                for (i, b) in buttons.iter().enumerate() {
                    if ui.button(*b).clicked() {
                        answer = Some(i);
                    }
                }
            });
        });
        let Some(a) = answer else { return };
        self.ask = None;
        let cancel = a + 1 == buttons.len();
        match ask {
            Ask::SaveLibrary(then) => {
                if cancel {
                    return;
                }
                if a == 0 {
                    self.save_library(d, places, false, out);
                    if self.dirty {
                        return;
                    }
                } else {
                    self.dirty = false;
                    self.library = texture::library(places);
                }
                match then {
                    Then::Choose(k) => self.load(k, Some(d), path, places),
                    Then::New => self.new_texture(d, path, places, out),
                    Then::Leave(to) => {
                        let c = self.chosen.clone();
                        self.load(c, Some(d), path, places);
                        out.leave = Some(to);
                    }
                }
            }
            Ask::DeleteLibrary | Ask::DeleteUsed(_) if !cancel => self.delete_now(d, out),
            Ask::Update(apply) if !cancel => self.use_in_design(d, editor, path, places, apply, true, out),
            Ask::Replace if !cancel => self.save_library(d, places, true, out),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design() -> Design {
        let text = r#"{"format":"sumi-e","version":30,"textures":[{"name":"Brick"},{"name":"Wood"}],
            "Models":[{"name":"Model","entities":[
            {"entity":"MESH","id":"A1","layer":"0","faces":[[0,0,0,1,0,0,0,0,1]],"texture":"Brick"},
            {"entity":"MESH","id":"A2","layer":"0","faces":[[0,0,0,1,0,0,0,0,1]]}]}]}"#;
        Design::load_bytes(text.as_bytes(), &sumi_file::library::defaults()).unwrap()
    }

    /// The tab drawn (no GPU), then its handlers: an edit written to the design at once, a rename the entities
    /// follow, the texture applied to the selection and undone.
    #[test]
    fn edit_rename_apply() {
        let ctx = egui::Context::default();
        let mut d = Some(design());
        let mut ed = Editor::default();
        let places = Places::default();
        let mut tab = TexturesTab::default();
        tab.activate(d.as_ref(), None, &places);
        assert_eq!(tab.chosen, Some(Chosen::Design("Brick".into())));
        let mut out = ctx.run_ui(Default::default(), |ui| {
            tab.ui(ui, &mut d, &mut ed, None, &places);
        });
        out.textures_delta.clear();
        let dd = d.as_mut().unwrap();
        let mut o = Output::default();
        let mut t = tab.current.clone().unwrap();
        t.set("tileSize", Val::Num(3.0));
        tab.changed(t, dd, &mut o);
        assert!(o.changed);
        assert_eq!(dd.project.textures[0]["extras"]["sumi"]["tileSize"], serde_json::json!(3.0));
        tab.name = "Old brick".into();
        tab.rename(dd, None, &places, &mut o);
        assert_eq!(dd.texture_names(), ["Wood", "Old brick"]);
        assert_eq!(dd.entities()[0].extra["texture"], serde_json::json!("Old brick"));
        assert_eq!(tab.chosen, Some(Chosen::Design("Old brick".into())));
        ed.selection = vec![0, 1];
        tab.apply(dd, &mut ed, &mut o);
        assert_eq!(tab.status, "1 entities got Old brick");
        assert_eq!(dd.texture_users("Old brick"), 2);
        ed.history.undo(dd);
        assert_eq!(dd.texture_users("Old brick"), 1);
        // a design texture used: deleting asks first
        tab.delete(dd, &mut o);
        assert_eq!(tab.ask, Some(Ask::DeleteUsed(1)));
    }

    #[test]
    fn titles() {
        assert_eq!(TexturesTab::title("KHR_materials_clearcoat.clearcoatRoughnessFactor"), "Clearcoat roughness");
        assert_eq!(TexturesTab::title("baseColorTexture"), "Base color texture");
        assert_eq!(TexturesTab::title("KHR_materials_unlit"), "Unlit");
        assert_eq!(TexturesTab::title("KHR_materials_ior.ior"), "Ior");
    }
}
