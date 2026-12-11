//! The Renders tab (`fRenders`): a still image of a scene of the Scenes tab, ray traced (`crate::tracer`) from the view
//! there or from a saved camera. Render refines the picture sample by sample, Stop keeps what there is, Save image
//! writes it at the chosen size.
//!
//! Not yet: the animation (timeline, record), render of all the cameras in one go, the full screen window that walks.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use glam::Vec3;
use se_core::scene::rgb;

use super::scenes_tab::to_orbit;
use super::*;
use sumi_geom::Item;
use crate::path::{self, View};
use crate::tracer::{self, Camera, Tri};

/// `cmbDetail`
const DETAILS: [&str; 5] = ["Wireframe", "Color", "Material", "Texture", "Ray traced"];
const DETAIL_RAY: usize = 4;
const PATHS: [&str; 2] = ["Through the saved cameras", "Turntable around the view"];
const FPS: [f32; 3] = [12.0, 24.0, 30.0];
const SIZES: [(&str, usize, usize); 4] = [("640 x 360", 640, 360), ("1280 x 720", 1280, 720), ("1920 x 1080", 1920, 1080), ("1024 x 1024", 1024, 1024)];
/// Samples of each image of a sequence.
const SEQ_SAMPLES: u32 = 48;

/// What a sequence is of.
#[derive(Clone, Copy)]
pub enum Seq {
    /// One image of each saved camera.
    Cameras,
    /// This many frames through the saved cameras.
    Path(usize),
    /// This many frames of one turn around the view's target.
    Turntable(usize),
}

fn view_of(o: &sumi_render::camera::Orbit) -> View {
    let e = o.eye();
    View { eye: Vec3::new(e.x as f32, e.y as f32, e.z as f32), target: Vec3::new(o.target.x as f32, o.target.y as f32, o.target.z as f32), fov: o.fov as f32 }
}

struct Shared {
    accum: Mutex<Vec<f32>>,
    samples: AtomicU32,
    stop: AtomicBool,
}

struct Job {
    shared: Arc<Shared>,
    target: u32,
    w: usize,
    h: usize,
}

pub struct RendersState {
    /// 0 = the view of the Scenes tab; k = the scene's k-th saved camera.
    pub camera: usize,
    pub size: usize,
    job: Option<Job>,
    pub detail: usize,
    pub samples: u32,
    pub denoise: bool,
    pub path: usize,
    pub path_seconds: u32,
    pub fps: usize,
    /// The size in pixels of the live view (the resolution that fits the window).
    pub view_px: [usize; 2],
    batch: Option<(Arc<AtomicU32>, usize)>,
    texture: Option<egui::TextureHandle>,
    shown: u32,
    pub status: String,
}

impl Default for RendersState {
    fn default() -> Self {
        // real time first, as in the Gambas program: ray tracing is asked for
        RendersState { camera: 0, size: 0, job: None, detail: 3, samples: 64, denoise: true, path: 0, path_seconds: 5, fps: 1, view_px: [1280, 720], batch: None, texture: None, shown: 0, status: String::new() }
    }
}

fn v3(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0], p[1], p[2])
}

/// The scene's triangles for the tracer: each with its colour (the textures' maps aren't used), glass left out.
fn triangles(items: &[Item]) -> Vec<Tri> {
    let mut out = Vec::new();
    for it in items.iter().filter(|i| !i.is_2d) {
        for t in it.geo.tris.chunks_exact(3) {
            if t[0].color[3] < 0.3 {
                continue;
            }
            out.push(Tri {
                p: [v3(t[0].pos), v3(t[1].pos), v3(t[2].pos)],
                n: [v3(t[0].normal), v3(t[1].normal), v3(t[2].normal)],
                color: Vec3::new(t[0].color[0], t[0].color[1], t[0].color[2]),
                emissive: Vec3::ZERO,
                metal: 0.0,
                rough: 0.9,
            });
        }
    }
    out
}

