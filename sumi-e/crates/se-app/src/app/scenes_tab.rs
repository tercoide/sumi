//! The Scenes tab (`fScenes`): a scene puts Models of the design in one place (placements), lights it (a sun, omni
//! lights) and surrounds it with an environment (background, ground, fog). The view shows the placed Models with a
//! ground plane, the scene's sun and shadows, the environment's background and fog; the left panel edits the scene.
//!
//! Not yet: omni lights' glow, sky / 360 photo, weather, grass, water, fire, reflections, the section cut, camera
//! paths, billboards and sounds in the view (their data loads and saves).

use glam::{DMat4, DVec3};
use se_core::scene::{rgb, Light, LightKind, Orbit as SceneOrbit, Placement, SavedCamera, SunStudy};
use sumi_geom::{Geo, Item, Vertex};
use sumi_render::camera::Orbit;
use sumi_render::render::Mode;
use sumi_render::view;

use super::*;

/// The Scenes tab's own state.
#[derive(Default)]
pub struct ScenesState {
    /// The scene shown (index in the design's scenes).
    pub scene: usize,
    /// The id of the scene the view was built for: when it differs, or `dirty`, it is built again.
    pub built: Option<String>,
    pub dirty: bool,
    pub orbit: Option<Orbit>,
    pub camera_name: String,
    pub mouse: MouseNav,
    /// The Environment tab shows this environment around the scene, whatever the scene uses.
    pub env_override: Option<String>,
    pub was_moving: bool,
    /// What burns in the scene, and whether something moves (water, fire): then the view is drawn again as time passes.
    pub fires: Vec<sumi_render::render::Fire>,
    pub animated: bool,
    /// The scene's grass, and a number that changes with its mask
    pub grass: Option<sumi_render::render::Grass>,
    pub grass_id: u32,
    /// The 360 photos read (in a thread each) by their file
    pub photos: Photos,
    /// VR side by side: the view is two, one for each eye
    pub vr: bool,
    /// The Renders tab's detail: how the live view is drawn, instead of the scene's own shadows choice.
    pub mode_override: Option<Mode>,
}

pub(super) fn to_orbit(o: &SceneOrbit) -> Orbit {
    Orbit { target: DVec3::from_array(o.target), yaw: o.yaw.to_radians(), pitch: o.pitch.to_radians(), distance: o.distance, fov: o.fov.to_radians() }
}

fn from_orbit(o: &Orbit) -> SceneOrbit {
    SceneOrbit { target: o.target.to_array(), yaw: o.yaw.to_degrees(), pitch: o.pitch.to_degrees(), distance: o.distance, fov: o.fov.to_degrees() }
}

fn colour32(c: i64) -> egui::Color32 {
    let [r, g, b] = rgb(c);
    egui::Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

fn colour_int(c: egui::Color32) -> i64 {
    ((c.r() as i64) << 16) | ((c.g() as i64) << 8) | c.b() as i64
}

pub(super) fn colour_edit(ui: &mut egui::Ui, label: &str, c: &mut i64) -> bool {
    let mut col = colour32(*c);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        if ui.color_edit_button_srgba(&mut col).changed() {
            *c = colour_int(col);
            changed = true;
        }
    });
    changed
}

fn moved(it: &Item, m: &DMat4) -> Item {
    let mv = |v: &Vertex| {
        let p = m.transform_point3(DVec3::new(v.pos[0] as f64, v.pos[1] as f64, v.pos[2] as f64));
        let n = m.transform_vector3(DVec3::new(v.normal[0] as f64, v.normal[1] as f64, v.normal[2] as f64)).normalize_or_zero();
        Vertex { pos: [p.x as f32, p.y as f32, p.z as f32], normal: [n.x as f32, n.y as f32, n.z as f32], ..*v }
    };
    let geo = Geo { tris: it.geo.tris.iter().map(mv).collect(), lines: it.geo.lines.iter().map(mv).collect(), tex: it.geo.tex, own_tris: None };
    let (lo, hi) = geo.bounds().unwrap_or((it.lo, it.hi));
    Item { geo, lo, hi, ..it.clone() }
}

