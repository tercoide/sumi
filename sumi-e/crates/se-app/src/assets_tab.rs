//! The Assets tab (`fAssets`): the library of mesh files in the asset folders. On the left the categories (the folders), what
//! the assets can do and the licence; in the middle the assets as a grid of thumbnails (or a list); on the right a preview
//! of the chosen one, what is known about it, and putting it in the Model.
//!
//! The thumbnails are the ones the Gambas program keeps in `<folder>/.sumi/<file>.png`; the preview is ray traced here (a few
//! seconds) from a three-quarter view. Not yet: Poly Haven, export packs, new from the selection, the anchors' editor.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use glam::Vec3;
use se_core::asset_lib::{self, Info};
use sumi_geom::asset_mesh::AssetMesh;

use crate::{polyhaven, tracer};

const PREVIEW: usize = 256;
const PREVIEW_SAMPLES: u32 = 24;

#[derive(Default)]
pub struct AssetsTab {
    lib: Vec<Info>,
    loaded: bool,
    filter: String,
    /// The category chosen ("" = all).
    category: String,
    license: String,
    caps: [bool; 6],
    list_view: bool,
    selected: Option<usize>,
    changed: bool,
    pub status: String,
    tags_text: String,
    thumbs: HashMap<PathBuf, Option<egui::TextureHandle>>,
    preview: Option<(PathBuf, egui::TextureHandle)>,
    /// The preview being traced: the asset and its picture when ready.
    tracing: Option<Arc<Mutex<(PathBuf, Option<Vec<u8>>)>>>,
    haven: Haven,
}

/// The Poly Haven window: its list, and what is being fetched.
#[derive(Default)]
struct Haven {
    open: bool,
    index: Option<Vec<polyhaven::Remote>>,
    /// The list being fetched, or the model being downloaded (the result when it is there).
    listing: Option<Arc<Mutex<Option<Result<Vec<polyhaven::Remote>, String>>>>>,
    job: Option<Arc<Mutex<Option<Result<PathBuf, String>>>>>,
    filter: String,
    res: usize,
    status: String,
}

const HAVEN_RES: [&str; 4] = ["1k", "2k", "4k", "8k"];

const CAPS: [&str; 6] = ["Textured (PBR)", "Closed solid (printable)", "Light source", "Has parts", "Made in sumi-e", "Low poly (under 50k triangles)"];

/// What the tab asks the window to do.
pub enum Do {
    /// Put this file in the Model.
    Place(Box<Info>),
}

fn caps_of(a: &Info) -> [bool; 6] {
    [a.textured, a.closed == 1, a.flag("light"), a.flag("parts"), a.flag("native"), a.measured && a.triangles < 50_000]
}

