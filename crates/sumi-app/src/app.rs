//! The window: menus, the views bar (3D and one button per floor, as Gambas' `hbModels`), the parts panel,
//! the 3D / plan view, the tools and the properties of the selection.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui_wgpu::wgpu;
use glam::{DMat4, DVec3};
use sumi_i18n::{t, tf};

use crate::camera::{self, Orbit, Plan};
use crate::doc::Doc;
use crate::parts::{self, Visibility};
use crate::render::{GpuVertex, Mode, Renderer, TexImage, TexParams, Uniforms};
use crate::tools::{self, History, Tool};

const BACKGROUND: [f32; 3] = [0.11, 0.12, 0.14];
const SELECT_TINT: [f32; 4] = [1.0, 0.55, 0.1, 0.55];
const HOVER_TINT: [f32; 4] = [0.45, 0.8, 1.0, 0.35];
const SNAP_PX: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Model,
    /// The plan of a level (index in `Doc::levels`).
    Plan(usize),
}

/// What waits for the answer to "save the changes?".
#[derive(Debug, Clone)]
enum Pending {
    New,
    Open(Option<PathBuf>),
    Quit,
}

pub struct App {
    doc: Option<Doc>,
    vis: Visibility,
    renderer: Option<Renderer>,
    view: View,
    orbit: Orbit,
    plans: HashMap<usize, Plan>,
    scene_dirty: bool,
    selection: Vec<usize>,
    selection_dirty: bool,
    /// A selection window being drawn: where its first click was (screen).
    window: Option<egui::Pos2>,
    hover: Option<usize>,
    hover_dirty: bool,
    vp: DMat4,
    rect: egui::Rect,
    tool: Tool,
    tool_points: Vec<DVec3>,
    cursor: Option<DVec3>,
    history: History,
    grid_snap: bool,
    ortho: bool,
    inspector: bool,
    slab_material: String,
    slab_thickness: f64,
    message: Option<String>,
    status: String,
    pending: Option<Pending>,
    allow_close: bool,
    shown_count: usize,
    /// Fit the view once its size is known.
    needs_fit: bool,
    /// The selected element's data being edited: (entity, field -> text).
    edit: Option<(usize, Vec<(String, char, String)>)>,
    mode: Mode,
    settings: Settings,
    /// Decoded colour maps, by file (None: unreadable)
    tex_cache: HashMap<PathBuf, Option<image::RgbaImage>>,
    /// The texture ids whose maps are on the GPU
    tex_uploaded: std::collections::BTreeSet<u32>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let renderer = cc
            .wgpu_render_state
            .as_ref()
            .map(|rs| Renderer::new(&rs.device));
        App {
            doc: None,
            vis: Visibility::default(),
            renderer,
            view: View::Model,
            orbit: Orbit::default(),
            plans: HashMap::new(),
            scene_dirty: true,
            selection: vec![],
            selection_dirty: true,
            window: None,
            hover: None,
            hover_dirty: true,
            vp: DMat4::IDENTITY,
            rect: egui::Rect::NOTHING,
            tool: Tool::Select,
            tool_points: vec![],
            cursor: None,
            history: History::default(),
            grid_snap: true,
            ortho: false,
            inspector: true,
            slab_material: "H21".into(),
            slab_thickness: 0.12,
            message: None,
            status: String::new(),
            pending: None,
            allow_close: false,
            shown_count: 0,
            needs_fit: false,
            edit: None,
            mode: Mode::Textured,
            settings: Settings::load(),
            tex_cache: HashMap::new(),
            tex_uploaded: Default::default(),
        }
    }

    // ------------------------------------------------------------------ files

    pub fn open(&mut self, path: &Path) {
        let t0 = std::time::Instant::now();
        let work = config_dir().map(|c| c.join("work"));
        match Doc::open(path, work.as_deref()) {
            Ok(d) => {
                if d.version > sumi_file::FILE_VERSION {
                    self.message = Some(tf(
                        "This file was saved by a newer version of sumi-designer (format {0}; this version reads up to {1}). Some data may not be shown, and will be lost if you save it.",
                        &[&d.version, &sumi_file::FILE_VERSION],
                    ));
                }
                self.status = tf(
                    "Opened {0} in {1} s",
                    &[
                        &path.display(),
                        &format!("{:.2}", t0.elapsed().as_secs_f64()),
                    ],
                );
                self.set_doc(d);
            }
            Err(e) => self.message = Some(tf("Could not open {0}: {1}", &[&path.display(), &e])),
        }
    }

    fn set_doc(&mut self, mut d: Doc) {
        d.set_textures(&library_places());
        self.tex_uploaded.clear();
        self.vis = Visibility::from_doc(&d);
        self.doc = Some(d);
        self.history.clear();
        self.selection.clear();
        self.hover = None;
        self.tool = Tool::Select;
        self.tool_points.clear();
        self.plans.clear();
        self.view = View::Model;
        self.needs_fit = true;
        self.mark_all();
    }

    fn mark_all(&mut self) {
        self.edit = None;
        self.scene_dirty = true;
        self.selection_dirty = true;
        self.hover_dirty = true;
    }

    fn save(&mut self, path: Option<PathBuf>) {
        let Some(d) = &mut self.doc else { return };
        let path = match path.or_else(|| d.path.clone().filter(|p| sumi_file::io::is_own_file(p))) {
            Some(p) => p,
            None => match save_dialog(d.path.as_deref()) {
                Some(p) => p,
                None => return,
            },
        };
        self.vis.store(d);
        let result = if sumi_file::Kind::of(&path) == sumi_file::Kind::Pack {
            // with the texture maps and mesh files it uses (ProjectPack.Files)
            let places = config_dir()
                .map(|c| sumi_file::pack::Places::from_config(&c.join("config.json")))
                .unwrap_or_default();
            let files: Vec<(String, PathBuf)> =
                sumi_file::pack::files(&d.project, d.project_dir().as_deref(), &places)
                    .into_iter()
                    .collect();
            sumi_file::io::save_pack(&path, &d.project, &files)
        } else {
            sumi_file::save(&path, &d.project)
        };
        match result {
            Ok(()) => {
                d.path = Some(path.clone());
                d.dirty = false;
                self.settings.add_recent(&path);
                self.status = tf("Saved {0}", &[&path.display()]);
            }
            Err(e) => self.message = Some(tf("Could not save {0}: {1}", &[&path.display(), &e])),
        }
    }

    fn ask_or(&mut self, p: Pending) {
        if self.doc.as_ref().is_some_and(|d| d.dirty) {
            self.pending = Some(p);
        } else {
            self.run_pending(p);
        }
    }

    fn run_pending(&mut self, p: Pending) {
        match p {
            Pending::New => self.set_doc(Doc::new_empty()),
            Pending::Open(Some(path)) => self.open(&path),
            Pending::Open(None) => {
                if let Some(path) = open_dialog() {
                    self.open(&path);
                }
            }
            Pending::Quit => self.allow_close = true,
        }
    }

    // ------------------------------------------------------------------ views

    pub fn show_plan(&mut self, n: usize) {
        let Some(d) = &self.doc else { return };
        if let Some(&(_, level)) = d.plans.get(n) {
            self.set_view(View::Plan(level));
        }
    }

    fn set_view(&mut self, v: View) {
        if self.view != v {
            self.view = v;
            self.tool_points.clear();
            if let View::Plan(l) = v {
                if !self.plans.contains_key(&l) {
                    self.plans.insert(l, Plan::default());
                    self.needs_fit = true;
                }
            } else if self.tool != Tool::Select && self.tool != Tool::Move {
                self.tool = Tool::Select;
            }
            self.mark_all();
        }
    }

    pub fn set_mode(&mut self, m: &str) {
        self.mode = match m {
            "wireframe" => Mode::Wireframe,
            "xray" => Mode::XRay,
            "shaded" | "colours" => Mode::Shaded,
            _ => Mode::Textured,
        };
    }

    /// Uploads the maps of the textures in use when new ones appear (decoded once each, several at a time).
    fn upload_textures(&mut self, rs: &egui_wgpu::RenderState) {
        let Some(d) = &self.doc else { return };
        let used = d.used_textures();
        if used.is_subset(&self.tex_uploaded) && !self.tex_uploaded.is_empty() || (used.is_empty() && self.tex_uploaded.is_empty() && d.looks.is_empty()) {
            return;
        }
        let want: Vec<PathBuf> = used
            .iter()
            .filter_map(|k| d.looks.get(*k as usize - 1)?.base_color.clone())
            .filter(|p| !self.tex_cache.contains_key(p))
            .collect();
        let decoded: Vec<(PathBuf, Option<image::RgbaImage>)> = std::thread::scope(|s| {
            let hs: Vec<_> = want
                .iter()
                .map(|p| s.spawn(move || (p.clone(), image::open(p).ok().map(|i| i.to_rgba8()))))
                .collect();
            hs.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        self.tex_cache.extend(decoded);
        let images: Vec<TexImage> = d
            .looks
            .iter()
            .enumerate()
            .map(|(i, l)| TexImage {
                rgba: used
                    .contains(&(i as u32 + 1))
                    .then(|| l.base_color.as_ref().and_then(|p| self.tex_cache.get(p).cloned().flatten()))
                    .flatten(),
                params: TexParams {
                    place: [
                        (1.0 / l.tile) as f32,
                        l.rotation.to_radians() as f32,
                        l.offset[0] as f32,
                        l.offset[1] as f32,
                    ],
                    factor: l.factor,
                },
            })
            .collect();
        if let Some(r) = &mut self.renderer {
            r.set_textures(&rs.device, &rs.queue, &images);
        }
        self.tex_uploaded = used;
        if self.tex_uploaded.is_empty() {
            // nothing textured: don't try again every frame
            self.tex_uploaded.insert(0);
        }
    }

    pub fn standard_view(&mut self, which: &str) {
        self.set_view(View::Model);
        self.orbit.standard(which);
        self.needs_fit = true;
    }

    fn aspect(&self) -> f64 {
        if self.rect.is_positive() {
            (self.rect.width() / self.rect.height()) as f64
        } else {
            1.5
        }
    }

    fn fit(&mut self) {
        let aspect = self.aspect();
        let Some(d) = &self.doc else { return };
        match self.view {
            View::Model => {
                if let Some((lo, hi)) = d.bounds(|i| !i.is_2d && self.vis.layer_shown(&i.layer)) {
                    self.orbit.fit(lo, hi);
                }
            }
            View::Plan(l) => {
                if let Some((lo, hi)) = d
                    .bounds(|i| i.level == Some(l) && !i.is_2d)
                    .or_else(|| d.bounds(|i| i.level == Some(l)))
                {
                    self.plans.entry(l).or_default().fit(lo, hi, aspect);
                }
            }
        }
    }

    /// Whether an item is drawn in the current view.
    fn shown(&self, it: &sumi_geom::Item) -> bool {
        if !self.vis.layer_shown(&it.layer) {
            return false;
        }
        match self.view {
            View::Model => {
                !it.is_2d && !it.level.is_some_and(|l| self.vis.off_storeys.contains(&l))
            }
            View::Plan(l) => it.level == Some(l),
        }
    }

    /// The heights drawn: everything in 3D, up to the cut in a plan.
    fn clip(&self) -> (f64, f64) {
        match (self.view, &self.doc) {
            (View::Plan(l), Some(d)) => (-1e9, d.plan_cut(l)),
            _ => (-1e9, 1e9),
        }
    }

    fn view_proj(&self, aspect: f64) -> DMat4 {
        match self.view {
            View::Model => {
                let ext = self
                    .doc
                    .as_ref()
                    .and_then(|d| d.bounds(|_| true))
                    .map(|(lo, hi)| (hi - lo).length())
                    .unwrap_or(50.0);
                self.orbit.proj(aspect, ext) * self.orbit.view()
            }
            View::Plan(l) => {
                let p = self.plans.get(&l).copied().unwrap_or_default();
                let (lo, hi) = self
                    .doc
                    .as_ref()
                    .and_then(|d| d.bounds(|i| i.level == Some(l)))
                    .map(|(a, b)| (a.y, b.y))
                    .unwrap_or((-10.0, 10.0));
                p.view_proj(aspect, lo - 1.0, hi.max(self.clip().1) + 1.0)
            }
        }
    }

    // ------------------------------------------------------------------ GPU

    fn upload(&mut self, rs: &egui_wgpu::RenderState) {
        let Some(d) = &self.doc else { return };
        fn collect<'a>(
            items: impl Iterator<Item = &'a sumi_geom::Item>,
        ) -> (Vec<GpuVertex>, Vec<GpuVertex>) {
            let (mut tris, mut lines) = (Vec::new(), Vec::new());
            for it in items {
                tris.extend(it.geo.tris.iter().map(GpuVertex::from));
                lines.extend(it.geo.lines.iter().map(GpuVertex::from));
            }
            (tris, lines)
        }
        let item_of = |e: usize| d.by_entity.get(e).copied().flatten().map(|k| &d.items[k]);
        let plan = matches!(self.view, View::Plan(_));
        let scene = self.scene_dirty.then(|| {
            let shown: Vec<&sumi_geom::Item> = d.items.iter().filter(|i| self.shown(i)).collect();
            let (mut tris, mut lines) = (Vec::new(), Vec::new());
            for it in &shown {
                // plans: walls by their type's colour, columns opaque, beams and slabs fainter (set3)
                let colour = if plan { plan_colour(d, it) } else { None };
                match colour {
                    Some(c) => tris.extend(
                        it.geo
                            .tris
                            .iter()
                            .map(|v| GpuVertex::from(&sumi_geom::Vertex { color: c, ..*v })),
                    ),
                    None => tris.extend(it.geo.tris.iter().map(GpuVertex::from)),
                }
                lines.extend(it.geo.lines.iter().map(GpuVertex::from));
            }
            (shown.len(), (tris, lines))
        });
        let sel = self
            .selection_dirty
            .then(|| collect(self.selection.iter().filter_map(|&e| item_of(e))));
        let hov = self
            .hover_dirty
            .then(|| collect(self.hover.and_then(item_of).into_iter()));
        let Some(r) = &mut self.renderer else { return };
        if let Some((n, (tris, lines))) = scene {
            r.scene.upload(&rs.device, &tris, &lines);
            self.shown_count = n;
        }
        if let Some((tris, lines)) = sel {
            r.selected.upload(&rs.device, &tris, &lines);
        }
        if let Some((tris, lines)) = hov {
            r.hovered.upload(&rs.device, &tris, &lines);
        }
        self.scene_dirty = false;
        self.selection_dirty = false;
        self.hover_dirty = false;
    }

    // ------------------------------------------------------------------ picking and points

    fn ndc(&self, pos: egui::Pos2) -> (f64, f64) {
        let r = self.rect;
        (
            ((pos.x - r.left()) / r.width() * 2.0 - 1.0) as f64,
            (1.0 - (pos.y - r.top()) / r.height() * 2.0) as f64,
        )
    }

    fn to_screen(&self, p: DVec3) -> Option<egui::Pos2> {
        let c = self.vp * p.extend(1.0);
        if c.w <= 1e-9 {
            return None;
        }
        let (x, y) = (c.x / c.w, c.y / c.w);
        Some(egui::pos2(
            self.rect.left() + ((x + 1.0) / 2.0) as f32 * self.rect.width(),
            self.rect.top() + ((1.0 - y) / 2.0) as f32 * self.rect.height(),
        ))
    }

    /// The entity under the cursor.
    fn pick(&self, pos: egui::Pos2) -> Option<usize> {
        let d = self.doc.as_ref()?;
        let (nx, ny) = self.ndc(pos);
        let (o, dir) = camera::ray(self.vp, nx, ny);
        let clip = self.clip();
        let clip = Some((clip.0, clip.1));
        let mut best: Option<(f64, usize)> = None;
        for it in d.items.iter().filter(|i| self.shown(i)) {
            if let Some(s) = sumi_geom::ray_hit(it, o, dir, clip) {
                // in a plan, the top of what is cut is a tie: smaller things (columns, boxes) first
                let s = if matches!(self.view, View::Plan(_)) {
                    s + (it.hi - it.lo).length() * 1e-4
                } else {
                    s
                };
                if best.is_none_or(|b| s < b.0) {
                    best = Some((s, it.entity));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Ends a selection window from `a` to `b` (screen): left to right takes what is wholly inside, right to left
    /// what it touches; Shift removes from the selection, Ctrl adds, else it replaces it. Too small a window only
    /// clears (as in Gambas).
    fn finish_window(&mut self, a: egui::Pos2, b: egui::Pos2, shift: bool, ctrl: bool) {
        let Some(d) = self.doc.as_ref() else { return };
        let crossing = b.x < a.x;
        let r = egui::Rect::from_two_pos(a, b);
        let mut found = Vec::new();
        if (b - a).x.abs() + (b - a).y.abs() > 10.0 {
            let (ylo, yhi) = self.clip();
            let plan = matches!(self.view, View::Plan(_));
            for it in d.items.iter().filter(|i| self.shown(i)) {
                let pts: Vec<DVec3> = it
                    .geo
                    .tris
                    .iter()
                    .chain(&it.geo.lines)
                    .map(|v| sumi_geom::builder::to_d(v.pos))
                    .filter(|p| !plan || (p.y >= ylo - 1e-6 && p.y <= yhi + 1e-6))
                    .collect();
                if pts.is_empty() {
                    continue;
                }
                let scr: Vec<Option<egui::Pos2>> = pts.iter().map(|p| self.to_screen(*p)).collect();
                let hit = if crossing {
                    scr.iter().flatten().any(|p| r.contains(*p))
                        || self.crosses(it, r)
                } else {
                    scr.iter().all(|p| p.is_some_and(|p| r.contains(p)))
                };
                if hit {
                    found.push(it.entity);
                }
            }
        }
        if shift {
            self.selection.retain(|e| !found.contains(e));
        } else if ctrl {
            for e in found {
                if !self.selection.contains(&e) {
                    self.selection.push(e);
                }
            }
        } else {
            self.selection = found;
        }
        self.selection_dirty = true;
    }

    /// Whether an item's edges or faces cross a screen rectangle with none of its points inside it.
    fn crosses(&self, it: &sumi_geom::Item, r: egui::Rect) -> bool {
        let seg = |a: egui::Pos2, b: egui::Pos2| -> bool {
            let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
            (0..4).any(|i| segments_cross(a, b, corners[i], corners[(i + 1) % 4]))
        };
        let sp = |v: &sumi_geom::Vertex| self.to_screen(sumi_geom::builder::to_d(v.pos));
        for l in it.geo.lines.chunks_exact(2) {
            if let (Some(a), Some(b)) = (sp(&l[0]), sp(&l[1])) {
                if seg(a, b) {
                    return true;
                }
            }
        }
        for t in it.geo.tris.chunks_exact(3) {
            let (Some(a), Some(b), Some(c)) = (sp(&t[0]), sp(&t[1]), sp(&t[2])) else {
                continue;
            };
            if seg(a, b) || seg(b, c) || seg(c, a) || in_triangle(r.center(), a, b, c) {
                return true;
            }
        }
        false
    }

    /// The point of the plan's level under the cursor, snapped.
    fn plan_point(&self, pos: egui::Pos2) -> Option<DVec3> {
        let View::Plan(l) = self.view else {
            return None;
        };
        let d = self.doc.as_ref()?;
        let y = d.levels.get(l)?.elevation;
        let (nx, ny) = self.ndc(pos);
        let (o, dir) = camera::ray(self.vp, nx, ny);
        if dir.y.abs() < 1e-9 {
            return None;
        }
        let mut p = o + dir * ((y - o.y) / dir.y);
        // ends and corners first
        let mut snapped = false;
        let mut best = SNAP_PX;
        for q in tools::snap_points(d, l) {
            if let Some(s) = self.to_screen(DVec3::new(q.x, y, q.z)) {
                let dist = s.distance(pos);
                if dist < best {
                    best = dist;
                    p = DVec3::new(q.x, y, q.z);
                    snapped = true;
                }
            }
        }
        if !snapped {
            if let (true, Some(last)) = (self.ortho, self.tool_points.last()) {
                if (p.x - last.x).abs() > (p.z - last.z).abs() {
                    p.z = last.z;
                } else {
                    p.x = last.x;
                }
            }
            if self.grid_snap {
                let g = 0.05;
                p.x = (p.x / g).round() * g;
                p.z = (p.z / g).round() * g;
            }
        }
        Some(p)
    }

    // ------------------------------------------------------------------ editing

    fn tool_click(&mut self, p: DVec3) {
        let View::Plan(level) = self.view else { return };
        let Some(d) = &mut self.doc else { return };
        let new = match self.tool {
            Tool::Wall | Tool::Beam => {
                if let Some(&a) = self.tool_points.last() {
                    if a.distance(p) < 0.01 {
                        return;
                    }
                    let e = if self.tool == Tool::Wall {
                        tools::wall(d, level, a, p)
                    } else {
                        tools::beam(d, level, a, p)
                    };
                    self.tool_points = vec![p];
                    e
                } else {
                    self.tool_points.push(p);
                    return;
                }
            }
            Tool::Column => tools::column(d, level, p),
            Tool::Slab => {
                if let Some(&a) = self.tool_points.last() {
                    self.tool_points.clear();
                    tools::slab(d, level, a, p, &self.slab_material, self.slab_thickness)
                } else {
                    self.tool_points.push(p);
                    return;
                }
            }
            Tool::Move => {
                if let Some(&a) = self.tool_points.last() {
                    self.tool_points.clear();
                    let n = tools::translate(d, &mut self.history, &self.selection.clone(), p - a);
                    self.status = tf("Moved {0} entities", &[&n]);
                    self.tool = Tool::Select;
                    self.mark_all();
                } else if !self.selection.is_empty() {
                    self.tool_points.push(p);
                }
                return;
            }
            Tool::Select => return,
        };
        if new.is_empty() {
            return;
        }
        let names: Vec<String> = new
            .iter()
            .filter(|e| e.entity != "NODE")
            .map(|e| format!("{} {}", t(&e.entity), e.id))
            .collect();
        let idx = tools::append(d, &mut self.history, new);
        self.status = tf("Added {0}", &[&names.join(", ")]);
        self.selection = idx
            .into_iter()
            .filter(|&i| d.entities()[i].entity != "NODE")
            .collect();
        self.mark_all();
    }

    fn delete_selection(&mut self) {
        let Some(d) = &mut self.doc else { return };
        if self.selection.is_empty() {
            return;
        }
        let n = tools::delete(d, &mut self.history, std::mem::take(&mut self.selection));
        self.status = tf("Deleted {0} entities", &[&n]);
        self.hover = None;
        self.mark_all();
    }

    fn undo(&mut self, redo: bool) {
        let Some(d) = &mut self.doc else { return };
        let ok = if redo {
            self.history.redo(d)
        } else {
            self.history.undo(d)
        };
        if !ok {
            self.status = t(if redo {
                "Nothing to redo"
            } else {
                "Nothing to undo"
            })
            .into();
        }
        let n = d.entities().len();
        self.selection.retain(|&i| i < n);
        self.hover = None;
        self.mark_all();
    }

    // ------------------------------------------------------------------ UI

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(t("File"), |ui| {
                if ui.button(t("New")).clicked() {
                    self.ask_or(Pending::New);
                }
                if ui.button(t("Open…")).clicked() {
                    self.ask_or(Pending::Open(None));
                }
                let recent = self.settings.recent.clone();
                if !recent.is_empty() {
                    ui.menu_button(t("Recent"), |ui| {
                        for r in recent {
                            if ui.button(r.to_string_lossy()).clicked() {
                                self.ask_or(Pending::Open(Some(r)));
                            }
                        }
                    });
                }
                if let Some(ex) = example_project() {
                    if ui.button(t("Open example project")).clicked() {
                        self.ask_or(Pending::Open(Some(ex)));
                    }
                }
                ui.separator();
                let has = self.doc.is_some();
                if ui.add_enabled(has, egui::Button::new(t("Save"))).clicked() {
                    self.save(None);
                }
                if ui
                    .add_enabled(has, egui::Button::new(t("Save as…")))
                    .clicked()
                {
                    if let Some(p) = save_dialog(self.doc.as_ref().and_then(|d| d.path.as_deref()))
                    {
                        self.save(Some(p));
                    }
                }
                ui.separator();
                if ui.button(t("Quit")).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button(t("Edit"), |ui| {
                if ui
                    .add_enabled(self.history.can_undo(), egui::Button::new(t("Undo")))
                    .clicked()
                {
                    self.undo(false);
                }
                if ui
                    .add_enabled(self.history.can_redo(), egui::Button::new(t("Redo")))
                    .clicked()
                {
                    self.undo(true);
                }
                ui.separator();
                if ui
                    .add_enabled(!self.selection.is_empty(), egui::Button::new(t("Delete")))
                    .clicked()
                {
                    self.delete_selection();
                }
                if ui.button(t("Clear selection")).clicked() {
                    self.selection.clear();
                    self.selection_dirty = true;
                }
            });
            ui.menu_button(t("View"), |ui| {
                if ui.button(t("Fit to window")).clicked() {
                    self.fit();
                }
                ui.separator();
                for (k, name) in [
                    ("iso", "Isometric"),
                    ("top", "Top"),
                    ("front", "Front"),
                    ("back", "Back"),
                    ("left", "Left"),
                    ("right", "Right"),
                ] {
                    if ui.button(t(name)).clicked() {
                        self.standard_view(k);
                    }
                }
                ui.separator();
                for (m, name) in [
                    (Mode::Textured, "Textures"),
                    (Mode::Shaded, "Colours"),
                    (Mode::Wireframe, "Wireframe"),
                    (Mode::XRay, "X-ray"),
                ] {
                    if ui.radio(self.mode == m, t(name)).clicked() {
                        self.mode = m;
                    }
                }
                ui.separator();
                ui.checkbox(&mut self.inspector, t("Hover inspector"));
            });
            ui.menu_button(t("Language"), |ui| {
                if ui
                    .radio(sumi_i18n::get() == sumi_i18n::Lang::Es, "Español")
                    .clicked()
                {
                    sumi_i18n::set(sumi_i18n::Lang::Es);
                }
                if ui
                    .radio(sumi_i18n::get() == sumi_i18n::Lang::En, "English")
                    .clicked()
                {
                    sumi_i18n::set(sumi_i18n::Lang::En);
                }
            });
        });
    }

    fn views_bar(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.doc else { return };
        let plans = d.plans.clone();
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.view == View::Model, t("3D"))
                    .clicked()
                {
                    self.set_view(View::Model);
                }
                ui.separator();
                for (name, level) in plans {
                    if ui
                        .selectable_label(self.view == View::Plan(level), name)
                        .clicked()
                    {
                        self.set_view(View::Plan(level));
                    }
                }
            });
        });
    }

    fn tools_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Tools"));
        ui.horizontal_wrapped(|ui| {
            for tool in Tool::ALL {
                let enabled = tool == Tool::Select
                    || tool == Tool::Move
                    || matches!(self.view, View::Plan(_));
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(t(tool.label())).selected(self.tool == tool),
                    )
                    .clicked()
                {
                    self.tool = tool;
                    self.tool_points.clear();
                }
            }
        });
        if !matches!(self.view, View::Plan(_)) {
            ui.small(t("Drawing tools work in the plans: choose a floor."));
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.grid_snap, t("Grid snap"));
            ui.checkbox(&mut self.ortho, t("Ortho"));
        });
        let Some(d) = &mut self.doc else { return };
        let cur = &mut d.project.current;
        match self.tool {
            Tool::Wall => {
                let names: Vec<String> = d
                    .project
                    .wall_types
                    .iter()
                    .map(|w| w.name.clone())
                    .collect();
                combo(ui, t("Wall type"), &mut cur.wall_type, &names);
            }
            Tool::Column => {
                let names: Vec<String> =
                    d.project.sections.iter().map(|s| s.name.clone()).collect();
                combo(ui, t("Section"), &mut cur.section, &names);
            }
            Tool::Beam => {
                let names: Vec<String> =
                    d.project.sections.iter().map(|s| s.name.clone()).collect();
                combo(ui, t("Beam section"), &mut cur.beam_section, &names);
            }
            Tool::Slab => {
                let names: Vec<String> =
                    d.project.materials.iter().map(|m| m.name.clone()).collect();
                combo(ui, t("Material"), &mut self.slab_material, &names);
                ui.horizontal(|ui| {
                    ui.label(t("Thickness"));
                    ui.add(
                        egui::DragValue::new(&mut self.slab_thickness)
                            .range(0.05..=1.0)
                            .speed(0.005)
                            .suffix(" m"),
                    );
                });
            }
            _ => {}
        }
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("Properties"));
        let Some(d) = &self.doc else { return };
        match self.selection.len() {
            0 => {
                ui.label(t("Nothing selected"));
            }
            1 => {
                let i = self.selection[0];
                let e = &d.entities()[i];
                entity_grid(ui, d, e, 0);
                self.data_editor(ui, i);
            }
            n => {
                ui.label(tf("{0} selected", &[&n]));
                let mut count: std::collections::BTreeMap<&str, usize> = Default::default();
                for &i in &self.selection {
                    *count.entry(d.entities()[i].entity.as_str()).or_default() += 1;
                }
                for (g, n) in count {
                    ui.label(format!("{}: {n}", t(g)));
                }
            }
        }
    }

    /// The element's own data, edited as text and applied as one Undo step.
    fn data_editor(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(d) = &self.doc else { return };
        let e = &d.entities()[i];
        let Some(kinds) = sumi_file::ElementData::field_kinds(&e.entity) else {
            entity_grid(ui, d, e, 40);
            return;
        };
        if self.edit.as_ref().is_none_or(|(k, _)| *k != i) {
            let json = e.element().map(|x| x.to_json()).unwrap_or_default();
            let fields = kinds
                .iter()
                .filter(|(k, _)| !HIDDEN_FIELDS.contains(k))
                .map(|(k, c)| {
                    (
                        k.to_string(),
                        *c,
                        json.get(*k).map(show_full).unwrap_or_default(),
                    )
                })
                .collect();
            self.edit = Some((i, fields));
        }
        let Some((_, fields)) = &mut self.edit else {
            return;
        };
        ui.separator();
        let mut apply = false;
        egui::Grid::new("data-editor")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for (k, kind, v) in fields.iter_mut() {
                    ui.label(k.as_str());
                    let ok = *kind == 's' || v.trim().parse::<f64>().is_ok();
                    let r = ui.add(
                        egui::TextEdit::singleline(v)
                            .desired_width(150.0)
                            .text_color_opt((!ok).then_some(egui::Color32::LIGHT_RED)),
                    );
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        apply = true;
                    }
                    ui.end_row();
                }
            });
        ui.horizontal(|ui| {
            if ui.button(t("Apply")).clicked() {
                apply = true;
            }
            if ui.button(t("Cancel")).clicked() {
                self.edit = None;
            }
        });
        if apply {
            self.apply_edit();
        }
    }

    fn apply_edit(&mut self) {
        let Some((i, fields)) = self.edit.take() else {
            return;
        };
        let Some(d) = &mut self.doc else { return };
        let Some(old) = d.entities().get(i).cloned() else {
            return;
        };
        let mut map = old.element().map(|x| x.to_json()).unwrap_or_default();
        for (k, kind, v) in fields {
            let value = match kind {
                's' => serde_json::Value::String(v),
                _ => match v.trim().parse::<f64>() {
                    Ok(f) => sumi_file::data::number(if kind == 'i' { f.round() } else { f }),
                    Err(_) => continue,
                },
            };
            map.insert(k, value);
        }
        let Some(data) = sumi_file::ElementData::from_json(&old.entity, &map) else {
            return;
        };
        let mut new = old.clone();
        new.set_element(&data);
        let step = vec![tools::Change::Set {
            at: i,
            old: Box::new(old),
            new: Box::new(new),
        }];
        tools::apply(d, &step);
        self.history.push(step);
        self.mark_all();
    }

    fn central(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        self.rect = rect;
        if self.doc.is_none() {
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_rgb(28, 30, 36));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!(
                    "{}\n{}",
                    t("No project open"),
                    t("Open a project with File > Open, or the example project.")
                ),
                egui::FontId::proportional(18.0),
                egui::Color32::GRAY,
            );
            return;
        }
        if self.needs_fit && rect.is_positive() {
            self.fit();
            self.needs_fit = false;
        }
        let ppp = ui.ctx().pixels_per_point();
        let size = [
            (rect.width() * ppp).round() as u32,
            (rect.height() * ppp).round() as u32,
        ];
        self.vp = self.view_proj(self.aspect());

        // input
        let plan = matches!(self.view, View::Plan(_));
        if resp.dragged() {
            let dlt = resp.drag_delta();
            let (dx, dy) = (dlt.x as f64, dlt.y as f64);
            let primary = resp.dragged_by(egui::PointerButton::Primary);
            match self.view {
                View::Model if primary => self.orbit.rotate(dx, dy),
                View::Model => self.orbit.pan(dx, dy, rect.height() as f64),
                View::Plan(l) => {
                    let p = self.plans.entry(l).or_default();
                    let k = p.scale(rect.height() as f64);
                    p.center.x -= dx * k;
                    p.center.z -= dy * k;
                }
            }
            self.vp = self.view_proj(self.aspect());
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y) as f64;
            if scroll.abs() > 0.0 {
                let factor = (-scroll * 0.0015).exp();
                let pos = ui.input(|i| i.pointer.hover_pos());
                match self.view {
                    View::Model => {
                        let toward = pos.and_then(|p| self.pick_point(p));
                        self.orbit.zoom(factor, toward);
                    }
                    View::Plan(l) => {
                        // around the cursor
                        let before =
                            pos.map(|p| camera::ray(self.vp, self.ndc(p).0, self.ndc(p).1).0);
                        let pl = self.plans.entry(l).or_default();
                        pl.half = (pl.half * factor).clamp(0.2, 5000.0);
                        if let (Some(b), Some(p)) = (before, pos) {
                            self.vp = self.view_proj(self.aspect());
                            let after = camera::ray(self.vp, self.ndc(p).0, self.ndc(p).1).0;
                            let pl = self.plans.entry(l).or_default();
                            pl.center.x += b.x - after.x;
                            pl.center.z += b.z - after.z;
                        }
                    }
                }
                self.vp = self.view_proj(self.aspect());
            }
        }
        let pointer = resp.hover_pos();
        self.cursor = pointer.and_then(|p| self.plan_point(p));
        if !resp.dragged() {
            let h = pointer.and_then(|p| self.pick(p));
            if h != self.hover {
                self.hover = h;
                self.hover_dirty = true;
            }
        }
        if resp.clicked() {
            let shift = ui.input(|i| i.modifiers.shift);
            if self.tool == Tool::Select
                || (self.tool == Tool::Move
                    && self.tool_points.is_empty()
                    && self.selection.is_empty())
            {
                let ctrl = ui.input(|i| i.modifiers.command);
                if let Some(start) = self.window.take() {
                    // the second click ends the window (cadSelection: left to right inside, right to left crossing)
                    if let Some(end) = pointer {
                        self.finish_window(start, end, shift, ctrl);
                    }
                } else if self.hover.is_none() && self.tool == Tool::Select {
                    self.window = pointer;
                } else {
                match (self.hover, shift) {
                    (Some(e), true) => {
                        if let Some(k) = self.selection.iter().position(|&s| s == e) {
                            self.selection.remove(k);
                        } else {
                            self.selection.push(e);
                        }
                    }
                    (Some(e), false) if ctrl => {
                        if !self.selection.contains(&e) {
                            self.selection.push(e);
                        }
                    }
                    (Some(e), false) => self.selection = vec![e],
                    (None, false) => self.selection.clear(),
                    (None, true) => {}
                }
                }
                self.selection_dirty = true;
            } else if let Some(p) = self.cursor.or_else(|| {
                if plan {
                    None
                } else {
                    pointer.and_then(|p| self.pick_point(p))
                }
            }) {
                self.tool_click(p);
            }
        }
        if resp.secondary_clicked() && self.tool != Tool::Select {
            self.tool_points.clear();
        }

        // draw
        if let Some(rs) = frame.wgpu_render_state() {
            self.upload_textures(rs);
            self.upload(rs);
            let clip = self.clip();
            let light = {
                let v = DVec3::new(-0.45, 0.8, 0.35).normalize();
                [v.x as f32, v.y as f32, v.z as f32]
            };
            let vp = camera::to_f32(self.vp);
            let c = (clip.0 as f32, clip.1 as f32);
            let mode = if plan { Mode::Shaded } else { self.mode };
            let alpha = if mode == Mode::XRay { 0.22 } else { 1.0 };
            let tx = mode == Mode::Textured;
            let u = [
                Uniforms::new(vp, light, c, plan, [0.0; 4], alpha).with_textures(tx),
                Uniforms::new(vp, light, c, plan, SELECT_TINT, 1.0).with_textures(tx),
                Uniforms::new(vp, light, c, plan, HOVER_TINT, 1.0).with_textures(tx),
            ];
            if let Some(r) = &mut self.renderer {
                r.draw(rs, mode, size, BACKGROUND, u);
                if let Some(tex) = r.texture {
                    ui.painter().image(
                        tex,
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
            }
        }
        self.overlay(ui);
        if self.inspector && self.tool == Tool::Select && !resp.dragged() {
            if let (Some(e), Some(p)) = (self.hover, pointer) {
                self.inspector_box(ui, e, p);
            }
        }
    }

    /// The point of the model under the cursor (zoom and 3D picks).
    fn pick_point(&self, pos: egui::Pos2) -> Option<DVec3> {
        let d = self.doc.as_ref()?;
        let (nx, ny) = self.ndc(pos);
        let (o, dir) = camera::ray(self.vp, nx, ny);
        d.items
            .iter()
            .filter(|i| self.shown(i))
            .filter_map(|i| sumi_geom::ray_hit(i, o, dir, None))
            .min_by(f64::total_cmp)
            .map(|s| o + dir * s)
    }

    /// The tool's rubber band, the snap mark and the plan's origin.
    fn overlay(&self, ui: &egui::Ui) {
        let painter = ui.painter().with_clip_rect(self.rect);
        let stroke = egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 170, 40));
        if let (View::Plan(l), Some(d)) = (self.view, &self.doc) {
            // the rooms' names, a fixed size on screen
            for (name, c) in d.room_labels(l) {
                if let Some(p) = self.to_screen(c) {
                    painter.text(
                        p,
                        egui::Align2::CENTER_CENTER,
                        name,
                        egui::FontId::proportional(12.0),
                        egui::Color32::from_rgb(235, 235, 210),
                    );
                }
            }
            if let Some(o) = self.to_screen(DVec3::ZERO) {
                let s = egui::Stroke::new(1.0, egui::Color32::from_rgb(200, 60, 60));
                painter.line_segment([o - egui::vec2(8.0, 0.0), o + egui::vec2(8.0, 0.0)], s);
                painter.line_segment([o - egui::vec2(0.0, 8.0), o + egui::vec2(0.0, 8.0)], s);
            }
        }
        if let (Some(a), Some(b)) = (self.window, ui.input(|i| i.pointer.hover_pos())) {
            let crossing = b.x < a.x;
            let col = if crossing {
                egui::Color32::from_rgb(230, 80, 70)
            } else {
                egui::Color32::from_rgb(90, 200, 110)
            };
            let r = egui::Rect::from_two_pos(a, b);
            painter.rect_filled(r, 0.0, col.gamma_multiply(0.12));
            painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, col), egui::StrokeKind::Inside);
        }
        let Some(c) = self.cursor else { return };
        if self.tool == Tool::Select {
            return;
        }
        let Some(cs) = self.to_screen(c) else { return };
        painter.circle_stroke(cs, 4.0, stroke);
        if let Some(&a) = self.tool_points.last() {
            let Some(asn) = self.to_screen(a) else { return };
            if self.tool == Tool::Slab {
                let b = self.to_screen(DVec3::new(c.x, a.y, a.z));
                let d = self.to_screen(DVec3::new(a.x, a.y, c.z));
                if let (Some(b), Some(d)) = (b, d) {
                    painter.add(egui::Shape::closed_line(vec![asn, b, cs, d], stroke));
                }
            } else {
                painter.line_segment([asn, cs], stroke);
            }
            let len = DVec3::new(c.x - a.x, 0.0, c.z - a.z).length();
            painter.text(
                cs + egui::vec2(10.0, -10.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{len:.2} m"),
                egui::FontId::proportional(13.0),
                egui::Color32::from_rgb(255, 200, 90),
            );
        }
    }

    fn inspector_box(&self, ui: &egui::Ui, e: usize, pos: egui::Pos2) {
        if self.window.is_some() {
            return;
        }
        let Some(d) = &self.doc else { return };
        let Some(ent) = d.entities().get(e) else {
            return;
        };
        egui::Area::new(egui::Id::unique("hover-inspector"))
            .fixed_pos(pos + egui::vec2(18.0, 18.0))
            .interactable(false)
            .order(egui::Order::Tooltip)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(320.0);
                    entity_grid(ui, d, ent, 8);
                });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.doc.as_ref().is_some_and(|d| d.dirty)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let title = self
            .doc
            .as_ref()
            .map(|d| d.title())
            .unwrap_or_else(|| "sumi-designer".into());
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        self.keys(&ctx);

        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::top("views").show(ui, |ui| self.views_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(d) = &self.doc {
                    ui.label(tf("{0} entities, {1} shown", &[&d.entities().len(), &self.shown_count]));
                    ui.separator();
                }
                let prompt = self.tool.prompt(self.tool_points.len());
                if !prompt.is_empty() {
                    ui.label(egui::RichText::new(t(prompt)).color(egui::Color32::from_rgb(255, 190, 80)));
                    ui.separator();
                }
                if let Some(c) = self.cursor {
                    ui.monospace(format!("x {:.3}  z {:.3}", c.x, c.z));
                    ui.separator();
                }
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.small(t(if matches!(self.view, View::Plan(_)) {
                        "Drag: pan · wheel: zoom · click: select (Shift adds) · click on empty space: window"
                    } else {
                        "Left drag: orbit · right or middle drag: pan · wheel: zoom · click: select (Shift adds) · click on empty space: window"
                    }));
                });
            });
        });
        if self.doc.is_some() {
            egui::Panel::left("parts")
                .resizable(true)
                .default_size(240.0)
                .show(ui, |ui| {
                    ui.heading(t("Parts"));
                    let d = self.doc.as_ref().unwrap();
                    if parts::panel(ui, d, &mut self.vis) {
                        self.scene_dirty = true;
                    }
                });
            egui::Panel::right("props")
                .resizable(true)
                .default_size(290.0)
                .show(ui, |ui| {
                    self.tools_panel(ui);
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| self.properties(ui));
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.central(ui, frame));
        self.modals(&ctx);
    }
}