impl App {
    /// The scene's Models placed, and its ground, as the items the view draws (`SceneRenderer.Build`).
    pub(super) fn build_scene(&mut self) {
        self.items.clear();
        self.not_drawn.clear();
        self.marks_dirty = true;
        let Some(d) = &self.design else { return };
        let Some(sc) = d.scenes.scenes.get(self.scenes.scene) else { return };
        let p = &d.project;
        let mut folders = self.textures.places.assets.clone();
        if folders.is_empty() {
            folders.extend(config_dir().map(|d| d.join("assets")));
        }
        let dir = self.path.as_deref().and_then(Path::parent);
        let mut assets = sumi_geom::asset3d::Assets::new(dir, folders);
        let mut items: Vec<Item> = Vec::new();
        for pl in sc.placements.iter().filter(|pl| pl.visible) {
            let Some(model) = p.models.iter().find(|m| m.id == pl.model) else { continue };
            let built = sumi_geom::asset3d::build_model(p, &model.entities, &mut assets, &self.textures.ids);
            let m = pl.matrix();
            items.extend(built.iter().filter(|i| !i.is_2d).map(|i| moved(i, &m)));
        }
        if sc.section_on {
            for it in items.iter_mut() {
                clip_item(it, sc.section_axis.clamp(0, 2) as usize, sc.section_at as f32, sc.section_flip);
            }
        }
        self.missing = assets.missing;
        self.own_textures = assets.own;
        // the ground: a big square under it all, in the environment's colour
        let env_id = self.scenes.env_override.clone().unwrap_or_else(|| sc.environment.clone());
        let env = d.scenes.environments.iter().find(|e| e.id == env_id);
        let lo_hi = items.iter().fold(None, |b: Option<(DVec3, DVec3)>, i| Some(b.map_or((i.lo, i.hi), |(l, h)| (l.min(i.lo), h.max(i.hi)))));
        if let (Some(env), Some((lo, hi))) = (env, lo_hi) {
            if env.ground {
                let c = (lo + hi) / 2.0;
                let r = ((hi - lo).length() * 3.0).max(50.0);
                let y = sc.ground_height as f32;
                let [cr, cg, cb] = rgb(env.ground_color);
                let v = |x: f64, z: f64| Vertex { pos: [(c.x + x) as f32, y, (c.z + z) as f32], normal: [0.0, 1.0, 0.0], color: [cr, cg, cb, 1.0], tex: 0, uv: [0.0; 2] };
                // over a 360 photo the ground fades out around the Models' box (`groundFade`) so the photo's own shows
                let fade = if env.kind == 2 && !env.photo.is_empty() { env.ground_fade } else { 0.0 };
                let tris = if fade > 0.0 {
                    let xs = [-r, lo.x - c.x - fade, lo.x - c.x, hi.x - c.x, hi.x - c.x + fade, r];
                    let zs = [-r, lo.z - c.z - fade, lo.z - c.z, hi.z - c.z, hi.z - c.z + fade, r];
                    // 1 inside the box (the two middle lines), 0 at its fade distance and beyond
                    let al = |k: usize| -> f32 { if k == 2 || k == 3 { 1.0 } else { 0.0 } };
                    let mut t = Vec::new();
                    for i in 0..5 {
                        for j in 0..5 {
                            let corner = |ii: usize, jj: usize| {
                                let mut q = v(xs[ii], zs[jj]);
                                q.color[3] = al(ii).min(al(jj));
                                q
                            };
                            let q = [corner(i, j), corner(i, j + 1), corner(i + 1, j + 1), corner(i + 1, j)];
                            if q.iter().all(|k| k.color[3] == 0.0) {
                                continue;
                            }
                            t.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
                        }
                    }
                    t
                } else {
                    vec![v(-r, -r), v(-r, r), v(r, r), v(-r, -r), v(r, r), v(r, -r)]
                };
                let geo = Geo { tris, ..Geo::default() };
                items.push(Item { entity: usize::MAX, gender: "GROUND".into(), id: String::new(), layer: String::new(), level: None, is_2d: false, geo, lo: DVec3::new(c.x - r, y as f64, c.z - r), hi: DVec3::new(c.x + r, y as f64, c.z + r) });
            }
        }
        // the box that frames the view is the Models', not the ground's
        self.bounds = items.iter().filter(|i| i.gender != "GROUND").fold(None, |b, i| match b {
            None => Some((i.lo, i.hi)),
            Some((lo, hi)) => Some((lo.min(i.lo), hi.max(i.hi))),
        });
        // what burns: for each chunk with a Fire texture, the box of those faces: the flames stand on its top (SceneLook.EmissiveLights)
        self.scenes.fires.clear();
        self.scenes.animated = false;
        let looks = self.textures.looks();
        for it in &items {
            let mut bx: Option<([f32; 3], [f32; 3])> = None;
            let mut flame = 0.0f32;
            for t in it.geo.tris.chunks_exact(3) {
                let Some(l) = (t[0].tex as usize).checked_sub(1).and_then(|k| looks.get(k)) else { continue };
                match l.effect {
                    1 => self.scenes.animated = true,
                    2 => {
                        self.scenes.animated = true;
                        flame = l.flame_height as f32;
                        for v in t {
                            let (lo, hi) = bx.get_or_insert((v.pos, v.pos));
                            for a in 0..3 {
                                lo[a] = lo[a].min(v.pos[a]);
                                hi[a] = hi[a].max(v.pos[a]);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some((lo, hi)) = bx {
                let radius = (((hi[0] - lo[0]) + (hi[2] - lo[2])) / 4.0).max(0.05);
                let seed = ((lo[0] * 1.7 + lo[2] * 2.3).abs() / 50.0).fract() * 50.0;
                self.scenes.fires.push(sumi_render::render::Fire { base: [(lo[0] + hi[0]) / 2.0, hi[1], (lo[2] + hi[2]) / 2.0], radius, height: if flame > 0.0 { flame } else { radius * 3.0 }, seed });
            }
        }
        // the grass: over the area the scene says, else over the Models' box, and not where something stands on the ground
        self.scenes.grass = None;
        if let (Some(env), Some((blo, bhi))) = (env, self.bounds) {
            if env.grass && env.ground {
                let g = sc.grass_area.as_ref().filter(|f| f.len() == 4).map_or([blo.x as f32, blo.z as f32, bhi.x as f32, bhi.z as f32], |f| [f[0] as f32, f[1] as f32, f[2] as f32, f[3] as f32]);
                let lin = |c: i64| rgb(c).map(|x| x.powf(2.2));
                let mbox = [blo.x as f32 - 1.0, blo.z as f32 - 1.0, bhi.x as f32 + 1.0, bhi.z as f32 + 1.0];
                let mask = grass_mask(&items, sc.ground_height as f32, mbox);
                self.scenes.grass_id = self.scenes.grass_id.wrapping_add(1);
                self.scenes.grass = Some(sumi_render::render::Grass {
                    area: g,
                    ground_y: sc.ground_height as f32,
                    density: env.grass_density as f32,
                    height: env.grass_height as f32,
                    edge_fade: if env.kind == 2 && !env.photo.is_empty() { env.ground_fade as f32 / 3.0 } else { 0.0 },
                    color: lin(env.grass_color),
                    ground: lin(env.ground_color),
                    mask: Some((mask, mbox)),
                    mask_id: self.scenes.grass_id,
                });
            }
        }
        self.items = items;
        self.scene_dirty = true;
        self.items_are_scene = true;
        self.scenes.built = Some(sc.id.clone());
        self.scenes.dirty = false;
    }

    /// The scene's items built when they aren't, and its view (the scene's own camera, or all of it in view the first time).
    pub(super) fn prepare_scene(&mut self) {
        let n = self.design.as_ref().map_or(0, |d| d.scenes.scenes.len());
        if n > 0 && self.scenes.scene >= n {
            self.scenes.scene = n - 1;
        }
        let cur_id = self.design.as_ref().and_then(|d| d.scenes.scenes.get(self.scenes.scene)).map(|s| s.id.clone());
        if self.scenes.dirty || self.scenes.built != cur_id || !self.items_are_scene {
            self.build_scene();
            // the scene's own view, or all of it in view the first time
            let fit = self.bounds;
            let cam = self.design.as_ref().and_then(|d| d.scenes.scenes.get(self.scenes.scene)).map(|s| to_orbit(&s.camera));
            self.scenes.orbit = cam;
            let aspect = self.aspect();
            if let (Some((lo, hi)), Some(o)) = (fit, self.scenes.orbit.as_mut()) {
                if o.distance >= 99.9 {
                    fit_bounds(o, lo, hi, aspect);
                }
            }
        }
    }

    pub(super) fn scenes_tab(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if self.design.is_none() {
            ui.label("File > Open a sumi-e project (.sumi-proj)");
            return;
        }
        self.prepare_scene();
        egui::Panel::left("scene_tools").exact_size(gui::BUTTON * 2.0 + 28.0).resizable(false).show(ui, |ui| self.scene_left(ui));
        egui::Panel::right("scene_panel").default_size(300.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.scene_panel(ui));
        });
        egui::Panel::bottom("scenes_row").show(ui, |ui| self.scenes_row(ui));
        self.scene_view(ui, frame.wgpu_render_state());
    }

    /// VR side by side on (`--vr`).
    pub fn set_vr(&mut self, on: bool) {
        self.scenes.vr = on;
    }

    pub(super) fn scene_view(&mut self, ui: &mut egui::Ui, rs: Option<&egui_wgpu::RenderState>) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        self.rect = rect;
        let Some(mut orbit) = self.scenes.orbit else {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "This design has no scenes: add one", egui::FontId::proportional(18.0), egui::Color32::GRAY);
            return;
        };
        let ev = self.scenes.mouse.frame(&mut orbit, ui, &resp);
        let vp = orbit.proj((rect.width() / rect.height().max(1.0)) as f64, 10.0) * orbit.view();
        let wheel = nav::wheel(&mut orbit, ui, &resp, rect, vp) | (resp.hovered() && nav::keys(&mut orbit, ui.ctx(), rect, vp, true));
        if ev.moved || wheel {
            ui.ctx().request_repaint();
        }
        self.scenes.orbit = Some(orbit);
        let moving = ev.moved || wheel;
        let Some(rs) = rs else { return };
        let (sc_shadows, sc_grid, sc_refl, sun, env) = {
            let Some(d) = &self.design else { return };
            let Some(sc) = d.scenes.scenes.get(self.scenes.scene) else { return };
            let env_id = self.scenes.env_override.clone().unwrap_or_else(|| sc.environment.clone());
            let env = d.scenes.environments.iter().find(|e| e.id == env_id).cloned();
            (sc.shadows, sc.draw_grid, sc.reflections, sc.sun_direction(), env)
        };
        let sun_f64 = sun;
        let sun = sun.map(|s| [s[0] as f32, s[1] as f32, s[2] as f32]).unwrap_or_else(view::sun);
        // the grid belongs to the Models tab only
        let grid = false;
        let _ = sc_grid;
        let mode = self.scenes.mode_override.unwrap_or(if sc_shadows { Mode::Shadows } else { Mode::Textured });
        let fog = env.as_ref().map_or(0.0, |e| e.fog_density());
        let background = env.as_ref().map_or([0.0; 3], |e| e.backdrop(sun_f64));
        self.upload(rs);
        let aspect = self.aspect();
        let extent = self.extent();
        let ppp = ui.ctx().pixels_per_point();
// while the camera moves the view is drawn at half size and without occlusion (a slow GPU keeps up); when it stops,
        // one more draw at full size settles it
        let k = if moving { 0.5 } else { 1.0 };
        let size = [((rect.width() * ppp * k).round() as u32).max(1), ((rect.height() * ppp * k).round() as u32).max(1)];
        if self.scenes.was_moving && !moving {
            ui.ctx().request_repaint();
        }
        self.scenes.was_moving = moving;
        let mut vp = orbit.proj(aspect, extent) * orbit.view();
        // VR side by side: the camera is the head, each eye is half of the picture
        let vr = self.scenes.vr.then(|| {
            let head = crate::vr::Head::looking(orbit.eye().as_vec3(), orbit.target.as_vec3());
            let fov = crate::vr::Fov::symmetric(orbit.fov as f32, aspect as f32 / 2.0);
            let near = (orbit.distance * 0.002).max(0.01) as f32;
            let far = (orbit.distance * 4.0 + extent * 4.0 + 100.0) as f32;
            [-1.0f32, 1.0].map(|side| {
                let e = head.eye(side, crate::vr::IPD);
                (e.position.as_dvec3(), (fov.projection(near, far) * e.view()).as_dmat4(), fov.projection(near, far).as_dmat4())
            })
        });
        if let Some(v) = &vr {
            vp = v[0].1;
        }
        let f = view::Frame { vp, proj: orbit.proj(aspect, extent), mode, plan: false, eye: vr.map_or(orbit.eye(), |v| v[0].0), walking: false, distance: orbit.distance, clip: (-1e9, 1e9), bounds: self.bounds, ghost_opacity: 0.25 };
        // the fog thickens the view's own haze
        let mut u = f.uniforms_lit(sun, 1.0 + (fog * 40.0) as f32);
        let mut right_eye = vr.map(|v| view::Frame { vp: v[1].1, proj: v[1].2, eye: v[1].0, ..f }.uniforms_lit(sun, 1.0 + (fog * 40.0) as f32));
        // water and fire move with the time
        // and the wind on what sways
        let wind = env.as_ref().map_or([0.0; 4], |e| {
            let a = e.wind_direction.to_radians();
            [a.cos() as f32, a.sin() as f32, (e.wind / 60.0).clamp(0.0, 1.0) as f32, e.wind_gust as f32]
        });
        let blows = (self.has_sway || self.scenes.grass.is_some()) && wind[2] > 0.0;
        for x in u.iter_mut().chain(right_eye.iter_mut().flatten()) {
            x.wind = wind;
        }
        // a scene shows the materials with the sun's shadows (the Shadows mode is the colours alone)
        if mode == Mode::Shadows {
            for x in u.iter_mut().take(3).chain(right_eye.iter_mut().flat_map(|r| r.iter_mut().take(3))) {
                *x = x.with_textures(true);
            }
        }
        let animated = self.scenes.animated || blows;
        if animated {
            let t = ui.input(|i| i.time) as f32;
            for x in u.iter_mut().chain(right_eye.iter_mut().flatten()) {
                x.look[2] = t;
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        let Some(r) = &mut self.renderer else { return };
        r.stereo = right_eye;
        r.ao = if moving { Default::default() } else { f.ao() };
        // the flames' squares face the camera
        let v = orbit.view();
        let (right, up) = ([v.x_axis.x as f32, v.y_axis.x as f32, v.z_axis.x as f32], [v.x_axis.y as f32, v.y_axis.y as f32, v.z_axis.y as f32]);
        r.set_fires(&rs.device, &rs.queue, &self.scenes.fires, right, up);
        let backdrop = env.as_ref().and_then(|e| environment_of(e, sun_f64, &self.scenes.photos, ui.ctx()));
        r.set_environment(&rs.device, &rs.queue, backdrop.as_ref());
        r.set_grass(&rs.queue, self.scenes.grass.as_ref().filter(|_| !matches!(mode, Mode::Wireframe | Mode::Hidden)));
        r.no_edges = matches!(mode, Mode::Textured | Mode::Shadows);
        // shiny surfaces reflect the scene as the camera saw it (`Scene.Reflections`), moved to the box of the Models
        r.set_reflections(self.bounds.filter(|_| sc_refl).map(|(lo, hi)| sumi_render::render::Reflections { min: [lo.x as f32, lo.y as f32, lo.z as f32], max: [hi.x as f32, hi.y as f32, hi.z as f32] }));
        r.draw(rs, mode, size, background, u, grid);
        if let Some(tex) = r.texture {
            ui.painter().image(tex, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        if let Some(e) = &env {
            weather(ui, rect, e.rain, e.snow, (e.wind / 60.0).clamp(0.0, 1.0));
        }
        if let Some(sc) = self.design.as_ref().and_then(|d| d.scenes.scenes.get(self.scenes.scene)) {
            if vr.is_none() {
                markers(ui, rect, &vp, sc);
            }
        }
        self.window_shot(ui.ctx());
    }

    /// Left (`pnlLeft`): the frames of toolbuttons, Camera, Lights, Shaders, Billboards and Sounds.
    fn scene_left(&mut self, ui: &mut egui::Ui) {
        sumi_ui::icons::set_dark(ui.visuals().dark_mode);
        let have = self.design.as_ref().is_some_and(|d| d.scenes.scenes.get(self.scenes.scene).is_some());
        let mut act: Option<&'static str> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            gui::frame(ui, "Camera", 2, |b| {
                for (icon, tip, key) in [
                    ("actions/view-refresh.svg", "Reset camera", "camreset"),
                    ("cad/view-top.svg", "Top view", "camtop"),
                    ("cad/view-front.svg", "Front view", "camfront"),
                    ("actions/zoom-fit-drawing.svg", "Fit all models", "camfit"),
                    ("actions/camera-save.svg", "Save this view as a camera for the Renders tab", "camsave"),
                ] {
                    if b.add(icon, tip, false, have) {
                        act = Some(key);
                    }
                }
                b.add("actions/camera-aim.svg", "Move the selected camera to this view (not ported yet)", false, false);
            });
            gui::frame(ui, "Lights", 2, |b| {
                for (icon, tip, key) in [
                    ("actions/sun.svg", "Add sun light", "lightsun"),
                    ("actions/light-bulb.svg", "Add point light", "lightomni"),
                    ("actions/list-remove.svg", "Remove the last light", "lightremove"),
                ] {
                    if b.add(icon, tip, false, have) {
                        act = Some(key);
                    }
                }
            });
            gui::frame(ui, "Shaders", 2, |b| {
                for (icon, tip, mode) in [
                    ("cad/view-wireframe.svg", "Show wireframe", Some(Mode::Wireframe)),
                    ("actions/shading-color.svg", "Show color", Some(Mode::Hidden)),
                    ("actions/shading-shaded.svg", "Show material", Some(Mode::Textured)),
                    ("actions/shading-texture.svg", "Show texture", None),
                ] {
                    if b.add(icon, tip, self.scenes.mode_override == mode, have) {
                        self.scenes.mode_override = mode;
                    }
                }
            });
            gui::frame(ui, "Billboards", 2, |b| {
                b.add("actions/insert-image.svg", "Add billboard: a still picture that faces the camera (not ported yet)", false, false);
            });
            gui::frame(ui, "Sounds", 2, |b| {
                b.add("actions/multimedia-volume-control.svg", "Put a sound of the Sounds tab in this scene (not ported yet)", false, false);
            });
            ui.add_space(6.0);
            ui.checkbox(&mut self.scenes.vr, "VR view").on_hover_text("Two views, one for each eye, to see with a headset's lenses or cross-eyed; the camera is the head");
        });
        let Some(key) = act else { return };
        let aspect = self.aspect();
        let bounds = self.bounds;
        let si = self.scenes.scene;
        let Some(d) = self.design.as_mut() else { return };
        let Some(sc) = d.scenes.scenes.get_mut(si) else { return };
        match key {
            "camreset" => {
                self.scenes.orbit = Some(to_orbit(&sc.camera));
                if let (Some((lo, hi)), Some(o)) = (bounds, self.scenes.orbit.as_mut()) {
                    fit_bounds(o, lo, hi, aspect);
                }
            }
            "camtop" | "camfront" => {
                if let Some(o) = self.scenes.orbit.as_mut() {
                    o.standard(if key == "camtop" { "top" } else { "front" });
                }
            }
            "camfit" => {
                if let (Some((lo, hi)), Some(o)) = (bounds, self.scenes.orbit.as_mut()) {
                    fit_bounds(o, lo, hi, aspect);
                }
            }
            "camsave" => {
                if let Some(o) = &self.scenes.orbit {
                    let name = format!("View {}", sc.cameras.len() + 1);
                    sc.cameras.push(SavedCamera { name, view: from_orbit(o) });
                    sc.camera = from_orbit(o);
                    d.dirty = true;
                }
            }
            "lightsun" => {
                let n = sc.lights.len() + 1;
                sc.lights.push(Light { name: format!("Sun {n}"), kind: LightKind::Sun, position: [0.4, 1.0, 0.7], intensity: 0.75, ..Light::default() });
                d.dirty = true;
                self.scenes.dirty = true;
            }
            "lightomni" => {
                let n = sc.lights.len() + 1;
                sc.lights.push(Light { name: format!("Lamp {n}"), kind: LightKind::Omni, position: [0.0, 2.5, 0.0], intensity: 0.8, ..Light::default() });
                d.dirty = true;
                self.scenes.dirty = true;
            }
            "lightremove" => {
                sc.lights.pop();
                d.dirty = true;
                self.scenes.dirty = true;
            }
            _ => {}
        }
    }

    /// Under the view (`hbScenes`): a button for each scene, "+", right click to rename or delete.
    fn scenes_row(&mut self, ui: &mut egui::Ui) {
        let Some(d) = self.design.as_mut() else { return };
        let names: Vec<String> = d.scenes.scenes.iter().map(|s| s.name.clone()).collect();
        match gui::tab_row(ui, &names, self.scenes.scene, "Add a scene") {
            gui::Tabs::Nothing => {}
            gui::Tabs::Select(i) => self.scenes.scene = i,
            gui::Tabs::Add => {
                let mut ids: Vec<String> = (0..4).map(|_| d.new_id()).collect();
                ids.reverse();
                let i = d.scenes.add_scene(&mut || ids.pop().unwrap_or_default());
                self.scenes.scene = i;
                d.dirty = true;
            }
            gui::Tabs::Rename(i) => self.rename = Some(models_ui::Rename { scene: true, index: i, text: names[i].clone() }),
            gui::Tabs::Delete(i) => {
                if d.scenes.scenes.len() > 1 {
                    d.scenes.scenes.remove(i);
                    self.scenes.scene = self.scenes.scene.min(d.scenes.scenes.len() - 1);
                    self.scenes.dirty = true;
                    d.dirty = true;
                }
            }
        }
    }

    /// The panel: placements, lights, saved views and environment of the scene.
    fn scene_panel(&mut self, ui: &mut egui::Ui) {
        let Some(d) = self.design.as_mut() else { return };
        let mut rebuild = false;
        let mut touched = false;
        let mut go_environment = false;
        let si = self.scenes.scene;
        let models: Vec<(String, String)> = d.project.models.iter().map(|m| (m.id.clone(), m.name.clone())).collect();
        let envs: Vec<(String, String)> = d.scenes.environments.iter().map(|e| (e.id.clone(), e.name.clone())).collect();
        if d.scenes.scenes.get(si).is_none() {
            return;
        }
        let sc = &mut d.scenes.scenes[si];
        ui.horizontal(|ui| {
            ui.label("Environment");
            let cur = envs.iter().find(|e| e.0 == sc.environment).map(|e| e.1.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("env_pick").selected_text(cur).show_ui(ui, |ui| {
                for (id, name) in &envs {
                    if ui.selectable_label(sc.environment == *id, name).clicked() {
                        sc.environment = id.clone();
                        touched = true;
                        rebuild = true;
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            touched |= ui.checkbox(&mut sc.shadows, "Shadows").changed();
        });
        ui.horizontal(|ui| {
            if ui.checkbox(&mut sc.section_on, "Section").changed() {
                touched = true;
                rebuild = true;
            }
            if sc.section_on {
                egui::ComboBox::from_id_salt("section_axis").selected_text(["X", "Y (plan)", "Z"][sc.section_axis.clamp(0, 2) as usize]).show_ui(ui, |ui| {
                    for (k, n) in ["X", "Y (plan)", "Z"].iter().enumerate() {
                        if ui.selectable_value(&mut sc.section_axis, k as i64, *n).changed() {
                            touched = true;
                            rebuild = true;
                        }
                    }
                });
                if ui.add(egui::DragValue::new(&mut sc.section_at).speed(0.05).suffix(" m")).changed() {
                    touched = true;
                    rebuild = true;
                }
                if ui.checkbox(&mut sc.section_flip, "Flip").changed() {
                    touched = true;
                    rebuild = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Ground height");
            if ui.add(egui::DragValue::new(&mut sc.ground_height).speed(0.05)).changed() {
                touched = true;
                rebuild = true;
            }
        });

        ui.separator();
        ui.heading("Placements");
        let mut remove = None;
        for (i, p) in sc.placements.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                if ui.checkbox(&mut p.visible, "").changed() {
                    touched = true;
                    rebuild = true;
                }
                ui.label(models.iter().find(|m| m.0 == p.model).map(|m| m.1.as_str()).unwrap_or("(missing Model)"));
                if ui.small_button("x").on_hover_text("Remove").clicked() {
                    remove = Some(i);
                }
            });
            for (label, v, speed) in [("Position", &mut p.position, 0.1), ("Rotation°", &mut p.rotation, 1.0), ("Scale", &mut p.scale, 0.01)] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    for x in v.iter_mut() {
                        if ui.add(egui::DragValue::new(x).speed(speed)).changed() {
                            touched = true;
                            rebuild = true;
                        }
                    }
                });
            }
        }
        if let Some(i) = remove {
            sc.placements.remove(i);
            touched = true;
            rebuild = true;
        }
        ui.menu_button("Add a Model", |ui| {
            for (id, name) in &models {
                if ui.button(name).clicked() {
                    sc.placements.push(Placement { model: id.clone(), ..Placement::default() });
                    touched = true;
                    rebuild = true;
                    ui.close();
                }
            }
        });

        ui.separator();
        ui.heading("Lights");
        let mut remove = None;
        for (i, l) in sc.lights.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                touched |= ui.checkbox(&mut l.enabled, "").changed();
                ui.text_edit_singleline(&mut l.name);
                if ui.small_button("x").clicked() {
                    remove = Some(i);
                }
            });
            ui.horizontal(|ui| {
                ui.label(if l.kind == LightKind::Sun { "Sun" } else { "Omni" });
                touched |= ui.add(egui::Slider::new(&mut l.intensity, 0.0..=1.0).text("intensity")).changed();
            });
            touched |= colour_edit(ui, "Colour", &mut l.color);
            if l.kind == LightKind::Sun {
                touched |= ui.checkbox(&mut l.shadow, "Casts a shadow").changed();
                let mut study = l.study.is_some();
                if ui.checkbox(&mut study, "Sun study (place, day, hour)").changed() {
                    l.study = study.then_some(SunStudy { latitude: -27.5, day: 172, hour: 12.0, north: 0.0 });
                    touched = true;
                }
                if let Some(s) = &mut l.study {
                    let mut c = false;
                    ui.horizontal(|ui| {
                        ui.label("Latitude");
                        c |= ui.add(egui::DragValue::new(&mut s.latitude).speed(0.1).range(-90.0..=90.0)).changed();
                        ui.label("Day");
                        c |= ui.add(egui::DragValue::new(&mut s.day).range(1..=365)).changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Hour");
                        c |= ui.add(egui::DragValue::new(&mut s.hour).speed(0.05).range(0.0..=24.0)).changed();
                        ui.label("North°");
                        c |= ui.add(egui::DragValue::new(&mut s.north).speed(1.0)).changed();
                    });
                    if c {
                        l.position = s.direction();
                        touched = true;
                    }
                    ui.label(format!("Sunset at {:.1} h", s.sunset_hour()));
                } else {
                    ui.horizontal(|ui| {
                        ui.label("Towards");
                        for x in l.position.iter_mut() {
                            touched |= ui.add(egui::DragValue::new(x).speed(0.05)).changed();
                        }
                    });
                }
            } else {
                ui.horizontal(|ui| {
                    ui.label("At");
                    for x in l.position.iter_mut() {
                        touched |= ui.add(egui::DragValue::new(x).speed(0.1)).changed();
                    }
                });
            }
        }
        if let Some(i) = remove {
            sc.lights.remove(i);
            touched = true;
        }
        ui.horizontal(|ui| {
            if ui.button("Add sun").clicked() {
                let n = sc.lights.len() + 1;
                sc.lights.push(Light { name: format!("Sun {n}"), kind: LightKind::Sun, position: [0.4, 1.0, 0.7], intensity: 0.75, ..Light::default() });
                touched = true;
            }
            if ui.button("Add lamp").clicked() {
                let n = sc.lights.len() + 1;
                sc.lights.push(Light { name: format!("Lamp {n}"), kind: LightKind::Omni, position: [0.0, 2.5, 0.0], intensity: 0.8, ..Light::default() });
                touched = true;
            }
        });

