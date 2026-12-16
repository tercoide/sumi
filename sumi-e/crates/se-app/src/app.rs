//! sumi-e's window (`fMain`): the tabs, the Models tab first (`fModels`): the design's Model in 3D, drawn with
//! the suite's shared view (`sumi_render`: the renderer, `view` for the frame) and moved as Gambas sumi-e moves
//! it (`nav`: `MouseNav` and `glCamera`, its own, not sumi-designer's).
//!
//! The Assets placed in the Model (`3DAsset`) are drawn with `sumi_geom::asset3d`: mesh Assets from their files
//! (`AssetMesh`), found where `Asset.FindSource` looks, a magenta box for a file that isn't there.
//!
//! Selection and the transform tools (`edit`): hover, click, window (left to right) or crossing (right to left)
//! with Ctrl adding and Shift removing, Esc, Delete, Undo / Redo; Move, Copy, Rotate, Scale, Mirror, Erase, with
//! points from the end points under the mouse (a few pixels), a face under it, or the drawing plane (XZ), or typed
//! (`x,y,z`, `@dx,dy,dz`, a number) and Enter.
//!
//! Not yet: Gambas' other snaps and the grid, grips, the drawing tools and the modelling ones, the property
//! panel, textures, and the other tabs.

use std::path::{Path, PathBuf};

use glam::{DMat4, DVec3};
use se_core::Design;
use sumi_geom::meshbool::Op;
use sumi_render::camera::Orbit;
use crate::edit::{Again, Editor, Kind};
use crate::{prefs, snaps};
use crate::textures::Textures;
use crate::textures_tab::TexturesTab;
use sumi_ui::materials::MaterialsTab;
use se_core::draw::Shape;
use crate::nav::{self, MouseNav};
use sumi_cad::select::{self, Combine};
use sumi_render::render::{GpuVertex, Mode, Renderer};
use sumi_render::view;

/// `fMain`'s tabs, in its order. Only Models works yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Models,
    Scenes,
    Renders,
    Textures,
    Materials,
    Assets,
    Environment,
    Sounds,
    Sprites,
}

const TABS: [(Tab, &str); 9] = [
    (Tab::Models, "Models"),
    (Tab::Scenes, "Scenes"),
    (Tab::Renders, "Renders"),
    (Tab::Textures, "Textures"),
    (Tab::Materials, "Materials"),
    (Tab::Assets, "Assets"),
    (Tab::Environment, "Environment"),
    (Tab::Sounds, "Sounds"),
    (Tab::Sprites, "Sprites"),
];


/// A view mode by its name on the command line.
pub fn mode_named(s: &str) -> Option<Mode> {
    Some(match s {
        "shaded" => Mode::Textured,
        "shadows" => Mode::Shadows,
        "hidden" => Mode::Hidden,
        "wireframe" => Mode::Wireframe,
        "xray" => Mode::XRay,
        _ => return None,
    })
}

/// The Export STL window's state.
struct StlWin {
    scale: String,
    flip: bool,
    overlap: f64,
    said: String,
}

mod environment_tab;
mod gui;
mod models_ui;
pub(crate) mod ai_app;
mod renders_tab;
mod scene_grid;
mod scenes_tab;
mod sounds_tab;
mod sprites_tab;

pub struct App {
    pub tab: Tab,
    pub mode: Mode,
    /// Save the first frame of the view there and quit (`--shot`).
    pub shot: Option<PathBuf>,
    pub(crate) path: Option<PathBuf>,
    pub(crate) design: Option<Design>,
    items: Vec<sumi_geom::Item>,
    /// The box of what is 3D.
    bounds: Option<(DVec3, DVec3)>,
    /// Entities the view doesn't draw yet, by kind.
    not_drawn: Vec<(String, usize)>,
    /// Mesh Assets whose file wasn't read (drawn as a box), and why.
    missing: Vec<(String, String)>,
    /// The design's textures (`textures`).
    textures: Textures,
    /// The Textures tab.
    textures_tab: TexturesTab,
    /// The Materials tab.
    materials_tab: MaterialsTab,
    /// The mesh Assets' own materials, their texture ids after the design's.
    own_textures: Vec<sumi_geom::asset_mesh::MeshMaterial>,
    orbit: Orbit,
    mouse: MouseNav,
    pub(crate) editor: Editor,
    /// The entity under the mouse (`Model.HoveredEntity`), while selecting.
    hover: Option<usize>,
    /// A window being marked: its first corner (`cadSelection.RectActive`, `SelStartX/Y`).
    window: Option<egui::Pos2>,
    /// Select with polyline: the corners clicked so far (Enter or a right click closes it; Alt takes what it crosses)
    lasso: Option<Vec<egui::Pos2>>,
    /// What is typed at the cursor (`ScreenEntry`).
    typed: String,
    /// The point under the mouse and the snap that gave it (`CurentTrackedPoint`, `CurrentPoint`).
    point: Option<(DVec3, Option<&'static str>)>,
    /// The Export STL window (`fExportStl`): scale text, flip, overlap mm, and what the last export said.
    stl: Option<StlWin>,
    /// The starter project is open as a template: saving asks for another name (`RequiresFileRename`).
    template: bool,
    /// The hosted Assets were synced once since the file was read.
    hosted: bool,
    assets_tab: crate::assets_tab::AssetsTab,
    renders: renders_tab::RendersState,
    env: environment_tab::EnvState,
    sounds: sounds_tab::SoundsState,
    audio: crate::audio::Audio,
    pub(crate) ai: crate::ai::Assistant,
    /// `--render`: the Renders tab starts a render by itself and holds a `--shot` until it has some samples.
    pub auto_render: bool,
    was_moving: bool,
    /// Something in the Model is marked to sway in the wind
    has_sway: bool,
    /// The Undo of each Model that isn't on view, by its id
    model_history: std::collections::HashMap<String, sumi_cad::history::History>,
    rename: Option<models_ui::Rename>,
    alter: Option<models_ui::AlterForm>,
    layer_table: bool,
    /// The command box's text
    command: String,
    pub(crate) prefs: Option<prefs::Window>,
    /// Config.SnapDistancePix
    pub(crate) snap_pixels: f64,
    close_iso: bool,
    props_tab: u8,
    about: bool,
    /// `--window`: a `--shot` of the Models tab is the whole window, not only the view.
    pub window_mode: bool,
    pub(crate) report_win: Option<crate::errors::ReportWin>,
    pub(crate) recovered: Option<Vec<PathBuf>>,
    waiting: bool,
    /// The Scenes tab.
    scenes: scenes_tab::ScenesState,
    /// `items` hold the scene's placed Models, not the Models tab's.
    items_are_scene: bool,
    /// The isolated view, if open (`Design.Isolation`).
    isolation: Option<se_core::isolation::Isolation>,
    /// What is highlighted changed: the selection's and the hover's meshes are made again.
    pub(crate) marks_dirty: bool,
    /// The snaps that are on (`snaps::END`...).
    snaps: u16,
    renderer: Option<Renderer>,
    scene_dirty: bool,
    needs_fit: bool,
    rect: egui::Rect,
    vp: DMat4,
    status: String,
    frames: u32,
    /// The status bar's toggles (`fMain`).
    toggles: Toggles,
}

/// DYN, DXY, ORBIT and ORTHO: the distance and angle at the cursor, the legs dx dy dz, a left press that only turns the
/// view, and the point that follows the nearest axis from the last one.
#[derive(Debug, Default, Clone, Copy)]
struct Toggles {
    dyn_input: bool,
    dxy: bool,
    orbit: bool,
    ortho: bool,
    /// The drawing plane's dots are hidden (the axes stay)
    no_grid: bool,
    /// Parallel projection (no perspective), the same distance and field
    parallel: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let renderer = cc.wgpu_render_state.as_ref().map(|rs| Renderer::new(&rs.device));
        App {
            tab: Tab::Models,
            mode: Mode::Textured,
            shot: None,
            path: None,
            design: None,
            items: Vec::new(),
            bounds: None,
            not_drawn: Vec::new(),
            missing: Vec::new(),
            textures: Textures::new(places()),
            own_textures: Vec::new(),
            textures_tab: TexturesTab::default(),
            materials_tab: MaterialsTab::new(config_dir().map(|d| d.join("materials.json"))),
            orbit: gl_camera(),
            mouse: MouseNav::default(),
            editor: Editor::default(),
            hover: None,
            window: None,
            lasso: None,
            typed: String::new(),
            point: None,
            stl: None,
            scenes: Default::default(),
            assets_tab: Default::default(),
            renders: Default::default(),
            env: Default::default(),
            sounds: Default::default(),
            audio: Default::default(),
            ai: Default::default(),
            auto_render: false,
            was_moving: false,
            has_sway: false,
            model_history: Default::default(),
            rename: None,
            alter: None,
            layer_table: false,
            command: String::new(),
            prefs: None,
            snap_pixels: prefs::Prefs::load().snap_pixels as f64,
            close_iso: false,
            props_tab: 0,
            about: false,
            window_mode: false,
            report_win: None,
            recovered: Some(sumi_report::report::recovered_files(&crate::errors::recovery_dir(), "sumi-proj")),
            waiting: false,
            hosted: false,
            template: false,
            items_are_scene: false,
            isolation: None,
            marks_dirty: true,
            snaps: snaps::DEFAULT,
            renderer,
            scene_dirty: true,
            needs_fit: true,
            rect: egui::Rect::NOTHING,
            vp: DMat4::IDENTITY,
            status: String::new(),
            frames: 0,
            toggles: Toggles::default(),
        }
    }

    /// The materials library: sumi-e's (`Config.Root/materials.json`) if there, else the factory one.
    pub(crate) fn library() -> sumi_file::library::Library {
        let file = config_dir().map(|d| d.join("materials.json"));
        sumi_file::library::load(file.as_deref())
    }

    /// The design open is the starter project: its first save asks for a name.
    pub fn set_template(&mut self) {
        self.template = self.design.is_some();
    }

    /// Opens a file the user chose and, if it opened, keeps it among the recent files.
    pub fn open_remembered(&mut self, path: &Path) {
        self.open(path);
        if self.path.as_deref() == Some(path) {
            remember(path);
        }
    }