impl App {
    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (esc, del, z, y, s, o, f) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Delete),
                cmd && i.key_pressed(egui::Key::Z) && !i.modifiers.shift,
                cmd && (i.key_pressed(egui::Key::Y)
                    || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                cmd && i.key_pressed(egui::Key::S),
                cmd && i.key_pressed(egui::Key::O),
                i.key_pressed(egui::Key::F8),
            )
        });
        if esc {
            if self.window.is_some() {
                self.window = None;
            } else if !self.tool_points.is_empty() {
                self.tool_points.clear();
            } else if self.tool != Tool::Select {
                self.tool = Tool::Select;
            } else {
                self.selection.clear();
                self.selection_dirty = true;
            }
        }
        if del {
            self.delete_selection();
        }
        if z {
            self.undo(false);
        }
        if y {
            self.undo(true);
        }
        if s {
            self.save(None);
        }
        if o {
            self.ask_or(Pending::Open(None));
        }
        if f {
            self.ortho = !self.ortho;
        }
    }

    fn modals(&mut self, ctx: &egui::Context) {
        if let Some(msg) = self.message.clone() {
            egui::Modal::new(egui::Id::unique("message")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.label(msg);
                if ui.button(t("OK")).clicked() {
                    self.message = None;
                }
            });
        }
        if let Some(p) = self.pending.clone() {
            egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
                ui.label(t("There are unsaved changes. Save them?"));
                ui.horizontal(|ui| {
                    if ui.button(t("Save")).clicked() {
                        self.pending = None;
                        self.save(None);
                        if !self.doc.as_ref().is_some_and(|d| d.dirty) {
                            self.run_pending(p.clone());
                        }
                    }
                    if ui.button(t("Don't save")).clicked() {
                        self.pending = None;
                        if let Some(d) = &mut self.doc {
                            d.dirty = false;
                        }
                        self.run_pending(p.clone());
                    }
                    if ui.button(t("Cancel")).clicked() {
                        self.pending = None;
                    }
                });
            });
        }
    }
}