        ui.separator();
        ui.heading("Views");
        let mut go = None;
        let mut del = None;
        for (i, c) in sc.cameras.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.button(&c.name).clicked() {
                    go = Some(i);
                }
                if ui.small_button("x").clicked() {
                    del = Some(i);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.scenes.camera_name).desired_width(120.0).hint_text("name"));
            if ui.button("Save this view").clicked() {
                if let Some(o) = &self.scenes.orbit {
                    let name = if self.scenes.camera_name.trim().is_empty() { format!("View {}", sc.cameras.len() + 1) } else { self.scenes.camera_name.trim().to_string() };
                    sc.cameras.push(SavedCamera { name, view: from_orbit(o) });
                    sc.camera = from_orbit(o);
                    self.scenes.camera_name.clear();
                    touched = true;
                }
            }
        });
        if let Some(i) = del {
            sc.cameras.remove(i);
            touched = true;
        }
        if let Some(i) = go {
            self.scenes.orbit = Some(to_orbit(&sc.cameras[i].view));
        }

        // the environment is edited in its own tab (shared by the scenes that use it)
        ui.separator();
        if ui.button("Edit the environment…").clicked() {
            go_environment = true;
        }
        if touched {
            d.dirty = true;
        }
        if rebuild {
            self.scenes.dirty = true;
        }
        if go_environment {
            self.tab_named("Environment");
        }
    }
}