impl App {
    pub(super) fn renders_tab(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if self.design.is_none() {
            ui.label("File > Open a sumi-e project (.sumi-proj)");
            return;
        }
        let n_scenes = self.design.as_ref().map_or(0, |d| d.scenes.scenes.len());
        if n_scenes == 0 {
            ui.label("This design has no scenes: add one in the Scenes tab");
            return;
        }
        self.scenes.scene = self.scenes.scene.min(n_scenes - 1);
        let r = &mut self.renders;
        let (cams, scenes): (Vec<String>, Vec<String>) = {
            let d = self.design.as_ref().unwrap();
            (d.scenes.scenes[self.scenes.scene].cameras.iter().map(|c| c.name.clone()).collect(), d.scenes.scenes.iter().map(|s| s.name.clone()).collect())
        };
        let ray = r.detail == DETAIL_RAY;
        // the live view shows the scene in the detail chosen; only the ray traced one is made by Render
        self.scenes.mode_override = Some(match r.detail {
            0 => Mode::Wireframe,
            1 => Mode::Hidden,
            2 => Mode::Textured,
            _ => Mode::Shadows,
        });
        let running = r.job.as_ref().is_some_and(|j| j.shared.samples.load(Ordering::Relaxed) < j.target && !j.shared.stop.load(Ordering::Relaxed));
        let busy = r.batch.as_ref().is_some_and(|(d, t)| (d.load(Ordering::Relaxed) as usize) < *t);
        let (mut render, mut stop, mut save) = (false, false, false);
        let mut seq = None;
        egui::Panel::right("renders_right").default_size(260.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.group(|ui| {
                    ui.label(egui::RichText::new("Scene").strong());
                    egui::ComboBox::from_id_salt("render_scene").selected_text(scenes[self.scenes.scene].clone()).width(220.0).show_ui(ui, |ui| {
                        for (i, n) in scenes.iter().enumerate() {
                            ui.selectable_value(&mut self.scenes.scene, i, n);
                        }
                    });
                });
                ui.group(|ui| {
                    ui.label(egui::RichText::new("Camera").strong());
                    egui::ComboBox::from_id_salt("render_cam").selected_text(if r.camera == 0 { "The view of Scenes".to_string() } else { cams.get(r.camera - 1).cloned().unwrap_or_default() }).width(220.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut r.camera, 0, "The view of Scenes");
                        for (i, c) in cams.iter().enumerate() {
                            ui.selectable_value(&mut r.camera, i + 1, c);
                        }
                    });
                });
                ui.group(|ui| {
                    ui.label(egui::RichText::new("Mode").strong());
                    ui.label("Still image");
                });
                ui.group(|ui| {
                    ui.label(egui::RichText::new("Detail").strong());
                    egui::ComboBox::from_id_salt("render_detail").selected_text(DETAILS[r.detail.min(4)]).width(220.0).show_ui(ui, |ui| {
                        for (i, n) in DETAILS.iter().enumerate() {
                            ui.selectable_value(&mut r.detail, i, *n);
                        }
                    });
                    ui.add_enabled_ui(ray, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Samples").on_hover_text("Samples per pixel: more is cleaner and slower");
                            ui.add(egui::DragValue::new(&mut r.samples).range(1..=2048));
                        });
                        ui.checkbox(&mut r.denoise, "Denoise").on_hover_text("Clean the noise of the render, keeping textures and edges");
                    });
                });
                ui.group(|ui| {
                    ui.label(egui::RichText::new("Resolution").strong());
                    egui::ComboBox::from_id_salt("render_size").selected_text(if r.size == 0 { "Fit the window" } else { SIZES[(r.size - 1).min(3)].0 }).width(220.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut r.size, 0, "Fit the window");
                        for (i, s) in SIZES.iter().enumerate() {
                            ui.selectable_value(&mut r.size, i + 1, s.0);
                        }
                    });
                });
                ui.group(|ui| {
                    ui.label(egui::RichText::new("Camera path").strong());
                    egui::ComboBox::from_id_salt("render_path").selected_text(PATHS[r.path.min(1)]).width(220.0).show_ui(ui, |ui| {
                        for (i, n) in PATHS.iter().enumerate() {
                            ui.selectable_value(&mut r.path, i, *n);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Seconds");
                        ui.add(egui::DragValue::new(&mut r.path_seconds).range(1..=600));
                        egui::ComboBox::from_id_salt("render_fps").selected_text(format!("{} fps", FPS[r.fps.min(2)])).width(70.0).show_ui(ui, |ui| {
                            for (i, f) in FPS.iter().enumerate() {
                                ui.selectable_value(&mut r.fps, i, format!("{f} fps"));
                            }
                        });
                    });
                    if ui.add_enabled(!busy, egui::Button::new("Render path…")).clicked() {
                        let n = (r.path_seconds as f32 * FPS[r.fps.min(2)]) as usize;
                        seq = Some(if r.path == 0 { Seq::Path(n) } else { Seq::Turntable(n) });
                    }
                });
            });
        });
        egui::Panel::bottom("renders_bottom").show(ui, |ui| {
            ui.horizontal(|ui| {
                let (have, target) = r.job.as_ref().map_or((0, 1), |j| (j.shared.samples.load(Ordering::Relaxed), j.target));
                ui.add(egui::ProgressBar::new(have as f32 / target.max(1) as f32).desired_width(240.0));
                if let Some((d, t)) = &r.batch {
                    ui.label(format!("{} / {t} images", d.load(Ordering::Relaxed)));
                } else if r.job.is_some() {
                    ui.label(format!("{have} / {target} samples"));
                }
                render = ui.add_enabled(ray && !running, egui::Button::new("Render")).clicked();
                stop = ui.add_enabled(running, egui::Button::new("Stop")).clicked();
                save = ui.add_enabled(r.job.is_some(), egui::Button::new("Save image…")).clicked();
                if ui.add_enabled(!busy, egui::Button::new("Render all cameras…")).on_hover_text("Render every saved camera of the scene, one after another, each into a PNG in a folder").clicked() {
                    seq = Some(Seq::Cameras);
                }
                ui.label(&r.status);
            });
        });
        if let Some(q) = seq {
            self.start_render(Some(q));
        }
        let r = &mut self.renders;
        if stop {
            if let Some(j) = &r.job {
                j.shared.stop.store(true, Ordering::Relaxed);
            }
        }
        if self.auto_render && r.job.is_none() {
            r.detail = DETAIL_RAY;
            self.start_render(None);
            // not started (a 360 photo still being read): again in a moment
            if self.renders.job.is_some() {
                self.auto_render = false;
                self.waiting = true;
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        let r = &mut self.renders;
        if self.waiting {
            let have = r.job.as_ref().map_or(0, |j| j.shared.samples.load(Ordering::Relaxed));
            if have < 6 {
                self.frames = 0;
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            } else {
                self.waiting = false;
            }
        }
        if render {
            self.start_render(None);
        }
        if save {
            self.save_render();
        }
        if busy || running {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        // the middle: the traced picture while it is the ray traced detail with a render, else the live view
        let r = &mut self.renders;
        if ray && r.job.is_some() {
            self.window_shot(ui.ctx());
            let r = &mut self.renders;
            let j = r.job.as_ref().unwrap();
            let s = j.shared.samples.load(Ordering::Relaxed);
            if s != r.shown || r.texture.is_none() {
                let mut px = tracer::to_rgba(&j.shared.accum.lock().unwrap(), s);
                if r.denoise {
                    tracer::denoise(&mut px, j.w, j.h);
                }
                let img = egui::ColorImage::from_rgba_unmultiplied([j.w, j.h], &px);
                r.texture = Some(ui.ctx().load_texture("render", img, egui::TextureOptions::LINEAR));
                r.shown = s;
            }
            if let Some(t) = &r.texture {
                let avail = ui.available_size();
                let sz = t.size_vec2();
                let k = (avail.x / sz.x).min(avail.y / sz.y).min(1.0).max(0.05);
                ui.centered_and_justified(|ui| ui.image((t.id(), sz * k)));
            }
        } else {
            self.prepare_scene();
            self.scene_view(ui, frame.wgpu_render_state());
            let ppp = ui.ctx().pixels_per_point();
            self.renders.view_px = [(self.rect.width() * ppp) as usize, (self.rect.height() * ppp) as usize];
        }
    }

    fn start_render(&mut self, seq: Option<Seq>) {
        if let Some(j) = &self.renders.job {
            j.shared.stop.store(true, Ordering::Relaxed);
        }
        // the scene's items and view, as the Scenes tab builds them
        self.prepare_scene();
        let Some(d) = &self.design else { return };
        let sc = &d.scenes.scenes[self.scenes.scene];
        let env = d.scenes.environments.iter().find(|e| e.id == sc.environment).cloned().unwrap_or_default();
        let orbit = if self.renders.camera == 0 { self.scenes.orbit } else { sc.cameras.get(self.renders.camera - 1).map(|c| to_orbit(&c.view)) };
        let Some(orbit) = orbit.or(self.scenes.orbit) else { return };
        let tris = triangles(&self.items);
        if tris.is_empty() {
            self.renders.status = "Nothing to render: the scene has no Models placed".into();
            return;
        }
        let sun = sc.sun_direction();
        let sun_light = sc.lights.iter().find(|l| l.kind == se_core::scene::LightKind::Sun && l.shines());
        let zenith = Vec3::from(env.backdrop(sun));
        // a 360 degree photo behind it, once it is read (the live view reads it)
        let photo = if env.kind == 2 {
            match super::scenes_tab::environment_of(&env, sun, &self.scenes.photos, &egui::Context::default()) {
                Some(e) => match e.photo {
                    Some((px, w, h, _)) => Some(std::sync::Arc::new(tracer::Photo { px, w, h, turn: e.turn, span: e.span, aspect: e.aspect, horizon: e.horizon, exposure: e.exposure, linear: e.linear })),
                    None => None,
                },
                None => {
                    self.renders.status = "The 360 photo is still being read: try again in a moment".into();
                    return;
                }
            }
        } else {
            None
        };
        let l = tracer::Light {
            photo,
            sun_dir: sun.map(|s| Vec3::new(s[0] as f32, s[1] as f32, s[2] as f32)),
            sun_color: sun_light.map_or(Vec3::ZERO, |l| Vec3::from(rgb(l.color)) * (l.intensity as f32 * 2.6)),
            sky_zenith: zenith,
            sky_horizon: zenith.lerp(Vec3::ONE, 0.45),
            sky_power: (env.ambient as f32 * 2.0).clamp(0.0, 2.0),
        };
        let eye = orbit.eye();
        let cam = Camera { eye: Vec3::new(eye.x as f32, eye.y as f32, eye.z as f32), target: Vec3::new(orbit.target.x as f32, orbit.target.y as f32, orbit.target.z as f32), fov: orbit.fov as f32 };
        let (w, h) = if self.renders.size == 0 {
            let [vw, vh] = self.renders.view_px;
            (vw.clamp(64, 4096), vh.clamp(64, 4096))
        } else {
            let (_, w, h) = SIZES[(self.renders.size - 1).min(3)];
            (w, h)
        };
        let target = self.renders.samples.max(1);
        let mut scene = tracer::Scene::new(tris);
        // the lamps: the omni lights that are on, at night most of the light
        scene.lamps = sc
            .lights
            .iter()
            .filter(|l| l.kind == se_core::scene::LightKind::Omni && l.shines())
            .map(|l| tracer::Lamp { pos: Vec3::new(l.position[0] as f32, l.position[1] as f32, l.position[2] as f32), color: Vec3::from(rgb(l.color)) * (l.intensity as f32 * 12.0), shadow: l.shadow && sc.shadows })
            .collect();
        let scene = Arc::new(scene);
        if let Some(seq) = seq {
            let saved: Vec<View> = sc.cameras.iter().map(|c| view_of(&to_orbit(&c.view))).collect();
            let here = view_of(&orbit);
            let (views, name) = match seq {
                Seq::Cameras => (saved.clone(), "camera"),
                Seq::Path(n) => (path::through(&if saved.is_empty() { vec![here] } else { saved.clone() }, n), "path"),
                Seq::Turntable(n) => (path::turntable(here, n), "turntable"),
            };
            if views.is_empty() {
                self.renders.status = "This scene has no saved cameras".into();
                return;
            }
            let Some(dir) = rfd::FileDialog::new().set_title("Folder for the images").pick_folder() else { return };
            let done = Arc::new(AtomicU32::new(0));
            let total = views.len();
            let (d2, name) = (done.clone(), name.to_string());
            std::thread::spawn(move || {
                for (k, v) in views.iter().enumerate() {
                    let cam = Camera { eye: v.eye, target: v.target, fov: v.fov };
                    let mut sum = vec![0.0f32; w * h * 3];
                    for pass in 1..=SEQ_SAMPLES {
                        for (x, y) in sum.iter_mut().zip(scene.pass(&cam, &l, w, h, pass)) {
                            *x += y;
                        }
                    }
                    let _ = save_png(&dir.join(format!("{name} {:04}.png", k + 1)), w as u32, h as u32, &tracer::to_rgba(&sum, SEQ_SAMPLES));
                    d2.store(k as u32 + 1, Ordering::Relaxed);
                }
            });
            self.renders.batch = Some((done, total));
            self.renders.status = format!("Rendering {total} images, {SEQ_SAMPLES} samples each");
            return;
        }
        let shared = Arc::new(Shared { accum: Mutex::new(vec![0.0; w * h * 3]), samples: AtomicU32::new(0), stop: AtomicBool::new(false) });
        let sh = shared.clone();
        std::thread::spawn(move || {
            for pass in 1..=target {
                if sh.stop.load(Ordering::Relaxed) {
                    break;
                }
                let buf = scene.pass(&cam, &l, w, h, pass);
                {
                    let mut a = sh.accum.lock().unwrap();
                    for (x, y) in a.iter_mut().zip(buf) {
                        *x += y;
                    }
                }
                sh.samples.store(pass, Ordering::Relaxed);
            }
        });
        self.renders.job = Some(Job { shared, target, w, h });
        self.renders.texture = None;
        self.renders.status = format!("Tracing {} triangles", self.items.iter().map(|i| i.geo.tris.len() / 3).sum::<usize>());
    }

    fn save_render(&mut self) {
        let Some(j) = &self.renders.job else { return };
        let s = j.shared.samples.load(Ordering::Relaxed);
        if s == 0 {
            self.renders.status = "Nothing to save yet".into();
            return;
        }
        let mut px = tracer::to_rgba(&j.shared.accum.lock().unwrap(), s);
        let (w, h) = (j.w, j.h);
        if self.renders.denoise {
            tracer::denoise(&mut px, w, h);
        }
        let Some(f) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name("render.png").save_file() else { return };
        self.renders.status = match save_png(&f, w as u32, h as u32, &px) {
            Ok(()) => format!("Saved {} ({} samples)", f.display(), s),
            Err(e) => e,
        };
    }
}