    /// The arrow by Open: the files opened lately (as in sumi-2d).
    fn recent_menu(&mut self, ui: &mut egui::Ui) {
        let (rect, r) = ui.allocate_exact_size(egui::vec2(12.0, 28.0), egui::Sense::click());
        let r = r.on_hover_text("Recent files");
        let ink = if r.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
        let c = rect.center();
        ui.painter().add(egui::Shape::convex_polygon(vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 3.0)], ink, egui::Stroke::NONE));
        let mut chosen = None;
        egui::Popup::menu(&r).show(|ui| {
            // read each time the menu is drawn: another window may have added to it
            let list = config_dir().map(|d| sumi_recent::recent_files(&d)).unwrap_or_default();
            if list.is_empty() {
                ui.label("No recent files");
            }
            for f in &list {
                let p = Path::new(f);
                if ui.add_enabled(p.exists(), egui::Button::new(sumi_recent::display_name(f))).on_hover_text(f).on_disabled_hover_text("The file is no longer there").clicked() {
                    chosen = Some(p.to_path_buf());
                }
            }
        });
        if let Some(p) = chosen {
            self.open_remembered(&p);
        }
    }

    pub fn open(&mut self, path: &Path) {
        let t0 = std::time::Instant::now();
        match Design::load(path, &Self::library()) {
            Ok(d) => {
                self.path = Some(path.to_path_buf());
                self.template = false;
                self.hosted = false;
                self.textures.find(&d.project, path.parent());
                self.design = Some(d);
                self.editor = Editor::default();
                self.hover = None;
                self.window = None;
                self.build();
                self.needs_fit = true;
                self.status = format!("{} read in {:.2} s", path.display(), t0.elapsed().as_secs_f64());
                self.textures_tab = TexturesTab::default();
                if self.tab == Tab::Textures {
                    let places = self.textures.places.clone();
                    self.textures_tab.activate(self.design.as_ref(), Some(path), &places);
                }
            }
            Err(e) => self.status = format!("{}: {e}", path.display()),
        }
    }

    fn save_as(&mut self, path: &Path) {
        let Some(d) = &self.design else { return };
        match d.save(path) {
            Ok(()) => {
                remember(path);
                self.path = Some(path.to_path_buf());
                self.template = false;
                if let Some(d) = &mut self.design {
                    d.dirty = false;
                }
                self.status = format!("Saved {}", path.display());
            }
            Err(e) => self.status = format!("{}: {e}", path.display()),
        }
    }

    /// The Model's shapes (`clsEntities.BuildGeometry`).
    fn build(&mut self) {
        self.items.clear();
        self.not_drawn.clear();
        self.marks_dirty = true;
        let Some(d) = &mut self.design else { return };
        d.rebuild = false;
        // the Assets attached to a host follow it
        d.sync_hosts(!self.hosted);
        self.hosted = true;
        let d = &*d;
        let p = &d.project;
        let Some(m) = d.model_index().and_then(|i| p.models.get(i)) else { return };
        // Config.AssetFolders: the user's libraries (config.json), else the one in the config folder
        let mut folders = self.textures.places.assets.clone();
        if folders.is_empty() {
            folders.extend(config_dir().map(|d| d.join("assets")));
        }
        let dir = self.path.as_deref().and_then(Path::parent);
        let mut assets = sumi_geom::asset3d::Assets::new(dir, folders);
        self.items = sumi_geom::asset3d::build_model(p, &m.entities, &mut assets, &self.textures.ids);
        self.items.extend(se_core::text3d::items(&m.entities));
        self.missing = assets.missing;
        // a layer that is off or frozen is not shown
        let hidden: std::collections::HashSet<&str> = p.layers.iter().filter(|l| !l.visible || l.frozen).map(|l| l.name.as_str()).collect();
        if !hidden.is_empty() {
            let ents = &m.entities;
            self.items.retain(|it| ents.get(it.entity).is_none_or(|e| !hidden.contains(e.layer.as_str())));
        }
        if let Some(iso) = &self.isolation {
            let ents = &m.entities;
            self.items.retain(|it| ents.get(it.entity).is_none_or(|e| !iso.hides(&e.id)));
        }
        self.own_textures = assets.own;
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
        self.proj() * self.orbit.view()
    }

    /// The projection: perspective, or parallel at the same distance and field.
    fn proj(&self) -> DMat4 {
        if !self.toggles.parallel {
            return self.orbit.proj(self.aspect(), self.extent());
        }
        let h = self.orbit.distance * (self.orbit.fov / 2.0).tan();
        let far = self.orbit.distance * 4.0 + self.extent() * 4.0 + 100.0;
        DMat4::orthographic_rh(-h * self.aspect(), h * self.aspect(), -h, h, -far, far)
    }

    fn upload(&mut self, rs: &egui_wgpu::RenderState) {
        if !self.scene_dirty {
            return;
        }
        let Some(r) = &mut self.renderer else { return };
        let (mut tris, mut lines, mut glass) = (Vec::new(), Vec::new(), Vec::new());
        // what is marked to sway (the "sway" property of an Asset): the wind moves it more the higher the vertex
        let sways: std::collections::HashSet<&str> = self
            .design
            .iter()
            .flat_map(|d| d.project.models.iter().flat_map(|m| m.entities.iter()))
            .filter(|e| e.props.as_ref().and_then(|p| p.get("sway")).and_then(|v| v.as_bool()) == Some(true))
            .map(|e| e.id.as_str())
            .collect();
        self.has_sway = false;
        self.scenes.sprites_start = None;
        self.scenes.figures_start = None;
        for it in self.items.iter().filter(|i| !i.is_2d) {
            let (low, high) = if sways.contains(it.id.as_str()) {
                self.has_sway = true;
                it.geo.tris.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v.pos[1]), h.max(v.pos[1])))
            } else {
                (0.0, 0.0)
            };
            let swaying = high > low;
            if it.gender == "BILLBOARD" && self.scenes.sprites_start.is_none() {
                self.scenes.sprites_start = Some(tris.len());
            }
            if it.gender == "FIGURE" && self.scenes.figures_start.is_none() {
                self.scenes.figures_start = Some(tris.len());
            }
            for t in it.geo.tris.chunks(3) {
                // a triangle with a see-through corner is glass whole
                // (a texture with a colour alpha, as Glass and Water have, makes its faces see-through too)
                let looks = self.textures.looks();
                let k = |v: &sumi_geom::Vertex| (v.tex > 0).then(|| looks.get(v.tex as usize - 1).map_or(1.0, |l| l.factor[3])).unwrap_or(1.0);
                let see = t.iter().any(|v| v.color[3] < 0.999 || k(v) < 0.999);
                for v in t {
                    // nothing at the foot, the square of the height over the insert's up to its height at the top (`AddSway`)
                    let sway = if swaying { let k = (v.pos[1] - low) / (high - low); (high - low) * k * k } else { 0.0 };
                    let mut g = GpuVertex::from(v).with_sway(sway);
                    if see {
                        g.set_alpha(v.color[3] * k(v));
                        glass.push(g);
                    } else {
                        tris.push(g);
                    }
                }
            }
            lines.extend(it.geo.lines.iter().map(GpuVertex::from));
        }
        r.scene.upload(&rs.device, &tris, &lines);
        r.glass.upload(&rs.device, &glass, &[]);
        r.ghost.upload(&rs.device, &[], &[]);
        let (lo, hi) = self.bounds.unwrap_or((DVec3::splat(-10.0), DVec3::splat(10.0)));
        let (mut dots, axes) = view::helpers(lo, hi);
        if self.toggles.no_grid {
            dots.clear();
        }
        r.helpers.upload(&rs.device, &dots, &axes);
        // the textures the model uses now
        let used = self.items.iter().flat_map(|i| i.geo.tris.iter().map(|v| v.tex)).filter(|t| *t > 0).collect();
        self.textures.upload(r, rs, used, &self.own_textures);
        r.shadow_dirty = true;
        r.fresh = true;
        self.scene_dirty = false;
    }

    /// Selects entities by id, `a,b,c` (`--select`, for a shot of the highlight).
    pub fn select_ids(&mut self, ids: &str) {
        let Some(d) = &self.design else { return };
        let want: Vec<&str> = ids.split(',').map(str::trim).collect();
        self.editor.selection = d.entities().iter().enumerate().filter(|(_, e)| want.contains(&e.id.as_str())).map(|(i, _)| i).collect();
        self.marks_dirty = true;
    }

    /// The selection's and the hover's meshes, the selection as the tool's preview moves it.
    fn upload_marks(&mut self, rs: &egui_wgpu::RenderState) {
        if !self.marks_dirty {
            return;
        }
        let drawing = self.drawing_preview();
        let Some(r) = &mut self.renderer else { return };
        let preview = self.editor.tool.as_ref().and_then(|t| t.preview);
        let mesh = |which: &dyn Fn(usize) -> bool, m: Option<DMat4>| {
            let (mut tris, mut lines) = (Vec::new(), Vec::new());
            for it in self.items.iter().filter(|it| which(it.entity)) {
                let moved = |v: &sumi_geom::Vertex| {
                    let mut v = *v;
                    if let Some(m) = m {
                        let p = m.transform_point3(DVec3::new(v.pos[0] as f64, v.pos[1] as f64, v.pos[2] as f64));
                        v.pos = [p.x as f32, p.y as f32, p.z as f32];
                        let n = m.transform_vector3(DVec3::new(v.normal[0] as f64, v.normal[1] as f64, v.normal[2] as f64)).normalize_or_zero();
                        v.normal = [n.x as f32, n.y as f32, n.z as f32];
                    }
                    GpuVertex::from(&v)
                };
                tris.extend(it.geo.tris.iter().map(moved));
                lines.extend(it.geo.lines.iter().map(moved));
            }
            (tris, lines)
        };
        let sel = &self.editor.selection;
        let (t, l) = mesh(&|i| sel.contains(&i), preview);
        r.selected.upload(&rs.device, &t, &l);
        let hover = self.hover.filter(|h| !sel.contains(h));
        let (mut t, mut l) = mesh(&|i| Some(i) == hover, None);
        // the shape being drawn, as it would be now (`cadEntityBuilder.Draw`)
        for it in &drawing {
            t.extend(it.geo.tris.iter().map(GpuVertex::from));
            l.extend(it.geo.lines.iter().map(GpuVertex::from));
        }
        r.hovered.upload(&rs.device, &t, &l);
        r.fresh = true;
        self.marks_dirty = false;
    }

    /// The normal of the mesh face under the mouse, if there is one.
    fn face_normal(&self, pos: egui::Pos2) -> Option<DVec3> {
        let (i, s) = self.hit(pos)?;
        let e = self.design.as_ref()?.entities().get(i)?;
        if e.entity != "MESH" {
            return None;
        }
        let (o, dir) = self.ray_at(pos);
        let faces = snaps::faces(e);
        let f = sumi_geom::imprint::face_near(&faces, o + dir * s)?;
        sumi_geom::imprint::face_normal(&faces[f])
    }

    /// What is drawn of the shape being drawn.
    fn drawing_preview(&self) -> Vec<sumi_geom::Item> {
        let Some(d) = &self.design else { return Vec::new() };
        let e = match (&self.editor.drawing, self.editor.grip, self.point) {
            (Some(b), _, _) => b.preview(),
            (None, Some((i, k)), Some((p, _))) => d.entities().get(i).and_then(|e| se_core::nurbs::with_control_point(e, k, p)),
            _ => None,
        };
        let Some(e) = e else { return Vec::new() };
        let mut assets = sumi_geom::asset3d::Assets::new(None, Vec::new());
        let mut items = sumi_geom::asset3d::build_model(&d.project, std::slice::from_ref(&e), &mut assets, &self.textures.ids);
        items.extend(se_core::text3d::items(std::slice::from_ref(&e)));
        items
    }

    /// The ray under a point of the view.
    fn ray_at(&self, pos: egui::Pos2) -> (DVec3, DVec3) {
        let (nx, ny) = nav_ndc(self.rect, pos);
        sumi_render::camera::ray(self.vp, nx, ny)
    }

    /// The entity under a point of the view (`Model.HoveredEntity`) and how far along the ray: the nearest face
    /// the ray meets, else the nearest line within a few pixels of it on the screen.
    fn hit(&self, pos: egui::Pos2) -> Option<(usize, f64)> {
        let (o, dir) = self.ray_at(pos);
        let face = self
            .items
            .iter()
            .filter_map(|it| sumi_geom::ray_hit(it, o, dir, None).map(|s| (it.entity, s)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if face.is_some() {
            return face;
        }
        let screen = self.screen();
        let m = glam::DVec2::new(pos.x as f64, pos.y as f64);
        let mut best: Option<(f64, usize, f64)> = None;
        for it in &self.items {
            for l in it.geo.lines.chunks_exact(2) {
                let (a, b) = (to_d(l[0].pos), to_d(l[1].pos));
                let (Some(pa), Some(pb)) = (screen.project(a), screen.project(b)) else { continue };
                let ab = pb - pa;
                let t = if ab.length_squared() > 1e-12 { ((m - pa).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                let px = (pa + ab * t - m).length();
                if px <= PICK_PIXELS && best.is_none_or(|(bp, _, _)| px < bp) {
                    best = Some((px, it.entity, (a.lerp(b, t) - o).dot(dir)));
                }
            }
        }
        best.map(|(_, e, s)| (e, s))
    }

    /// The point a tool gets from the mouse (`ToolsBase.MousePoint`): a snap within a few pixels (`snaps`), else
    /// where the ray meets a face, else the drawing plane (XZ through the origin).
    fn mouse_point(&self, pos: egui::Pos2) -> Option<(DVec3, Option<&'static str>)> {
        let d = self.design.as_ref()?;
        let moving = |i: usize| self.editor.tool.as_ref().is_some_and(|t| t.preview.is_some() && self.editor.selection.contains(&i));
        let m = glam::DVec2::new(pos.x as f64, pos.y as f64);
        if let Some((p, kind)) = snaps::find(d.entities(), &moving, &self.screen(), m, self.ray_at(pos), self.snaps, self.snap_pixels, self.from_point()) {
            return Some((p, Some(snaps::name(kind))));
        }
        let (o, dir) = self.ray_at(pos);
        if let Some((_, s)) = self.hit(pos) {
            return Some((o + dir * s, None));
        }
        // the drawing plane, y = 0
        (dir.y.abs() > 1e-12).then(|| -o.y / dir.y).filter(|t| *t > 0.0).map(|t| (o + dir * t, None))
    }

    fn screen(&self) -> select::Screen {
        select::Screen {
            vp: self.vp,
            origin: glam::DVec2::new(self.rect.left() as f64, self.rect.top() as f64),
            size: glam::DVec2::new(self.rect.width() as f64, self.rect.height() as f64),
        }
    }

    /// The entities a window from `a` to `b` takes: left to right all inside, right to left crossing.
    fn window_select(&self, a: egui::Pos2, b: egui::Pos2) -> Vec<usize> {
        let v = |p: egui::Pos2| glam::DVec2::new(p.x as f64, p.y as f64);
        self.polygon_select(select::rect(v(a), v(b)), b.x <= a.x)
    }

    /// Select with polyline closed: what is wholly inside the screen polygon, or (`crossing`) touches it.
    fn close_lasso(&mut self, crossing: bool) {
        let Some(l) = self.lasso.take() else { return };
        if l.len() < 3 {
            self.editor.message = "A selection polyline needs three points".into();
            return;
        }
        let poly = l.iter().map(|p| glam::DVec2::new(p.x as f64, p.y as f64)).collect();
        let taken = self.polygon_select(poly, crossing);
        self.editor.message = format!("{} entities in the polyline", taken.len());
        self.editor.pick_window(&taken, Combine::New);
        self.marks_dirty = true;
    }

    fn polygon_select(&self, poly: Vec<glam::DVec2>, crossing: bool) -> Vec<usize> {
        let screen = self.screen();
        let w = select::Window::new(poly, crossing);
        let pts = |vs: &[sumi_geom::Vertex]| -> Vec<DVec3> { vs.iter().map(|v| DVec3::new(v.pos[0] as f64, v.pos[1] as f64, v.pos[2] as f64)).collect() };
        let mut out: Vec<usize> = Vec::new();
        for it in &self.items {
            let (tris, lines) = (pts(&it.geo.tris), pts(&it.geo.lines));
            if w.hit(&screen, select::Shape { lines: &lines, tris: &tris, points: &[] }) && !out.contains(&it.entity) {
                out.push(it.entity);
            }
        }
        out
    }

    /// The keys of the Models tab: what is typed at the cursor, Enter, Esc, Delete, Undo and Redo, F5.
    fn keys(&mut self, ui: &egui::Ui) {
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Text(t) => {
                    if self.editor.tool.is_some() || self.editor.drawing.is_some() || self.editor.grip.is_some() {
                        self.typed.push_str(&t);
                    }
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    let Some(d) = self.design.as_mut() else { return };
                    match key {
                        egui::Key::Z if modifiers.command && modifiers.shift => {
                            self.editor.redo(d);
                        }
                        egui::Key::Z if modifiers.command => {
                            self.editor.undo(d);
                        }
                        egui::Key::Y if modifiers.command => {
                            self.editor.redo(d);
                        }
                        // L: cuts the loop of quads through the edge nearest the cursor, in the first selected mesh
                        egui::Key::L if self.typed.is_empty() && !modifiers.command && self.editor.tool.is_none() && self.editor.drawing.is_none() => {
                            if let (Some((p, _)), Some(&i)) = (self.point, self.editor.selection.first()) {
                                self.editor.message = match d.loop_preview(i, p, 1, 0.5) {
                                    Some(((a, b), _)) => match d.loop_cut(&mut self.editor.history, i, a, b, 1, 0.5) {
                                        Ok(c) => format!("{} faces cut{}", c.faces, if c.closed { " (a closed loop)" } else { "" }),
                                        Err(e) => e,
                                    },
                                    None => "The mesh has no edges".into(),
                                };
                            }
                        }
                        egui::Key::Backspace => {
                            self.typed.pop();
                        }
                        egui::Key::Enter if self.lasso.is_some() => self.close_lasso(modifiers.alt),
                        egui::Key::Enter => {
                            let t = std::mem::take(&mut self.typed);
                            self.editor.typed(&t, d);
                        }
                        egui::Key::Escape => {
                            // the text first, then the window, then the tool or the selection
                            if !self.typed.is_empty() {
                                self.typed.clear();
                            } else if self.lasso.is_some() {
                                self.lasso = None;
                            } else if self.window.is_some() {
                                self.window = None;
                            } else {
                                self.editor.cancel();
                            }
                        }
                        egui::Key::F8 => self.toggles.ortho = !self.toggles.ortho,
                        egui::Key::Delete if self.typed.is_empty() && !modifiers.command && !modifiers.alt => {
                            self.editor.start(Kind::Erase, d);
                        }
                        _ => {}
                    }
                    self.marks_dirty = true;
                }
                _ => {}
            }
        }
    }

    /// The mouse over the view: hover, the tool's points, clicks.
    fn mouse_events(&mut self, ui: &egui::Ui, resp: &egui::Response) -> bool {
        let pos = ui.input(|i| i.pointer.hover_pos()).filter(|p| self.rect.contains(*p));
        let selecting = self.editor.selecting();
        // Fillet, Chamfer, Divide and Break point at what they work on
        self.editor.add_pick = ui.input(|i| i.modifiers.command);
        let picking = self.editor.tool.as_ref().is_some_and(|t| (t.kind.rounds() || t.kind.cuts() || t.kind == Kind::Sweep) && t.stage == 1 || t.kind == Kind::Array && t.stage == crate::array_tool::PATH);
        // the entity under the mouse, while selecting and not moving the view
        let hover = match pos {
            Some(p) if (selecting || picking) && self.window.is_none() && !ui.input(|i| i.pointer.any_down()) => {
                self.hit(p).map(|(e, _)| e)
            }
            _ if ui.input(|i| i.pointer.any_down()) => self.hover,
            _ => None,
        };
        if hover != self.hover {
            self.hover = hover;
            self.editor.hover = hover;
            self.marks_dirty = true;
        }
        let ev = self.mouse.frame(&mut self.orbit, ui, resp);
        if ev.moved {
            self.vp = self.view_proj();
            // a window that was started is let go when the view moves
            self.window = None;
        }
        self.point = pos.and_then(|p| self.mouse_point(p));
        // orthogonal (the toggle, or Ctrl): the point follows the nearest axis from the last one (`FaceWork.OrthoOn`)
        if self.toggles.ortho || ui.input(|i| i.modifiers.command) {
            if let (Some((p, k)), Some(b)) = (self.point, self.from_point()) {
                self.point = Some((ortho_point(b, p), k.filter(|_| false)));
            }
        }
        let Some(d) = self.design.as_mut() else { return ev.moved };
        // the tool follows the mouse (`ToolsBase3D.MouseMove`)
        if let (Some((p, _)), Some(t)) = (self.point, &self.editor.tool) {
            if t.stage > 0 && pos.is_some() {
                self.editor.point(p, false, d);
                self.marks_dirty = true;
            }
        }
        if let (Some((p, _)), true) = (self.point, self.editor.drawing.is_some()) {
            // the plane of the face under the mouse (`fModels`' `Model.CurrentNormal`), else the drawing plane
            let n = pos.and_then(|q| self.face_normal(q)).unwrap_or(crate::edit::PLANE_NORMAL);
            let Some(d) = self.design.as_mut() else { return ev.moved };
            if let Some(b) = &mut self.editor.drawing {
                b.take_plane(n);
            }
            self.editor.point(p, false, d);
            self.marks_dirty = true;
        }
        // a control point being moved: the surface follows the mouse
        if self.editor.grip.is_some() {
            self.marks_dirty = true;
        }
        let near_grip = pos.and_then(|q| self.grip_near(q));
        let Some(d) = self.design.as_mut() else { return ev.moved };
        let Some((b, at)) = ev.click else { return ev.moved };
        let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        if self.lasso.is_some() {
            if b.right {
                self.close_lasso(ui.input(|i| i.modifiers.alt));
            } else if b.left {
                if let Some(l) = self.lasso.as_mut() {
                    l.push(at);
                }
            }
            return ev.moved;
        }
        if b.right {
            // with a tool or drawing, Enter (or the step's default: `cadEntityBuilder.MouseUp`); else the last tool
            // again, on the entity under the mouse, or the last shape again (`RepeatLastTool`)
            if self.editor.tool.is_some() || self.editor.drawing.is_some() || self.editor.grip.is_some() {
                self.editor.enter(d);
            } else {
                match self.editor.last {
                    Some(Again::Edit(_)) => {
                        if let Some(h) = self.hover {
                            if !self.editor.selection.contains(&h) {
                                self.editor.selection = vec![h];
                            }
                            self.editor.again(d);
                        }
                    }
                    Some(Again::Draw(_)) => self.editor.again(d),
                    None => {}
                }
            }
        } else if b.left && self.toggles.orbit {
            // only the view moves
        } else if b.left {
            if !selecting {
                if let Some((p, _)) = self.point {
                    self.editor.point(p, true, d);
                }
            } else if let Some((i, k)) = near_grip.filter(|_| self.window.is_none()) {
                self.editor.take_grip(i, k);
            } else if let Some(a) = self.window.take() {
                // the window ends: big enough to take something, else a click that takes nothing
                let taken = if (at.x - a.x).abs() + (at.y - a.y).abs() > 10.0 { self.window_select(a, at) } else { Vec::new() };
                self.editor.pick_window(&taken, Combine::of(shift, ctrl));
            } else if let Some(h) = self.hover {
                self.editor.pick(h, Combine::of(shift, ctrl));
            } else {
                self.window = Some(at);
            }
        }
        self.marks_dirty = true;
        ev.moved
    }

    /// Where the tool or the shape being drawn measures from: its last point.
    fn from_point(&self) -> Option<DVec3> {
        if let Some(b) = &self.editor.drawing {
            return b.last_point();
        }
        if let Some((i, k)) = self.editor.grip {
            return self.control_points_of(i).0.get(k).copied();
        }
        let t = self.editor.tool.as_ref()?;
        t.pts.last().copied().or(t.base)
    }

    fn control_points_of(&self, i: usize) -> (Vec<DVec3>, usize) {
        self.design.as_ref().and_then(|d| d.entities().get(i)).map(se_core::nurbs::control_points).unwrap_or_default()
    }

    /// The NURBS surface whose grips show: the one selected alone, with nothing else going on.
    fn gripped(&self) -> Option<usize> {
        let e = &self.editor;
        (e.tool.is_none() && e.drawing.is_none() && e.selection.len() == 1).then(|| e.selection[0])
    }

    /// The control point of the selected surface under the mouse.
    fn grip_near(&self, pos: egui::Pos2) -> Option<(usize, usize)> {
        if self.editor.grip.is_some() {
            return None;
        }
        let i = self.gripped()?;
        let screen = self.screen();
        let m = glam::DVec2::new(pos.x as f64, pos.y as f64);
        self.control_points_of(i)
            .0
            .iter()
            .enumerate()
            .filter_map(|(k, p)| screen.project(*p).map(|q| (k, q.distance(m))))
            .filter(|(_, d)| *d <= PICK_PIXELS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| (i, k))
    }

    /// Drawn over the view: the window, the tool's line from its base point, the snap, the text at the cursor.
    fn overlay(&self, ui: &egui::Ui) {
        let painter = ui.painter().with_clip_rect(self.rect);
        let pos = ui.input(|i| i.pointer.hover_pos()).filter(|p| self.rect.contains(*p));
        if let (Some(a), Some(b)) = (self.window, pos) {
            // green a window, red a crossing (`cadSelection.DrawOverlay`)
            let crossing = b.x <= a.x;
            let c = if crossing { egui::Color32::from_rgb(230, 60, 60) } else { egui::Color32::from_rgb(60, 200, 80) };
            let r = egui::Rect::from_two_pos(a, b);
            painter.rect_filled(r, 0.0, c.gamma_multiply(0.12));
            painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, c), egui::StrokeKind::Inside);
        }
        // the faces the Area and Paint tools hold
        if let (Some(t), Some(d)) = (&self.editor.tool, &self.design) {
            let screen = self.screen();
            for &(i, f, _) in &t.faces {
                let Some(e) = d.entities().get(i) else { continue };
                let (faces, _) = sumi_geom::imprint::mesh_of(e);
                let Some(face) = faces.get(f) else { continue };
                let pts: Vec<egui::Pos2> = face.iter().filter_map(|p| screen.project(*p)).map(|q| egui::pos2(q.x as f32, q.y as f32)).collect();
                if pts.len() == face.len() && pts.len() >= 3 {
                    painter.add(egui::Shape::convex_polygon(pts, egui::Color32::from_rgba_unmultiplied(255, 200, 60, 70), egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 200, 60))));
                }
            }
        }
        // the control net of the selected NURBS surface and its grips
        if let Some(i) = self.gripped() {
            let (mut points, row) = self.control_points_of(i);
            if let (Some((_, k)), Some((p, _))) = (self.editor.grip, self.point) {
                if let Some(q) = points.get_mut(k) {
                    *q = p;
                }
            }
            let screen = self.screen();
            let at: Vec<Option<egui::Pos2>> = points.iter().map(|p| screen.project(*p).map(|q| egui::pos2(q.x as f32, q.y as f32))).collect();
            let net = egui::Stroke::new(1.0, egui::Color32::from_rgb(90, 150, 255));
            for (k, p) in at.iter().enumerate() {
                let Some(p) = *p else { continue };
                if (k + 1) % row != 0 {
                    if let Some(Some(q)) = at.get(k + 1) {
                        painter.line_segment([p, *q], net);
                    }
                }
                if let Some(Some(q)) = at.get(k + row) {
                    painter.line_segment([p, *q], net);
                }
                let taken = self.editor.grip.is_some_and(|g| g.1 == k);
                let c = if taken { egui::Color32::from_rgb(255, 170, 40) } else { egui::Color32::from_rgb(90, 150, 255) };
                painter.rect_filled(egui::Rect::from_center_size(p, egui::vec2(7.0, 7.0)), 0.0, c);
            }
        }
        if let Some(l) = &self.lasso {
            let c = egui::Color32::from_rgb(60, 200, 80);
            let mut path = l.clone();
            path.extend(pos);
            if path.len() > 1 {
                painter.add(egui::Shape::line(path, egui::Stroke::new(1.5, c)));
            }
        }
        let screen = self.screen();
        let to = |p: DVec3| screen.project(p).map(|q| egui::pos2(q.x as f32, q.y as f32));
        if let Some((a, b)) = self.editor.drawing.as_ref().and_then(|d| d.rubber()) {
            if let (Some(a), Some(b)) = (to(a), to(b)) {
                painter.line_segment([a, b], egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 170, 40)));
            }
        }
        if let Some(t) = self.editor.tool.as_ref().filter(|t| t.kind.measures()) {
            // the marked points, and the leg to the mouse, in the ruler's green
            let green = egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 160, 90));
            let mut chain: Vec<DVec3> = t.pts.clone();
            if let (Some((p, _)), false) = (self.point, chain.is_empty()) {
                chain.push(p);
            }
            for w in chain.windows(2) {
                if let (Some(a), Some(b)) = (to(w[0]), to(w[1])) {
                    painter.line_segment([a, b], green);
                }
            }
        } else if let (Some(t), Some((p, _))) = (&self.editor.tool, self.point) {
            if let (Some(a), Some(b)) = (t.base.and_then(to), to(p)) {
                painter.line_segment([a, b], egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 170, 40)));
            }
        }
        if let Some((p, Some(kind))) = self.point {
            if let Some(q) = to(p) {
                let s = 5.0;
                painter.rect_stroke(egui::Rect::from_center_size(q, egui::vec2(2.0 * s, 2.0 * s)), 0.0, egui::Stroke::new(1.5, egui::Color32::YELLOW), egui::StrokeKind::Middle);
                painter.text(q + egui::vec2(8.0, 8.0), egui::Align2::LEFT_TOP, kind, egui::FontId::proportional(11.0), egui::Color32::YELLOW);
            }
        }
        // the dimensions' text: the measure (or the text that replaces it) at the middle of the dimension line
        if self.tab == Tab::Models {
            if let Some(d) = &self.design {
                for e in d.entities().iter().filter(|e| e.visible && e.entity.starts_with("DIMENSION")) {
                    let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
                    let Some((a, b, p, _)) = sumi_geom::elements::dimension(e, &pts) else { continue };
                    let u = sumi_geom::elements::dim_dir(e, a, b);
                    let round = matches!(e.entity.as_str(), "DIMENSION_RADIUS" | "DIMENSION_DIAMETER");
                    let (a2, b2) = if round { (p, p) } else { (p + u * (a - p).dot(u), p + u * (b - p).dot(u)) };
                    let measure = sumi_geom::elements::dim_value(e, a, b);
                    let text = match e.drawing() {
                        Some(sumi_file::drawing::Drawing::Dimension(dd)) if !dd.text_override.is_empty() => dd.text_override,
                        _ if e.entity == "DIMENSION_RADIUS" => format!("R{measure:.2}"),
                        _ if e.entity == "DIMENSION_DIAMETER" => format!("\u{2300}{measure:.2}"),
                        _ => format!("{measure:.2}"),
                    };
                    if let Some(q) = to((a2 + b2) / 2.0) {
                        painter.text(q + egui::vec2(0.0, -4.0), egui::Align2::CENTER_BOTTOM, text, egui::FontId::proportional(12.0), egui::Color32::from_rgb(240, 190, 90));
                    }
                }
            }
        }
        // the dynamic input: the distance and angle from the last point, and its legs (`DrawingAids.DrawDynInput`)
        if let (Some(b), Some((p, _))) = (self.from_point(), self.point) {
            if self.toggles.dyn_input || self.toggles.dxy {
                if let (Some(qa), Some(qb)) = (to(b), to(p)) {
                    let v = p - b;
                    let mid = qa + (qb - qa) * 0.5;
                    let mut text = Vec::new();
                    if self.toggles.dyn_input {
                        let ang = v.z.atan2(v.x).to_degrees();
                        let ang = if ang < 0.0 { ang + 360.0 } else { ang };
                        text.push(format!("{:.3}  {:.1}°", v.length(), ang));
                    }
                    if self.toggles.dxy {
                        text.push(format!("dx {:.3}  dy {:.3}  dz {:.3}", v.x, v.z, v.y));
                    }
                    painter.text(mid + egui::vec2(6.0, -6.0), egui::Align2::LEFT_BOTTOM, text.join("\n"), egui::FontId::proportional(12.0), egui::Color32::from_rgb(120, 200, 255));
                }
            }
        }
        // the prompt and what is typed, by the cursor (`DrawingAids.Helper`, `ScreenEntry`)
        if let Some(p) = pos {
            let mut lines = Vec::new();
            if !self.editor.prompt.is_empty() {
                lines.push(self.editor.prompt.clone());
            }
            if !self.typed.is_empty() {
                lines.push(format!("{}_", self.typed));
            }
            if !lines.is_empty() {
                painter.text(p + egui::vec2(16.0, 18.0), egui::Align2::LEFT_TOP, lines.join("\n"), egui::FontId::proportional(12.0), egui::Color32::from_rgb(235, 235, 210));
            }
        }
    }

    /// The tools' bar over the view.
    /// The Models tab: the 3D view.
    fn models_tab(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::Panel::top("views").show(ui, |ui| self.views_row(ui));
        egui::Panel::bottom("models_row").show(ui, |ui| self.models_row(ui));
        if self.items_are_scene {
            self.items_are_scene = false;
            self.build();
            self.needs_fit = true;
        }
        self.models_view(ui, frame.wgpu_render_state());
    }

    /// The view, drawn when there is a GPU (`rs`); without one (the tests) it does all but drawing.
    fn models_view(&mut self, ui: &mut egui::Ui, rs: Option<&egui_wgpu::RenderState>) {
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
        // the keys, then the mouse: the camera's movement (Gambas sumi-e's, nav), hover, the tools
        // not what is being written in the assistant or another box
        if (resp.hovered() || resp.has_focus()) && !ui.ctx().egui_wants_keyboard_input() {
            self.keys(ui);
        }
        let letters = self.typed.is_empty() && self.editor.tool.is_none() && self.editor.drawing.is_none();
        let (rect, vp) = (self.rect, self.vp);
        let moved = self.mouse_events(ui, &resp)
            | nav::wheel(&mut self.orbit, ui, &resp, rect, vp)
            | (resp.hovered() && nav::keys(&mut self.orbit, ui.ctx(), rect, vp, letters));
        // a box the Select by volume tool chose: what is wholly in it (or, crossing, touches it) is selected
        if let Some((lo, hi, crossing)) = self.editor.box_request.take() {
            let mut taken: Vec<usize> = Vec::new();
            for it in self.items.iter().filter(|i| i.entity != usize::MAX) {
                let inside = it.lo.cmpge(lo).all() && it.hi.cmple(hi).all();
                let touches = it.lo.cmple(hi).all() && it.hi.cmpge(lo).all();
                if (inside || crossing && touches) && !taken.contains(&it.entity) {
                    taken.push(it.entity);
                }
            }
            let combine = if self.editor.add_pick { Combine::Add } else { Combine::New };
            self.editor.pick_window(&taken, combine);
            self.editor.message = format!("{} entities in the box", taken.len());
            self.marks_dirty = true;
            ui.ctx().request_repaint();
        }
        if self.was_moving && !moved {
            ui.ctx().request_repaint();
        }
        self.was_moving = moved;
        if moved {
            self.vp = self.view_proj();
            ui.ctx().request_repaint();
        }
        // an edit changed the Model: built again, and what is selected is still there
        if self.design.as_ref().is_some_and(|d| d.rebuild) {
            self.build();
            let n = self.design.as_ref().map_or(0, |d| d.entities().len());
            self.editor.selection.retain(|&i| i < n);
            self.hover = None;
        }
        let Some(rs) = rs else {
            self.overlay(ui);
            return;
        };
        self.upload(rs);
        self.upload_marks(rs);
        let ppp = ui.ctx().pixels_per_point();
        let size = [(rect.width() * ppp).round() as u32, (rect.height() * ppp).round() as u32];
        let f = view::Frame {
            vp: self.vp,
            proj: self.proj(),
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
        // while the camera moves: half size and no occlusion; the draw when it stops is the full one
        let size = if moved { [(size[0] / 2).max(1), (size[1] / 2).max(1)] } else { size };
        r.ao = if moved { Default::default() } else { f.ao() };
        // the material and texture views are renderings: no edges
        r.no_edges = matches!(self.mode, Mode::Textured | Mode::Shadows);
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
        if self.window_mode {
            self.window_shot(ui.ctx());
        } else if let Some(path) = self.shot.clone() {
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
        self.overlay(ui);
        self.stl_window(ui.ctx());
    }

    /// The Export STL window: the selection (or everything) as pieces for a slicer.
    fn stl_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.stl.take() else { return };
        let mut open = true;
        let mut run = false;
        egui::Window::new("Export STL").open(&mut open).resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Scale");
                ui.add(egui::TextEdit::singleline(&mut w.scale).desired_width(60.0));
                ui.label("(20 or 1:20)");
            });
            ui.checkbox(&mut w.flip, "Upside down (a table prints best on its top)");
            ui.horizontal(|ui| {
                ui.label("Overlap, mm per side");
                ui.add(egui::DragValue::new(&mut w.overlap).range(0.0..=5.0).speed(0.01));
            });
            ui.label(if self.editor.selection.is_empty() { "All the solids" } else { "The selection" });
            if ui.button("Export…").clicked() {
                run = true;
            }
            if !w.said.is_empty() {
                ui.separator();
                ui.label(&w.said);
            }
        });
        if run {
            w.said = self.export_stl(&w);
        }
        if open {
            self.stl = Some(w);
        }
    }

    fn export_stl(&mut self, w: &StlWin) -> String {
        let scale = se_core::stl::parse_scale(&w.scale);
        let sel: std::collections::HashSet<usize> = self.editor.selection.iter().copied().collect();
        let pieces = self.stl_pieces(&sel);
        if self.design.is_none() {
            return "No design".into();
        }
        match se_core::stl::export(&pieces, scale, w.flip, w.overlap, 0.8) {
            Err(e) => e,
            Ok((bytes, r)) => {
                let Some(f) = rfd::FileDialog::new().add_filter("STL", &["stl"]).set_file_name("piece.stl").save_file() else { return String::new() };
                if let Err(e) = std::fs::write(&f, bytes) {
                    return format!("{}: {e}", f.display());
                }
                let mut said = format!("{} pieces, {} triangles, {} x {} x {} mm", r.pieces, r.triangles, r.size[0], r.size[1], r.size[2]);
                if !r.open.is_empty() {
                    said += &format!("\nNot closed (a slicer can mend only small holes): {}", r.open.join(", "));
                }
                if !r.thin.is_empty() {
                    said += &format!("\nThinner than 0.8 mm: {}", r.thin.join(", "));
                }
                if !r.skipped.is_empty() {
                    said += &format!("\nWithout triangles: {}", r.skipped.join(", "));
                }
                said
            }
        }
    }

    /// The triangles of each solid of `only` (none: all), by entity id.
    fn stl_pieces(&self, only: &std::collections::HashSet<usize>) -> Vec<(String, Vec<[DVec3; 3]>)> {
        let Some(d) = &self.design else { return Vec::new() };
        let ents = d.entities();
        self.items
            .iter()
            .filter(|i| !i.is_2d && (only.is_empty() || only.contains(&i.entity)))
            .map(|i| {
                let v = |k: usize| DVec3::new(i.geo.tris[k].pos[0] as f64, i.geo.tris[k].pos[1] as f64, i.geo.tris[k].pos[2] as f64);
                let tris = (0..i.geo.tris.len() / 3).map(|t| [v(t * 3), v(t * 3 + 1), v(t * 3 + 2)]).collect();
                (ents.get(i.entity).map(|e| e.id.clone()).unwrap_or_default(), tris)
            })
            .collect()
    }

    /// `Isolation.Close`: back to the whole Model.
    fn close_isolation(&mut self, keep: bool) {
        let (Some(iso), Some(d)) = (self.isolation.take(), self.design.as_mut()) else { return };
        self.editor.floor = 0;
        self.editor.selection.clear();
        iso.close(keep, &mut self.editor.history, d);
        self.build();
        self.needs_fit = true;
    }

    /// UNION / SUBTRACT / INTERSECT on the selection: the first selected is the body, the others the tools.
    fn boolean(&mut self, op: Op) {
        let Some(d) = self.design.as_mut() else { return };
        let (body, tools) = se_core::boolean::split(&self.editor.selection, op, &self.editor.selection[1..]);
        let r = d.boolean(&mut self.editor.history, &body, &tools, op, false);
        self.editor.message = match r {
            Ok(done) => {
                self.editor.selection = done.modified.clone();
                format!("{} modified, {} deleted", done.modified.len(), done.deleted.len())
            }
            Err(e) => e,
        };
    }

    /// The row of buttons above the tabs (`pnlToolbarTop`): there is no menu bar, as in the Gambas program.
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        use gui::tool_button as tb;
        sumi_ui::icons::set_dark(ui.visuals().dark_mode);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
            let can = self.design.is_some();
            if tb(ui, "actions/document-new.svg", "New: a design from the starter project", false, true).clicked() {
                if let Some(p) = base_project().filter(|p| p.exists()) {
                    self.open(&p);
                    self.path = None;
                    self.set_template();
                }
            }
            if tb(ui, "actions/document-open.svg", "Open a sumi-e project (the arrow: recent files)", false, true).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("sumi-e", &["sumi-proj"]).pick_file() {
                    self.open_remembered(&f);
                }
            }
            self.recent_menu(ui);
            if tb(ui, "actions/document-save.svg", "Save", false, can && self.path.is_some() && !self.template).clicked() {
                if let Some(p) = self.path.clone() {
                    self.save_as(&p);
                }
            }
            if tb(ui, "actions/document-save-as.svg", "Save as", false, can).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("sumi-e", &["sumi-proj"]).save_file() {
                    self.save_as(&f);
                }
            }
            if tb(ui, "actions/document-export.svg", "Export STL for 3D printing", false, can).clicked() {
                self.stl = Some(StlWin { scale: "1".into(), flip: false, overlap: 0.05, said: String::new() });
            }
            ui.separator();
            if tb(ui, "actions/configure.svg", "Preferences", self.prefs.is_some(), true).clicked() {
                let p = prefs::Prefs::load();
                self.prefs = Some(prefs::Window { saved: p.clone(), edit: p, message: String::new() });
            }
            ui.separator();
            if tb(ui, "actions/zoom-fit-drawing.svg", "Zoom to view all the drawing", false, can).clicked() {
                self.needs_fit = true;
            }
            ui.separator();
            if let Some(d) = self.design.as_mut() {
                if tb(ui, "actions/edit-undo.svg", "Undo (Ctrl+Z)", false, self.editor.history.can_undo()).clicked() {
                    self.editor.undo(d);
                    self.marks_dirty = true;
                }
                if tb(ui, "actions/edit-redo.svg", "Redo (Ctrl+Y)", false, self.editor.history.can_redo()).clicked() {
                    self.editor.redo(d);
                    self.marks_dirty = true;
                }
            }
            ui.separator();
            if tb(ui, "cad/set-levels.svg", "Layer table: show, freeze and lock the layers", self.layer_table, can).clicked() {
                self.layer_table = !self.layer_table;
            }
            ui.separator();
            if tb(ui, "actions/help-about.svg", "About this program", false, true).clicked() {
                self.about = !self.about;
            }
            if tb(ui, "actions/bug-report.svg", "Report a problem", false, true).clicked() {
                self.manual_report();
            }
        });
    }
}