/// The section cut (`SectionOn`): what is on the far side of the plane `axis = at` is cut off (triangles are clipped
/// where they cross it; no cap is drawn). `flip` keeps the other side.
fn clip_item(it: &mut Item, axis: usize, at: f32, flip: bool) {
    let sign = if flip { -1.0 } else { 1.0 };
    // positive = kept
    let d = |v: &Vertex| (at - v.pos[axis]) * sign;
    let mix = |a: &Vertex, b: &Vertex, t: f32| {
        let l = |x: f32, y: f32| x + (y - x) * t;
        Vertex {
            pos: [l(a.pos[0], b.pos[0]), l(a.pos[1], b.pos[1]), l(a.pos[2], b.pos[2])],
            normal: a.normal,
            color: [l(a.color[0], b.color[0]), l(a.color[1], b.color[1]), l(a.color[2], b.color[2]), l(a.color[3], b.color[3])],
            tex: a.tex,
            uv: [l(a.uv[0], b.uv[0]), l(a.uv[1], b.uv[1])],
        }
    };
    let mut out: Vec<Vertex> = Vec::with_capacity(it.geo.tris.len());
    for t in it.geo.tris.chunks_exact(3) {
        // Sutherland-Hodgman against the one plane
        let mut poly: Vec<Vertex> = Vec::with_capacity(4);
        for k in 0..3 {
            let (a, b) = (&t[k], &t[(k + 1) % 3]);
            let (da, db) = (d(a), d(b));
            if da >= 0.0 {
                poly.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                poly.push(mix(a, b, da / (da - db)));
            }
        }
        for k in 1..poly.len().saturating_sub(1) {
            out.extend([poly[0], poly[k], poly[k + 1]]);
        }
    }
    it.geo.tris = out;
    let mut lines = Vec::with_capacity(it.geo.lines.len());
    for l in it.geo.lines.chunks_exact(2) {
        if d(&l[0]) >= 0.0 && d(&l[1]) >= 0.0 {
            lines.extend([l[0], l[1]]);
        }
    }
    it.geo.lines = lines;
    it.geo.own_tris = None;
}