/// A three-quarter picture of the file's mesh: sun and sky, a ground square under it.
fn trace_preview(path: &Path, unit: &str, up: &str) -> Option<Vec<u8>> {
    let m = AssetMesh::load(path, unit, up, "").ok()?;
    let (lo, hi) = m.bounds?;
    let mut tris = Vec::new();
    for (i, t) in m.tris.chunks_exact(3).enumerate() {
        let p = [Vec3::from(t[0]), Vec3::from(t[1]), Vec3::from(t[2])];
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        let c = m.colors.get(i * 3).copied().unwrap_or([0.7; 3]);
        tris.push(tracer::Tri { p, n: [n; 3], color: Vec3::from(c), emissive: Vec3::ZERO, metal: 0.0, rough: 0.9, glass: 0.0, tex: 0, uv: [[0.0; 2]; 3] });
    }
    let (c, r) = ((lo + hi) / 2.0, ((hi - lo).length() / 2.0).max(0.05));
    let c = Vec3::new(c.x as f32, c.y as f32, c.z as f32);
    let r = r as f32;
    let y0 = lo.y as f32;
    let g = r * 4.0;
    let gc = Vec3::splat(0.55);
    let q = |x: f32, z: f32| Vec3::new(c.x + x, y0 - 1e-3, c.z + z);
    for p in [[q(-g, -g), q(-g, g), q(g, g)], [q(-g, -g), q(g, g), q(g, -g)]] {
        tris.push(tracer::Tri { p, n: [Vec3::Y; 3], color: gc, emissive: Vec3::ZERO, metal: 0.0, rough: 1.0, glass: 0.0, tex: 0, uv: [[0.0; 2]; 3] });
    }
    let scene = tracer::Scene::new(tris);
    let eye = c + Vec3::new(1.0, 0.7, 1.4).normalize() * r * 2.6;
    let cam = tracer::Camera { eye, target: c, fov: 0.7 };
    let light = tracer::Light { photo: None, sun_dir: Some(Vec3::new(0.5, 0.8, 0.4).normalize()), sun_color: Vec3::splat(1.6), sky_zenith: Vec3::new(0.5, 0.65, 0.9), sky_horizon: Vec3::splat(0.85), sky_power: 0.9, fog: 0.0 };
    let mut sum = vec![0.0f32; PREVIEW * PREVIEW * 3];
    for pass in 1..=PREVIEW_SAMPLES {
        for (x, y) in sum.iter_mut().zip(scene.pass(&cam, &light, PREVIEW, PREVIEW, pass)) {
            *x += y;
        }
    }
    let mut px = tracer::to_rgba(&sum, PREVIEW_SAMPLES);
    tracer::denoise(&mut px, PREVIEW, PREVIEW);
    Some(px)
}

