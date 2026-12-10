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
use crate::snaps;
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

const MODES: [(Mode, &str); 5] = [
    // Gambas shows the textures unless in wireframe (`fModels`: `VBO.ShowTextures`): its shaded view is textured
    (Mode::Textured, "Shaded"),
    (Mode::Shadows, "Shadows"),
    (Mode::Hidden, "Hidden lines"),
    (Mode::Wireframe, "Wireframe"),
    (Mode::XRay, "X-ray"),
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
mod renders_tab;
mod scenes_tab;
mod sounds_tab;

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
    editor: Editor,
    /// The entity under the mouse (`Model.HoveredEntity`), while selecting.
    hover: Option<usize>,
    /// A window being marked: its first corner (`cadSelection.RectActive`, `SelStartX/Y`).
    window: Option<egui::Pos2>,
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
    /// `--render`: the Renders tab starts a render by itself and holds a `--shot` until it has some samples.
    pub auto_render: bool,
    was_moving: bool,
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
    marks_dirty: bool,
    /// The snaps that are on (`snaps::END`...).
    snaps: u8,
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
            typed: String::new(),
            point: None,
            stl: None,
            scenes: Default::default(),
            assets_tab: Default::default(),
            renders: Default::default(),
            env: Default::default(),
            sounds: Default::default(),
            auto_render: false,
            was_moving: false,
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
        }
    }

    /// The materials library: sumi-e's (`Config.Root/materials.json`) if there, else the factory one.
    fn library() -> sumi_file::library::Library {
        let file = config_dir().map(|d| d.join("materials.json"));
        sumi_file::library::load(file.as_deref())
    }

    /// The design open is the starter project: its first save asks for a name.
    pub fn set_template(&mut self) {
        self.template = self.design.is_some();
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
        let Some(m) = p.model() else { return };
        // Config.AssetFolders: the user's libraries (config.json), else the one in the config folder
        let mut folders = self.textures.places.assets.clone();
        if folders.is_empty() {
            folders.extend(config_dir().map(|d| d.join("assets")));
        }
        let dir = self.path.as_deref().and_then(Path::parent);
        let mut assets = sumi_geom::asset3d::Assets::new(dir, folders);
        self.items = sumi_geom::asset3d::build_model(p, &m.entities, &mut assets, &self.textures.ids);
        self.missing = assets.missing;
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
        let (lo, hi) = self.bounds.unwrap_or((DVec3::splat(-10.0), DVec3::splat(10.0)));
        let (dots, axes) = view::helpers(lo, hi);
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
        let (Some(d), Some(b)) = (&self.design, &self.editor.drawing) else { return Vec::new() };
        let Some(e) = b.preview() else { return Vec::new() };
        let mut assets = sumi_geom::asset3d::Assets::new(None, Vec::new());
        sumi_geom::asset3d::build_model(&d.project, std::slice::from_ref(&e), &mut assets, &self.textures.ids)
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
        if let Some((p, kind)) = snaps::find(d.entities(), &moving, &self.screen(), m, self.ray_at(pos), self.snaps, SNAP_PIXELS) {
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
        let screen = self.screen();
        let v = |p: egui::Pos2| glam::DVec2::new(p.x as f64, p.y as f64);
        let w = select::Window::new(select::rect(v(a), v(b)), b.x <= a.x);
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
                    if self.editor.tool.is_some() || self.editor.drawing.is_some() {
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
                        egui::Key::L if self.typed.is_empty() && !modifiers.command && self.editor.tool.is_none() => {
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
                        egui::Key::Enter => {
                            let t = std::mem::take(&mut self.typed);
                            self.editor.typed(&t, d);
                        }
                        egui::Key::Escape => {
                            // the text first, then the window, then the tool or the selection
                            if !self.typed.is_empty() {
                                self.typed.clear();
                            } else if self.window.is_some() {
                                self.window = None;
                            } else {
                                self.editor.cancel();
                            }
                        }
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
        // the entity under the mouse, while selecting and not moving the view
        let hover = match pos {
            Some(p) if selecting && self.window.is_none() && !ui.input(|i| i.pointer.any_down()) => {
                self.hit(p).map(|(e, _)| e)
            }
            _ if ui.input(|i| i.pointer.any_down()) => self.hover,
            _ => None,
        };
        if hover != self.hover {
            self.hover = hover;
            self.marks_dirty = true;
        }
        let ev = self.mouse.frame(&mut self.orbit, ui, resp);
        if ev.moved {
            self.vp = self.view_proj();
            // a window that was started is let go when the view moves
            self.window = None;
        }
        self.point = pos.and_then(|p| self.mouse_point(p));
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
        let Some(d) = self.design.as_mut() else { return ev.moved };
        let Some((b, at)) = ev.click else { return ev.moved };
        let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        if b.right {
            // with a tool or drawing, Enter (or the step's default: `cadEntityBuilder.MouseUp`); else the last tool
            // again, on the entity under the mouse, or the last shape again (`RepeatLastTool`)
            if self.editor.tool.is_some() || self.editor.drawing.is_some() {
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
        } else if b.left {
            if !selecting {
                if let Some((p, _)) = self.point {
                    self.editor.point(p, true, d);
                }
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
        let screen = self.screen();
        let to = |p: DVec3| screen.project(p).map(|q| egui::pos2(q.x as f32, q.y as f32));
        if let Some((a, b)) = self.editor.drawing.as_ref().and_then(|d| d.rubber()) {
            if let (Some(a), Some(b)) = (to(a), to(b)) {
                painter.line_segment([a, b], egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 170, 40)));
            }
        }
        if let (Some(t), Some((p, _))) = (&self.editor.tool, self.point) {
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
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let Some(d) = self.design.as_mut() else {
                ui.label("");
                return;
            };
            for k in Kind::ALL {
                let on = self.editor.tool.as_ref().is_some_and(|t| t.kind == k);
                if ui.add(egui::Button::selectable(on, k.name())).clicked() {
                    self.editor.start(k, d);
                    self.marks_dirty = true;
                }
            }
            ui.separator();
            ui.label(format!("{} selected", self.editor.selection.len()));
        });
        ui.horizontal(|ui| {
            let Some(d) = self.design.as_mut() else { return };
            for s in Shape::ALL {
                let on = self.editor.drawing.as_ref().is_some_and(|b| b.shape == s);
                if ui.add(egui::Button::selectable(on, s.name())).clicked() {
                    self.editor.start_draw(s, d);
                    self.marks_dirty = true;
                }
            }
            ui.checkbox(&mut self.editor.auto_divide, "Divide faces").on_hover_text(
                "A curve drawn closed inside a face of a mesh, or across it from edge to edge, divides the face and is used up",
            );
            ui.separator();
            ui.label("Snap:");
            for (bit, name) in snaps::ALL {
                let mut on = self.snaps & bit != 0;
                if ui.toggle_value(&mut on, name).changed() {
                    self.snaps ^= bit;
                }
            }
        });
    }

    /// The Models tab: the 3D view.
    fn models_tab(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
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
        if resp.hovered() || resp.has_focus() {
            self.keys(ui);
        }
        let letters = self.typed.is_empty() && self.editor.tool.is_none() && self.editor.drawing.is_none();
        let (rect, vp) = (self.rect, self.vp);
        let moved = self.mouse_events(ui, &resp)
            | nav::wheel(&mut self.orbit, ui, &resp, rect, vp)
            | (resp.hovered() && nav::keys(&mut self.orbit, ui.ctx(), rect, vp, letters));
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
        // while the camera moves: half size and no occlusion; the draw when it stops is the full one
        let size = if moved { [(size[0] / 2).max(1), (size[1] / 2).max(1)] } else { size };
        r.ao = if moved { Default::default() } else { f.ao() };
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
        let Some(d) = &self.design else { return "No design".into() };
        let ents = d.entities();
        let pieces: Vec<(String, Vec<[DVec3; 3]>)> = self
            .items
            .iter()
            .filter(|i| !i.is_2d && (sel.is_empty() || sel.contains(&i.entity)))
            .map(|i| {
                let v = |k: usize| DVec3::new(i.geo.tris[k].pos[0] as f64, i.geo.tris[k].pos[1] as f64, i.geo.tris[k].pos[2] as f64);
                let tris = (0..i.geo.tris.len() / 3).map(|t| [v(t * 3), v(t * 3 + 1), v(t * 3 + 2)]).collect();
                (ents.get(i.entity).map(|e| e.id.clone()).unwrap_or_default(), tris)
            })
            .collect();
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
        ui.horizontal(|ui| {
            let can = self.design.is_some();
            if ui.button("New").on_hover_text("A new design from the starter project").clicked() {
                if let Some(p) = base_project().filter(|p| p.exists()) {
                    self.open(&p);
                    self.path = None;
                    self.set_template();
                }
            }
            if ui.button("Open").on_hover_text("Open a sumi-e project").clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("sumi-e", &["sumi-proj"]).pick_file() {
                    self.open(&f);
                }
            }
            if ui.add_enabled(can && self.path.is_some() && !self.template, egui::Button::new("Save")).clicked() {
                if let Some(p) = self.path.clone() {
                    self.save_as(&p);
                }
            }
            if ui.add_enabled(can, egui::Button::new("Save as")).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("sumi-e", &["sumi-proj"]).save_file() {
                    self.save_as(&f);
                }
            }
            if ui.add_enabled(can, egui::Button::new("Export STL")).on_hover_text("Export STL for 3D printing").clicked() {
                self.stl = Some(StlWin { scale: "1".into(), flip: false, overlap: 0.05, said: String::new() });
            }
            ui.separator();
            if ui.add_enabled(can, egui::Button::new("Zoom all")).on_hover_text("Zoom to view all the drawing").clicked() {
                self.needs_fit = true;
            }
            ui.separator();
            if let Some(d) = self.design.as_mut() {
                if ui.add_enabled(self.editor.history.can_undo(), egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                    self.editor.undo(d);
                    self.marks_dirty = true;
                }
                if ui.add_enabled(self.editor.history.can_redo(), egui::Button::new("Redo")).on_hover_text("Ctrl+Y").clicked() {
                    self.editor.redo(d);
                    self.marks_dirty = true;
                }
            }
            ui.separator();
            if ui.button("Report a problem").clicked() {
                self.manual_report();
            }
        });
    }

    /// The Models tab's left panel (`pnlToolbarLeft`): in frames, what the Gambas program does by typed commands.
    fn side_tools(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::CollapsingHeader::new("Solids").default_open(true).show(ui, |ui| {
                ui.label("Select the solids: the first one stays");
                for (op, name) in [(Op::Union, "Union"), (Op::Subtract, "Subtract (the rest from the first)"), (Op::Intersect, "Intersect")] {
                    let enough = self.editor.selection.len() >= 2;
                    if ui.add_enabled(self.design.is_some() && enough, egui::Button::new(name)).clicked() {
                        
                        self.boolean(op);
                    }
                }
            });
            egui::CollapsingHeader::new("Isolate").default_open(true).show(ui, |ui| {
                if let Some(iso) = &self.isolation {
                    ui.label(format!("Isolated: {} ({} changes)", iso.title, iso.changes(&self.editor.history)));
                    if ui.button("Close and keep the changes").clicked() {
                        
                        self.close_isolation(true);
                    }
                    if ui.button("Close and discard the changes").clicked() {
                        
                        self.close_isolation(false);
                    }
                } else if ui.add_enabled(!self.editor.selection.is_empty() && self.design.is_some(), egui::Button::new("Isolate the selection")).clicked() {
                    
                    if let Some(d) = &self.design {
                        match se_core::isolation::Isolation::open(d, &self.editor.selection, &self.editor.history) {
                            Ok(iso) => {
                                self.editor.floor = iso.mark;
                                self.isolation = Some(iso);
                                self.build();
                                self.needs_fit = true;
                            }
                            Err(e) => self.editor.message = e,
                        }
                    }
                }
            });
            egui::CollapsingHeader::new("Asset").default_open(true).show(ui, |ui| {
                ui.label("On its own axes (placed assets)");
                let sel = !self.editor.selection.is_empty() && self.design.is_some();
                let mut todo = None;
                for (i, a) in ["x", "y", "z"].iter().enumerate() {
                    if ui.add_enabled(sel, egui::Button::new(format!("Turn 90° about its {a}"))).clicked() {
                        todo = Some((se_core::own::Own::Rotate(i, 90.0), false));
                    }
                }
                for (i, a) in ["x", "y", "z"].iter().enumerate() {
                    if ui.add_enabled(sel, egui::Button::new(format!("Mirror across its {a}"))).clicked() {
                        todo = Some((se_core::own::Own::Mirror(i), false));
                    }
                }
                if let Some((what, keep)) = todo {
                    
                    let which = self.editor.selection.clone();
                    if let Some(d) = self.design.as_mut() {
                        self.editor.message = match d.own(&mut self.editor.history, &which, what, keep) {
                            Ok(o) => format!("{} assets changed", o.modified.len() + o.created.len()),
                            Err(e) => e,
                        };
                    }
                }
            });
            egui::CollapsingHeader::new("Mesh").default_open(true).show(ui, |ui| {
                let sel = !self.editor.selection.is_empty() && self.design.is_some();
                if ui.add_enabled(sel, egui::Button::new("Weld (joins several into one)")).clicked() {
                    
                    let which = self.editor.selection.clone();
                    if let Some(d) = self.design.as_mut() {
                        self.editor.message = match d.weld(&mut self.editor.history, &which, 0.001, true) {
                            Ok(w) => {
                                self.editor.selection = w.modified.clone();
                                format!("{} vertices welded, {} faces removed", w.welded, w.dropped)
                            }
                            Err(e) => e,
                        };
                    }
                }
                if ui.add_enabled(sel, egui::Button::new("Subdivide (Catmull-Clark)")).clicked() {
                    
                    let which = self.editor.selection.clone();
                    if let Some(d) = self.design.as_mut() {
                        self.editor.message = match d.subdivide(&mut self.editor.history, &which, 1) {
                            Ok(m) => format!("{} meshes subdivided", m.len()),
                            Err(e) => e,
                        };
                    }
                }
                ui.label("Loop cut: select a mesh, point at an edge, press L");
            });
            egui::CollapsingHeader::new("Measure and view").default_open(true).show(ui, |ui| {
                for (m, name) in MODES {
                    if ui.radio(self.mode == m, name).clicked() {
                        self.mode = m;
                        
                    }
                }
                ui.separator();
                if ui.button("Zoom to all").clicked() {
                    self.needs_fit = true;
                    
                }
            });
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
            typed: String::new(),
            point: None,
            stl: None,
            scenes: Default::default(),
            assets_tab: Default::default(),
            renders: Default::default(),
            env: Default::default(),
            sounds: Default::default(),
            auto_render: false,
            was_moving: false,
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
            egui::Panel::top("tools").show(ui, |ui| self.toolbar(ui));
            egui::Panel::left("side_tools").default_size(190.0).show(ui, |ui| self.side_tools(ui));
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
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
        if self.tab != Tab::Renders {
            self.scenes.mode_override = None;
        }
        if self.tab != Tab::Environment && self.scenes.env_override.take().is_some() {
            self.scenes.dirty = true;
        }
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
const SNAP_PIXELS: f64 = 10.0;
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