#[cfg(test)]
mod section_tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vertex {
        Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], tex: 0, uv: [0.0; 2] }
    }

    #[test]
    fn a_triangle_is_cut_where_it_crosses_the_plane() {
        let geo = Geo { tris: vec![v(0.0, 0.0), v(2.0, 0.0), v(0.0, 2.0)], ..Geo::default() };
        let mk = |geo: Geo| Item { entity: 0, gender: "X".into(), id: String::new(), layer: String::new(), level: None, is_2d: false, geo, lo: DVec3::ZERO, hi: DVec3::ZERO };
        // keep y <= 1: a trapezoid (2 triangles)
        let mut a = mk(geo.clone());
        clip_item(&mut a, 1, 1.0, false);
        assert_eq!(a.geo.tris.len(), 6);
        assert!(a.geo.tris.iter().all(|p| p.pos[1] <= 1.0 + 1e-6));
        // keep y >= 1: a small triangle
        let mut b = mk(geo.clone());
        clip_item(&mut b, 1, 1.0, true);
        assert_eq!(b.geo.tris.len(), 3);
        // all beyond: nothing
        let mut c = mk(geo);
        clip_item(&mut c, 1, -1.0, false);
        assert!(c.geo.tris.is_empty());
    }
}

/// Rain and snow drawn over the view: streaks and flakes that fall with time and lean with the wind (the weather's
/// look, not a simulation: the same in any view).
fn weather(ui: &egui::Ui, rect: egui::Rect, rain: f64, snow: f64, wind: f64) {
    if rain <= 0.0 && snow <= 0.0 {
        return;
    }
    let t = ui.input(|i| i.time) as f32;
    let p = ui.painter().with_clip_rect(rect);
    let lean = wind as f32 * 0.4;
    let hash = |k: u32| {
        let mut x = k.wrapping_mul(2654435761) ^ 0x9e3779b9;
        x ^= x >> 15;
        x = x.wrapping_mul(2246822519);
        x ^= x >> 13;
        (x & 0xffff) as f32 / 65535.0
    };
    let n_rain = (rain * 500.0) as u32;
    for k in 0..n_rain {
        let (hx, hy) = (hash(k * 2), hash(k * 2 + 1));
        let y = (hy + t * 1.6).fract();
        let x = (hx + y * lean).rem_euclid(1.0);
        let a = egui::pos2(rect.left() + x * rect.width(), rect.top() + y * rect.height());
        p.line_segment([a, a + egui::vec2(lean * 14.0, 14.0)], egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(190, 200, 220, 120)));
    }
    let n_snow = (snow * 400.0) as u32;
    for k in 0..n_snow {
        let (hx, hy) = (hash(k * 2 + 90001), hash(k * 2 + 90002));
        let y = (hy + t * 0.12).fract();
        let x = (hx + y * lean + (t * 0.7 + hx * 20.0).sin() * 0.01).rem_euclid(1.0);
        p.circle_filled(egui::pos2(rect.left() + x * rect.width(), rect.top() + y * rect.height()), 1.0 + hash(k) * 1.6, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 200));
    }
    ui.ctx().request_repaint();
}