/// `Walls.Palette`: the plans' automatic wall colours, one per type in the table's order.
const PALETTE: [i64; 12] = [
    0xD75F37, 0x468CDC, 0x5AB46E, 0xB45AC8, 0xE6B432, 0x32B4B4, 0xDC5A8C, 0x8C6E50, 0x6E78A0,
    0xA0B43C, 0xE6826E, 0x3C6EB4,
];

/// An element's colour in a plan (`Walls.ColourOf`, `BIMEntityBase.PlanShade`).
fn plan_colour(d: &Doc, it: &sumi_geom::Item) -> Option<[f32; 4]> {
    let bg = BACKGROUND;
    let mix = |c: [f32; 3], k: f32| {
        Some([
            c[0] * k + bg[0] * (1.0 - k),
            c[1] * k + bg[1] * (1.0 - k),
            c[2] * k + bg[2] * (1.0 - k),
            1.0,
        ])
    };
    match it.gender.as_str() {
        "WALL" => {
            let e = &d.entities()[it.entity];
            let ty = match e.element() {
                Some(sumi_file::ElementData::Wall(w)) => w.type_name,
                _ => String::new(),
            };
            let types = &d.project.wall_types;
            let k = types.iter().position(|t| t.name == ty);
            let own = k
                .and_then(|k| types[k].extra.get("Colour"))
                .and_then(|v| v.as_i64())
                .filter(|c| *c >= 0);
            let c = own.unwrap_or(PALETTE[k.unwrap_or(0) % PALETTE.len()]);
            let c = sumi_geom::builder::rgb(c);
            Some(c)
        }
        "COLUMN" | "SHEARWALL" => Some([0.82, 0.82, 0.84, 1.0]),
        "BEAM" => mix([0.7, 0.7, 0.72], 0.5),
        "SLAB" => mix([0.55, 0.56, 0.6], 0.35),
        "FOOTING" | "STRIPFOOTING" => mix([0.6, 0.6, 0.62], 0.5),
        _ => None,
    }
}

