//! sumi-e's window (`fMain`): the tabs, the Models tab first (`fModels`): the design's Model in 3D, drawn with
//! the suite's shared view (`sumi_render`: the renderer, `view` for the frame) and moved as Gambas sumi-e moves
//! it (`nav`: `MouseNav` and `glCamera`, its own, not sumi-designer's).
//!
//! The Assets placed in the Model (`3DAsset`) are drawn with `sumi_geom::asset3d`: mesh Assets from their files
//! (`AssetMesh`), found where `Asset.FindSource` looks, a magenta box for a file that isn't there.
//!
//! Not yet: tools and selection (the shared CAD core comes out of sumi-app next), textures, and the other tabs.

use std::path::{Path, PathBuf};

use glam::{DMat4, DVec3};
use se_core::Design;
use sumi_render::camera::Orbit;
use crate::nav::{self, MouseNav};
use sumi_render::render::{GpuVertex, Mode, Renderer};
use sumi_render::view;

/// `fMain`'s tabs, in its order. Only Models works yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Models,
    Scenes,
    Textures,
    Materials,
    Assets,
    Renders,
    Sounds,
    Sprites,
}

const TABS: [(Tab, &str); 8] = [
    (Tab::Models, "Models"),
    (Tab::Scenes, "Scenes"),
    (Tab::Textures, "Textures"),
    (Tab::Materials, "Materials"),
    (Tab::Assets, "Assets"),
    (Tab::Renders, "Renders"),
    (Tab::Sounds, "Sounds"),
    (Tab::Sprites, "Sprites"),
];

const MODES: [(Mode, &str); 5] = [
    (Mode::Shaded, "Shaded"),
    (Mode::Shadows, "Shadows"),
    (Mode::Hidden, "Hidden lines"),
    (Mode::Wireframe, "Wireframe"),
    (Mode::XRay, "X-ray"),
];

/// A view mode by its name on the command line.
pub fn mode_named(s: &str) -> Option<Mode> {
    Some(match s {
        "shaded" => Mode::Shaded,
        "shadows" => Mode::Shadows,
        "hidden" => Mode::Hidden,
        "wireframe" => Mode::Wireframe,
        "xray" => Mode::XRay,
        _ => return None,
    })
}