impl AssetsTab {
    /// The window of Poly Haven's models: search, resolution, Download into the library's first folder.
    fn haven_window(&mut self, ctx: &egui::Context, folders: &[PathBuf]) {
        if !self.haven.open {
            return;
        }
        // what came back from the threads
        let listed = self.haven.listing.as_ref().and_then(|l| l.lock().unwrap().take());
        if let Some(r) = listed {
            self.haven.listing = None;
            match r {
                Ok(v) => {
                    self.haven.status = format!("{} models from Poly Haven (CC0)", v.len());
                    self.haven.index = Some(v);
                }
                Err(e) => self.haven.status = format!("Poly Haven's list: {e}"),
            }
        }
        let got = self.haven.job.as_ref().and_then(|l| l.lock().unwrap().take());
        if let Some(r) = got {
            self.haven.job = None;
            match r {
                Ok(p) => {
                    self.haven.status = format!("Downloaded {}", p.display());
                    self.rescan(folders);
                }
                Err(e) => self.haven.status = format!("Download failed: {e}"),
            }
        }
        if self.haven.index.is_none() && self.haven.listing.is_none() {
            let cell = Arc::new(Mutex::new(None));
            let c2 = cell.clone();
            let dir = crate::app::config_dir().unwrap_or_else(std::env::temp_dir);
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                *c2.lock().unwrap() = Some(polyhaven::load_index(&dir));
                ctx2.request_repaint();
            });
            self.haven.listing = Some(cell);
            self.haven.status = "Asking Poly Haven for its list...".into();
        }
        let mut open = true;
        let mut start: Option<polyhaven::Remote> = None;
        egui::Window::new("Poly Haven models (CC0)").open(&mut open).default_size([520.0, 480.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.haven.filter).hint_text("search names, tags, categories").desired_width(230.0));
                egui::ComboBox::from_id_salt("haven_res").selected_text(format!("Textures {}", HAVEN_RES[self.haven.res.min(3)])).show_ui(ui, |ui| {
                    for (i, r) in HAVEN_RES.iter().enumerate() {
                        ui.selectable_value(&mut self.haven.res, i, *r);
                    }
                });
            });
            ui.weak(&self.haven.status);
            let f = self.haven.filter.to_lowercase();
            let busy = self.haven.job.is_some();
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                for m in self.haven.index.iter().flatten().filter(|m| f.is_empty() || format!("{} {} {}", m.name, m.category, m.tags.join(" ")).to_lowercase().contains(&f)).take(300) {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!busy && !folders.is_empty(), egui::Button::new("Download")).clicked() {
                            start = Some(m.clone());
                        }
                        ui.label(&m.name);
                        ui.weak(format!("{}   {}", m.category, asset_lib::count_text(m.triangles)));
                    });
                }
            });
        });
        self.haven.open = open;
        if let (Some(m), Some(lib)) = (start, folders.first()) {
            let cell = Arc::new(Mutex::new(None));
            let c2 = cell.clone();
            let (res, lib, ctx2) = (HAVEN_RES[self.haven.res.min(3)].to_string(), lib.clone(), ctx.clone());
            self.haven.status = format!("Downloading {}...", m.name);
            std::thread::spawn(move || {
                *c2.lock().unwrap() = Some(polyhaven::download(&m, &res, &lib));
                ctx2.request_repaint();
            });
            self.haven.job = Some(cell);
        }
    }
    /// The assets that pass the filters (text, category, licence, capabilities).
    fn shown(&self) -> Vec<usize> {
        let f = self.filter.to_lowercase();
        (0..self.lib.len())
            .filter(|&i| {
                let a = &self.lib[i];
                let hay = format!("{} {} {} {}", a.name, a.category, a.tags.join(" "), a.author).to_lowercase();
                let c = caps_of(a);
                (f.is_empty() || hay.contains(&f))
                    && (self.category.is_empty() || a.category == self.category || a.category.starts_with(&format!("{}/", self.category)))
                    && (self.license.is_empty() || a.license == self.license)
                    && self.caps.iter().zip(c).all(|(want, has)| !*want || has)
            })
            .collect()
    }

    /// The library changed elsewhere: read again when shown.
    pub fn stale(&mut self) {
        self.loaded = false;
    }

    /// A Poly Haven model fetched in the background, shown in its window.
    pub fn download(&mut self, m: polyhaven::Remote, res: String, library: PathBuf, ctx: &egui::Context) -> Result<(), String> {
        if self.haven.job.is_some() {
            return Err("A download is running".into());
        }
        let cell = Arc::new(Mutex::new(None));
        let (c2, ctx2) = (cell.clone(), ctx.clone());
        self.haven.status = format!("Downloading {}...", m.name);
        self.haven.open = true;
        std::thread::spawn(move || {
            *c2.lock().unwrap() = Some(polyhaven::download(&m, &res, &library));
            ctx2.request_repaint();
        });
        self.haven.job = Some(cell);
        Ok(())
    }

    pub fn rescan(&mut self, folders: &[PathBuf]) {
        self.lib = asset_lib::scan(folders);
        self.loaded = true;
        self.selected = None;
        self.changed = false;
        self.thumbs.clear();
        self.status = format!("{} assets in {} folder(s)", self.lib.len(), folders.len());
    }

    fn thumb(&mut self, ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
        if let Some(t) = self.thumbs.get(path) {
            return t.clone();
        }
        let t = image::open(asset_lib::thumb_path(path)).ok().map(|i| {
            let i = i.to_rgba8();
            let img = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
            ctx.load_texture(path.display().to_string(), img, egui::TextureOptions::LINEAR)
        });
        self.thumbs.insert(path.to_path_buf(), t.clone());
        t
    }

    /// Copies files into the library, in the category chosen (the first folder if it is all).
    fn import(&mut self, files: Vec<PathBuf>, folders: &[PathBuf]) {
        let Some(root) = folders.first() else { return };
        let dir = root.join(&self.category);
        let _ = std::fs::create_dir_all(&dir);
        let mut n = 0;
        for f in files {
            if let Some(name) = f.file_name() {
                if std::fs::copy(&f, dir.join(name)).is_ok() {
                    n += 1;
                }
            }
        }
        self.rescan(folders);
        self.status = format!("{n} file(s) copied into {}", dir.display());
    }

    pub fn show(&mut self, ui: &mut egui::Ui, folders: &[PathBuf]) -> Option<Do> {
        if !self.loaded {
            self.rescan(folders);
        }
        // `SE_ASSET=name` (for checks): chosen at the start
        if self.selected.is_none() {
            if let Some(n) = std::env::var_os("SE_ASSET") {
                self.selected = self.lib.iter().position(|a| a.name.as_str() == n.to_string_lossy());
                self.tags_text = self.selected.map(|i| self.lib[i].tags.join(", ")).unwrap_or_default();
            }
        }
        let ctx = ui.ctx().clone();
        self.haven_window(&ctx, folders);
        let mut out = None;
        egui::Panel::top("assets_top").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Import files…").on_hover_text("Copy .glb, .gltf, .obj or .stl files into the library, in the chosen category").clicked() {
                    if let Some(f) = rfd::FileDialog::new().add_filter("Meshes", &asset_lib::EXTENSIONS).pick_files() {
                        self.import(f, folders);
                    }
                }
                if ui.button("Import folder…").on_hover_text("Copy every mesh file of a folder (and its subfolders) into the library").clicked() {
                    if let Some(d) = rfd::FileDialog::new().pick_folder() {
                        let found: Vec<PathBuf> = asset_lib::scan(&[d]).into_iter().map(|i| i.path).collect();
                        self.import(found, folders);
                    }
                }
                if ui.button("Export pack…").on_hover_text("A zip with the assets that are shown (or the chosen one), with their files, to bring into another library with Import").clicked() {
                    let list: Vec<Info> = match self.selected.filter(|i| *i < self.lib.len()) {
                        Some(i) => vec![self.lib[i].clone()],
                        None => self.shown().into_iter().map(|i| self.lib[i].clone()).collect(),
                    };
                    if !list.is_empty() {
                        let name = if self.category.is_empty() { "assets".to_string() } else { self.category.replace('/', "_").replace(' ', "_") };
                        if let Some(p) = rfd::FileDialog::new().set_title(format!("Export {} assets as a pack", list.len())).add_filter("Asset pack (zip)", &["zip"]).set_file_name(format!("{name}.zip")).save_file() {
                            self.status = match asset_lib::export_pack(&list, &p) {
                                Ok(n) => format!("{n} assets written to {}", p.display()),
                                Err(e) => format!("Could not write {}: {e}", p.display()),
                            };
                        }
                    }
                }
                if ui.button("Poly Haven…").on_hover_text("Free (CC0) models from polyhaven.com, downloaded into the library").clicked() {
                    self.haven.open = true;
                }
                ui.separator();
                ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("search names, tags, categories").desired_width(220.0));
                if ui.button("Rescan").clicked() {
                    self.rescan(folders);
                }
                ui.toggle_value(&mut self.list_view, "List").on_hover_text("Grid of thumbnails or list with columns");
            });
        });
        egui::Panel::left("assets_cats").default_size(200.0).show(ui, |ui| {
            ui.label(egui::RichText::new("Categories").strong());
            egui::ScrollArea::vertical().max_height((ui.available_height() - 230.0).max(120.0)).show(ui, |ui| {
                if ui.selectable_label(self.category.is_empty(), "All").clicked() {
                    self.category.clear();
                }
                // every folder and the folders it is in
                let mut cats: Vec<String> = Vec::new();
                for a in &self.lib {
                    let mut at = String::new();
                    for part in a.category.split('/').filter(|p| !p.is_empty()) {
                        if !at.is_empty() {
                            at.push('/');
                        }
                        at.push_str(part);
                        cats.push(at.clone());
                    }
                }
                cats.sort_by_key(|c| c.to_lowercase());
                cats.dedup();
                for c in cats {
                    let depth = c.matches('/').count();
                    ui.horizontal(|ui| {
                        ui.add_space(12.0 * depth as f32);
                        let name = c.rsplit('/').next().unwrap_or(&c).to_string();
                        if ui.selectable_label(self.category == c, name).clicked() {
                            self.category = c.clone();
                        }
                    });
                }
            });
            ui.separator();
            ui.label(egui::RichText::new("Capabilities").strong());
            for (i, n) in CAPS.iter().enumerate() {
                ui.checkbox(&mut self.caps[i], *n);
            }
            ui.horizontal(|ui| {
                ui.label("License");
                egui::ComboBox::from_id_salt("asset_lic_filter").selected_text(if self.license.is_empty() { "any" } else { self.license.as_str() }).width(90.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.license, String::new(), "any");
                    for l in asset_lib::LICENSES {
                        ui.selectable_value(&mut self.license, l.to_string(), l);
                    }
                });
            });
        });
        // the right: the preview and the details
        egui::Panel::right("assets_detail").default_size(300.0).show(ui, |ui| {
            let Some(i) = self.selected.filter(|i| *i < self.lib.len()) else {
                ui.label(&self.status);
                return;
            };
            // the preview: the one made, else the thumbnail
            let path = self.lib[i].path.clone();
            if self.preview.as_ref().is_none_or(|(p, _)| p != &path) {
                self.preview = None;
                let ready = self.tracing.as_ref().and_then(|t| {
                    let g = t.lock().unwrap();
                    (g.0 == path).then(|| g.1.clone()).flatten()
                });
                if let Some(px) = ready {
                    let img = egui::ColorImage::from_rgba_unmultiplied([PREVIEW, PREVIEW], &px);
                    self.preview = Some((path.clone(), ui.ctx().load_texture("asset_preview", img, egui::TextureOptions::LINEAR)));
                } else if self.tracing.as_ref().is_none_or(|t| t.lock().unwrap().0 != path) {
                    let slot = Arc::new(Mutex::new((path.clone(), None)));
                    self.tracing = Some(slot.clone());
                    let (u, up) = (self.lib[i].unit.clone(), self.lib[i].up_axis.clone());
                    let ctx = ui.ctx().clone();
                    let p2 = path.clone();
                    std::thread::spawn(move || {
                        let px = trace_preview(&p2, &u, &up).unwrap_or_default();
                        slot.lock().unwrap().1 = Some(px);
                        ctx.request_repaint();
                    });
                } else {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                }
            }
            let side = ui.available_width().min(280.0);
            if let Some((_, t)) = &self.preview {
                ui.image((t.id(), egui::vec2(side, side)));
            } else if let Some(t) = self.thumb(ui.ctx(), &path) {
                ui.image((t.id(), egui::vec2(side, side)));
                ui.weak("Preview being made…");
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                let a = &mut self.lib[i];
                ui.heading(&a.name);
                ui.weak(a.path.display().to_string());
                let mut ch = false;
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ch |= ui.text_edit_singleline(&mut a.name).changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Unit");
                    egui::ComboBox::from_id_salt("unit").selected_text(a.unit.clone()).width(60.0).show_ui(ui, |ui| {
                        for u in ["mm", "cm", "m", "in", "ft"] {
                            ch |= ui.selectable_value(&mut a.unit, u.to_string(), u).changed();
                        }
                    });
                    ui.label("Up");
                    for ax in ["Y", "Z"] {
                        ch |= ui.selectable_value(&mut a.up_axis, ax.to_string(), ax).changed();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Goes on");
                    egui::ComboBox::from_id_salt("placement").selected_text(a.placement.clone()).width(90.0).show_ui(ui, |ui| {
                        for p in asset_lib::PLACEMENTS {
                            ch |= ui.selectable_value(&mut a.placement, p.to_string(), p).changed();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("License");
                    egui::ComboBox::from_id_salt("license").selected_text(a.license.clone()).width(90.0).show_ui(ui, |ui| {
                        for l in asset_lib::LICENSES {
                            ch |= ui.selectable_value(&mut a.license, l.to_string(), l).changed();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Author");
                    ch |= ui.add(egui::TextEdit::singleline(&mut a.author).desired_width(160.0)).changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Tags");
                    if ui.add(egui::TextEdit::singleline(&mut self.tags_text).desired_width(180.0)).changed() {
                        a.tags = self.tags_text.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
                        ch = true;
                    }
                });
                ch |= ui.add(egui::TextEdit::multiline(&mut a.description).desired_rows(2).desired_width(f32::INFINITY).hint_text("description")).changed();
                if a.measured {
                    ui.label(format!("{}   {} triangles   {}", a.size_text(), asset_lib::count_text(a.triangles), if a.textured { "textured" } else { "plain colours" }));
                    if a.stale() {
                        ui.colored_label(egui::Color32::from_rgb(230, 160, 60), "The file changed since it was measured");
                    }
                } else {
                    ui.label("Not measured");
                }
                let (m, s, p) = ui
                    .horizontal(|ui| {
                        let m = ui.button("Measure").clicked();
                        let s = ui.add_enabled(self.changed || ch, egui::Button::new("Save")).clicked();
                        let p = ui.button("Add to the Model").clicked();
                        (m, s, p)
                    })
                    .inner;
                if ch {
                    self.changed = true;
                }
                if m {
                    self.status = match a.measure() {
                        Ok(()) => {
                            self.changed = true;
                            format!("{}: {}, {} triangles", a.name, a.size_text(), a.triangles)
                        }
                        Err(e) => e,
                    };
                }
                if s {
                    self.status = match a.save() {
                        Ok(()) => {
                            self.changed = false;
                            format!("Saved {}", a.name)
                        }
                        Err(e) => e,
                    };
                }
                if p {
                    out = Some(Do::Place(Box::new(a.clone())));
                }
                ui.label(&self.status);
            });
        });
        // the middle: the assets that pass the filters
        egui::CentralPanel::default().show(ui, |ui| {
            let shown = self.shown();
            ui.weak(format!("{} of {} assets", shown.len(), self.lib.len()));
            let mut pick = None;
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                if self.list_view {
                    for &i in &shown {
                        let a = &self.lib[i];
                        let text = format!("{:<30} {:<28} {:>22} {:>8}  {}", a.name, a.category, a.size_text(), asset_lib::count_text(a.triangles), a.license);
                        if ui.selectable_label(self.selected == Some(i), egui::RichText::new(text).monospace()).clicked() {
                            pick = Some(i);
                        }
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for &i in &shown {
                            let (path, name) = (self.lib[i].path.clone(), self.lib[i].name.clone());
                            let tex = self.thumb(ui.ctx(), &path);
                            let on = self.selected == Some(i);
                            ui.allocate_ui(egui::vec2(104.0, 128.0), |ui| {
                                ui.set_min_size(egui::vec2(104.0, 128.0));
                                ui.vertical_centered(|ui| {
                                    let r = match tex {
                                        Some(t) => ui.add(egui::Button::image(egui::Image::new((t.id(), egui::vec2(96.0, 96.0)))).selected(on)),
                                        None => ui.add_sized([96.0, 96.0], egui::Button::new("no image").selected(on)),
                                    };
                                    if r.clicked() {
                                        pick = Some(i);
                                    }
                                    ui.add(egui::Label::new(egui::RichText::new(name).small()).truncate());
                                });
                            });
                        }
                    });
                }
            });
            if let Some(i) = pick {
                self.selected = Some(i);
                self.changed = false;
                self.tags_text = self.lib[i].tags.join(", ");
            }
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mesh_file_gets_a_preview_picture() {
        let d = std::env::temp_dir().join(format!("se-prev-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("box.obj");
        std::fs::write(&f, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\nf 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 4 8 5 1\n").unwrap();
        let px = trace_preview(&f, "m", "Y").expect("a preview");
        assert_eq!(px.len(), PREVIEW * PREVIEW * 4);
        // not all one colour: the box, the ground and the sky are there
        let first = &px[0..3];
        assert!(px.chunks_exact(4).any(|p| p[0..3] != *first));
        assert!(trace_preview(&d.join("nothing.obj"), "m", "Y").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