fn combo(ui: &mut egui::Ui, label: &str, value: &mut String, options: &[String]) {
    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(label)
            .selected_text(value.as_str())
            .show_ui(ui, |ui| {
                for o in options {
                    ui.selectable_value(value, o.clone(), o);
                }
            });
    });
}

/// Type, id, layer, storey and up to `max` data fields of an entity.
fn entity_grid(ui: &mut egui::Ui, d: &Doc, e: &sumi_file::Entity, max: usize) {
    egui::Grid::new(("entity", max))
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            ui.strong(t("Type"));
            ui.strong(t(&e.entity));
            ui.end_row();
            ui.label(t("Id"));
            ui.label(&e.id);
            ui.end_row();
            ui.label(t("Layer"));
            ui.label(&e.layer);
            ui.end_row();
            if let Some(lv) = d
                .by_entity
                .get(
                    d.entities()
                        .iter()
                        .position(|x| std::ptr::eq(x, e))
                        .unwrap_or(usize::MAX),
                )
                .copied()
                .flatten()
                .and_then(|k| d.items[k].level)
            {
                ui.label(t("Storey"));
                ui.label(&d.levels[lv].name);
                ui.end_row();
            }
            let fields: Vec<(String, String)> = match e.element() {
                // the signatures and limits are the sync's bookkeeping, not the user's
                Some(data) => data
                    .to_json()
                    .into_iter()
                    .filter(|(k, _)| {
                        !matches!(
                            k.as_str(),
                            "Sign" | "Under" | "Over" | "Start" | "EndAt" | "Ducts" | "Cuts"
                        )
                    })
                    .map(|(k, v)| (k, show(&v)))
                    .collect(),
                None => {
                    let mut v = vec![];
                    if let Some(p) = e.points().next() {
                        v.push((
                            t("Points").to_string(),
                            format!(
                                "{} ({:.3}, {:.3}, {:.3})",
                                e.pts.len() / 3,
                                p[0],
                                p[1],
                                p[2]
                            ),
                        ));
                    }
                    v
                }
            };
            for (k, v) in fields
                .into_iter()
                .filter(|(_, v)| !v.is_empty() && max > 0)
                .take(max)
            {
                ui.label(k);
                ui.label(v);
                ui.end_row();
            }
            if let Some(props) = &e.props {
                for (k, v) in props.iter().take(max) {
                    ui.label(k);
                    ui.label(show(v));
                    ui.end_row();
                }
            }
        });
}

