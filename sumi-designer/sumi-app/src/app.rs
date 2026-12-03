//! The window: menus, the views bar (3D and one button per floor, as Gambas' `hbModels`), the parts panel,
//! the 3D / plan view, the tools and the properties of the selection.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui_wgpu::wgpu;
use glam::{DMat4, DVec3};
use sumi_i18n::{t, tf};

use crate::camera::{self, Orbit, Plan, Walk};
use crate::doc::Doc;
use crate::parts::Visibility;
use crate::render::{GpuVertex, Mode, Renderer, TexImage, TexParams, Uniforms};
use crate::tools::{self, History, Tool};

// Gambas' view: black
const BACKGROUND: [f32; 3] = [0.0, 0.0, 0.0];
/// Behind the windows in the inside views
const SKY: [f32; 3] = [0.50, 0.60, 0.72];
const SELECT_TINT: [f32; 4] = [1.0, 0.55, 0.1, 0.55];
const HOVER_TINT: [f32; 4] = [0.45, 0.8, 1.0, 0.18];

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
    /// The main tab (`fMain.tabMain`: Models, Building...) and the right side's (Props, Layer, Parts)
    main_tab: usize,
    side_tab: usize,
    /// A special view (`Views.module`, Cmd VIEW): what it shows, solid; with ghost, the rest of its storeys
    /// see-through
    focus: Option<Focus>,
    /// The AI companion
    ai: ai::Assistant,
    /// Seen from inside (the room view): the eye, and the name of the room
    walk: Option<(Walk, String)>,
    /// The wall editor, while open
    wall_edit: Option<wall_edit::WallEdit>,
    /// The Materials tab: what is chosen, the library (read once), the texture thumbnails
    mat_sel: Option<materials::MatSel>,
    /// The room chosen in the Rooms tab
    room_sel: Option<String>,
    /// The Rooms tab's name field (create, rename)
    room_name: String,
    /// A row clicked in a tab's table (the tab picks it into the selection)
    tab_click: std::cell::Cell<Option<usize>>,
    /// The installation tabs' edit bar: label, apartment, height / power, cooling, heating
    row_edit: [String; 4],
    /// The command line under the help
    command_line: String,
    settings_win: settings_win::SettingsWin,
    /// The error report window (after a panic, or "Report a problem")
    report_win: Option<errors::ReportWin>,
    /// Designs a crash saved, offered at start
    recovered: Option<Vec<PathBuf>>,
    /// The drawing plane (Cmd PLANE): solids and revolve's default axis
    plane: sumi_geom::solids::Plane,
    /// The last point typed (the base of @)
    last_typed: [f64; 3],
    /// The Walls tab's dialog: 1 wall types, 2 openings
    walls_dialog: u8,
    library: Option<materials::Library>,
    thumbs: materials::Thumbs,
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
    /// The snap the cursor took (`snaps::END`...), shown by it
    snap_hit: Option<u32>,
    /// The grip being dragged: (entity, its point)
    grip: Option<(usize, usize)>,
    /// The Go to boxes being typed (x, y, z), None = showing the cursor's coordinates
    pub(crate) goto: Option<[String; 3]>,
    /// The Issues tab's state
    issues_ui: issues::IssuesUi,
    /// The Iron profiles tab's state
    profiles_ui: profiles::ProfilesUi,
    /// Where the open issue is pinned
    pub(crate) issue_pin: Option<(DVec3, DVec3)>,
    /// What the installations lack, computed once per revision: (revision, plumbing, HVAC, electrical)
    pub(crate) checks: Option<(u64, Vec<String>, Vec<String>, Vec<(String, String, String)>, Vec<String>)>,
    /// The rooms' loads (`Loads.Info`), computed once per revision
    pub(crate) loads: Option<(u64, std::rc::Rc<crate::loads::Info>)>,
    /// The Quantities tab's state
    qty_ui: quantities::QtyUi,
    /// The Wiring tab's state
    wiring_ui: wiring::WiringUi,
    /// The Building tab's state
    building_ui: building_tab::BuildingUi,
    /// What the box, fixture and conduit tools place
    pub(crate) place: Place,
    /// The last click in the view (when, where), for double clicks
    last_click: Option<(std::time::Instant, egui::Pos2)>,
    inspector: bool,
    slab_material: String,
    slab_thickness: f64,
    /// What the wall tool's clicks are: 0 its axis, 1 its face on side A, 2 its face on side B
    pub(crate) wall_line: u8,
    message: Option<String>,
    status: String,
    pending: Option<Pending>,
    allow_close: bool,
    shown_count: usize,
    /// Fit the view once its size is known.
    needs_fit: bool,
    /// The selected element's data being edited: (entity, field -> text).
    edit: Option<(usize, Vec<(String, char, String)>)>,
    /// Several selected: their common named properties (selection, [(name, value, as it was)])
    multi: Option<(Vec<usize>, Vec<(String, String, String)>)>,
    /// The quick form adding a rectangular section for the selected beams or columns
    quick_section: Option<crate::prop_widgets::QuickSection>,
    mode: Mode,
    settings: Settings,
    /// The saved interface size was applied
    zoom_set: bool,
    /// Decoded colour maps, by file (None: unreadable)
    tex_cache: HashMap<PathBuf, Option<image::RgbaImage>>,
    /// The texture ids whose maps are on the GPU
    tex_uploaded: std::collections::BTreeSet<u32>,
    /// `--shot <file.png>`: the window saved there once it has drawn, then the program ends (for checks)
    pub shot: Option<(std::path::PathBuf, u32)>,
}

#[path = "shell.rs"]
mod shell;
#[path = "tabs.rs"]
pub(crate) mod tabs;
#[path = "wall_edit.rs"]
pub(crate) mod wall_edit;
#[path = "materials.rs"]
pub(crate) mod materials;
#[path = "walls_tab.rs"]
mod walls_tab;
#[path = "ai.rs"]
mod ai;
#[path = "cmd.rs"]
pub(crate) mod cmd;
#[path = "cmd_tables.rs"]
mod cmd_tables;
#[path = "cmd_more.rs"]
mod cmd_more;
#[path = "tools_more.rs"]
mod tools_more;
#[path = "clipboard.rs"]
mod clipboard;
#[path = "settings_win.rs"]
mod settings_win;
#[path = "typed.rs"]
pub(crate) mod typed;

#[path = "issues.rs"]
mod issues;

#[path = "profiles.rs"]
mod profiles;

#[path = "terrain_tab.rs"]
mod terrain_tab;

#[path = "quantities.rs"]
pub(crate) mod quantities;

#[path = "wiring.rs"]
pub(crate) mod wiring;

#[path = "building_tab.rs"]
mod building_tab;