#[cfg(test)]
impl App {
    /// A window without GPU, for the tests: the Models tab with this design.
    fn headless(d: Design) -> App {
        let mut app = App {
            tab: Tab::Models,
            mode: Mode::Textured,
            shot: None,
            path: None,
            design: None,
            items: Vec::new(),
            bounds: None,
            not_drawn: Vec::new(),
            missing: Vec::new(),
            textures: Textures::default(),
            own_textures: Vec::new(),
            textures_tab: TexturesTab::default(),
            materials_tab: MaterialsTab::new(config_dir().map(|d| d.join("materials.json"))),
            orbit: gl_camera(),
            mouse: MouseNav::default(),
            editor: Editor::default(),
            hover: None,
            window: None,
            lasso: None,
            typed: String::new(),
            point: None,
            stl: None,
            scenes: Default::default(),
            assets_tab: Default::default(),
            renders: Default::default(),
            env: Default::default(),
            sounds: Default::default(),
            audio: Default::default(),
            ai: Default::default(),
            auto_render: false,
            was_moving: false,
            has_sway: false,
            model_history: Default::default(),
            rename: None,
            alter: None,
            layer_table: false,
            command: String::new(),
            prefs: None,
            snap_pixels: 10.0,
            close_iso: false,
            props_tab: 0,
            about: false,
            window_mode: false,
            report_win: None,
            recovered: Some(sumi_report::report::recovered_files(&crate::errors::recovery_dir(), "sumi-proj")),
            waiting: false,
            hosted: false,
            template: false,
            items_are_scene: false,
            isolation: None,
            marks_dirty: true,
            snaps: snaps::DEFAULT,
            renderer: None,
            scene_dirty: true,
            needs_fit: true,
            rect: egui::Rect::NOTHING,
            vp: DMat4::IDENTITY,
            status: String::new(),
            frames: 0,
            toggles: Toggles::default(),
        };
        app.design = Some(d);
        app.build();
        app
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // a panic in a frame is caught: the design is saved and the report shown (errors.rs, Gambas' ErrorReport)
        if self.crash_mode() {
            let ctx = ui.ctx().clone();
            self.report_window(&ctx, Some(ui));
            return;
        }
        if let Err(c) = sumi_report::report::guard(|| self.frame(ui, frame)) {
            self.crashed(c);
            ui.ctx().request_repaint();
        }
    }
}