/// The sync's bookkeeping: not the user's to edit.
const HIDDEN_FIELDS: [&str; 7] = ["Sign", "Under", "Over", "Start", "EndAt", "Ducts", "Cuts"];

fn show_full(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn show(v: &serde_json::Value) -> String {
    let s = match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() != 0.0 => format!("{f:.4}").trim_end_matches('0').to_string(),
            _ => n.to_string(),
        },
        other => other.to_string(),
    };
    if s.chars().count() > 60 {
        format!("{}…", s.chars().take(60).collect::<String>())
    } else {
        s
    }
}

/// What the program remembers between sessions (`settings.json` in [`config_dir`]; the Gambas program keeps its
/// own `config.json` there, which this one doesn't touch).
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Settings {
    #[serde(default)]
    language: String,
    #[serde(default)]
    recent: Vec<PathBuf>,
}

impl Settings {
    fn path() -> Option<PathBuf> {
        config_dir().map(|d| d.join("rust-settings.json"))
    }

    fn load() -> Settings {
        let s: Settings = Self::path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // the language chosen in the menu, unless SUMI_LANG says otherwise
        if std::env::var_os("SUMI_LANG").is_none() {
            match s.language.as_str() {
                "en" => sumi_i18n::set(sumi_i18n::Lang::En),
                "es" => sumi_i18n::set(sumi_i18n::Lang::Es),
                _ => {}
            }
        }
        s
    }