pub struct App {
    pub tab: Tab,
    pub mode: Mode,
    /// Save the first frame of the view there and quit (`--shot`).
    pub shot: Option<PathBuf>,
    path: Option<PathBuf>,
    design: Option<Design>,
    items: Vec<sumi_geom::Item>,
    /// The box of what is 3D.
    bounds: Option<(DVec3, DVec3)>,
    /// Entities the view doesn't draw yet, by kind.
    not_drawn: Vec<(String, usize)>,
    /// Mesh Assets whose file wasn't read (drawn as a box), and why.
    missing: Vec<(String, String)>,
    orbit: Orbit,
    mouse: MouseNav,
    renderer: Option<Renderer>,
    scene_dirty: bool,
    needs_fit: bool,
    rect: egui::Rect,
    vp: DMat4,
    status: String,
    frames: u32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let renderer = cc.wgpu_render_state.as_ref().map(|rs| Renderer::new(&rs.device));
        App {
            tab: Tab::Models,
            mode: Mode::Shaded,
            shot: None,
            path: None,
            design: None,
            items: Vec::new(),
            bounds: None,
            not_drawn: Vec::new(),
            missing: Vec::new(),
            orbit: gl_camera(),
            mouse: MouseNav::default(),
            renderer,
            scene_dirty: true,
            needs_fit: true,
            rect: egui::Rect::NOTHING,
            vp: DMat4::IDENTITY,
            status: String::new(),
            frames: 0,
        }
    }

    /// The materials library: sumi-e's (`Config.Root/materials.json`) if there, else the factory one.
    fn library() -> sumi_file::library::Library {
        let file = config_dir().map(|d| d.join("materials.json"));
        sumi_file::library::load(file.as_deref())
    }

    pub fn open(&mut self, path: &Path) {
        let t0 = std::time::Instant::now();
        match Design::load(path, &Self::library()) {
            Ok(d) => {
                self.path = Some(path.to_path_buf());
                self.design = Some(d);
                self.build();
                self.needs_fit = true;
                self.status = format!("{} read in {:.2} s", path.display(), t0.elapsed().as_secs_f64());
            }
            Err(e) => self.status = format!("{}: {e}", path.display()),
        }
    }

    fn save_as(&mut self, path: &Path) {
        let Some(d) = &self.design else { return };
        match d.save(path) {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.status = format!("Saved {}", path.display());
            }
            Err(e) => self.status = format!("{}: {e}", path.display()),
        }
    }

    /// The Model's shapes (`clsEntities.BuildGeometry`).
    fn build(&mut self) {
        self.items.clear();
        self.not_drawn.clear();
        let Some(d) = &self.design else { return };
        let p = &d.project;
        let Some(m) = p.model() else { return };
        // Config.AssetFolders: the user's library
        let folders = config_dir().map(|d| vec![d.join("assets")]).unwrap_or_default();
        let dir = self.path.as_deref().and_then(Path::parent);
        let mut assets = sumi_geom::asset3d::Assets::new(dir, folders);
        self.items = sumi_geom::asset3d::build_model(p, &m.entities, &mut assets);
        self.missing = assets.missing;
        for (name, why) in &self.missing {
            eprintln!("Asset {name}: {why}");
        }
        let drawn: std::collections::HashSet<usize> = self.items.iter().map(|i| i.entity).collect();
        for (i, e) in m.entities.iter().enumerate() {
            if e.visible && !drawn.contains(&i) {
                match self.not_drawn.iter_mut().find(|(g, _)| *g == e.entity) {
                    Some((_, n)) => *n += 1,
                    None => self.not_drawn.push((e.entity.clone(), 1)),
                }
            }
        }
        self.bounds = self.items.iter().filter(|i| !i.is_2d).fold(None, |b, i| match b {
            None => Some((i.lo, i.hi)),
            Some((lo, hi)) => Some((lo.min(i.lo), hi.max(i.hi))),
        });
        self.scene_dirty = true;
    }

    fn aspect(&self) -> f64 {
        if self.rect.is_positive() {
            (self.rect.width() / self.rect.height()) as f64
        } else {
            1.5
        }
    }

    fn extent(&self) -> f64 {
        self.bounds.map(|(lo, hi)| (hi - lo).length()).unwrap_or(50.0)
    }

    fn view_proj(&self) -> DMat4 {
        self.orbit.proj(self.aspect(), self.extent()) * self.orbit.view()
    }

    fn upload(&mut self, rs: &egui_wgpu::RenderState) {
        if !self.scene_dirty {
            return;
        }
        let Some(r) = &mut self.renderer else { return };
        let (mut tris, mut lines, mut glass) = (Vec::new(), Vec::new(), Vec::new());
        for it in self.items.iter().filter(|i| !i.is_2d) {
            for v in &it.geo.tris {
                if v.color[3] < 0.999 {
                    glass.push(GpuVertex::from(v));
                } else {
                    tris.push(GpuVertex::from(v));
                }
            }
            lines.extend(it.geo.lines.iter().map(GpuVertex::from));
        }
        r.scene.upload(&rs.device, &tris, &lines);
        r.glass.upload(&rs.device, &glass, &[]);
        r.ghost.upload(&rs.device, &[], &[]);
        r.selected.upload(&rs.device, &[], &[]);
        r.hovered.upload(&rs.device, &[], &[]);
        let (lo, hi) = self.bounds.unwrap_or((DVec3::splat(-10.0), DVec3::splat(10.0)));
        let (dots, axes) = view::helpers(lo, hi);
        r.helpers.upload(&rs.device, &dots, &axes);
        r.shadow_dirty = true;
        r.fresh = true;
        self.scene_dirty = false;
    }

    /// The Models tab: the 3D view.
    fn models_tab(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        self.rect = rect;
        if self.design.is_none() {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "File > Open a sumi-e project (.sumi-proj)",
                egui::FontId::proportional(18.0),
                egui::Color32::GRAY,
            );
            return;
        }
        if self.needs_fit && rect.is_positive() {
            if let Some((lo, hi)) = self.bounds {
                let aspect = self.aspect();
                fit_bounds(&mut self.orbit, lo, hi, aspect);
            }
            self.needs_fit = false;
        }
        self.vp = self.view_proj();
        // the camera's movement, Gambas sumi-e's (nav): the tool is the selection and nothing is hovered yet
        if ui.input(|i| i.key_pressed(egui::Key::F5)) {
            self.mouse.orbit = !self.mouse.orbit;
        }
        let moved = self.mouse.frame(&mut self.orbit, ui, &resp, true, false) | nav::wheel(&mut self.orbit, ui, &resp);
        if moved {
            self.vp = self.view_proj();
            ui.ctx().request_repaint();
        }
        let Some(rs) = frame.wgpu_render_state() else { return };
        self.upload(rs);
        let ppp = ui.ctx().pixels_per_point();
        let size = [(rect.width() * ppp).round() as u32, (rect.height() * ppp).round() as u32];
        let f = view::Frame {
            vp: self.vp,
            proj: self.orbit.proj(self.aspect(), self.extent()),
            mode: self.mode,
            plan: false,
            eye: self.orbit.eye(),
            walking: false,
            distance: self.orbit.distance,
            clip: (-1e9, 1e9),
            bounds: self.bounds,
            ghost_opacity: 0.25,
        };
        let u = f.uniforms();
        let Some(r) = &mut self.renderer else { return };
        r.ao = f.ao();
        r.draw(rs, self.mode, size, f.background(), u, true);
        if let Some(tex) = r.texture {
            ui.painter().image(
                tex,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        // --shot: a few frames for the view to settle, then its image and out
        if let Some(path) = self.shot.clone() {
            self.frames += 1;
            ui.ctx().request_repaint();
            if self.frames >= 5 {
                if let Some((w, h, px)) = r.read_image(rs) {
                    if let Err(e) = save_png(&path, w, h, &px) {
                        eprintln!("{}: {e}", path.display());
                    }
                }
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("Open…").clicked() {
                    ui.close();
                    if let Some(f) = rfd::FileDialog::new().add_filter("sumi-e", &["sumi-proj"]).pick_file() {
                        self.open(&f);
                    }
                }
                let can_save = self.design.is_some();
                if ui.add_enabled(can_save && self.path.is_some(), egui::Button::new("Save")).clicked() {
                    ui.close();
                    if let Some(p) = self.path.clone() {
                        self.save_as(&p);
                    }
                }
                if ui.add_enabled(can_save, egui::Button::new("Save as…")).clicked() {
                    ui.close();
                    if let Some(f) = rfd::FileDialog::new().add_filter("sumi-e", &["sumi-proj"]).save_file() {
                        self.save_as(&f);
                    }
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("View", |ui| {
                for (m, name) in MODES {
                    if ui.radio(self.mode == m, name).clicked() {
                        self.mode = m;
                        ui.close();
                    }
                }
                ui.separator();
                if ui.checkbox(&mut self.mouse.orbit, "Orbit mode (F5)").clicked() {
                    ui.close();
                }
                if ui.button("Zoom to all").clicked() {
                    self.needs_fit = true;
                    ui.close();
                }
            });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (t, name) in TABS {
                    let on = t == Tab::Models;
                    let b = ui.add_enabled(on, egui::Button::selectable(self.tab == t, name));
                    if b.clicked() {
                        self.tab = t;
                    }
                }
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                if !self.missing.is_empty() {
                    ui.separator();
                    let names: Vec<&str> = self.missing.iter().map(|(n, _)| n.as_str()).collect();
                    ui.label(format!("Asset files not found: {}", names.join(", ")))
                        .on_hover_text(self.missing.iter().map(|(n, w)| format!("{n}: {w}")).collect::<Vec<_>>().join("\n"));
                }
                if !self.not_drawn.is_empty() {
                    let s: Vec<String> = self.not_drawn.iter().map(|(g, n)| format!("{n} {g}")).collect();
                    ui.separator();
                    ui.label(format!("Not drawn yet: {}", s.join(", ")));
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Models => self.models_tab(ui, frame),
            _ => {}
        });
    }
}

/// The Models tab's camera as `glCamera._new` leaves it: yaw 45, pitch 20 degrees, 45 degrees of field.
fn gl_camera() -> Orbit {
    Orbit { target: DVec3::ZERO, yaw: 45f64.to_radians(), pitch: 20f64.to_radians(), distance: 100.0, fov: 45f64.to_radians() }
}

/// `glCamera.FitBounds` (perspective): the box in view, the direction kept; a tall view fits its width.
fn fit_bounds(cam: &mut Orbit, lo: DVec3, hi: DVec3, aspect: f64) {
    cam.target = (lo + hi) / 2.0;
    let r = (hi - lo).length() / 2.0;
    let r = if r <= 0.0 { 1.0 } else { r };
    let mut half = cam.fov / 2.0;
    if aspect < 1.0 {
        half = (half.tan() * aspect).atan();
    }
    cam.distance = (r / half.sin() * 1.05).max(0.01);
}

/// sumi-e's settings folder (`Config.Root`): `~/.config/sumi-e` on Linux.
pub fn config_dir() -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("sumi-e"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/sumi-e"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|c| c.join("sumi-e"))
    }
}

fn save_png(path: &Path, w: u32, h: u32, px: &[u8]) -> Result<(), String> {
    let img = image::RgbaImage::from_raw(w, h, px.to_vec()).ok_or("bad image size")?;
    img.save(path).map_err(|e| e.to_string())
}