impl App {
    fn frame(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.report_window(&ctx, None);
        self.recovery_window(&ctx);
        crate::errors::crash_test(self.design.as_mut());
        self.rename_window(&ctx);
        self.alter_window(&ctx);
        self.layer_window(&ctx);
        self.prefs_window(&ctx);
        self.ai_poll(&ctx);
        self.ai_window(&ctx);
        self.close_iso_window(&ctx);
        if self.about {
            egui::Window::new("About sumi-e").open(&mut self.about).collapsible(false).resizable(false).show(&ctx, |ui| {
                ui.heading("sumi-e");
                ui.label(format!("Version {} (Rust)", env!("SUMI_BUILD_VERSION")));
                ui.label("Models, scenes and renders: the Rust port of the Gambas program.");
            });
        }
        egui::Panel::top("menu").show(ui, |ui| self.top_bar(ui));
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, (t, name)) in TABS.into_iter().enumerate() {
                    let on = matches!(t, Tab::Models | Tab::Scenes | Tab::Textures | Tab::Materials | Tab::Assets | Tab::Renders | Tab::Environment | Tab::Sounds | Tab::Sprites);
                    let b = ui.add_enabled(on, egui::Button::selectable(self.tab == t, name));
                    if b.clicked() && self.tab != t {
                        self.switch_tab(i);
                    }
                }
            });
        });
        if self.tab == Tab::Models {
            egui::Panel::left("side_tools").exact_size(gui::BUTTON * 4.0 + 28.0).resizable(false).show(ui, |ui| self.models_left(ui));
            egui::Panel::right("props").default_size(260.0).show(ui, |ui| self.models_right(ui));
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.tab == Tab::Models {
                    for (label, tip, on) in [
                        ("DYN", "Dynamic input: the distance and angle from the last point, at the cursor", &mut self.toggles.dyn_input),
                        ("DXY", "The legs dx, dy and dz from the last point", &mut self.toggles.dxy),
                        ("ORBIT", "A left press only turns the view: it doesn't select or give points", &mut self.toggles.orbit),
                        ("ORTHO", "Orthogonal (F8, or Ctrl while drawing): the point follows the nearest axis from the last one", &mut self.toggles.ortho),
                    ] {
                        if ui.add(egui::Button::selectable(*on, label)).on_hover_text(tip).clicked() {
                            *on = !*on;
                        }
                    }
                    ui.separator();
                    let r = ui.add(egui::TextEdit::singleline(&mut self.command).hint_text("Command").desired_width(110.0));
                    let r = r.on_hover_text("A command and Enter: line, circle, move, copy, offset, fillet, union, undo... (L, CC, M, FF are short for them)");
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.command.trim().is_empty() {
                        let text = std::mem::take(&mut self.command);
                        if ui.input(|i| i.modifiers.command) {
                            self.ai_ask_text(ui.ctx(), &text);
                        } else {
                            self.run_command(&text);
                        }
                    }
                    if ui.selectable_label(self.ai.open, "AI").on_hover_text("The assistant (Claude): ask in words; Ctrl+Enter in the command box sends it there").clicked() {
                        self.ai.open = !self.ai.open;
                    }
                    ui.separator();
                }
                if !self.editor.message.is_empty() {
                    ui.colored_label(egui::Color32::from_rgb(240, 180, 90), &self.editor.message);
                    ui.separator();
                }
                if self.design.as_ref().is_some_and(|d| d.dirty) {
                    ui.label("Modified");
                    ui.separator();
                }
                ui.label(&self.status);
                let lost = self.textures.missing();
                if !lost.is_empty() {
                    ui.separator();
                    ui.label(format!("Texture maps not found: {}", lost.join(", ")));
                }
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
        // the scene's sounds are heard only while it is on screen
        if self.tab != Tab::Scenes {
            self.audio.stop_scene();
        }
        // the library's people are read again after other tabs, which may have changed them
        if !matches!(self.tab, Tab::Sprites | Tab::Scenes) {
            self.sounds.people = None;
        }
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Models => self.models_tab(ui, frame),
            Tab::Scenes => self.scenes_tab(ui, frame),
            Tab::Renders => self.renders_tab(ui, frame),
            Tab::Environment => self.environment_tab(ui, frame),
            Tab::Sounds => self.sounds_tab(ui),
            Tab::Sprites => self.sprites_tab(ui),
            Tab::Assets => {
                self.window_shot(ui.ctx());
                let mut folders = self.textures.places.assets.clone();
                if folders.is_empty() {
                    folders.extend(config_dir().map(|d| d.join("assets")));
                }
                if let Some(crate::assets_tab::Do::Place(info)) = self.assets_tab.show(ui, &folders) {
                    if let Some(d) = self.design.as_mut() {
                        self.assets_tab.status = match d.place_asset(&mut self.editor.history, &info, [0.0; 3]) {
                            Ok(_) => format!("{} is in the Model, at the origin", info.name),
                            Err(e) => e,
                        };
                        self.editor.message = self.assets_tab.status.clone();
                    } else {
                        self.assets_tab.status = "Open a design first".into();
                    }
                }
            }
            Tab::Textures => {
                self.window_shot(ui.ctx());
                let places = self.textures.places.clone();
                let out = self.textures_tab.ui(ui, &mut self.design, &mut self.editor, self.path.as_deref(), &places);
                if out.changed {
                    self.textures_changed();
                }
                if let Some(i) = out.leave {
                    self.tab = TABS[i].0;
                }
            }
            Tab::Materials => {
                self.window_shot(ui.ctx());
                if let Some(design) = self.design.as_mut() {
                    let mut host = crate::materials_tab::MatHost {
                        design,
                        textures: &mut self.textures,
                        path: self.path.as_deref(),
                        status: &mut self.status,
                        editor: &mut self.editor,
                    };
                    self.materials_tab.show(ui, &mut host);
                }
            }
        });
    }
}