    fn save(&self) {
        let Some(p) = Self::path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(p, b);
        }
    }

    fn add_recent(&mut self, path: &Path) {
        let p = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent.retain(|r| r != &p);
        self.recent.insert(0, p);
        self.recent.truncate(10);
        self.save();
    }
}

/// sumi-designer's settings folder on each system (`main` in Gambas: `~/.config/sumi-designer`).
/// The texture and asset libraries of the settings (Gambas' `config.json`, shared with it).
fn library_places() -> sumi_file::pack::Places {
    config_dir()
        .map(|c| sumi_file::pack::Places::from_config(&c.join("config.json")))
        .unwrap_or_default()
}

pub fn config_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("sumi-designer"))
    } else if cfg!(target_os = "macos") {
        home.map(|h| h.join("Library/Application Support/sumi-designer"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|h| h.join(".config")))
            .map(|p| p.join("sumi-designer"))
    }
}

fn example_project() -> Option<PathBuf> {
    let p = config_dir()?.join("base").join("base.designer-proj");
    p.exists().then_some(p)
}

fn open_dialog() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(
            t("Projects"),
            &[
                "designer-proj",
                "designer-projz",
                "designer-projx",
                "sumi-proj",
                "gcd",
            ],
        )
        .add_filter(t("All files"), &["*"])
        .pick_file()
}