/// The scene's lamps, billboards and sounds as marks in the view (the lamps' light is traced in Renders, the sounds are
/// heard in no view yet): a small shape and the name, where each stands.
fn markers(ui: &egui::Ui, rect: egui::Rect, vp: &glam::DMat4, sc: &se_core::scene::Scene) {
    let p = ui.painter().with_clip_rect(rect);
    let at = |q: [f64; 3]| {
        let c = *vp * glam::DVec4::new(q[0], q[1], q[2], 1.0);
        (c.w > 1e-6).then(|| egui::pos2(rect.left() + ((c.x / c.w) as f32 * 0.5 + 0.5) * rect.width(), rect.top() + (0.5 - (c.y / c.w) as f32 * 0.5) * rect.height()))
    };
    let font = egui::FontId::proportional(11.0);
    for l in sc.lights.iter().filter(|l| l.kind == se_core::scene::LightKind::Omni) {
        if let Some(a) = at(l.position) {
            let col = if l.shines() { egui::Color32::from_rgb(255, 220, 90) } else { egui::Color32::GRAY };
            p.circle_stroke(a, 5.0, egui::Stroke::new(1.5, col));
            p.text(a + egui::vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, &l.name, font.clone(), col);
        }
    }
    for b in sc.billboards.iter().filter(|b| b.visible) {
        if let Some(a) = at(b.position) {
            let top = at([b.position[0], b.position[1] + b.height, b.position[2]]).unwrap_or(a);
            let col = egui::Color32::from_rgb(120, 200, 255);
            p.line_segment([a, top], egui::Stroke::new(1.5, col));
            p.rect_stroke(egui::Rect::from_center_size(top, egui::vec2(10.0, 10.0)), 0.0, egui::Stroke::new(1.5, col), egui::StrokeKind::Middle);
            p.text(top + egui::vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, &b.name, font.clone(), col);
        }
    }
    for s in sc.sounds.iter().filter(|s| s.visible) {
        if let Some(a) = at(s.position) {
            let col = egui::Color32::from_rgb(140, 230, 140);
            p.circle_filled(a, 3.5, col);
            p.circle_stroke(a, 8.0, egui::Stroke::new(1.0, col));
            p.text(a + egui::vec2(11.0, 0.0), egui::Align2::LEFT_CENTER, &s.name, font.clone(), col);
        }
    }
}