impl App {
    /// `--shot` on a tab without the 3D view: the whole window, after a few frames.
    fn window_shot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        if self.frames == 5 {
            let c = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let px: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Err(e) = save_png(&path, img.size[0] as u32, img.size[1] as u32, &px) {
                    eprintln!("{}: {e}", path.display());
                }
                c.send_viewport_cmd(egui::ViewportCommand::Close);
                c.request_repaint();
            })));
        }
    }

    /// Shows a tab by its name (`--tab`).
    pub fn tab_named(&mut self, name: &str) {
        if let Some(i) = TABS.iter().position(|(_, n)| n.eq_ignore_ascii_case(name)) {
            self.switch_tab(i);
        }
    }

    /// To tab `i` (`fMain`'s tabs: the Textures tab asks first about a changed library texture, and is shown
    /// afresh).
    pub fn switch_tab(&mut self, i: usize) {
        if self.tab == Tab::Textures && !self.textures_tab.leave(i) {
            return;
        }
        self.tab = TABS[i].0;
        if !matches!(self.tab, Tab::Renders | Tab::Scenes) {
            self.scenes.mode_override = None;
        }
        if self.tab != Tab::Environment && self.scenes.env_override.take().is_some() {
            self.scenes.dirty = true;
        }
        if self.tab == Tab::Textures {
            let places = self.textures.places.clone();
            self.textures_tab.activate(self.design.as_ref(), self.path.as_deref(), &places);
        }
    }

    /// The design's textures changed: found again, and the model redrawn with them.
    fn textures_changed(&mut self) {
        if let Some(d) = &mut self.design {
            self.textures.find(&d.project, self.path.as_deref().and_then(Path::parent));
            d.rebuild = true;
        }
    }
}