#[path = "errors.rs"]
pub(crate) mod errors;
pub use shell::ORANGE;

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        Self::style(&cc.egui_ctx);
        let renderer = cc
            .wgpu_render_state
            .as_ref()
            .map(|rs| Renderer::new(&rs.device));
        let mut app = Self::with_renderer(renderer);
        app.inspector = app.settings.inspector.unwrap_or(true);
        crate::icons::set_system(app.settings.system_icons.unwrap_or(true));
        app.recovered = Some(sumi_report::report::recovered_files(&errors::recovery_dir(), sumi_file::FILE_EXTENSION));
        app
    }

    #[cfg(test)]
    pub(crate) fn test_with(d: crate::doc::Doc) -> Self {
        let mut a = Self::with_renderer(None);
        a.vis = Visibility::from_doc(&d);
        a.doc = Some(d);
        a
    }

    #[cfg(test)]
    pub(crate) fn doc_ref(&self) -> &crate::doc::Doc {
        self.doc.as_ref().unwrap()
    }

    /// The app without a window yet (and in tests, without any)
    pub(crate) fn with_renderer(renderer: Option<Renderer>) -> Self {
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
            main_tab: 0,
            side_tab: 2,
            wall_edit: None,
            walk: None,
            goto: None,
            last_click: None,
            issues_ui: Default::default(),
            profiles_ui: Default::default(),
            issue_pin: None,
            checks: None,
            loads: None,
            qty_ui: Default::default(),
            wiring_ui: Default::default(),
            building_ui: Default::default(),
            place: Place::default(),
            focus: None,
            ai: Default::default(),
            mat_sel: None,
            room_sel: None,
            room_name: String::new(),
            tab_click: Default::default(),
            row_edit: Default::default(),
            command_line: String::new(),
            settings_win: Default::default(),
            report_win: None,
            recovered: None,
            plane: Default::default(),
            last_typed: [0.0; 3],
            walls_dialog: 0,
            library: None,
            thumbs: Default::default(),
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
            snap_hit: None,
            grip: None,
            inspector: true,
            slab_material: "H21".into(),
            slab_thickness: 0.12,
            wall_line: 0,
            message: None,
            status: String::new(),
            pending: None,
            allow_close: false,
            shown_count: 0,
            needs_fit: false,
            edit: None,
            quick_section: None,
            multi: None,
            mode: Mode::Textured,
            settings: Settings::load(),
            zoom_set: false,
            tex_cache: HashMap::new(),
            tex_uploaded: Default::default(),
            shot: None,
        }
    }

    // ------------------------------------------------------------------ files

    pub fn open(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ifc")) {
            self.import_ifc(path);
            return;
        }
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
                sumi_report::log::info(&format!("Opened {} ({} entities)", path.display(), d.entities().len()), "App::open");
                self.status = tf(
                    "Opened {0} in {1} s",
                    &[
                        &path.display(),
                        &format!("{:.2}", t0.elapsed().as_secs_f64()),
                    ],
                );
                self.set_doc(d);
            }
            Err(e) => {
                sumi_report::log::warning(&format!("Could not open {}: {e}", path.display()), "App::open");
                self.message = Some(tf("Could not open {0}: {1}", &[&path.display(), &e]));
            }
        }
    }

    /// An IFC file (Revit, ArchiCAD...) as a new project: not saved until it is given a name.
    fn import_ifc(&mut self, path: &Path) {
        let t0 = std::time::Instant::now();
        let read = std::fs::read(path).map_err(|e| e.to_string());
        match read.and_then(|b| sumi_ifc::import(&b).map_err(|e| e.to_string())) {
            Ok((project, r)) => {
                let mut d = Doc::from_project(project);
                // its name for Save as (an .ifc is never written over)
                d.path = Some(path.to_path_buf());
                d.dirty = true;
                for l in r.lines() {
                    sumi_report::log::info(&l, "App::import_ifc");
                }
                self.status = tf(
                    "Imported {0} in {1} s",
                    &[&path.display(), &format!("{:.2}", t0.elapsed().as_secs_f64())],
                );
                let mut lines = vec![
                    tf("{0} from {1}", &[&r.schema, &r.origin]),
                    tf(
                        "{0} storeys, {1} walls with {2} openings, {3} slabs, {4} columns, {5} beams, {6} rooms",
                        &[&r.storeys, &r.walls, &r.openings, &r.slabs, &r.columns, &r.beams, &r.rooms],
                    ),
                ];
                if let Some(n) = r.restored {
                    lines.push(tf("A sumi-designer file: the project rebuilt as it was ({0} elements)", &[&n]));
                }
                if r.shear_walls > 0 {
                    lines.push(tf("{0} shear walls", &[&r.shear_walls]));
                }
                if r.curved > 0 {
                    lines.push(tf("{0} curved walls as straight ones along their chords", &[&r.curved]));
                }
                lines.extend(r.notes.iter().cloned());
                if r.meshes > 0 {
                    let what: Vec<String> = r.meshed.iter().map(|(k, n)| format!("{k} {n}")).collect();
                    lines.push(tf("{0} other elements as meshes: {1}", &[&r.meshes, &what.join(", ")]));
                }
                if let Some((x, y)) = r.moved {
                    lines.push(tf("Far from the origin: moved by ({0}, {1}) m", &[&format!("{:.1}", -x), &format!("{:.1}", -y)]));
                }
                if !r.skipped.is_empty() {
                    let what: Vec<String> = r.skipped.iter().map(|(k, n)| format!("{k} {n}")).collect();
                    lines.push(tf("Not read: {0}", &[&what.join(", ")]));
                }
                self.message = Some(lines.join("\n"));
                self.set_doc(d);
            }
            Err(e) => {
                sumi_report::log::warning(&format!("Could not import {}: {e}", path.display()), "App::import_ifc");
                self.message = Some(tf("Could not open {0}: {1}", &[&path.display(), &e]));
            }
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
                sumi_report::log::info(&format!("Saved {}", path.display()), "App::save");
                d.path = Some(path.clone());
                d.dirty = false;
                self.settings.add_recent(&path);
                self.status = tf("Saved {0}", &[&path.display()]);
                if self.settings.glb_on_save {
                    if let Err(e) = crate::glb::export(d, &path) {
                        self.status = tf("Could not write the .glb: {0}", &[&e]);
                    }
                }
            }
            Err(e) => {
                sumi_report::log::error(&format!("Could not save {}: {e}", path.display()), "App::save");
                self.message = Some(tf("Could not save {0}: {1}", &[&path.display(), &e]));
            }
        }
    }

    /// Writes the .glb for sumi-e next to the project (`file_exportglb`)
    pub(super) fn export_glb(&mut self) {
        let Some(d) = &self.doc else { return };
        let Some(path) = d.path.clone() else {
            self.message = Some(t("Save the project first: the .glb goes next to it").to_string());
            return;
        };
        match crate::glb::export(d, &path) {
            Ok(n) => self.status = tf("{0} elements written to {1}", &[&n, &path.with_extension("glb").display()]),
            Err(e) => self.message = Some(tf("Could not write the .glb: {0}", &[&e])),
        }
    }

    /// The design as an IFC file (IFC4 or IFC4.3), where the user says (`File > Export > IFC`)
    pub(super) fn export_ifc(&mut self, schema: sumi_ifc::export::Schema) {
        let Some(d) = &self.doc else { return };
        let mut dlg = rfd::FileDialog::new().add_filter("IFC", &["ifc"]);
        if let Some(cur) = d.path.as_deref() {
            if let Some(dir) = cur.parent() {
                dlg = dlg.set_directory(dir);
            }
            if let Some(stem) = cur.file_stem() {
                dlg = dlg.set_file_name(format!("{}.ifc", stem.to_string_lossy()));
            }
        }
        let Some(path) = dlg.save_file() else { return };
        let path = if path.extension().is_none() { path.with_extension("ifc") } else { path };
        let t0 = std::time::Instant::now();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (text, x) = sumi_ifc::export::export(&d.project, &name, schema);
        // written beside and renamed: a reader never gets half a file
        let part = path.with_extension("ifc.part");
        match std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, &path)) {
            Ok(()) => {
                self.status = tf(
                    "IFC written to {0}: {1} walls, {2} slabs, {3} columns and beams, {4} rooms, {5} others ({6} s)",
                    &[&path.display(), &x.walls, &x.slabs, &x.members, &x.spaces, &x.others, &format!("{:.2}", t0.elapsed().as_secs_f64())],
                );
                sumi_report::log::info(&format!("IFC export to {}", path.display()), "App::export_ifc");
            }
            Err(e) => self.message = Some(tf("Could not write {0}: {1}", &[&path.display(), &e])),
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
        // a plan or the Model's button ends the room view
        self.walk = None;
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
            "hidden" => Mode::Hidden,
            "shaded" | "colours" => Mode::Shaded,
            "shadows" => Mode::Shadows,
            "rendered" | "noedges" => Mode::Rendered,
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
            .filter_map(|k| d.looks.get(*k as usize - 1))
            .flat_map(|l| [l.base_color.clone(), l.normal.clone()])
            .flatten()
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
                normal: used
                    .contains(&(i as u32 + 1))
                    .then(|| l.normal.as_ref().and_then(|p| self.tex_cache.get(p).cloned().flatten()))
                    .flatten(),
                params: TexParams {
                    place: [
                        (1.0 / l.tile) as f32,
                        l.rotation.to_radians() as f32,
                        l.offset[0] as f32,
                        l.offset[1] as f32,
                    ],
                    factor: l.factor,
                    pbr: [l.metallic as f32, l.roughness as f32, l.normal_scale as f32, l.normal.as_ref().is_some_and(|p| self.tex_cache.get(p).is_some_and(|x| x.is_some())) as u8 as f32],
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

    /// A special view of one discipline (its parts' layers), the rest see-through.
    pub fn set_focus(&mut self, discipline: &str) {
        let Some(d) = &self.doc else { return };
        let ids = d.items.iter().filter(|i| i.layer.starts_with(discipline)).map(|i| i.entity).collect();
        self.open_focus(Focus::new(d, ids, true, discipline.to_string()));
    }

    /// A point of view: the eye somewhere, looking at a point (walked and turned as the room view).
    pub fn look_from(&mut self, eye: DVec3, at: DVec3) {
        self.set_view(View::Model);
        self.walk = Some((Walk::looking(eye, at), format!("{:.2}; {:.2}; {:.2}", eye.x, eye.y, eye.z)));
        self.scene_dirty = true;
    }

    /// The floor under a point: the highest level at or below it (its elevation).
    fn floor_under(&self, y: f64) -> f64 {
        self.doc
            .as_ref()
            .and_then(|d| d.levels.iter().map(|l| l.elevation).filter(|&e| e <= y + 0.05).max_by(f64::total_cmp))
            .unwrap_or(y)
    }

    /// Stands at a point picked in 3D: on the floor under it, 1.6 m up (past it when it is a wall: a double click on
    /// a facade enters the building), looking as the camera looked (level).
    pub fn stand_at(&mut self, p: DVec3) {
        let dir = match &self.walk {
            Some((w, _)) => w.dir(),
            None => (self.orbit.target - self.orbit.eye()).normalize_or(DVec3::NEG_Z),
        };
        let h = DVec3::new(dir.x, 0.0, dir.z).normalize_or(DVec3::NEG_Z);
        let floor = self.floor_under(p.y);
        // a floor: stand on it; a wall (well above its floor): go through it, into the room behind
        let mut eye = if p.y - floor > 0.3 { p + h * 0.6 } else { p };
        eye.y = floor + 1.6;
        self.look_from(eye, eye + h);
    }

    /// Goes to the floor above (+1) or below (-1) while walking, at eye height.
    fn walk_floor(&mut self, step: i32) {
        let Some(d) = &self.doc else { return };
        let mut el: Vec<f64> = d.levels.iter().map(|l| l.elevation).collect();
        el.sort_by(f64::total_cmp);
        let Some((w, label)) = &mut self.walk else { return };
        let here = w.eye.y - 1.6;
        let next = if step > 0 {
            el.iter().copied().find(|&e| e > here + 0.05)
        } else {
            el.iter().copied().rev().find(|&e| e < here - 0.05)
        };
        if let Some(e) = next {
            w.eye.y = e + 1.6;
            *label = format!("{:.2}; {:.2}; {:.2}", w.eye.x, w.eye.y, w.eye.z);
            self.scene_dirty = true;
        }
    }

    /// Opens a special view (it replaces the one open).
    pub fn open_focus(&mut self, f: Focus) {
        self.status = tf("View: {0}", &[&f.title]);
        // framed on what it shows (Gambas' isolated tab fits its camera the first time)
        let frame = self.doc.as_ref().and_then(|d| d.bounds(|i| f.ids.contains(&i.entity) && !i.is_2d));
        self.focus = Some(f);
        self.set_view(View::Model);
        if let Some((lo, hi)) = frame {
            self.walk = None;
            self.orbit.fit(lo, hi);
            self.needs_fit = false;
        }
        self.scene_dirty = true;
        self.selection_dirty = true;
    }

    pub fn standard_view(&mut self, which: &str) {
        self.walk = None;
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
                if let Some((lo, hi)) = d.bounds(|i| !i.is_2d && self.vis.item_shown(&i.layer, i.level)) {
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
    /// Drawn see-through: in a special view with ghost, what it doesn't show (3D only).
    fn ghosted(&self, it: &sumi_geom::Item) -> bool {
        match (&self.focus, self.view) {
            (Some(f), View::Model) => f.active && f.ghost && !f.ids.contains(&it.entity),
            _ => false,
        }
    }

    fn shown(&self, it: &sumi_geom::Item) -> bool {
        // a special view: what it shows, and with ghost the rest of those storeys (3D only)
        if let (Some(f), View::Model) = (&self.focus, self.view) {
            if f.active && !f.ids.contains(&it.entity) {
                if !f.ghost || it.is_2d || !it.level.is_none_or(|l| f.levels.contains(&l)) {
                    return false;
                }
            }
        }
        if !self.vis.item_shown(&it.layer, it.level) {
            return false;
        }
        match self.view {
            View::Model => !it.is_2d,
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
                if let Some((w, _)) = &self.walk {
                    return w.proj(aspect, ext) * w.view();
                }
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
        let _t = Profile::new("upload");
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
        let view = self.view;
        let below = match self.view {
            View::Plan(l) => self.vis.below_shown(l),
            View::Model => true,
        };
        let scene = self.scene_dirty.then(|| {
            let shown: Vec<&sumi_geom::Item> = d.items.iter().filter(|i| self.shown(i)).collect();
            let (mut tris, mut lines) = (Vec::new(), Vec::new());
            let (mut gtris, mut glines) = (Vec::new(), Vec::new());
            let mut glass = Vec::new();
            for it in &shown {
                if self.ghosted(it) {
                    gtris.extend(it.geo.tris.iter().map(GpuVertex::from));
                    glines.extend(it.geo.lines.iter().map(GpuVertex::from));
                    continue;
                }
                // plans: walls by their type's colour, columns opaque, beams and slabs fainter (set3)
                let colour = if plan { plan_colour(d, it) } else { None };
                match colour {
                    Some(c) => tris.extend(
                        it.geo
                            .tris
                            .iter()
                            .map(|v| GpuVertex::from(&sumi_geom::Vertex { color: c, ..*v })),
                    ),
                    None => {
                        for v in &it.geo.tris {
                            // what has its own transparency (glass) goes see-through
                            if v.color[3] < 0.99 {
                                glass.push(GpuVertex::from(v));
                            } else {
                                tris.push(GpuVertex::from(v));
                            }
                        }
                    }
                }
                lines.extend(it.geo.lines.iter().map(GpuVertex::from));
                // a stair in its plan: its whole symbol over the cut (outline, treads, walking line), as Gambas
                if let (View::Plan(l), "STAIR") = (view, it.gender.as_str()) {
                    if it.level == Some(l) {
                        if let Some(e) = d.entities().get(it.entity) {
                            lines.extend(stair_symbol(e, d.plan_cut(l) - 0.01).iter().map(GpuVertex::from));
                        }
                    }
                }
            }
            (shown.len(), (tris, lines), (gtris, glines), glass)
        });
        // the open issue's pin (with the selection): a ball where the void goes and a mast over it
        let pin = self.issue_pin.filter(|_| self.focus.as_ref().is_some_and(|f| f.active));
        let sel = self.selection_dirty.then(|| {
            let (mut tris, mut lines) = collect(self.selection.iter().filter_map(|&e| item_of(e)));
            if let Some((p, eye)) = pin {
                // from the crossing toward the eye, so its head shows even when the crossing is inside the concrete
                let tip = p + (eye - p).normalize_or(DVec3::Y) * 0.7;
                let red = [0.95, 0.15, 0.1, 1.0];
                let mut g = sumi_geom::Geo::default();
                g.ball(p, 0.05, red);
                g.round_tube(&[p, tip], 0.008, red);
                g.ball(tip, 0.06, red);
                tris.extend(g.tris.iter().map(GpuVertex::from));
                lines.extend(g.lines.iter().map(GpuVertex::from));
            }
            (tris, lines)
        });
        // seen from inside the hover isn't tinted (a whole wall would be): only its inspector box
        let walking = self.walk.is_some();
        let hov = self
            .hover_dirty
            .then(|| collect(self.hover.filter(|_| !walking).and_then(item_of).into_iter()));
        let Some(r) = &mut self.renderer else { return };
        r.fresh |= scene.is_some() || sel.is_some() || hov.is_some();
        if let Some((n, (tris, lines), (gtris, glines), glass)) = scene {
            r.scene.upload(&rs.device, &tris, &lines);
            r.glass.upload(&rs.device, &glass, &[]);
            r.shadow_dirty = true;
            r.ghost.upload(&rs.device, &gtris, &glines);
            self.shown_count = n;
            // 3D: the dot grid and the axes; a plan: the level below in grey (part Structure/Level below)
            let (dots, axes) = match view {
                View::Plan(l) if below => (Vec::new(), plan_refs(d, l)),
                View::Plan(_) => (Vec::new(), Vec::new()),
                View::Model => helpers(d),
            };
            r.helpers.upload(&rs.device, &dots, &axes);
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
        let _t = Profile::new("pick");
        let d = self.doc.as_ref()?;
        let (nx, ny) = self.ndc(pos);
        let (o, dir) = camera::ray(self.vp, nx, ny);
        let clip = self.clip();
        let clip = Some((clip.0, clip.1));
        let mut best: Option<(f64, usize)> = None;
        for it in d.items.iter().filter(|i| self.shown(i) && self.vis.pickable(&i.layer, i.level) && !self.ghosted(i)) {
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
            for it in d.items.iter().filter(|i| self.shown(i) && self.vis.pickable(&i.layer, i.level) && !self.ghosted(i)) {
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

    /// The grips of what is selected in this plan: (entity, its point, where). At most 200 entities.
    fn grip_points(&self) -> Vec<(usize, usize, DVec3)> {
        let (View::Plan(l), Some(d)) = (self.view, &self.doc) else { return vec![] };
        let on: std::collections::HashSet<usize> = d.items.iter().filter(|it| it.level == Some(l)).map(|it| it.entity).collect();
        let y = d.levels.get(l).map(|x| x.elevation).unwrap_or(0.0);
        let sizes = crate::snaps::Sizes::of(&d.project);
        self.selection
            .iter()
            .filter(|i| on.contains(i))
            .take(200)
            .filter_map(|&i| d.entities().get(i).map(|e| (i, e)))
            .flat_map(|(i, e)| crate::snaps::grips(e, &sizes).into_iter().map(move |(k, p)| (i, k, DVec3::new(p.x, y, p.z))))
            .collect()
    }

    /// The grip under a point of the screen (within 7 pixels)
    fn grip_at(&self, pos: egui::Pos2) -> Option<(usize, usize)> {
        self.grip_points()
            .into_iter()
            .filter_map(|(i, k, p)| self.to_screen(p).map(|s| (i, k, s.distance(pos))))
            .filter(|g| g.2 <= self.settings.grip_px() * 0.5 + 3.0)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|g| (g.0, g.1))
    }

    /// The point of the plan's level under the cursor, snapped (the snap it took in `snap_hit`).
    fn plan_point(&mut self, pos: egui::Pos2) -> Option<DVec3> {
        self.snap_hit = None;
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
        // the object snaps, among what the plan shows near the cursor (not the grip's own entity)
        let reach = {
            let k = self.to_screen(p + DVec3::X).map(|q| q.distance(pos)).unwrap_or(1.0).max(1e-3) as f64;
            self.settings.snap_px() as f64 / k + 0.01
        };
        let skip = self.grip.map(|g| g.0);
        let apparent = self.settings.snaps() & crate::snaps::APPARENT_INTERSECTION != 0;
        let sizes = crate::snaps::Sizes::of(&d.project);
        let shapes: Vec<crate::snaps::Shape> = d
            .items
            .iter()
            .filter(|it| it.level == Some(l) && Some(it.entity) != skip && self.shown(it))
            .filter(|it| {
                // near the cursor: its box grown by the snap's reach (the lines of apparent intersections go on)
                apparent || (p.x >= it.lo.x - reach && p.x <= it.hi.x + reach && p.z >= it.lo.z - reach && p.z <= it.hi.z + reach)
            })
            .filter_map(|it| d.entities().get(it.entity))
            .map(|e| crate::snaps::shape(e, y, &sizes))
            .collect();
        let base = match self.grip {
            // the grip's entity's other end: square to another wall from there
            Some((e, k)) => d.entities().get(e).and_then(|e| {
                let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
                (q.len() == 2).then(|| DVec3::new(q[1 - k.min(1)].x, y, q[1 - k.min(1)].z))
            }),
            None => self.tool_points.last().map(|q| DVec3::new(q.x, y, q.z)),
        };
        let screen = |q: DVec3| self.to_screen(q);
        let hit = crate::snaps::find(&shapes, self.settings.snaps(), pos, self.settings.snap_px(), base, &screen);
        if let Some((q, kind, _)) = hit {
            self.snap_hit = Some(kind);
            return Some(DVec3::new(q.x, y, q.z));
        }
        if let (true, Some(last)) = (self.ortho, base) {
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
        Some(p)
    }

    // ------------------------------------------------------------------ editing

    fn tool_click(&mut self, p: DVec3) {
        let View::Plan(level) = self.view else { return };
        if let Tool::Do(k) = self.tool {
            self.do_click(k, level, p);
            return;
        }
        let Some(d) = &mut self.doc else { return };
        let new = match self.tool {
            Tool::Wall | Tool::Beam => {
                if let Some(&a) = self.tool_points.last() {
                    if a.distance(p) < 0.01 {
                        return;
                    }
                    let e = if self.tool == Tool::Wall {
                        // drawn by a face: the axis goes half the wall (and that side's finish) to the other side
                        let (a, b) = match (self.wall_line, crate::snaps::Sizes::of(&d.project).walls.get(&d.project.current.wall_type).copied()) {
                            (1 | 2, Some((n0, n1))) => {
                                let u = DVec3::new(p.x - a.x, 0.0, p.z - a.z).normalize_or_zero();
                                let n = DVec3::new(-u.z, 0.0, u.x);
                                let off = if self.wall_line == 1 { n1 } else { n0 };
                                (a - n * off, p - n * off)
                            }
                            _ => (a, p),
                        };
                        tools::wall(d, level, a, b)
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
            Tool::Box | Tool::Fixture => {
                let r = if self.tool == Tool::Box {
                    tools::elec_box(d, level, p, &self.place.box_kind, &self.place.system)
                } else {
                    tools::fixture(d, level, p, &self.place.fixture_kind)
                };
                match r {
                    Ok(v) => v,
                    Err(e) => {
                        self.status = t(&e).to_string();
                        return;
                    }
                }
            }
            Tool::Conduit => {
                // the box or unit nearest the click in plan (0.35 m)
                let near = d
                    .entities()
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| matches!(e.entity.as_str(), "ELECBOX" | "PLUMBFIX") && !e.id.contains('~'))
                    .filter_map(|(i, e)| {
                        let q = DVec3::from(e.points().next()?);
                        let lv = d.levels[level].elevation;
                        let next = d.levels.get(level + 1).map(|l| l.elevation).unwrap_or(f64::MAX);
                        (q.y >= lv - 0.01 && q.y < next - 0.01).then(|| (i, glam::DVec2::new(q.x - p.x, q.z - p.z).length()))
                    })
                    .filter(|x| x.1 <= 0.35)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|x| x.0);
                let Some(i) = near else {
                    self.status = t("No box or unit there").to_string();
                    return;
                };
                match self.place.from.take() {
                    None => {
                        self.place.from = Some(i);
                        self.tool_points = vec![p];
                        self.status = tf("From {0}: now the box or unit it goes to", &[&d.entities()[i].id]);
                        return;
                    }
                    Some(a) => {
                        self.tool_points.clear();
                        let pl = self.place.clone();
                        match tools::conduit(d, a, i, &pl.line_system, &pl.tube, pl.diameter) {
                            Ok(v) => v,
                            Err(e) => {
                                self.status = t(&e).to_string();
                                return;
                            }
                        }
                    }
                }
            }
            Tool::Pipe => {
                let Some(i) = tools::pipe_end_near(d, level, p) else {
                    self.status = t("Click a fixture or a duct: a pipe goes from one to another").to_string();
                    return;
                };
                match self.place.from.take() {
                    None => {
                        self.place.from = Some(i);
                        self.tool_points = vec![p];
                        self.status = tf("From {0}: now the fixture or duct where it ends", &[&d.entities()[i].id]);
                        return;
                    }
                    Some(a) => {
                        self.tool_points.clear();
                        let pl = self.place.clone();
                        match tools::pipe(d, a, i, &pl.pipe_system, pl.pipe_diameter) {
                            Ok(v) => v,
                            Err(e) => {
                                self.status = t(&e).to_string();
                                return;
                            }
                        }
                    }
                }
            }
            Tool::Select | Tool::Do(_) => return,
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

    /// What the current tool takes (the type, section, material...), over the properties.
    fn tool_options(&mut self, ui: &mut egui::Ui) {
        if self.tool != Tool::Select {
            ui.strong(t(self.tool.label()));
        }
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
                ui.horizontal(|ui| {
                    ui.label(t("Draw by"));
                    for (k, name, tip) in [
                        (0u8, "Axis", "The clicks are the wall's axis"),
                        (1, "Face A", "The clicks are the face on the right of the way you draw (side A): the wall goes to the left"),
                        (2, "Face B", "The clicks are the face on the left of the way you draw (side B): the wall goes to the right"),
                    ] {
                        ui.selectable_value(&mut self.wall_line, k, t(name)).on_hover_text(t(tip));
                    }
                });
            }
            Tool::Column => {
                let names: Vec<String> =
                    d.project.sections.iter().map(|s| s.name.clone()).collect();
                combo(ui, t("Section"), &mut cur.section, &names);
                let mats: Vec<String> = d.project.materials.iter().filter(|m| m.e > 0.0).map(|m| m.name.clone()).collect();
                combo(ui, t("Material"), &mut cur.column_material, &mats);
            }
            Tool::Beam => {
                let names: Vec<String> =
                    d.project.sections.iter().map(|s| s.name.clone()).collect();
                combo(ui, t("Beam section"), &mut cur.beam_section, &names);
                let mats: Vec<String> = d.project.materials.iter().filter(|m| m.e > 0.0).map(|m| m.name.clone()).collect();
                combo(ui, t("Material"), &mut cur.beam_material, &mats);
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
                let wall = e.entity == "WALL";
                entity_grid(ui, d, e, 0);
                if wall && ui.button(t("Edit wall")).clicked() {
                    self.edit_wall(i);
                    return;
                }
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
                self.multi_editor(ui);
            }
        }
    }

    /// Several selected: the named properties they all have (writable), a value where they agree; Apply sets what
    /// changed on all of them (Cmd SET, one undo step), as Gambas' inspector does
    fn multi_editor(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.doc else { return };
        let sel = self.selection.clone();
        if self.multi.as_ref().is_none_or(|m| m.0 != sel) {
            let genders: std::collections::BTreeSet<&str> = sel.iter().filter_map(|&i| d.entities().get(i)).map(|e| e.entity.as_str()).collect();
            let first = genders.iter().next().copied().unwrap_or("");
            let names: Vec<String> = crate::props::names(first).into_iter().filter(|n| genders.iter().all(|g| crate::props::has(g, n))).collect();
            let rows = names
                .iter()
                .map(|n| {
                    let vals: std::collections::BTreeSet<String> = sel.iter().filter_map(|&i| d.entities().get(i)).filter_map(|e| crate::props::get(e, n)).map(|v| show_full(&v)).collect();
                    let v = if vals.len() == 1 { vals.into_iter().next().unwrap() } else { String::new() };
                    (n.to_string(), v.clone(), v)
                })
                .collect();
            self.multi = Some((sel.clone(), rows));
        }
        let Some((_, rows)) = &mut self.multi else { return };
        if rows.is_empty() {
            return;
        }
        ui.separator();
        let mut apply = false;
        let gender = sel.first().and_then(|&i| d.entities().get(i)).map(|e| e.entity.clone()).unwrap_or_default();
        let mut new_section = false;
        egui::Grid::new("multi-editor").num_columns(2).striped(true).show(ui, |ui| {
            for (n, v, _) in rows.iter_mut() {
                ui.label(crate::props::label(&gender, n));
                let w = crate::prop_widgets::widget_for_prop(d, &gender, n);
                match crate::prop_widgets::edit(ui, ("multi", n.as_str()), &w, v) {
                    Some(p) => {
                        apply |= p.changed;
                        new_section |= p.new_section;
                    }
                    None => {
                        if ui.add(egui::TextEdit::singleline(v).desired_width(150.0)).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            apply = true;
                        }
                    }
                }
                ui.end_row();
            }
        });
        if new_section {
            let cur = rows.iter().find(|r| r.0 == "section").map(|r| r.1.clone()).unwrap_or_default();
            self.quick_section = Some(crate::prop_widgets::QuickSection::for_member(d, &gender, &cur));
        }
        if let Some(q) = &mut self.quick_section {
            match q.ui(ui, d) {
                Some(true) => {
                    let q = self.quick_section.take().unwrap();
                    let name = q.add(self.doc.as_mut().unwrap());
                    if let Some((_, rows)) = &mut self.multi {
                        if let Some(r) = rows.iter_mut().find(|r| r.0 == "section") {
                            r.1 = name;
                        }
                    }
                    apply = true;
                }
                Some(false) => self.quick_section = None,
                None => {}
            }
        }
        let Some(d) = &self.doc else { return };
        let Some((_, rows)) = &self.multi else { return };
        if ui.button(t("Apply")).clicked() {
            apply = true;
        }
        if !apply {
            return;
        }
        let props: serde_json::Map<String, serde_json::Value> = rows
            .iter()
            .filter(|(_, v, old)| v != old && !v.trim().is_empty())
            .map(|(n, v, _)| (n.clone(), v.trim().parse::<f64>().map(|f| serde_json::json!(f)).unwrap_or_else(|_| serde_json::json!(v.trim()))))
            .collect();
        if props.is_empty() {
            return;
        }
        let ids: Vec<String> = sel.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
        let r = self.cmd("SET", &serde_json::json!({"ids": ids, "props": props}));
        self.multi = None;
        self.status = if r["ok"] == serde_json::json!(true) { t("Done").to_string() } else { r["error"].as_str().unwrap_or("").to_string() };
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
                        // a float to 6 decimals: 0.19, not 0.18999999999999997
                        json.get(*k)
                            .map(|v| match v.as_f64().filter(|_| v.is_f64()) {
                                Some(f) => format!("{}", (f * 1e6).round() / 1e6 + 0.0),
                                None => show_full(v),
                            })
                            .unwrap_or_default(),
                    )
                })
                .collect();
            self.edit = Some((i, fields));
        }
        // what the program works out is shown, not edited (its sync would undo it), but for the values that can
        // also be the user's own (a stair's riser and tread)
        let gender = e.entity.clone();
        let derived = crate::props::derived_fields(&gender);
        let Some((_, fields)) = &mut self.edit else {
            return;
        };
        ui.separator();
        let mut apply = false;
        let mut new_section = false;
        egui::Grid::new("data-editor")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for (k, kind, v) in fields.iter_mut() {
                    let own = crate::props::own_input(&gender, k).is_some();
                    let label = ui.label(t(k));
                    if own {
                        label.on_hover_text(t("Worked out by the program; type a value to fix it, 0 to work it out again"));
                    } else if derived.contains(&k.as_str()) {
                        label.on_hover_text(t("Worked out by the program"));
                        // as wide as the boxes, wrapped: a long problem would widen the panel for good
                        ui.scope(|ui| {
                            ui.set_max_width(150.0);
                            // a float as 0.7, not -0.7000000000000002
                            let shown = v.trim().parse::<f64>().map(|f| format!("{}", (f * 1e4).round() / 1e4 + 0.0)).unwrap_or_else(|_| v.clone());
                            ui.add(egui::Label::new(egui::RichText::new(shown).weak()).wrap());
                        });
                        ui.end_row();
                        continue;
                    }
                    // a name from the project's tables from a list, yes / no as a checkbox; chosen, it is applied
                    let w = crate::prop_widgets::widget_for(d, &gender, k);
                    if let Some(p) = crate::prop_widgets::edit(ui, ("data", k.as_str()), &w, v) {
                        apply |= p.changed;
                        new_section |= p.new_section;
                        ui.end_row();
                        continue;
                    }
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
        if new_section {
            let cur = fields.iter().find(|f| f.0 == "Section").map(|f| f.2.clone()).unwrap_or_default();
            self.quick_section = Some(crate::prop_widgets::QuickSection::for_member(d, &gender, &cur));
        }
        if let Some(q) = &mut self.quick_section {
            match q.ui(ui, d) {
                Some(true) => {
                    let q = self.quick_section.take().unwrap();
                    let name = q.add(self.doc.as_mut().unwrap());
                    if let Some((_, fields)) = &mut self.edit {
                        if let Some(f) = fields.iter_mut().find(|f| f.0 == "Section") {
                            f.2 = name;
                        }
                    }
                    apply = true;
                }
                Some(false) => self.quick_section = None,
                None => {}
            }
        }
        ui.horizontal(|ui| {
            if ui.button(t("Apply")).clicked() {
                apply = true;
            }
            if ui.button(t("Cancel")).clicked() {
                self.edit = None;
                self.quick_section = None;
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
        let derived = crate::props::derived_fields(&old.entity);
        for (k, kind, v) in fields {
            let value = match kind {
                's' => serde_json::Value::String(v),
                _ => match v.trim().parse::<f64>() {
                    Ok(f) => sumi_file::data::number(if kind == 'i' { f.round() } else { f }),
                    Err(_) => continue,
                },
            };
            match crate::props::own_input(&old.entity, &k) {
                // a derived value typed over becomes the user's own: kept in its own field, the shown one follows
                Some(own) => {
                    let was = map.get(&k).and_then(|x| x.as_f64());
                    if value.as_f64().is_some_and(|f| was.is_none_or(|w| (f - w).abs() > 1e-6)) {
                        map.insert(own.to_string(), value);
                    }
                }
                None if derived.contains(&k.as_str()) => {}
                None => {
                    map.insert(k, value);
                }
            }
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
        // a grip of what is selected, dragged: its point follows the cursor (snapped) and goes there when let go
        if plan && self.tool == Tool::Select && resp.drag_started_by(egui::PointerButton::Primary) {
            self.grip = ui.input(|i| i.pointer.press_origin()).and_then(|q| self.grip_at(q));
            if self.grip.is_some() {
                self.window = None;
            }
        }
        if resp.dragged() && self.grip.is_none() {
            let dlt = resp.drag_delta();
            let (dx, dy) = (dlt.x as f64, dlt.y as f64);
            let primary = resp.dragged_by(egui::PointerButton::Primary);
            match self.view {
                // inside, any drag looks around (fModels.RoomView)
                View::Model if self.walk.is_some() => self.walk.as_mut().unwrap().0.look(dx, dy),
                // Ctrl (Cmd on macOS) + left drag turns the view where the camera stands
                View::Model if primary && ui.input(|i| i.modifiers.command) => self.orbit.look(dx, dy),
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
        if resp.hovered() && matches!(self.view, View::Model) && self.walk.is_none() {
            // the wheel moves the camera toward the cursor or away from it (what is under the cursor stays under it, as
            // a zoom at the cursor in 2D CAD), 0.2 m a notch whatever is there, so it goes through walls; Shift is 4
            // notches. From the wheel's own events, not the smoothed scroll, which Shift may turn sideways
            let notches = ui.input(|i| wheel_notches(&i.events));
            if let (true, Some(pos)) = (notches != 0.0, ui.input(|i| i.pointer.hover_pos())) {
                let (nx, ny) = self.ndc(pos);
                let (_, dir) = camera::ray(self.vp, nx, ny);
                let n = notches * if ui.input(|i| i.modifiers.shift) { 4.0 } else { 1.0 };
                self.orbit.dolly(dir, 0.2 * n);
                self.vp = self.view_proj(self.aspect());
            }
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y) as f64;
            if scroll.abs() > 0.0 {
                let factor = (-scroll * 0.0015).exp();
                let pos = ui.input(|i| i.pointer.hover_pos());
                match self.view {
                    View::Model if self.walk.is_some() => {
                        // the wheel walks
                        self.walk.as_mut().unwrap().0.walk(scroll * 0.004, 0.0);
                    }
                    // above
                    View::Model => {}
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
        let pointer = resp.hover_pos().or_else(|| if self.grip.is_some() { ui.input(|i| i.pointer.hover_pos()) } else { None });
        self.cursor = match pointer {
            Some(p) => self.plan_point(p),
            None => None,
        };
        if self.grip.is_some() && !resp.dragged() {
            let (e, k) = self.grip.take().unwrap();
            if let (Some(to), Some(d)) = (self.cursor, self.doc.as_mut()) {
                if crate::snaps::grip_edit(d, &mut self.history, e, k, to) {
                    self.mark_all();
                    self.status = t("Point moved").to_string();
                }
            }
        }
        if !resp.dragged() {
            let h = pointer.and_then(|p| self.pick(p));
            if h != self.hover {
                self.hover = h;
                self.hover_dirty = true;
            }
        }
        // a double click in 3D stands there (a point of view at eye height, looking the same way). Counted here with
        // real time too: egui times clicks by frame, and on a big model the first click's frame can be long
        let mut double = resp.double_clicked();
        if resp.clicked() {
            let now = std::time::Instant::now();
            let at = ui.input(|i| i.pointer.interact_pos());
            if let (Some((t, p)), Some(q)) = (self.last_click, at) {
                double |= now.duration_since(t).as_secs_f64() < 0.7 && p.distance(q) < 6.0;
            }
            self.last_click = if double { None } else { at.map(|q| (now, q)) };
        }
        if double && self.view == View::Model {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()).and_then(|q| self.pick_point(q)) {
                self.stand_at(p);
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
            // the sun fixed in the world, from the north-west (-X, -Z) at ~50 degrees (fModels.SunDirection)
            let light = {
                let v = DVec3::new(-0.455, 0.766, -0.455).normalize();
                [v.x as f32, v.y as f32, v.z as f32]
            };
            // the eye, the light it carries inside, the haze by the model's size
            let (eye, headlight) = match (&self.walk, self.view) {
                (Some((w, _)), View::Model) => (w.eye, 0.5f32),
                (_, View::Model) => (self.orbit.eye(), 0.12),
                _ => (DVec3::new(0.0, 1e4, 0.0), 0.0),
            };
            let extent = self.doc.as_ref().and_then(|d| d.bounds(|i| !i.is_2d)).map(|(lo, hi)| (hi - lo).length()).unwrap_or(50.0).max(10.0);
            let haze = if plan { 0.0 } else { (0.6 / (extent * 3.0)) as f32 };
            let eye_f = [eye.x as f32, eye.y as f32, eye.z as f32];
            let vp = camera::to_f32(self.vp);
            let c = (clip.0 as f32, clip.1 as f32);
            let mode = if plan { Mode::Shaded } else { self.mode };
            let alpha = if mode == Mode::XRay { 0.22 } else { 1.0 };
            let tx = matches!(mode, Mode::Textured | Mode::Rendered);
            // the sun's shadows: its view over the model's bounds (Gambas' PrepareShadows)
            let shadow_vp = (mode == Mode::Shadows).then(|| {
                let (lo, hi) = self.doc.as_ref().and_then(|d| d.bounds(|i| !i.is_2d)).unwrap_or((DVec3::splat(-10.0), DVec3::splat(10.0)));
                let (c0, r) = ((lo + hi) / 2.0, ((hi - lo).length() / 2.0).max(1.0));
                let l = DVec3::new(light[0] as f64, light[1] as f64, light[2] as f64);
                let view = DMat4::look_at_rh(c0 + l * (r * 2.0), c0, DVec3::Y);
                camera::to_f32(DMat4::orthographic_rh(-r, r, -r, r, r * 0.5, r * 3.5) * view)
            });
            let scene_u = Uniforms::new(vp, light, c, plan, [0.0; 4], alpha).with_textures(tx).with_eye(eye_f, headlight, haze).with_shadows(shadow_vp);
            let scene_u = match mode {
                Mode::Hidden => scene_u.with_lines(Some(BACKGROUND)),
                Mode::Wireframe => scene_u.with_lines(None),
                _ => scene_u,
            };
            let u = [
                scene_u,
                Uniforms::new(vp, light, c, plan, SELECT_TINT, 1.0).with_textures(tx).with_eye(eye_f, headlight, haze),
                Uniforms::new(vp, light, c, plan, HOVER_TINT, 1.0).with_textures(tx).with_eye(eye_f, headlight, haze),
                // the see-through rest: pale faces, edges half faded
                Uniforms::new(vp, light, c, plan, [0.55, 0.6, 0.68, 0.4], self.settings.ghost_opacity()).with_eye(eye_f, headlight, haze),
            ];
            // ambient occlusion: 3D, lit modes; inside a small radius, from afar one that grows with distance
            let mut ao_params = crate::render::AoParams::default();
            if self.view == View::Model && matches!(mode, Mode::Textured | Mode::Rendered | Mode::Shaded | Mode::Shadows) {
                let ext = self.doc.as_ref().and_then(|d| d.bounds(|_| true)).map(|(lo, hi)| (hi - lo).length()).unwrap_or(50.0);
                let aspect = self.aspect();
                let (pm, radius, strength) = match &self.walk {
                    Some((w, _)) => (w.proj(aspect, ext), 0.5, 0.85),
                    None => (self.orbit.proj(aspect, ext), (self.orbit.distance * 0.02).clamp(0.3, 4.0), 0.7),
                };
                let c = pm.to_cols_array_2d();
                ao_params.proj = [c[0][0] as f32, c[1][1] as f32, c[2][2] as f32, c[3][2] as f32];
                ao_params.look = [strength, radius as f32, 0.0, 0.0];
            }
            if let Some(r) = &mut self.renderer {
                // seen from inside, a sky behind the windows instead of the black of the model space
                let bg = if self.walk.is_some() && !matches!(mode, Mode::Hidden | Mode::Wireframe) { SKY } else { BACKGROUND };
                r.ao = ao_params;
                let _t = Profile::new("draw");
                r.draw(rs, mode, size, bg, u, true);
                drop(_t);
                if let Some(tex) = r.texture {
                    ui.painter().image(
                        tex,
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
            }
            let ctx = ui.ctx().clone();
            self.bcf_step(rs, &ctx);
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
        let _t = Profile::new("pick_point");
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
            // texts and dimensions' values, at their size
            for it in &d.items {
                if !self.shown(it) || !(it.gender == "TEXT" || it.gender.starts_with("DIMENSION")) {
                    continue;
                }
                let Some(e) = d.entities().get(it.entity) else { continue };
                let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
                let (at, text, h) = if it.gender == "TEXT" {
                    let Some(&p) = q.first() else { continue };
                    let Some(sumi_file::drawing::Drawing::Text(tx)) = e.drawing() else { continue };
                    (p, tx.text, if tx.height > 0.0 { tx.height } else { 0.3 })
                } else {
                    let Some((a, b, _, mid)) = sumi_geom::elements::dimension(e, &q) else { continue };
                    (mid, format!("{:.2}", sumi_geom::elements::dim_value(e, a, b)), 0.18)
                };
                let (Some(p), Some(p2)) = (self.to_screen(at), self.to_screen(at + DVec3::X * h)) else { continue };
                let px = (p2 - p).length().clamp(6.0, 200.0);
                let anchor = if it.gender == "TEXT" { egui::Align2::LEFT_BOTTOM } else { egui::Align2::CENTER_BOTTOM };
                painter.text(p, anchor, text, egui::FontId::proportional(px), egui::Color32::from_rgb(240, 200, 120));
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
        // the grips of what is selected: blue squares, the one under the cursor or dragged red
        if self.tool == Tool::Select {
            let under = ui.input(|i| i.pointer.hover_pos()).and_then(|q| self.grip_at(q));
            for (i, k, p) in self.grip_points() {
                let Some(sp) = self.to_screen(p) else { continue };
                let hot = Some((i, k)) == self.grip || Some((i, k)) == under;
                let col = if hot { egui::Color32::from_rgb(230, 60, 50) } else { egui::Color32::from_rgb(60, 120, 230) };
                let g = self.settings.grip_px();
                let r = egui::Rect::from_center_size(sp, egui::vec2(g, g));
                painter.rect_filled(r, 0.0, col);
                painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, egui::Color32::WHITE), egui::StrokeKind::Inside);
            }
        }
        let Some(c) = self.cursor else { return };
        let Some(cs) = self.to_screen(c) else { return };
        // the snap taken: its mark and its name
        if let Some(kind) = self.snap_hit {
            if self.tool != Tool::Select || self.grip.is_some() {
                snap_mark(&painter, cs, kind);
            }
        }
        if let Some((e, k)) = self.grip {
            // the dragged point's rubber band from the entity's other points
            if let Some(d) = &self.doc {
                if let Some(ent) = d.entities().get(e) {
                    let q: Vec<DVec3> = ent.points().map(DVec3::from).collect();
                    for (j, p) in q.iter().enumerate() {
                        if j != k && (j + 1 == k || k + 1 == j) {
                            if let Some(ps) = self.to_screen(DVec3::new(p.x, c.y, p.z)) {
                                painter.line_segment([ps, cs], stroke);
                            }
                        }
                    }
                }
            }
            return;
        }
        if self.tool == Tool::Select {
            return;
        }
        painter.circle_stroke(cs, 4.0, stroke);
        let taken: Vec<egui::Pos2> = self.tool_points.iter().filter_map(|q| self.to_screen(*q)).collect();
        if taken.len() >= 2 {
            painter.add(egui::Shape::line(taken, stroke));
        }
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
        // a panic in a frame is caught: the design is saved and the report shown (errors.rs, Gambas' ErrorReport)
        if self.crash_mode() {
            self.crash_view(ui);
            return;
        }
        if let Err(c) = sumi_report::report::guard(|| self.frame(ui, frame)) {
            self.crashed(c);
            ui.ctx().request_repaint();
        }
        self.shot_step(ui.ctx());
    }
}

impl App {
    /// `--shot`: after some frames (the scene built and fitted), the window as a PNG, and out.
    fn shot_step(&mut self, ctx: &egui::Context) {
        let Some((path, n)) = &mut self.shot else { return };
        *n += 1;
        ctx.request_repaint();
        if *n == 20 {
            // a message would hide the view: it is in the log
            self.message = None;
        }
        if *n == 30 {
            let path = path.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.size;
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                let r = image::RgbaImage::from_raw(w as u32, h as u32, rgba).map(|b| b.save(&path));
                if !matches!(r, Some(Ok(()))) {
                    eprintln!("could not write {}", path.display());
                }
                std::process::exit(0);
            });
        }
    }
}

impl App {
    /// Whether an entity's part is locked on its storey: it can't be picked, moved or edited
    pub(crate) fn entity_locked(&self, i: usize) -> bool {
        let Some(d) = &self.doc else { return false };
        match d.by_entity.get(i).copied().flatten() {
            Some(k) => !self.vis.pickable(&d.items[k].layer, d.items[k].level),
            None => d.entities().get(i).is_some_and(|e| !self.vis.pickable(&e.layer, None)),
        }
    }

    /// What is locked leaves the selection, however it got there (a click, a table, the issues, a command)
    pub(crate) fn drop_locked_selection(&mut self) {
        if self.selection.iter().any(|&i| self.entity_locked(i)) {
            self.selection = self.selection.iter().copied().filter(|&i| !self.entity_locked(i)).collect();
            self.selection_dirty = true;
        }
    }

    fn frame(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let _frame_t = Profile::new("frame");
        let ctx = ui.ctx().clone();
        self.drop_locked_selection();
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
        // the chosen size from the first frame on (set before the window is known it lays out a 10000-point screen);
        // then remember it when Ctrl + / Ctrl - changed it
        if !self.zoom_set {
            self.zoom_set = true;
            ctx.set_zoom_factor(self.settings.ui_scale());
        } else if (ctx.zoom_factor() - self.settings.ui_scale()).abs() > 1e-3 {
            self.settings.ui_scale = Some(ctx.zoom_factor());
            self.settings.save();
        }

        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::top("tabs").show(ui, |ui| self.main_tabs(ui));
        if self.main_tab != 0 {
            egui::CentralPanel::default().show(ui, |ui| self.other_tab(ui));
            self.modals(&ctx);
            self.wall_editor(&ctx);
            self.walls_dialogs(&ctx);
            self.ai_poll(&ctx);
            self.ai_window(&ctx);
            self.settings_window(&ctx);
            self.report_window(&ctx);
            self.recovery_window(&ctx);
            errors::crash_test(self.doc.as_mut());
            return;
        }
        egui::Panel::left("tools")
            .resizable(true)
            .default_size(262.0)
            .show(ui, |ui| self.tool_groups(ui));
        egui::Panel::right("side")
            .resizable(true)
            .default_size(340.0)
            .show(ui, |ui| self.side(ui));
        egui::Panel::top("viewbar").show(ui, |ui| self.view_bar(ui));
        egui::Panel::bottom("models").show(ui, |ui| self.models_row(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.central(ui, frame));
        self.modals(&ctx);
        self.wall_editor(&ctx);
        self.walls_dialogs(&ctx);
        self.ai_poll(&ctx);
        self.ai_window(&ctx);
        self.settings_window(&ctx);
        self.report_window(&ctx);
        self.recovery_window(&ctx);
        errors::crash_test(self.doc.as_mut());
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
        if self.walk.is_some() && self.view == View::Model {
            let (pgup, pgdn) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::PageUp) || i.key_pressed(egui::Key::E),
                    i.key_pressed(egui::Key::PageDown) || i.key_pressed(egui::Key::Q),
                )
            });
            if pgup || pgdn {
                self.walk_floor(if pgup { 1 } else { -1 });
            }
            let fast = ctx.input(|i| i.modifiers.shift);
            let (dt, up, down, left, right, a, dkey) = ctx.input(|i| {
                (
                    i.stable_dt.min(0.1) as f64 * if fast { 3.0 } else { 1.0 },
                    i.key_down(egui::Key::ArrowUp) || i.key_down(egui::Key::W),
                    i.key_down(egui::Key::ArrowDown) || i.key_down(egui::Key::S),
                    i.key_down(egui::Key::ArrowLeft),
                    i.key_down(egui::Key::ArrowRight),
                    i.key_down(egui::Key::A),
                    i.key_down(egui::Key::D),
                )
            });
            let w = &mut self.walk.as_mut().unwrap().0;
            let step = 1.4 * dt;
            let fwd = (up as i32 - down as i32) as f64 * step;
            let side = (dkey as i32 - a as i32) as f64 * step;
            let turn = (right as i32 - left as i32) as f64 * dt * 1.2;
            if fwd != 0.0 || side != 0.0 || turn != 0.0 {
                w.walk(fwd, side);
                w.yaw += turn;
                ctx.request_repaint();
            }
        }
        if self.walk.is_none() && self.view == View::Model {
            // fly the orbit camera: arrows forward / back and strafe, PageUp / PageDown up and down (Shift faster)
            let (dt, fwd, side, rise) = ctx.input(|i| {
                let k = |a: egui::Key, b: egui::Key| (i.key_down(a) as i32 - i.key_down(b) as i32) as f64;
                let on = !i.modifiers.command && !i.modifiers.alt;
                (
                    i.stable_dt.min(0.1) as f64 * if i.modifiers.shift { 3.0 } else { 1.0 },
                    if on { k(egui::Key::ArrowUp, egui::Key::ArrowDown) } else { 0.0 },
                    if on { k(egui::Key::ArrowRight, egui::Key::ArrowLeft) } else { 0.0 },
                    if on { k(egui::Key::PageUp, egui::Key::PageDown) } else { 0.0 },
                )
            });
            if fwd != 0.0 || side != 0.0 || rise != 0.0 {
                let step = self.orbit.fly_speed() * dt;
                self.orbit.fly(fwd * step, side * step, rise * step);
                ctx.request_repaint();
            }
            // W / S as the wheel, held: toward the cursor (straight ahead if it is not on the view) and back; A / D
            // sideways, square to where it looks and to the vertical; 3 m/s, Shift 3 times that
            let (ws, ad, pointer) = ctx.input(|i| {
                let k = |a: egui::Key, b: egui::Key| (i.key_down(a) as i32 - i.key_down(b) as i32) as f64;
                let on = !i.modifiers.command && !i.modifiers.alt;
                (
                    if on { k(egui::Key::W, egui::Key::S) } else { 0.0 },
                    if on { k(egui::Key::D, egui::Key::A) } else { 0.0 },
                    i.pointer.hover_pos().filter(|p| self.rect.contains(*p)),
                )
            });
            if ws != 0.0 || ad != 0.0 {
                let ahead = (self.orbit.target - self.orbit.eye()).normalize_or_zero();
                let toward = pointer.map(|p| {
                    let (nx, ny) = self.ndc(p);
                    camera::ray(self.vp, nx, ny).1
                });
                let step = 3.0 * dt;
                self.orbit.dolly(toward.unwrap_or(ahead), ws * step);
                self.orbit.dolly(ahead.cross(glam::DVec3::Y), ad * step);
                self.vp = self.view_proj(self.aspect());
                ctx.request_repaint();
            }
        }
        if esc && self.walk.is_some() {
            // back to the camera it had (LeaveRoomView)
            self.walk = None;
            return;
        }
        if esc {
            if self.window.is_some() {
                self.window = None;
            } else if !self.tool_points.is_empty() {
                self.tool_points.clear();
                self.place.from = None;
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
        // copy, cut and paste (CadClipboard)
        for ev in ctx.input(|i| i.events.clone()) {
            match ev {
                egui::Event::Copy | egui::Event::Cut => {
                    if let Some(text) = self.copy_text() {
                        ctx.copy_text(text);
                        if matches!(ev, egui::Event::Cut) {
                            self.delete_selection();
                        }
                    }
                }
                egui::Event::Paste(text) => {
                    let r = self.paste_text(&text);
                    self.status = if r["ok"] == serde_json::json!(true) {
                        tf("Pasted {0}", &[&r["created"].as_array().map(|a| a.len()).unwrap_or(0)])
                    } else {
                        r["error"].as_str().unwrap_or("").to_string()
                    };
                }
                _ => {}
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && matches!(self.tool, Tool::Do(_)) {
            self.do_finish();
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
                            "Sign" | "Under" | "Over" | "Start" | "EndAt" | "Ducts" | "Cuts" | "RiserSet" | "TreadSet"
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
                ui.label(t(&k));
                ui.label(v);
                ui.end_row();
            }
            if let Some(props) = &e.props {
                for (k, v) in props.iter().take(max) {
                    ui.label(t(k));
                    ui.label(show(v));
                    ui.end_row();
                }
            }
        });
}

/// The sync's bookkeeping: not the user's to edit.
const HIDDEN_FIELDS: [&str; 9] = ["Sign", "Under", "Over", "Start", "EndAt", "Ducts", "Cuts", "RiserSet", "TreadSet"];

pub(super) fn show_full(v: &serde_json::Value) -> String {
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
/// The see-through rest of a special view: its opacity by default, and how far it goes
pub(crate) const GHOST_OPACITY: f32 = 0.055;
pub(crate) const GHOST_RANGE: (f32, f32) = (0.005, 0.3);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Settings {
    #[serde(default)]
    language: String,
    #[serde(default)]
    recent: Vec<PathBuf>,
    /// Write the .glb for sumi-e with every Save (`Config.GlbOnSave`)
    #[serde(default)]
    glb_on_save: bool,
    /// The size of the text and the whole interface (egui's zoom; Ctrl + / Ctrl - change it too)
    #[serde(default)]
    ui_scale: Option<f32>,
    /// The object snaps turned on (`snaps::END`...); none saved: `snaps::DEFAULT`
    #[serde(default)]
    pub(crate) snaps: Option<u32>,
    /// How close the cursor must be to snap, and the grips' size (pixels)
    #[serde(default)]
    pub(crate) snap_px: Option<f32>,
    #[serde(default)]
    pub(crate) grip_px: Option<f32>,
    /// The hover inspector on
    #[serde(default)]
    pub(crate) inspector: Option<bool>,
    /// How opaque the rest is in a special view with ghost (0.005 to 0.3)
    #[serde(default)]
    pub(crate) ghost_opacity: Option<f32>,
    /// The desktop theme's icons for the common buttons
    #[serde(default)]
    pub(crate) system_icons: Option<bool>,
}

/// Text and interface a bit bigger than egui's own size unless the user chose another.
pub const UI_SCALE: f32 = 1.2;

impl Settings {
    pub(crate) fn ghost_opacity(&self) -> f32 {
        self.ghost_opacity.unwrap_or(GHOST_OPACITY).clamp(GHOST_RANGE.0, GHOST_RANGE.1)
    }

    pub(crate) fn ui_scale(&self) -> f32 {
        self.ui_scale.filter(|z| (0.5..=3.0).contains(z)).unwrap_or(UI_SCALE)
    }

    pub(crate) fn snap_px(&self) -> f32 {
        self.snap_px.filter(|v| (2.0..=100.0).contains(v)).unwrap_or(settings_win::SNAP_PX)
    }

    pub(crate) fn grip_px(&self) -> f32 {
        self.grip_px.filter(|v| (3.0..=30.0).contains(v)).unwrap_or(settings_win::GRIP_PX)
    }

    pub(crate) fn snaps(&self) -> u32 {
        self.snaps.unwrap_or(crate::snaps::DEFAULT)
    }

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

/// The base project the tests compare with, in the config folder of each system (no HOME on Windows: a missing
/// folder gives a path that doesn't exist, and the tests that need it skip)
#[cfg(test)]
pub(crate) fn test_base_project() -> PathBuf {
    config_dir().unwrap_or_default().join("base").join("base.designer-proj")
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
                "ifc",
            ],
        )
        .add_filter(t("IFC (Revit, ArchiCAD, Allplan...)"), &["ifc", "IFC"])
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

/// Gambas' 3D view helpers: the drawing plane (y = 0) as a green dot grid around the model, every 0.5 m, and the
/// axes through the origin, X red, Y green, Z blue (as `fModels` draws them). The dots go in the triangle list and
/// are drawn as points.
fn helpers(d: &Doc) -> (Vec<GpuVertex>, Vec<GpuVertex>) {
    let v = |p: [f32; 3], c: [f32; 4]| GpuVertex::from(&sumi_geom::Vertex { pos: p, normal: [0.0; 3], color: c, tex: 0 });
    let (lo, hi) = d.bounds(|i| !i.is_2d).unwrap_or((DVec3::splat(-10.0), DVec3::splat(10.0)));
    let r = ((hi - lo).length() * 0.75).clamp(10.0, 400.0);
    let c = (lo + hi) / 2.0;
    let step = if r > 150.0 { 2.0 } else if r > 60.0 { 1.0 } else { 0.5 };
    let green = [0.1, 0.75, 0.15, 1.0];
    let mut dots = Vec::new();
    let (x0, z0) = (((c.x - r) / step).floor() * step, ((c.z - r) / step).floor() * step);
    let n = (2.0 * r / step) as i32;
    for i in 0..=n {
        for j in 0..=n {
            dots.push(v([(x0 + i as f64 * step) as f32, 0.0, (z0 + j as f64 * step) as f32], green));
        }
    }
    let e = (r * 1.5) as f32;
    let axes = vec![
        v([-e, 0.0, 0.0], [0.85, 0.1, 0.1, 1.0]),
        v([e, 0.0, 0.0], [0.85, 0.1, 0.1, 1.0]),
        v([0.0, -e, 0.0], [0.1, 0.8, 0.1, 1.0]),
        v([0.0, e, 0.0], [0.1, 0.8, 0.1, 1.0]),
        v([0.0, 0.0, -e], [0.15, 0.25, 0.95, 1.0]),
        v([0.0, 0.0, e], [0.15, 0.25, 0.95, 1.0]),
    ];
    (dots, axes)
}

/// What a plan marks in grey of the level below (`PlanView.Refs`, `RefEdges`): the beams and slabs at its base,
/// and the nodes there that no column of this storey stands on, drawn at the plan's height.
fn plan_refs(d: &Doc, l: usize) -> Vec<GpuVertex> {
    let Some(lv) = d.levels.get(l) else { return vec![] };
    let base = if l > 0 { d.levels[l - 1].elevation } else { return vec![] };
    let y = lv.elevation as f32;
    let grey = [0.45, 0.45, 0.45, 1.0];
    let v = |x: f32, z: f32| GpuVertex::from(&sumi_geom::Vertex { pos: [x, y, z], normal: [0.0; 3], color: grey, tex: 0 });
    let ents = d.entities();
    let at_base = |e: &sumi_file::Entity| {
        let mut n = 0;
        e.points().all(|p| {
            n += 1;
            (p[1] - base).abs() < 0.01
        }) && n > 0
    };
    let mut out = Vec::new();
    // columns of this storey: where they stand
    let columns: Vec<(f64, f64)> = d
        .items
        .iter()
        .filter(|it| it.gender == "COLUMN" && it.level == Some(l))
        .filter_map(|it| ents.get(it.entity).and_then(|e| e.points().next()).map(|p| (p[0], p[2])))
        .collect();
    for it in &d.items {
        let Some(e) = ents.get(it.entity) else { continue };
        match it.gender.as_str() {
            "BEAM" | "SLAB" if at_base(e) => {
                // its outline in plan: the edges of its geometry, flattened
                for seg in it.geo.lines.chunks_exact(2) {
                    let (a, b) = (seg[0].pos, seg[1].pos);
                    if (a[0] - b[0]).abs() + (a[2] - b[2]).abs() < 1e-4 {
                        continue;
                    }
                    out.push(v(a[0], a[2]));
                    out.push(v(b[0], b[2]));
                }
            }
            "NODE" if at_base(e) => {
                let Some(p) = e.points().next() else { continue };
                if columns.iter().any(|c| (c.0 - p[0]).abs() < 0.001 && (c.1 - p[2]).abs() < 0.001) {
                    continue;
                }
                let (x, z, h) = (p[0] as f32, p[2] as f32, 0.08f32);
                for (a, b) in [((-h, -h), (h, -h)), ((h, -h), (h, h)), ((h, h), (-h, h)), ((-h, h), (-h, -h))] {
                    out.push(v(x + a.0, z + a.1));
                    out.push(v(x + b.0, z + b.1));
                }
            }
            _ => {}
        }
    }
    out
}

/// A special view (`Isolation` with `Special`): what it shows (entity indices), whether the rest of their storeys
/// is drawn see-through, those storeys, and its title.
/// What the box, fixture and conduit tools place (fElec, fLowCurr, fPlumb, fHvac: what new ones take)
#[derive(Clone)]
pub struct Place {
    pub box_kind: String,
    pub system: String,
    pub fixture_kind: String,
    pub line_system: String,
    pub tube: String,
    pub diameter: f64,
    /// What new pipes take (`Pipes.CurrSystem`); diameter 0 = the usual one
    pub pipe_system: String,
    pub pipe_diameter: f64,
    /// The conduit tool's first box
    pub from: Option<usize>,
}

impl Default for Place {
    fn default() -> Self {
        Place {
            box_kind: "outlet".into(),
            system: "power".into(),
            fixture_kind: "split".into(),
            line_system: "power".into(),
            tube: "pvc".into(),
            diameter: 20.0,
            pipe_system: "cold".into(),
            pipe_diameter: 0.0,
            from: None,
        }
    }
}

/// The installations a placing tool works for: what its boxes, fixtures and lines take
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Discipline {
    Power,
    Low,
    Plumbing,
    Hvac,
}

/// The kinds of electrical boxes, low-current systems, fixtures, HVAC units and lines the tabs offer
pub const ELEC_KINDS: [&str; 10] = ["outlet", "special", "single", "switch", "light", "junction", "secondary", "main", "storey", "meter"];
pub const LOW_SYSTEMS: [&str; 10] = ["alarm", "fire", "cctv", "data", "intercom", "tv", "audio", "access", "automation", "low"];
pub const PLUMB_KINDS: [&str; 17] = ["toilet", "bidet", "basin", "shower", "bathtub", "sink", "laundry", "washer", "heater", "boiler", "tank", "cistern", "pump", "biodigester", "bed", "network", "chamber"];
pub const HVAC_KINDS: [&str; 13] = ["split", "cassette", "ducted", "fancoil", "radiator", "manifold", "extractor", "grille", "diffuser", "condenser", "chiller", "heatboiler", "ahu"];
pub const HVAC_LINES: [&str; 3] = ["refrigerant", "condensate", "heating"];
pub const HVAC_TUBES: [&str; 4] = ["copper", "pvc", "pex", "steel"];

impl Place {
    /// Sets what the box, fixture and line tools place to the discipline's, keeping what was chosen there before.
    pub fn ready(&mut self, d: Discipline) {
        match d {
            Discipline::Power => {
                self.system = "power".into();
                if !ELEC_KINDS.contains(&self.box_kind.as_str()) {
                    self.box_kind = "outlet".into();
                }
                self.line_system = "power".into();
                if !["pvc", "corrugated", "steel"].contains(&self.tube.as_str()) {
                    self.tube = "pvc".into();
                }
            }
            Discipline::Low => {
                if !LOW_SYSTEMS.contains(&self.system.as_str()) {
                    self.system = "alarm".into();
                }
                let kinds = crate::tools::low_kinds(&self.system);
                if !kinds.contains(&self.box_kind.as_str()) {
                    self.box_kind = kinds[0].to_string();
                }
                self.line_system = self.system.clone();
                self.tube = "pvc".into();
            }
            Discipline::Plumbing => {
                if !PLUMB_KINDS.contains(&self.fixture_kind.as_str()) {
                    self.fixture_kind = "toilet".into();
                }
            }
            Discipline::Hvac => {
                if !HVAC_KINDS.contains(&self.fixture_kind.as_str()) {
                    self.fixture_kind = "split".into();
                }
                if !HVAC_LINES.contains(&self.line_system.as_str()) {
                    self.line_system = "refrigerant".into();
                }
                if !HVAC_TUBES.contains(&self.tube.as_str()) {
                    self.tube = "copper".into();
                }
            }
        }
    }

    /// Whether the tool now places for the discipline
    pub fn is(&self, d: Discipline, tool: tools::Tool) -> bool {
        let line = tool == tools::Tool::Conduit;
        match d {
            Discipline::Power => if line { self.line_system == "power" } else { self.system == "power" },
            Discipline::Low => LOW_SYSTEMS.contains(&if line { &self.line_system } else { &self.system }.as_str()),
            Discipline::Plumbing => PLUMB_KINDS.contains(&self.fixture_kind.as_str()),
            Discipline::Hvac => if line { HVAC_LINES.contains(&self.line_system.as_str()) } else { HVAC_KINDS.contains(&self.fixture_kind.as_str()) },
        }
    }
}

pub struct Focus {
    /// Its tab is the one shown (the Model's button shows the whole model, the view stays open)
    pub active: bool,
    pub ids: std::collections::HashSet<usize>,
    pub ghost: bool,
    pub levels: std::collections::HashSet<usize>,
    pub title: String,
}

impl Focus {
    pub fn new(d: &Doc, ids: std::collections::HashSet<usize>, ghost: bool, title: String) -> Focus {
        let levels = ids.iter().filter_map(|&i| d.by_entity.get(i).copied().flatten().and_then(|k| d.items[k].level)).collect();
        Focus { active: true, ids, ghost, levels, title }
    }
}

/// SUMI_PROFILE=1 prints what takes over 30 ms.
pub(crate) struct Profile(&'static str, std::time::Instant);
impl Profile {
    pub(crate) fn new(what: &'static str) -> Self {
        Profile(what, std::time::Instant::now())
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let ms = self.1.elapsed().as_secs_f64() * 1000.0;
        if ms > 30.0 && std::env::var_os("SUMI_PROFILE").is_some() {
            eprintln!("{}: {:.0} ms", self.0, ms);
        }
    }
}

/// The mark of a snap at the cursor, as CAD programs draw them, with its name beside it.
fn snap_mark(painter: &egui::Painter, c: egui::Pos2, kind: u32) {
    use crate::snaps::*;
    let col = egui::Color32::from_rgb(90, 220, 120);
    let s = egui::Stroke::new(1.8, col);
    let r = 6.0;
    let v = egui::vec2;
    match kind {
        END => {
            painter.rect_stroke(egui::Rect::from_center_size(c, v(2.0 * r, 2.0 * r)), 0.0, s, egui::StrokeKind::Middle);
        }
        MID => {
            painter.add(egui::Shape::closed_line(vec![c + v(0.0, -r), c + v(r, r * 0.8), c + v(-r, r * 0.8)], s));
        }
        CENTER | APPARENT_CENTER => {
            painter.circle_stroke(c, r, s);
            if kind == APPARENT_CENTER {
                painter.line_segment([c + v(-r * 0.5, 0.0), c + v(r * 0.5, 0.0)], s);
                painter.line_segment([c + v(0.0, -r * 0.5), c + v(0.0, r * 0.5)], s);
            }
        }
        QUADRANT => {
            painter.add(egui::Shape::closed_line(vec![c + v(0.0, -r), c + v(r, 0.0), c + v(0.0, r), c + v(-r, 0.0)], s));
        }
        TANGENT => {
            painter.circle_stroke(c + v(0.0, 2.0), r * 0.7, s);
            painter.line_segment([c + v(-r, -r * 0.7), c + v(r, -r * 0.7)], s);
        }
        INTERSECTION | APPARENT_INTERSECTION => {
            painter.line_segment([c + v(-r, -r), c + v(r, r)], s);
            painter.line_segment([c + v(-r, r), c + v(r, -r)], s);
            if kind == APPARENT_INTERSECTION {
                painter.rect_stroke(egui::Rect::from_center_size(c, v(2.0 * r, 2.0 * r)), 0.0, s, egui::StrokeKind::Middle);
            }
        }
        PERPENDICULAR => {
            painter.add(egui::Shape::line(vec![c + v(-r, -r), c + v(-r, r), c + v(r, r)], s));
            painter.add(egui::Shape::line(vec![c + v(-r, 0.0), c + v(0.0, 0.0), c + v(0.0, r)], s));
        }
        NEAREST => {
            painter.add(egui::Shape::closed_line(vec![c + v(-r, -r), c + v(r, -r), c + v(-r, r), c + v(r, r)], s));
        }
        INSERT => {
            painter.rect_stroke(egui::Rect::from_min_size(c + v(-r, -r), v(r, r)), 0.0, s, egui::StrokeKind::Middle);
            painter.rect_stroke(egui::Rect::from_min_size(c, v(r, r)), 0.0, s, egui::StrokeKind::Middle);
        }
        _ => {
            painter.circle_stroke(c, r, s);
            painter.line_segment([c + v(-r, -r), c + v(r, r)], s);
            painter.line_segment([c + v(-r, r), c + v(r, -r)], s);
        }
    }
    painter.text(
        c + v(r + 6.0, r + 4.0),
        egui::Align2::LEFT_TOP,
        sumi_i18n::t(name(kind)),
        egui::FontId::proportional(12.0),
        col,
    );
}

/// A stair's plan symbol as line vertices at height y
fn stair_symbol(e: &sumi_file::Entity, y: f64) -> Vec<sumi_geom::Vertex> {
    let Some(sumi_file::data::ElementData::Stair(d)) = e.element() else { return vec![] };
    let Some(p) = e.points().next().map(DVec3::from) else { return vec![] };
    let s = sumi_geom::stairs::plan_symbol(p, &d);
    let v = |q: glam::DVec2, color: [f32; 4]| sumi_geom::Vertex { pos: [q.x as f32, y as f32, q.y as f32], normal: [0.0, 1.0, 0.0], color, tex: 0 };
    let (ink, walk) = ([0.92, 0.92, 0.88, 1.0], [0.95, 0.7, 0.3, 1.0]);
    let mut out = Vec::new();
    for r in &s.rings {
        for i in 0..r.len() {
            out.push(v(r[i], ink));
            out.push(v(r[(i + 1) % r.len()], ink));
        }
    }
    for &(a, b) in &s.treads {
        out.push(v(a, ink));
        out.push(v(b, ink));
    }
    for &(a, b) in &s.walk {
        out.push(v(a, walk));
        out.push(v(b, walk));
    }
    out
}

/// The wheel's notches in this frame's events (+ forward): a mouse sends lines; a touchpad sends points, about 40 a
/// notch. Shift may turn the wheel sideways, so the larger of the two directions counts.
fn wheel_notches(events: &[egui::Event]) -> f64 {
    let mut n = 0.0;
    for e in events {
        if let egui::Event::MouseWheel { unit, delta, .. } = e {
            let d = if delta.y.abs() >= delta.x.abs() { delta.y } else { delta.x } as f64;
            n += match unit {
                egui::MouseWheelUnit::Line => d,
                egui::MouseWheelUnit::Point => d / 40.0,
                egui::MouseWheelUnit::Page => d * 10.0,
            };
        }
    }
    n
}