/// Where the grass doesn't grow (`SceneLook.GrassMask`): what stands on the ground or close over it, seen from above;
/// not what is at the ground's own height (the lot is part of it), nor what is high (a treetop, a roof: it grows under).
fn grass_mask(items: &[Item], ground: f32, b: [f32; 4]) -> Vec<u8> {
    const N: usize = sumi_render::render::GRASS_MASK as usize;
    let mut mask = vec![0u8; N * N];
    let (sx, sz) = (N as f32 / (b[2] - b[0]), N as f32 / (b[3] - b[1]));
    for it in items.iter().filter(|i| i.gender != "GROUND") {
        for t in it.geo.tris.chunks_exact(3) {
            let (lo, hi) = t.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v.pos[1]), h.max(v.pos[1])));
            if hi <= ground + 0.005 || lo >= ground + 1.0 {
                continue;
            }
            let p: Vec<(f32, f32)> = t.iter().map(|v| ((v.pos[0] - b[0]) * sx, (v.pos[2] - b[1]) * sz)).collect();
            let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[1].1 - p[0].1) * (p[2].0 - p[0].0);
            if area.abs() < 1e-9 {
                continue;
            }
            let x0 = p.iter().map(|q| q.0).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let x1 = (p.iter().map(|q| q.0).fold(f32::MIN, f32::max).floor().max(0.0) as usize).min(N - 1);
            let z0 = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let z1 = (p.iter().map(|q| q.1).fold(f32::MIN, f32::max).floor().max(0.0) as usize).min(N - 1);
            for y in z0..=z1 {
                for x in x0..=x1 {
                    let (qx, qy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let e0 = (p[1].0 - p[0].0) * (qy - p[0].1) - (p[1].1 - p[0].1) * (qx - p[0].0);
                    let e1 = (p[2].0 - p[1].0) * (qy - p[1].1) - (p[2].1 - p[1].1) * (qx - p[1].0);
                    let e2 = (p[0].0 - p[2].0) * (qy - p[2].1) - (p[0].1 - p[2].1) * (qx - p[2].0);
                    if (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0) {
                        mask[y * N + x] = 255;
                    }
                }
            }
        }
    }
    mask
}