/// Where the texture and asset libraries are (`config.json`'s `TextureFolders`, `AssetFolders`).
fn places() -> sumi_file::pack::Places {
    config_dir().map(|c| sumi_file::pack::Places::from_config(&c.join("config.json"))).unwrap_or_default()
}

/// `BaseProject.OpenAtStart`: the starter project of the user's folder (`<config>/base/base.sumi-proj`), if there is one,
/// is opened as a template. (Making it when it is missing, with its commands, isn't ported.)
pub fn base_project() -> Option<PathBuf> {
    config_dir().map(|d| d.join("base").join("base.sumi-proj")).filter(|p| p.is_file())
}

/// `main`: the starter textures the first library lacks are made (in the background: it takes some seconds).
pub fn make_starter_textures() {
    if let Some(lib) = places().textures.first().cloned() {
        std::thread::spawn(move || {
            let made = se_core::procedural::make_missing(&lib, 512);
            if !made.is_empty() {
                eprintln!("Made {} procedural textures in {}", made.len(), lib.display());
            }
        });
    }
}

/// How near (pixels) an end point catches the mouse.
/// How near (pixels) a line is under the mouse.
const PICK_PIXELS: f64 = 5.0;

fn to_d(p: [f32; 3]) -> DVec3 {
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

fn nav_ndc(rect: egui::Rect, pos: egui::Pos2) -> (f64, f64) {
    (((pos.x - rect.left()) / rect.width() * 2.0 - 1.0) as f64, (1.0 - (pos.y - rect.top()) / rect.height() * 2.0) as f64)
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
/// Puts a file first in the recent files (`FilesLastOpen1`... of `config.json`, shared with the other programs).
pub fn remember(path: &Path) {
    // a test's file is not one of the user's recent ones
    if cfg!(test) {
        return;
    }
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = config_dir() {
        let _ = sumi_recent::add_recent(&dir, &full.to_string_lossy());
    }
}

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

#[cfg(test)]
mod tests {
    //! The Models tab driven as a user would: the mouse and the keys as egui events, one frame each, no GPU.
    use super::*;
    use sumi_file::library;

    struct Run {
        ctx: egui::Context,
        app: App,
        pos: egui::Pos2,
        mods: egui::Modifiers,
    }

    impl Run {
        fn new(d: Design) -> Run {
            let mut r = Run { ctx: egui::Context::default(), app: App::headless(d), pos: egui::pos2(400.0, 300.0), mods: Default::default() };
            r.frame(vec![]);
            r.frame(vec![]);
            r
        }

        fn frame(&mut self, mut events: Vec<egui::Event>) {
            events.insert(0, egui::Event::ModifiersChanged(self.mods));
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| app.models_view(ui, None));
            });
            out.textures_delta.clear();
        }

        /// Where a world point is on the screen now.
        fn at(&self, p: DVec3) -> egui::Pos2 {
            let q = self.app.screen().project(p).unwrap();
            egui::pos2(q.x as f32, q.y as f32)
        }

        fn hover(&mut self, p: egui::Pos2) {
            self.pos = p;
            self.frame(vec![egui::Event::PointerMoved(p)]);
            self.frame(vec![]);
        }

        fn click_with(&mut self, p: egui::Pos2, button: egui::PointerButton) {
            self.hover(p);
            let mods = self.mods;
            let ev = |pressed| egui::Event::PointerButton { pos: p, button, pressed, modifiers: mods };
            self.frame(vec![ev(true)]);
            self.frame(vec![ev(false)]);
            self.frame(vec![]);
        }

        fn click(&mut self, p: egui::Pos2) {
            self.click_with(p, egui::PointerButton::Primary);
        }

        fn key(&mut self, key: egui::Key) {
            let mods = self.mods;
            let ev = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: mods };
            self.frame(vec![ev(true), ev(false)]);
        }

        fn typed(&mut self, s: &str) {
            self.frame(vec![egui::Event::Text(s.into())]);
            self.key(egui::Key::Enter);
        }

        fn ids(&self) -> Vec<String> {
            let d = self.app.design.as_ref().unwrap();
            self.app.editor.selection.iter().map(|&i| d.entities()[i].id.clone()).collect()
        }
    }

    /// Two boxes side by side on the ground, 1 m each, 3 m apart, and a line in front of them.
    fn design() -> Design {
        let cube = |x: f64| {
            let f = |a: [f64; 12]| serde_json::json!(a);
            let (x0, x1) = (x, x + 1.0);
            serde_json::json!([
                f([x0, 0., 0., x1, 0., 0., x1, 0., 1., x0, 0., 1.]), f([x0, 1., 0., x0, 1., 1., x1, 1., 1., x1, 1., 0.]),
                f([x0, 0., 0., x0, 1., 0., x1, 1., 0., x1, 0., 0.]), f([x0, 0., 1., x1, 0., 1., x1, 1., 1., x0, 1., 1.]),
                f([x0, 0., 0., x0, 0., 1., x0, 1., 1., x0, 1., 0.]), f([x1, 0., 0., x1, 1., 0., x1, 1., 1., x1, 0., 1.])
            ])
        };
        let j = serde_json::json!({"format": "sumi-e", "version": 30, "Models": [{"name": "Model", "entities": [
            {"entity": "MESH", "id": "B1", "layer": "0", "visible": true, "pts": [0, 0, 0], "faces": cube(0.0)},
            {"entity": "MESH", "id": "B2", "layer": "0", "visible": true, "pts": [3, 0, 0], "faces": cube(3.0)},
            {"entity": "LINE", "id": "L1", "layer": "0", "visible": true, "pts": [2, 0, 3, 3, 0, 3]}
        ]}]});
        Design::load_bytes(j.to_string().as_bytes(), &library::defaults()).unwrap()
    }

    #[test]
    fn an_assistants_script_changes_the_model_as_one_undo() {
        let mut r = Run::new(design());
        let n = r.app.design.as_ref().unwrap().entities().len();
        let script = serde_json::json!({"message": "Two lines.", "steps": [
            {"tool": "add_entities", "input": {"entities": [{"entity": "LINE", "pts": [0, 0, 2, 1, 0, 2]}]}},
            {"tool": "add_entities", "input": {"entities": [{"entity": "LINE", "pts": [0, 0, 3, 1, 0, 3]}]}}]});
        r.app.ai_run_script(&egui::Context::default(), &script, false);
        let d = r.app.design.as_mut().unwrap();
        assert_eq!(d.entities().len(), n + 2);
        assert!(r.app.editor.undo(d));
        assert_eq!(d.entities().len(), n);
    }

    #[test]
    fn an_assistant_reaches_the_window_models_views_and_files() {
        let dir = std::env::temp_dir().join(format!("se-ai-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = Run::new(design());
        let ctx = egui::Context::default();
        let run = |app: &mut App, steps: serde_json::Value| {
            app.ai_run_script(&ctx, &serde_json::json!({"message": "", "steps": steps}), false);
        };
        run(&mut r.app, serde_json::json!([
            {"tool": "add_entities", "input": {"entities": [{"entity": "PARALLELEPIPED", "pts": [0, 0, 0, 1, 0, 0, 1, 0, 1, 0, 0, 1], "props": {"dy": 1}}]}},
            {"tool": "set_view", "input": {"view": "top", "mode": "wireframe", "grid": false, "snaps": ["end"]}},
            {"tool": "export_stl", "input": {"file": dir.join("a.stl"), "all": true}},
            {"tool": "save_design", "input": {"file": dir.join("a.sumi-proj")}},
            {"tool": "set_model", "input": {"name": "Second", "create": true}},
        ]));
        assert!(dir.join("a.stl").is_file() && dir.join("a.sumi-proj").is_file());
        assert_eq!((r.app.mode, r.app.toggles.no_grid, r.app.snaps), (Mode::Wireframe, true, snaps::END));
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.project.models[d.model_index().unwrap()].name, "Second");
        assert!(d.entities().is_empty());
        // the Model with the box into the scene, so that there is something to see
        let first = r.app.design.as_ref().unwrap().project.models[0].name.clone();
        run(&mut r.app, serde_json::json!([
            {"tool": "add_scene_item", "input": {"type": "model", "what": first}},
            {"tool": "render_scene", "input": {"file": dir.join("a.png"), "samples": 1, "resolution": "64x64"}},
        ]));
        let t0 = std::time::Instant::now();
        while !dir.join("a.png").is_file() && t0.elapsed().as_secs() < 30 {
            std::thread::yield_now();
        }
        assert!(dir.join("a.png").is_file(), "the render is written");
        run(&mut r.app, serde_json::json!([{"tool": "set_model", "input": {"name": "Second", "delete": true}}]));
        assert_eq!(r.app.design.as_ref().unwrap().model_tabs().len(), 2, "deleting waits for the user's yes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn divide_cuts_the_line_pointed_at_and_break_removes_a_piece() {
        let mut r = Run::new(design());
        let n = r.app.design.as_ref().unwrap().entities().len();
        r.app.editor.start(Kind::Divide, r.app.design.as_mut().unwrap());
        // pointing at nothing says so; at the line (2,0,3)-(3,0,3) it takes it
        let on_line = r.at(DVec3::new(2.5, 0.0, 3.0));
        r.hover(on_line);
        r.click(on_line);
        assert_eq!(r.app.editor.tool.as_ref().unwrap().stage, 2, "{}", r.app.editor.message);
        r.typed("2.5,0,3");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities().len(), n + 1, "{}", r.app.editor.message);
        assert_eq!(r.app.editor.tool.as_ref().unwrap().stage, 1);
        r.app.editor.cancel();
        assert!(r.app.editor.tool.is_none());
    }

    #[test]
    fn revolve_turns_the_selected_line_into_a_mesh() {
        let mut r = Run::new(design());
        let n = r.app.design.as_ref().unwrap().entities().len();
        let line = r.app.design.as_ref().unwrap().entities().iter().position(|e| e.id == "L1").unwrap();
        r.app.editor.selection = vec![line];
        r.app.editor.start(Kind::Revolve, r.app.design.as_mut().unwrap());
        r.hover(r.at(DVec3::new(0.5, 0.5, 0.5)));
        assert!(r.app.editor.prompt.contains("First point of the axis"), "{}", r.app.editor.prompt);
        r.typed("0,0,0");
        r.typed("");
        assert!(r.app.editor.prompt.contains("Angle [360]"), "{}", r.app.editor.prompt);
        r.typed("");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities().len(), n + 1, "{}", r.app.editor.message);
        assert_eq!(d.entities()[n].entity, "MESH");
    }

    #[test]
    fn a_3d_text_is_typed_in_and_can_be_picked() {
        let mut r = Run::new(design());
        let n = r.app.design.as_ref().unwrap().entities().len();
        r.app.editor.drawing = Some(crate::draw::Builder::new(se_core::draw::Shape::Text, DVec3::Y, "0", "CONTINUOUS"));
        r.hover(r.at(DVec3::new(0.5, 1.0, 0.5)));
        r.typed("-1,0,4");
        r.typed("");
        r.typed("0.5");
        r.typed("0.1");
        r.typed("Lobby, 2");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities().len(), n + 1, "{}", r.app.editor.message);
        let e = &d.entities()[n];
        assert_eq!((e.entity.as_str(), e.sparam.as_ref().unwrap()[0].as_str()), ("TEXT", "Lobby, 2"), "commas and all");
        assert_eq!(e.fparam.as_ref().unwrap()[..3], [0.5, 0.0, 0.1]);
        // it shows and is picked like a solid (a machine without fonts draws nothing)
        let e = e.clone();
        r.frame(vec![]);
        assert!(se_core::text3d::geometry(&e).is_empty() || r.app.items.iter().any(|it| it.entity == n && !it.geo.tris.is_empty()));
    }

    #[test]
    fn a_nurbs_surface_is_drawn_fitted_and_reshaped_by_a_grip() {
        let mut r = Run::new(design());
        let n = r.app.design.as_ref().unwrap().entities().len();
        r.app.editor.drawing = Some(crate::draw::Builder::new(se_core::draw::Shape::Nurbs, DVec3::Y, "0", "CONTINUOUS"));
        r.hover(r.at(DVec3::new(0.5, 1.0, 0.5)));
        r.typed("1,0,2");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities()[n].entity, "NURBSSURFACE", "{}", r.app.editor.message);
        assert_eq!(r.app.editor.selection, [n]);
        // its first control point is at the base point: click it, then type where it goes
        let corner = r.at(DVec3::new(1.0, 0.0, 2.0));
        r.click(corner);
        assert_eq!(r.app.editor.grip, Some((n, 0)), "{}", r.app.editor.message);
        r.typed("@0,1,0");
        assert_eq!(r.app.editor.grip, None);
        let p = se_core::nurbs::control_points(&r.app.design.as_ref().unwrap().entities()[n]).0[0];
        assert!(p.distance(DVec3::new(1.0, 1.0, 2.0)) < 1e-6, "{p}");
        // from the faces of the first box: all six, a 4 x 4 net, keeping them
        r.app.editor.selection = vec![0];
        r.app.editor.start(Kind::NurbsFit, r.app.design.as_mut().unwrap());
        assert!(r.app.editor.prompt.contains("6 faces"), "{}", r.app.editor.prompt);
        let top = r.at(DVec3::new(0.5, 1.0, 0.5));
        r.hover(top);
        r.click(top);
        assert!(r.app.editor.prompt.contains("1 faces"), "{}", r.app.editor.prompt);
        r.typed("");
        r.typed("4");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities().len(), n + 2, "{}", r.app.editor.message);
        assert_eq!(se_core::nurbs::control_points(&d.entities()[n + 1]).0.len(), 16);
        assert_eq!(d.entities()[0].entity, "MESH");
    }

    #[test]
    fn shell_leaves_the_clicked_face_open() {
        let mut r = Run::new(design());
        let faces = |r: &Run| r.app.design.as_ref().unwrap().entities()[0].extra["faces"].as_array().unwrap().len();
        r.app.editor.selection = vec![0];
        r.app.editor.start(Kind::Shell, r.app.design.as_mut().unwrap());
        let top = r.at(DVec3::new(0.5, 1.0, 0.5));
        r.hover(top);
        r.click(top);
        assert!(r.app.editor.prompt.contains("1 faces open"), "{} / {}", r.app.editor.prompt, r.app.editor.message);
        r.typed("");
        r.typed("0.1");
        // five faces outside, five inside, four strips around the hole
        assert_eq!(faces(&r), 14, "{}", r.app.editor.message);
        assert!(r.app.editor.tool.is_none());
    }

    #[test]
    fn area_adds_the_faces_clicked() {
        let mut r = Run::new(design());
        r.app.editor.start(Kind::Area, r.app.design.as_mut().unwrap());
        let top = r.at(DVec3::new(0.5, 1.0, 0.5));
        r.hover(top);
        r.click(top);
        assert!(r.app.editor.prompt.contains("1 faces: 1.000"), "{} / {}", r.app.editor.prompt, r.app.editor.message);
        r.typed("");
        assert_eq!(r.app.editor.message, "Area = 1.000 m² (1 faces)");
    }

    #[test]
    fn paint_puts_a_finish_on_the_faces_clicked() {
        let mut r = Run::new(design());
        r.app.design.as_mut().unwrap().project.finishes.push(sumi_file::model::Finish { name: "Plaster".into(), ..Default::default() });
        r.app.editor.start(Kind::Paint, r.app.design.as_mut().unwrap());
        let top = r.at(DVec3::new(0.5, 1.0, 0.5));
        r.hover(top);
        r.click(top);
        r.typed("nonsense");
        assert!(r.app.editor.message.contains("Plaster"), "{}", r.app.editor.message);
        r.typed("plaster");
        assert_eq!(r.app.editor.message, "1 faces got Plaster");
        let f = r.app.design.as_ref().unwrap().entities()[0].extra["face_finishes"].as_array().unwrap().iter().filter(|x| x.as_str() == Some("Plaster")).count();
        assert_eq!(f, 1);
    }

    #[test]
    fn trim_cuts_the_selection_by_a_plane() {
        let mut r = Run::new(design());
        r.app.editor.selection = vec![0];
        r.app.editor.start(Kind::Trim, r.app.design.as_mut().unwrap());
        r.hover(r.at(DVec3::new(0.5, 0.5, 0.5)));
        // a vertical plane through x = 0.5 (two points, then square to the drawing plane)
        r.typed("0.5,0,0");
        r.typed("0.5,0,1");
        r.typed("");
        assert!(r.app.editor.prompt.contains("Click the side to keep"), "{}", r.app.editor.prompt);
        r.typed("b");
        let n = r.app.design.as_ref().unwrap().entities().len();
        assert!(n >= 4, "{} {}", n, r.app.editor.message);
        assert!(r.app.editor.message.contains("cut"), "{}", r.app.editor.message);
    }

    #[test]
    fn select_by_volume_takes_what_is_wholly_inside() {
        let mut r = Run::new(design());
        r.app.editor.start(Kind::SelectBox, r.app.design.as_mut().unwrap());
        r.hover(r.at(DVec3::new(0.5, 0.5, 0.5)));
        // the first box is 0..1, the second 3..4: a box round the first only
        r.typed("-0.5,0,-0.5");
        r.typed("1.5,0,1.5");
        assert!(r.app.editor.prompt.contains("Height"), "{}", r.app.editor.prompt);
        r.typed("");
        r.frame(vec![]);
        assert_eq!(r.ids(), ["B1"], "{}", r.app.editor.message);
    }

    #[test]
    fn select_with_polyline_takes_what_is_inside_it() {
        let mut r = Run::new(design());
        r.app.lasso = Some(Vec::new());
        // a triangle round the first box only
        let c = r.at(DVec3::new(0.5, 0.5, 0.5));
        let far = r.at(DVec3::new(3.5, 0.5, 0.5));
        let w = (far - c).length();
        let k = w * 0.4;
        for d in [egui::vec2(-k, -k), egui::vec2(k, -k), egui::vec2(k, k), egui::vec2(-k, k)] {
            r.click(c + d);
        }
        assert_eq!(r.app.lasso.as_ref().map(|l| l.len()), Some(4));
        r.key(egui::Key::Enter);
        assert!(r.app.lasso.is_none());
        assert_eq!(r.ids(), ["B1"], "{}", r.app.editor.message);
    }

    #[test]
    fn a_layer_turned_off_is_not_drawn() {
        let mut r = Run::new(design());
        let n = r.app.items.len();
        assert!(n >= 3);
        let d = r.app.design.as_mut().unwrap();
        let name = d.project.layers[0].name.clone();
        assert_eq!(name, "0");
        d.project.layers[0].visible = false;
        r.app.build();
        assert!(r.app.items.is_empty(), "{}", r.app.items.len());
        r.app.design.as_mut().unwrap().project.layers[0].visible = true;
        r.app.build();
        assert_eq!(r.app.items.len(), n);
    }

    #[test]
    fn parallel_projection_has_parallel_rays_and_picks_the_same() {
        let mut r = Run::new(design());
        let p = r.at(DVec3::new(0.5, 0.5, 0.5));
        r.app.toggles.parallel = true;
        r.app.vp = r.app.view_proj();
        let (_, d1) = r.app.ray_at(egui::pos2(p.x - 100.0, p.y));
        let (_, d2) = r.app.ray_at(egui::pos2(p.x + 100.0, p.y));
        assert!((d1 - d2).length() < 1e-9, "{d1} {d2}");
        // the box is still under its own screen point
        let q = r.app.screen().project(DVec3::new(0.5, 0.5, 0.5)).unwrap();
        r.hover(egui::pos2(q.x as f32, q.y as f32));
        assert_eq!(r.app.hover, Some(0));
    }

    #[test]
    fn a_command_word_starts_its_tool() {
        let mut r = Run::new(design());
        r.app.run_command("cc");
        assert!(r.app.editor.drawing.as_ref().is_some_and(|d| d.shape == Shape::Circle));
        r.app.editor.cancel();
        r.app.run_command("all");
        assert_eq!(r.app.editor.selection.len(), 3);
        r.app.run_command("ff");
        assert!(r.app.editor.tool.as_ref().is_some_and(|t| t.kind == Kind::Offset));
        r.app.editor.cancel();
        r.app.run_command("nonsense");
        assert!(r.app.editor.message.contains("Unknown"));
    }

    #[test]
    fn the_lote_60_copy_builds_its_shapes() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../se-core/tests/data/lote60.sumi-proj");
        let d = se_core::Design::load(&path, &sumi_file::library::defaults()).unwrap();
        let r = Run::new(d);
        assert!(r.app.items.len() > 50, "{} items", r.app.items.len());
        let (lo, hi) = r.app.bounds.expect("it has a size");
        assert!((hi - lo).length() > 5.0, "{lo} {hi}");
    }

    #[test]
    fn hover_click_window_and_esc() {
        let mut r = Run::new(design());
        assert!(r.app.items.len() >= 3);
        // the mouse over the first box's middle: hovered; a click selects it
        let b1 = r.at(DVec3::new(0.5, 0.5, 0.5));
        r.hover(b1);
        assert_eq!(r.app.hover, Some(0));
        r.click(b1);
        assert_eq!(r.ids(), ["B1"]);
        // Ctrl adds the second, Shift takes the first away
        r.mods = egui::Modifiers::COMMAND;
        r.click(r.at(DVec3::new(3.5, 0.5, 0.5)));
        assert_eq!(r.ids(), ["B1", "B2"]);
        r.mods = egui::Modifiers::SHIFT;
        r.click(b1);
        assert_eq!(r.ids(), ["B2"]);
        r.mods = Default::default();
        r.key(egui::Key::Escape);
        assert!(r.ids().is_empty(), "Esc lets the selection go");
        // a window around the first box only, left to right: two clicks on nothing
        let (lo, hi) = (r.at(DVec3::new(-0.6, -0.6, 1.6)), r.at(DVec3::new(1.6, 1.6, -0.6)));
        let (a, b) = (egui::pos2(lo.x.min(hi.x) - 30.0, lo.y.max(hi.y) + 30.0), egui::pos2(lo.x.max(hi.x) + 30.0, lo.y.min(hi.y) - 30.0));
        r.click(a);
        assert!(r.app.window.is_some(), "a click on nothing starts the window");
        r.click(b);
        assert_eq!(r.ids(), ["B1"]);
        // right to left, crossing: the same window from its right end over half the second box takes both
        r.key(egui::Key::Escape);
        let half = r.at(DVec3::new(3.5, 0.5, 0.5));
        r.click(egui::pos2(half.x, b.y));
        r.click(egui::pos2(a.x, a.y));
        let mut got = r.ids();
        got.sort();
        assert_eq!(got, ["B1", "B2"]);
    }

    #[test]
    fn the_ruler_and_the_protractor_measure_typed_points() {
        let mut r = Run::new(design());
        r.app.editor.start(Kind::Ruler, r.app.design.as_mut().unwrap());
        // no selection asked for: it starts at its first point
        assert_eq!(r.app.editor.prompt, "Distance -> First point");
        r.hover(r.at(DVec3::new(0.5, 0.5, 0.5)));
        r.typed("0,0,0");
        r.typed("3,0,0");
        r.typed("3,4,0");
        // the leg to the mouse counts in the prompt, not in the result
        assert!(r.app.editor.prompt.contains("Total length"), "{}", r.app.editor.prompt);
        r.typed("");
        assert_eq!(r.app.editor.message, "Last segment = 4.000, Total length = 7.000");
        assert_eq!(r.app.editor.report_length, Some(7.0));
        // another measure began; Enter with nothing marked leaves the tool
        assert_eq!(r.app.editor.prompt, "Distance -> First point");
        r.typed("");
        assert!(r.app.editor.tool.is_none());
        // the protractor: the same point as the vertex is refused
        r.app.editor.start(Kind::Protractor, r.app.design.as_mut().unwrap());
        r.typed("1,0,0");
        r.typed("0,0,0");
        r.typed("0,0,0");
        assert_eq!(r.app.editor.message, "The points must differ from the vertex");
        r.typed("0,2,0");
        assert_eq!(r.app.editor.message, "Angle = 90.000°");
        assert_eq!(r.app.editor.report_angle, Some(90.0));
    }

    #[test]
    fn an_array_makes_its_copies_in_one_undo_step() {
        let mut r = Run::new(design());
        let before = r.app.design.as_ref().unwrap().entities().len();
        r.app.editor.selection = vec![0];
        r.app.editor.start(Kind::Array, r.app.design.as_mut().unwrap());
        r.hover(r.at(DVec3::new(0.5, 0.5, 0.5)));
        assert!(r.app.editor.prompt.contains("Rectangular or Polar"), "{}", r.app.editor.prompt);
        r.typed("");
        r.typed("3,2,1");
        r.typed("0,0,5");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities().len(), before + 5, "{}", r.app.editor.message);
        assert!(r.app.editor.tool.is_none());
        r.mods = egui::Modifiers::COMMAND;
        r.key(egui::Key::Z);
        r.mods = Default::default();
        r.frame(vec![]);
        assert_eq!(r.app.design.as_ref().unwrap().entities().len(), before);
    }

    #[test]
    fn an_array_goes_along_a_path_clicked() {
        let mut r = Run::new(design());
        let before = r.app.design.as_ref().unwrap().entities().len();
        r.app.editor.selection = vec![0];
        r.app.editor.start(Kind::Array, r.app.design.as_mut().unwrap());
        let on_line = r.at(DVec3::new(2.5, 0.0, 3.0));
        r.hover(on_line);
        r.typed("a");
        assert!(r.app.editor.prompt.contains("Click the path"), "{}", r.app.editor.prompt);
        r.click(on_line);
        assert!(r.app.editor.prompt.contains("Number of items on the path"), "{} / {}", r.app.editor.prompt, r.app.editor.message);
        r.typed("3");
        r.typed("");
        r.typed("n");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities().len(), before + 2, "{}", r.app.editor.message);
    }

    #[test]
    fn offset_asks_for_a_distance_and_refuses_zero() {
        let mut r = Run::new(design());
        r.app.editor.selection = vec![0];
        r.app.editor.start(Kind::Offset, r.app.design.as_mut().unwrap());
        r.hover(r.at(DVec3::new(0.5, 0.5, 0.5)));
        assert!(r.app.editor.prompt.contains("Distance (negative: smaller;"), "{}", r.app.editor.prompt);
        r.typed("s");
        assert!(r.app.editor.prompt.contains("Shell wall"), "{}", r.app.editor.prompt);
        r.typed("0");
        assert_eq!(r.app.editor.message, "The distance must not be zero");
        // a box isn't a mesh: said, and the tool goes on asking
        r.typed("0.2");
        assert!(r.app.editor.message.contains("MESH") || r.app.editor.message.contains("hollow"), "{}", r.app.editor.message);
    }

    #[test]
    fn move_by_clicks_and_typed_then_undo() {
        let mut r = Run::new(design());
        // Move started with nothing selected asks for the selection; Enter goes on
        r.app.editor.start(Kind::Move, r.app.design.as_mut().unwrap());
        assert!(r.app.editor.selecting());
        r.click(r.at(DVec3::new(0.5, 0.5, 0.5)));
        assert_eq!(r.ids(), ["B1"]);
        r.key(egui::Key::Enter);
        assert_eq!(r.app.editor.prompt, "1 elements -> Base point");
        // the base point snaps to the box's corner near the mouse
        let corner = r.at(DVec3::new(1.0, 1.0, 1.0));
        r.click(corner + egui::vec2(3.0, 2.0));
        assert_eq!(r.app.editor.tool.as_ref().unwrap().base, Some(DVec3::new(1.0, 1.0, 1.0)));
        // typed: 2 m along X from it
        r.typed("@2,0,0");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities()[0].pts, [2.0, 0.0, 0.0]);
        assert!(d.dirty);
        assert!(r.app.editor.tool.is_none() && r.app.editor.selection.is_empty());
        // the view was built again: hovering where the box went finds it
        r.hover(r.at(DVec3::new(2.5, 0.5, 0.5)));
        assert_eq!(r.app.hover, Some(0));
        // Ctrl+Z puts it back
        r.mods = egui::Modifiers::COMMAND;
        r.key(egui::Key::Z);
        r.mods = Default::default();
        r.frame(vec![]);
        assert_eq!(r.app.design.as_ref().unwrap().entities()[0].pts, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn drawing_by_clicks_snaps_and_typed() {
        let mut r = Run::new(design());
        let n = r.app.design.as_ref().unwrap().entities().len();
        // a line from the first box's top corner (caught by the snap) to a typed point
        r.app.editor.start_draw(Shape::Line, r.app.design.as_ref().unwrap());
        assert!(!r.app.editor.selecting());
        let corner = r.at(DVec3::new(1.0, 1.0, 1.0));
        r.hover(corner + egui::vec2(2.0, -3.0));
        assert_eq!(r.app.point.map(|p| p.1), Some(Some("End point")));
        r.click(corner + egui::vec2(2.0, -3.0));
        r.typed("1,1,3");
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities().len(), n + 1);
        assert_eq!(d.entities()[n].entity, "LINE");
        assert_eq!(d.entities()[n].pts, [1.0, 1.0, 1.0, 1.0, 1.0, 3.0]);
        assert_eq!(r.app.editor.selection, [n], "the new line is selected");
        assert!(r.app.editor.drawing.is_none());
        // its midpoint is caught now
        r.hover(r.at(DVec3::new(1.0, 1.0, 2.0)));
        assert_eq!(r.app.point.map(|p| p.1), Some(Some("Midpoint")));
        // the right button: the same shape again; a sphere instead, its center on the ground, Enter for the rest
        r.click_with(r.at(DVec3::new(2.0, 0.0, 0.5)), egui::PointerButton::Secondary);
        assert_eq!(r.app.editor.drawing.as_ref().map(|b| b.shape), Some(Shape::Line));
        r.key(egui::Key::Escape);
        r.app.editor.start_draw(Shape::Sphere, r.app.design.as_ref().unwrap());
        r.click(r.at(DVec3::new(2.0, 0.0, 0.5)));
        let c = r.app.design.as_ref().unwrap().entities().len();
        r.hover(r.at(DVec3::new(2.5, 0.0, 0.5)));
        assert!(!r.app.drawing_preview().is_empty(), "the sphere shows while the radius is given");
        r.key(egui::Key::Enter);
        r.key(egui::Key::Enter);
        let d = r.app.design.as_ref().unwrap();
        assert_eq!(d.entities().len(), c + 1);
        let e = &d.entities()[c];
        assert_eq!((e.entity.as_str(), e.fparam.clone()), ("MESH", Some(vec![1.0, 24.0])));
        assert!((e.pts[0] - 2.0).abs() < 1e-3 && e.pts[1].abs() < 1e-6 && (e.pts[2] - 0.5).abs() < 1e-3, "{:?}", e.pts);
        // one undo step each
        r.mods = egui::Modifiers::COMMAND;
        r.key(egui::Key::Z);
        r.key(egui::Key::Z);
        r.mods = Default::default();
        assert_eq!(r.app.design.as_ref().unwrap().entities().len(), n);
    }

    #[test]
    fn a_circle_on_a_wall_divides_it() {
        let mut r = Run::new(design());
        let faces = |r: &Run| r.app.design.as_ref().unwrap().entities()[0].extra["faces"].as_array().unwrap().len();
        assert_eq!(faces(&r), 6);
        r.app.editor.start_draw(Shape::Circle, r.app.design.as_ref().unwrap());
        // the center on the first box's +X wall: the circle takes the wall's plane
        r.click(r.at(DVec3::new(1.0, 0.5, 0.5)));
        let b = r.app.editor.drawing.as_ref().unwrap();
        assert!((b.spec.normal - DVec3::X).length() < 1e-9, "{}", b.spec.normal);
        assert!((b.spec.pts[0] - DVec3::new(1.0, 0.5, 0.5)).length() < 1e-3, "on the wall: {}", b.spec.pts[0]);
        // the radius typed
        r.typed("0.2");
        let n = r.app.design.as_ref().unwrap().entities().len();
        assert_eq!(n, 3, "the circle was used up");
        assert_eq!(faces(&r), 8, "the wall is now the disc and the ring around it");
        assert!(r.app.editor.message.starts_with("Divided a face of B1"), "{}", r.app.editor.message);
        // with Divide faces off, a circle stays one
        r.app.editor.auto_divide = false;
        r.app.editor.start_draw(Shape::Circle, r.app.design.as_ref().unwrap());
        r.click(r.at(DVec3::new(1.0, 0.5, 0.2)));
        r.typed("0.05");
        assert_eq!(r.app.design.as_ref().unwrap().entities().len(), 4);
        assert_eq!(r.app.design.as_ref().unwrap().entities()[3].entity, "CIRCLE");
    }

    #[test]
    fn rotate_with_the_mouse_delete_and_the_right_button() {
        let mut r = Run::new(design());
        let line = r.at(DVec3::new(2.5, 0.0, 3.0));
        r.click(line);
        assert_eq!(r.ids(), ["L1"]);
        r.app.editor.start(Kind::Rotate, r.app.design.as_mut().unwrap());
        // base at the line's start (snapped), Enter: the vertical axis, then the angle typed
        r.click(r.at(DVec3::new(2.0, 0.0, 3.0)));
        r.key(egui::Key::Enter);
        r.typed("90");
        let p = r.app.design.as_ref().unwrap().entities()[2].pts.clone();
        assert!((p[3] - 2.0).abs() < 1e-9 && (p[5] - 2.0).abs() < 1e-9, "{p:?}");
        // the right button on an entity: the last tool again, on it
        r.click_with(r.at(DVec3::new(0.5, 0.5, 0.5)), egui::PointerButton::Secondary);
        assert_eq!(r.app.editor.tool.as_ref().map(|t| t.kind), Some(Kind::Rotate));
        assert_eq!(r.ids(), ["B1"]);
        r.key(egui::Key::Escape);
        // Delete erases the selection
        r.click(r.at(DVec3::new(3.5, 0.5, 0.5)));
        r.key(egui::Key::Delete);
        assert_eq!(r.app.design.as_ref().unwrap().entities().len(), 2);
    }
}

/// The point moved onto the axis nearest to the way from `base` to it (`FaceWork.Ortho` in the world's axes).
pub(crate) fn ortho_point(base: DVec3, p: DVec3) -> DVec3 {
    let v = p - base;
    let a = v.abs();
    let axis = if a.x >= a.y && a.x >= a.z {
        DVec3::X
    } else if a.z >= a.y {
        DVec3::Z
    } else {
        DVec3::Y
    };
    base + axis * v.dot(axis)
}

#[cfg(test)]
mod ortho_tests {
    use super::*;

    #[test]
    fn the_point_follows_the_nearest_axis() {
        let b = DVec3::new(1.0, 2.0, 3.0);
        assert_eq!(ortho_point(b, b + DVec3::new(5.0, 1.0, -2.0)), b + DVec3::new(5.0, 0.0, 0.0));
        assert_eq!(ortho_point(b, b + DVec3::new(0.5, 0.2, -2.0)), b + DVec3::new(0.0, 0.0, -2.0));
        assert_eq!(ortho_point(b, b + DVec3::new(0.1, 3.0, 0.2)), b + DVec3::new(0.0, 3.0, 0.0));
    }
}