fn save_dialog(current: Option<&Path>) -> Option<PathBuf> {
    let mut d =
        rfd::FileDialog::new().add_filter(t("Projects"), &["designer-proj", "designer-projz"]);
    if let Some(c) = current {
        if let Some(dir) = c.parent() {
            d = d.set_directory(dir);
        }
        if let Some(stem) = c.file_stem() {
            d = d.set_file_name(format!(
                "{}.{}",
                stem.to_string_lossy(),
                sumi_file::FILE_EXTENSION
            ));
        }
    }
    d.save_file()
}

#[allow(dead_code)]
fn _wgpu_used(_: wgpu::TextureFormat) {}

fn segments_cross(a: egui::Pos2, b: egui::Pos2, c: egui::Pos2, d: egui::Pos2) -> bool {
    let o = |p: egui::Pos2, q: egui::Pos2, r: egui::Pos2| (q - p).x * (r - p).y - (q - p).y * (r - p).x;
    let (d1, d2) = (o(c, d, a), o(c, d, b));
    let (d3, d4) = (o(a, b, c), o(a, b, d));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

fn in_triangle(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2, c: egui::Pos2) -> bool {
    let o = |p: egui::Pos2, q: egui::Pos2, r: egui::Pos2| (q - p).x * (r - p).y - (q - p).y * (r - p).x;
    let (d1, d2, d3) = (o(a, b, p), o(b, c, p), o(c, a, p));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}