/// A 360 photo being read, read, or not readable.
#[derive(Clone)]
pub enum Photo {
    Loading,
    /// RGBA half floats, its size, a number for it, linear colours (an EXR), its width / height before it was made smaller
    Ready(std::sync::Arc<Vec<u16>>, u32, u32, u64, bool, f32),
    Failed(String),
}

pub type Photos = std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Photo>>>;

/// A float as the bits of a half float (what the GPU's Rgba16Float takes), rounded to nearest, large values kept finite.
fn half(x: f32) -> u16 {
    let b = x.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let e = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let m = b & 0x7f_ffff;
    if x.is_nan() {
        return sign | 0x7e00;
    }
    if e >= 31 {
        return sign | 0x7bff;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = (m | 0x80_0000) >> (1 - e);
        return sign | ((m + 0x1000) >> 13) as u16;
    }
    let r = (((e as u32) << 10) | (m >> 13)) + ((m >> 12) & 1);
    sign | (r.min(0x7bff)) as u16
}

/// Reads the photo in a thread: an EXR in linear light, the rest as sRGB; wider than `PHOTO_SIDE` it is made smaller.
fn read_photo(path: &str, photos: &Photos, ctx: &egui::Context) {
    let (path, photos, ctx) = (path.to_string(), photos.clone(), ctx.clone());
    std::thread::spawn(move || {
        let r = (|| -> Result<Photo, String> {
            let mut reader = image::ImageReader::open(&path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?;
            reader.no_limits();
            let linear = path.to_lowercase().ends_with(".exr");
            let img = reader.decode().map_err(|e| e.to_string())?;
            let aspect = img.width() as f32 / img.height().max(1) as f32;
            let mut f = img.to_rgba32f();
            let side = sumi_render::render::PHOTO_SIDE;
            if f.width() > side {
                f = image::imageops::resize(&f, side, (f.height() as u64 * side as u64 / f.width() as u64).max(1) as u32, image::imageops::FilterType::Triangle);
            }
            let (w, h) = f.dimensions();
            let halves: Vec<u16> = f.as_raw().iter().map(|&x| half(x)).collect();
            let id = (path.len() as u64) << 32 | (w as u64) << 16 | h as u64 ^ halves.iter().step_by(4097).fold(0u64, |a, &x| a.wrapping_mul(31).wrapping_add(x as u64));
            Ok(Photo::Ready(std::sync::Arc::new(halves), w, h, id, linear, aspect))
        })();
        photos.lock().expect("photos").insert(path, r.unwrap_or_else(Photo::Failed));
        ctx.request_repaint();
    });
}

/// What is behind the scene (`SceneRenderer.EnvUniforms`): its sky, or its photo once it is read; else the colour.
pub(super) fn environment_of(e: &se_core::scene::Environment, sun: Option<[f64; 3]>, photos: &Photos, ctx: &egui::Context) -> Option<sumi_render::render::Environment> {
    let s = sun.unwrap_or([0.32, 0.79, 0.53]);
    let h = s[1];
    let night = if h > 0.15 { 0.0 } else if h > 0.0 { (0.15 - h) / 0.15 * 0.6 } else { (0.6 + (-h / 0.12) * 0.4).min(1.0) };
    let mut env = sumi_render::render::Environment {
        kind: 1,
        turn: e.rotation.to_radians() as f32,
        span: e.span_tiled().to_radians() as f32,
        aspect: 2.0,
        horizon: e.horizon as f32,
        clouds: e.overcast().clamp(0.0, 1.0) as f32,
        exposure: 2f32.powf(e.exposure as f32),
        linear: false,
        sun: [s[0] as f32, s[1] as f32, s[2] as f32],
        night: night as f32,
        photo: None,
    };
    match e.kind {
        1 => Some(env),
        2 if !e.photo.is_empty() => {
            let state = {
                let mut m = photos.lock().expect("photos");
                match m.get(&e.photo) {
                    Some(p) => p.clone(),
                    None => {
                        m.insert(e.photo.clone(), Photo::Loading);
                        drop(m);
                        read_photo(&e.photo, photos, ctx);
                        Photo::Loading
                    }
                }
            };
            match state {
                Photo::Ready(px, w, h, id, linear, aspect) => {
                    env.kind = 2;
                    env.aspect = aspect;
                    env.linear = linear;
                    env.photo = Some((px, w, h, id));
                    Some(env)
                }
                _ => None,
            }
        }
        _ => None,
    }
}
