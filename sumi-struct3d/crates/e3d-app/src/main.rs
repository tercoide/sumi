//! estru3D desktop application: open, edit, calculate, view, save.
//!
//!   estru3d [file.ce5] [--diagram N|Qy|Qz|T|My|Mz] [--gambas-compat]

// A release build on Windows opens no console window behind the program
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod doc;
mod editors;
mod modeler;
mod scene;
mod section_form;
mod view;

use doc::Doc;
use e3d_i18n::{t as tr, tf};
use e3d_core::loads::{GenReport, STATE_DEAD, STATE_LIVE, STATE_SELF_WEIGHT};
use e3d_core::fem::SlabModel;
use e3d_core::{ce5, MaterialLibrary, Model};
use e3d_solver::{Options, Prepared, SolverKind, StateResult};
use editors::{release_label, Editors};
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, RichText};
use modeler::{Modeler, Tool};
use scene::{Hit, Overlay, Picked, Scene, SOLIC};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Models up to this many equations are recalculated after every edit.

fn main() -> eframe::Result {
    e3d_i18n::init_from_env();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let compat = match args.iter().position(|a| a == "--gambas-compat") {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    };
    let diagram = match args.iter().position(|a| a == "--diagram") {
        Some(i) if i + 1 < args.len() => {
            let d = args[i + 1].clone();
            args.drain(i..i + 2);
            SOLIC.iter().position(|s| s.eq_ignore_ascii_case(&d))
        }
        _ => None,
    };
    let view = match args.iter().position(|a| a == "--view") {
        Some(i) if i + 1 < args.len() => {
            let v = args[i + 1].clone();
            args.drain(i..i + 2);
            Some(v)
        }
        _ => None,
    };
    let slabs = match args.iter().position(|a| a == "--slabs") {
        Some(i) if i + 1 < args.len() => {
            let v = args[i + 1].clone();
            args.drain(i..i + 2);
            SlabModel::parse(&v)
        }
        _ => None,
    };
    let file = args.first().map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1300.0, 900.0]).with_title(format!("sumi-struct3d {}", env!("SUMI_BUILD_VERSION"))),
        ..Default::default()
    };
    eframe::run_native(
        "estru3D",
        options,
        Box::new(move |_cc| {
            let mut app = App { compat, slab_model: slabs.unwrap_or_default(), ..App::default() };
            app.scene.diagram = diagram;
            if let Some(v) = view.as_deref() {
                use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
                let (yaw, pitch) = match v {
                    "top" => (0.0, FRAC_PI_2),
                    "side" => (-FRAC_PI_2, 0.0),
                    "iso" => (-FRAC_PI_4, 0.6),
                    _ => (0.0, 0.0),
                };
                app.scene.set_view(yaw, pitch);
            }
            match file {
                Some(f) => app.open(f),
                None => app.run(Pending::New),
            }
            // testing hook: open a load generation dialog at start
            app.gen_ask = match std::env::var("ESTRU3D_TEST_GEN").as_deref() {
                Ok("self") => Some(GenKind::SelfWeight),
                Ok("slab") => Some(GenKind::SlabLoads),
                _ => None,
            };
            Ok(Box::new(app))
        }),
    )
}

/// Width of the slab strip each bar carries (2 x its tributary width), per
/// bar; 0 for bars that are not slab bars.
/// sumi-struct3d's configuration folder: `$XDG_CONFIG_HOME` or `~/.config` (`%APPDATA%` on Windows), then `sumi-struct3d`.
fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("sumi-struct3d"))
}

/// Puts a file first in the recent files (the list is kept in `config.json`, as in the other programs of the suite).
fn remember(path: &std::path::Path) {
    // a test's file is not one of the user's recent ones
    if cfg!(test) {
        return;
    }
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = config_dir() {
        let _ = sumi_recent::add_recent(&dir, &full.to_string_lossy());
    }
}

fn strip_widths(m: &Model) -> Vec<f64> {
    let mut w = vec![0.0; m.bars.len()];
    let members = m.slab_members(false);
    let ends = m.bar_ends_xyz();
    for (si, mem) in members.iter().enumerate() {
        if mem.is_empty() {
            continue;
        }
        let frame = m.bars_in_slab(si, mem, &ends);
        let tw = m.tributary_widths(&frame, m.slab_normal(si));
        for (&b, t) in frame.iter().zip(tw) {
            if m.bars[b].kind == 3 {
                w[b] = 2.0 * t;
            }
        }
    }
    w
}

fn slab_label(k: SlabModel) -> &'static str {
    match k {
        SlabModel::File => tr("grillage (as in the file)"),
        SlabModel::Hambly => tr("grillage (Hambly)"),
        SlabModel::Fem => tr("finite elements (plates)"),
    }
}

/// Full Gauss stores n x n: 5000 equations = 200 MB.
const GAUSS_LIMIT: usize = 5000;

fn solver_label(k: SolverKind) -> &'static str {
    match k {
        SolverKind::Band => tr("band (Gambas)"),
        SolverKind::Gauss => tr("full Gauss (small models)"),
        SolverKind::SparseLdl => tr("sparse LDLᵀ (fast)"),
        SolverKind::Pcg => tr("conjugate gradients (iterative)"),
    }
}

/// Opens a file with the system's default application.
/// How many working-length units a file-length unit is, for the form's example.
fn fmt_unit_ratio(file_length: &str, work_length: &str) -> String {
    let w = e3d_core::staad::work_factors(&e3d_core::Units { length: work_length.into(), ..Default::default() }).0;
    let f = e3d_core::staad::length_factor(file_length).unwrap_or(1.0);
    format!("{:.6}", f / w).trim_end_matches('0').trim_end_matches('.').to_string()
}

fn open_in_browser(path: &std::path::Path) {
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("cmd").args(["/C", "start", ""]).arg(path).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(path).spawn();
    if let Err(e) = r {
        eprintln!("could not open {}: {e}", path.display());
    }
}

/// Something to do once unsaved changes are dealt with.
#[derive(Clone)]
enum Pending {
    New,
    Open(Option<PathBuf>),
    Quit,
}

struct App {
    lib: MaterialLibrary,
    doc: Option<Doc>,
    prep: Option<Result<Prepared, String>>,
    results: BTreeMap<i32, Result<StateResult, String>>,
    state: i32,
    compat: bool,
    /// What the last calculation did, step by step, and the window that shows it.
    calc_log: Option<(e3d_solver::diag::Log, f64)>,
    show_log: bool,
    scene: Scene,
    editors: Editors,
    picked: Option<Picked>,
    message: String,
    pending: Option<Pending>,
    allow_close: bool,
    modeler: Modeler,
    hover: Option<Hit>,
    /// load generation asked (confirmation dialog) / done (summary)
    gen_ask: Option<GenKind>,
    gen_done: Option<Vec<GenReport>>,
    solver: SolverKind,
    /// How slabs are calculated.
    slab_model: SlabModel,
    /// With plates: the calculation model, drawn instead of the project
    /// (read only; edits go to the project and recalculate).
    shown: Option<Model>,
    /// The units form shown before reading a file that is not a `.ce5`.
    import_dlg: Option<ImportDlg>,
    /// A file that could not be opened: shown in a dialog, not only in the status line.
    load_error: Option<String>,
    /// `.ce5` export waiting for the user to accept what it loses: (path, what)
    export_ask: Option<(PathBuf, Vec<String>)>,
}

/// Form "units of the file / working units", opened on every import
/// (as estru3D's project information form had its units lists).
struct ImportDlg {
    path: PathBuf,
    /// What the file says (first `UNIT`).
    declared: e3d_core::staad::DeclaredUnits,
    file_length: String,
    file_force: String,
    work: e3d_core::Units,
}

#[derive(Clone, Copy, PartialEq)]
enum GenKind {
    SelfWeight,
    SlabLoads,
}

impl Default for App {
    fn default() -> Self {
        App {
            lib: MaterialLibrary::builtin(),
            doc: None,
            prep: None,
            results: BTreeMap::new(),
            state: 1,
            compat: false,
            calc_log: None,
            show_log: false,
            scene: Scene::default(),
            editors: Editors::default(),
            picked: None,
            message: tr("Open a .ce5 file or start a new one (File menu)").into(),
            pending: None,
            import_dlg: None,
            load_error: None,
            export_ask: None,
            allow_close: false,
            gen_ask: None,
            gen_done: None,
            solver: SolverKind::SparseLdl,
            slab_model: SlabModel::File,
            shown: None,
            modeler: Modeler::default(),
            hover: None,
        }
    }
}

impl App {
    fn mode(&self) -> ce5::ReadMode {
        if self.compat {
            ce5::ReadMode::GambasCompat
        } else {
            ce5::ReadMode::Fixed
        }
    }

    fn opts(&self) -> Options {
        if self.compat {
            Options::gambas()
        } else {
            Options { solver: self.solver, ..Options::default() }
        }
    }

    fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.dirty)
    }

    /// Runs `p` now, or asks about unsaved changes first.
    fn request(&mut self, p: Pending) {
        if self.dirty() {
            self.pending = Some(p);
        } else {
            self.run(p);
        }
    }

    fn run(&mut self, p: Pending) {
        match p {
            Pending::New => {
                // a new project starts with the library's materials (the library is the list of templates)
                let mats = self.lib.materials.iter().filter(|m| !m.name.starts_with('<')).cloned().collect();
                self.set_doc(Doc::with_materials(Model { structure_type: 3, ..Model::default() }, mats), tr("New structure (plane frame)").into())
            }
            Pending::Open(path) => {
                let path = path.or_else(|| rfd::FileDialog::new().add_filter("estru3D / STAAD", &["struc3d-proj", "struc3d-projz", "ce5", "estru3d", "estru3d-struct", "std"]).pick_file());
                if let Some(p) = path {
                    self.open(p);
                }
            }
            Pending::Quit => self.allow_close = true,
        }
    }

    fn open(&mut self, path: PathBuf) {
        if e3d_core::staad::is_staad_path(&path) {
            // never import silently: the units form comes first
            match e3d_core::staad::detect_units_file(&path) {
                Ok(declared) => {
                    let last = self.doc.as_ref().map(|d| d.model.units.clone()).unwrap_or_else(|| e3d_core::staad::ImportOptions::default().work);
                    self.import_dlg = Some(ImportDlg {
                        file_length: declared.length.clone().unwrap_or_else(|| "METER".into()),
                        file_force: declared.force.clone().unwrap_or_else(|| "KN".into()),
                        declared,
                        work: last,
                        path,
                    });
                }
                Err(e) => {
                    self.message = format!("{}: {e}", path.display());
                    self.load_error = Some(self.message.clone());
                }
            }
            return;
        }
        if e3d_core::project::is_project_path(&path) {
            match Doc::open_project(&path) {
                Ok(d) => {
                    let msg = tf("{0} — {1} nodes, {2} bars, {3} read warnings", &[&path.display(), &d.model.nodes.len(), &d.model.bars.len(), &d.warnings.len()]);
                    remember(&path);
                    self.set_doc(d, msg);
                }
                Err(e) => {
                    self.message = format!("{}: {e}", path.display());
                    self.load_error = Some(self.message.clone());
                }
            }
            return;
        }
        match Doc::open(&path, &self.lib, self.mode()) {
            Ok(d) => {
                let msg = tf("{0} — {1} nodes, {2} bars, {3} read warnings", &[&path.display(), &d.model.nodes.len(), &d.model.bars.len(), &d.warnings.len()]);
                remember(&path);
                self.set_doc(d, msg);
            }
            Err(e) => {
                self.message = format!("{}: {e}", path.display());
                self.load_error = Some(self.message.clone());
            }
        }
    }

    fn set_doc(&mut self, d: Doc, msg: String) {
        self.doc = Some(d);
        self.picked = None;
        self.results.clear();
        self.prep = None;
        self.scene.fit_pending = true;
        self.message = msg;
        self.calc_log = None;
        // nothing is calculated until the user asks: the results of an opened file are empty
        if let Some(d) = &mut self.doc {
            d.needs_calc = true;
        }
    }

    /// Returns false if cancelled or failed.
    fn save(&mut self, save_as: bool) -> bool {
        let Some(d) = &mut self.doc else { return false };
        // Save always writes the project. A document that came from a .ce5 (or a STAAD file) asks for
        // a project name first, suggested from the old one; the .ce5 itself is never overwritten.
        let path = match (&d.path, save_as) {
            (Some(p), false) if e3d_core::project::is_project_path(p) => Some(p.clone()),
            _ => {
                let mut dlg = rfd::FileDialog::new().add_filter("sumi-struct3d", &["struc3d-proj", "struc3d-projz"]);
                if let Some(p) = &d.path {
                    if let Some(dir) = p.parent() {
                        dlg = dlg.set_directory(dir);
                    }
                    if let Some(stem) = p.file_stem() {
                        dlg = dlg.set_file_name(format!("{}.struc3d-proj", stem.to_string_lossy()));
                    }
                } else {
                    dlg = dlg.set_file_name("untitled.struc3d-proj");
                }
                dlg.save_file().map(|mut f| {
                    if !e3d_core::project::is_project_path(&f) {
                        f.set_extension("struc3d-proj");
                    }
                    f
                })
            }
        };
        let Some(path) = path else { return false };
        match d.save_to(&path) {
            Ok(()) => {
                self.message = tf("Saved {0}", &[&path.display()]);
                remember(&path);
                true
            }
            Err(e) => {
                self.message = tf("Could not save {0}: {1}", &[&path.display(), &e]);
                false
            }
        }
    }

    /// File > Export for Gambas: a `.ce5`. What it cannot carry is listed first and the user confirms.
    fn export_ce5(&mut self) {
        let Some(d) = &self.doc else { return };
        let mut dlg = rfd::FileDialog::new().add_filter("estru3D (.ce5)", &["ce5"]);
        if let Some(stem) = d.path.as_ref().and_then(|p| p.file_stem()) {
            dlg = dlg.set_file_name(format!("{}.ce5", stem.to_string_lossy()));
        }
        let Some(mut path) = dlg.save_file() else { return };
        if path.extension().is_none() {
            path.set_extension("ce5");
        }
        let losses = d.ce5_losses(&self.lib);
        if losses.is_empty() {
            self.write_ce5(path);
        } else {
            self.export_ask = Some((path, losses));
        }
    }

    fn write_ce5(&mut self, path: PathBuf) {
        let Some(d) = &mut self.doc else { return };
        self.message = match d.export_ce5(&path) {
            Ok(()) => tf("Exported {0} for the Gambas program", &[&path.display()]),
            Err(e) => tf("Could not save {0}: {1}", &[&path.display(), &e]),
        };
    }

    fn export_dialog(&mut self, ui: &mut egui::Ui) {
        let Some((path, losses)) = &self.export_ask else { return };
        let (mut go, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("export_ce5")).show(ui.ctx(), |ui| {
            ui.heading(tr("Export for Gambas"));
            ui.label(tf("A .ce5 cannot carry everything in this project. Exporting {0} loses:", &[&path.display()]));
            for l in losses {
                ui.label(format!("•  {l}"));
            }
            ui.add_space(6.0);
            ui.label(tr("The project itself is not changed."));
            ui.horizontal(|ui| {
                go = ui.button(tr("Export anyway")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if cancel {
            self.export_ask = None;
        } else if go {
            if let Some((p, _)) = self.export_ask.take() {
                self.write_ce5(p);
            }
        }
    }

    /// The user pressed Calculate: calculates and shows the log.
    fn calculate(&mut self) {
        self.calculate_with(true);
    }

    /// The results no longer match what is shown (options changed): they wait for Calculate.
    fn invalidate(&mut self) {
        self.results.clear();
        self.prep = None;
        self.shown = None;
        if let Some(d) = &mut self.doc {
            d.needs_calc = true;
        }
    }

    /// Checks the model, solves it and checks what came out. `show`: open the log window.
    fn calculate_with(&mut self, show: bool) {
        self.results.clear();
        let opts = self.opts();
        let n = self.equations();
        if opts.solver == SolverKind::Gauss && n > GAUSS_LIMIT {
            self.message = tf("Full Gauss needs {0} MB for {1} equations: choose another solver", &[&((n * n) as f64 * 8e-6).round(), &n]);
            self.prep = None;
            return;
        }
        let Some(d) = &mut self.doc else { return };
        d.needs_calc = false;
        let t0 = std::time::Instant::now();
        let kind = if self.compat { SlabModel::File } else { self.slab_model };
        let (calc, _) = d.model.with_slab_model(kind);
        let lib = d.library();
        // 1. what the model looks like, before solving it
        let mut log = e3d_solver::diag::precheck(&calc, &lib, &opts);
        let prep = if log.has_errors() { Err(log.error_lines().join("; ")) } else { e3d_solver::prepare(&calc, &lib, &opts).map_err(|e| e.to_string()) };
        // 2. solve
        let t_solve = std::time::Instant::now();
        if let Ok(p) = &prep {
            let states = p.loaded_states();
            for (s, r) in states.iter().zip(e3d_solver::solve_all(p, &states, &opts)) {
                self.results.insert(*s, r.map_err(|e| e.to_string()));
            }
            // 3. what came out
            let list: Vec<(i32, Result<&StateResult, &str>)> = self.results.iter().map(|(s, r)| (*s, r.as_ref().map_err(|e| e.as_str()))).collect();
            e3d_solver::diag::postcheck(&mut log, &calc, p, &list, t_solve.elapsed().as_secs_f64());
        } else if let Err(e) = &prep {
            // the solver's own check found what the pre-check did not
            if !log.has_errors() {
                log.steps.push(e3d_solver::diag::Step { id: "check", title: tr("Check before solving").to_string(), level: e3d_solver::diag::Level::Error, lines: e.split("; ").map(String::from).collect() });
            }
        }
        let secs = t0.elapsed().as_secs_f64();
        let worst = log.worst();
        self.message = if worst == e3d_solver::diag::Level::Error {
            tr("The calculation found errors: see the calculation log").to_string()
        } else {
            tf("Calculated in {0} s ({1}, slabs: {2}){3}", &[&format!("{secs:.2}"), &solver_label(opts.solver), &slab_label(kind), &if worst == e3d_solver::diag::Level::Warn { tr(" — with warnings: see the calculation log") } else { "" }])
        };
        self.calc_log = Some((log, secs));
        if show {
            self.show_log = true;
        }
        // strip width of each slab bar: the grillage colour map per metre
        self.scene.strip_width = if calc.plates.is_empty() { strip_widths(&calc) } else { Vec::new() };
        self.shown = (kind == SlabModel::Fem).then_some(calc);
        self.prep = Some(prep);
    }

    /// The calculation log: one line per check with what it found.
    fn calc_window(&mut self, ui: &mut egui::Ui) {
        use e3d_solver::diag::Level;
        if !self.show_log {
            return;
        }
        let Some((log, secs)) = &self.calc_log else { return };
        let mut open = true;
        egui::Window::new(tr("Calculation")).open(&mut open).default_width(640.0).default_height(460.0).resizable(true).show(ui.ctx(), |ui| {
            let (e, w) = (log.count(Level::Error), log.count(Level::Warn));
            let (icon, color, text) = if e > 0 {
                ("✖", Color32::LIGHT_RED, tf("{0} errors, {1} warnings: the structure was not calculated", &[&e, &w]))
            } else if w > 0 {
                ("⚠", Color32::from_rgb(230, 170, 40), tf("Calculated with {0} warnings", &[&w]))
            } else {
                ("✔", Color32::from_rgb(110, 210, 130), tf("Calculated without problems in {0} s", &[&format!("{secs:.3}")]))
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).color(color).size(20.0));
                ui.label(RichText::new(text).strong());
            });
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for s in &log.steps {
                    let (icon, color) = match s.level {
                        Level::Ok => ("✔", Color32::from_rgb(110, 210, 130)),
                        Level::Info => ("ℹ", Color32::from_rgb(120, 170, 230)),
                        Level::Warn => ("⚠", Color32::from_rgb(230, 170, 40)),
                        Level::Error => ("✖", Color32::LIGHT_RED),
                    };
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new(icon).color(color));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&s.title).strong());
                            for (k, l) in s.lines.iter().enumerate() {
                                let t = RichText::new(l).small();
                                ui.label(if k == 0 || s.level >= Level::Warn { t } else { t.weak() });
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
            });
        });
        self.show_log = open;
    }

    /// Writes the HTML report next to the file (or in the temp folder) and
    /// opens it, or exports every table as CSV into a chosen folder.
    fn report(&mut self, csv: bool) {
        if self.doc.as_ref().is_some_and(|d| d.needs_calc) {
            self.calculate_with(false);
        }
        let (Some(d), Some(Ok(_))) = (&self.doc, &self.prep) else {
            self.message = tr("Nothing to report: the structure could not be calculated.").into();
            return;
        };
        // the report shows the model as calculated (plates included)
        let kind = if self.compat { SlabModel::File } else { self.slab_model };
        let (calc, _) = d.model.with_slab_model(kind);
        let opts = self.opts();
        let lib = d.library();
        let Ok(prep_c) = e3d_solver::prepare(&calc, &lib, &opts) else { return };
        let states = prep_c.loaded_states();
        let owned: Vec<StateResult> = e3d_solver::solve_all(&prep_c, &states, &opts).into_iter().filter_map(Result::ok).collect();
        let results: Vec<&StateResult> = owned.iter().collect();
        let prep = &prep_c;
        let mode = if self.compat { tr("Gambas-compatible (bugs included)") } else { tr("fixed (known Gambas bugs corrected)") };
        let design = if self.compat {
            Vec::new()
        } else {
            match e3d_design::run(&calc, &lib, &self.opts(), &e3d_design::Settings::default()) {
                Ok(x) => e3d_design::tables(&x, &calc),
                Err(e) => {
                    self.message = tf("Design not done: {0}", &[&e]);
                    Vec::new()
                }
            }
        };
        let mode = format!("{mode}; {}: {}", tr("slabs"), slab_label(kind));
        let inp = e3d_report::Input { model: &calc, lib: &lib, prep, results, file: d.path.as_ref().map(|p| p.display().to_string()), mode, design };
        if csv {
            let Some(dir) = rfd::FileDialog::new().pick_folder() else { return };
            let files = e3d_report::csv(&inp);
            let n = files.len();
            for (name, content) in files {
                if let Err(e) = std::fs::write(dir.join(&name), content) {
                    self.message = tf("Could not write {0}: {1}", &[&dir.join(name).display(), &e]);
                    return;
                }
            }
            self.message = tf("{0} CSV tables written to {1}", &[&n, &dir.display()]);
        } else {
            let path = match &d.path {
                Some(p) => p.with_extension("report.html"),
                None => std::env::temp_dir().join("estru3d-report.html"),
            };
            match std::fs::write(&path, e3d_report::html(&inp)) {
                Ok(()) => {
                    self.message = tf("Report written to {0}", &[&path.display()]);
                    open_in_browser(&path);
                }
                Err(e) => self.message = tf("Could not write {0}: {1}", &[&path.display(), &e]),
            }
        }
    }

    /// Solid model of the structure for other programs.
    fn export_model(&mut self) {
        let Some(d) = &self.doc else { return };
        let mut dlg = rfd::FileDialog::new().add_filter("glTF binary", &["glb"]).add_filter("STL", &["stl"]).add_filter("OBJ", &["obj"]);
        if let Some(p) = &d.path {
            if let Some(dir) = p.parent() {
                dlg = dlg.set_directory(dir);
            }
            if let Some(stem) = p.file_stem() {
                dlg = dlg.set_file_name(format!("{}.glb", stem.to_string_lossy()));
            }
        }
        let Some(path) = dlg.save_file() else { return };
        let mesh = e3d_mesh::build(&d.model);
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("glb").to_lowercase();
        let r = match ext.as_str() {
            "stl" => std::fs::write(&path, e3d_mesh::stl(&mesh)),
            "obj" => {
                let mtl = path.with_extension("mtl");
                let (o, m) = e3d_mesh::obj(&mesh, &mtl.file_name().unwrap_or_default().to_string_lossy());
                std::fs::write(&path, o).and_then(|_| std::fs::write(&mtl, m))
            }
            _ => std::fs::write(&path, e3d_mesh::glb(&mesh)),
        };
        self.message = match r {
            Ok(()) => tf("Exported {0} ({1} elements, {2} triangles)", &[&path.display(), &mesh.groups.len(), &mesh.triangle_count()]),
            Err(e) => tf("Could not write {0}: {1}", &[&path.display(), &e]),
        };
    }

    fn equations(&self) -> usize {
        self.doc
            .as_ref()
            .map(|d| d.model.nodes.len() * e3d_solver::StructureType::from_gambas(d.model.structure_type).map(|t| t.gr()).unwrap_or(6))
            .unwrap_or(0)
    }

    fn undo(&mut self) {
        if let Some(d) = &mut self.doc {
            d.undo();
            self.picked = None;
        }
    }

    fn redo(&mut self) {
        if let Some(d) = &mut self.doc {
            d.redo();
            self.picked = None;
        }
    }

    fn delete_picked(&mut self) {
        let (Some(d), Some(p)) = (&mut self.doc, self.picked) else { return };
        match p {
            Picked::Node(i) if i < d.model.nodes.len() => {
                let h = d.model.nodes[i].handle.clone();
                let bars = d.model.remove_node(i);
                self.message = tf("Node {0} deleted", &[&h]) + &if bars.is_empty() { String::new() } else { tf(" with bars {0}", &[&bars.join(", ")]) };
            }
            Picked::Bar(i) if i < d.model.bars.len() => {
                self.message = tf("Bar {0} deleted", &[&d.model.bars[i].handle]);
                d.model.remove_bar(i);
            }
            _ => return,
        }
        d.edited();
        self.picked = None;
    }

    fn shortcuts(&mut self, ui: &mut egui::Ui) {
        let typing = ui.ctx().egui_wants_keyboard_input();
        let pressed = |ui: &mut egui::Ui, m: Modifiers, k: Key| ui.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if pressed(ui, Modifiers::COMMAND, Key::N) {
            self.request(Pending::New);
        }
        if pressed(ui, Modifiers::COMMAND, Key::O) {
            self.request(Pending::Open(None));
        }
        if pressed(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            self.save(true);
        }
        if pressed(ui, Modifiers::COMMAND, Key::S) {
            self.save(false);
        }
        if pressed(ui, Modifiers::NONE, Key::Escape) {
            self.modeler.cancel();
        }
        if !typing {
            if pressed(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(ui, Modifiers::COMMAND, Key::Y) {
                self.redo();
            }
            if pressed(ui, Modifiers::COMMAND, Key::Z) {
                self.undo();
            }
            if pressed(ui, Modifiers::NONE, Key::Delete) {
                self.delete_picked();
            }
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(tr("File"), |ui| {
                if ui.add(egui::Button::new(tr("New")).shortcut_text("Ctrl+N")).clicked() {
                    self.request(Pending::New);
                }
                if ui.add(egui::Button::new(tr("Open…")).shortcut_text("Ctrl+O")).clicked() {
                    self.request(Pending::Open(None));
                }
                // the files opened or saved lately, the last first
                let mut chosen = None;
                ui.menu_button(tr("Recent files"), |ui| {
                    let list = config_dir().map(|d| sumi_recent::recent_files(&d)).unwrap_or_default();
                    if list.is_empty() {
                        ui.label(tr("No recent files"));
                    }
                    for f in &list {
                        let p = std::path::Path::new(f);
                        let there = p.exists();
                        if ui.add_enabled(there, egui::Button::new(sumi_recent::display_name(f))).on_hover_text(f).on_disabled_hover_text(tr("The file is no longer there")).clicked() {
                            chosen = Some(p.to_path_buf());
                            ui.close();
                        }
                    }
                });
                if let Some(p) = chosen {
                    self.request(Pending::Open(Some(p)));
                }
                let has = self.doc.is_some();
                if ui.button(tr("Import STAAD…")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("STAAD", &["std"]).pick_file() {
                        self.request(Pending::Open(Some(p)));
                    }
                }
                if ui.add_enabled(has, egui::Button::new(tr("Save")).shortcut_text("Ctrl+S")).clicked() {
                    self.save(false);
                }
                if ui.add_enabled(has, egui::Button::new(tr("Save as…")).shortcut_text("Ctrl+Shift+S")).clicked() {
                    self.save(true);
                }
                if ui.add_enabled(has, egui::Button::new(tr("Export for Gambas (.ce5)…"))).clicked() {
                    self.export_ce5();
                }
                ui.separator();
                if ui.add_enabled(has, egui::Button::new(tr("Report (opens in browser)"))).clicked() {
                    self.report(false);
                }
                if ui.add_enabled(has, egui::Button::new(tr("Export tables as CSV…"))).clicked() {
                    self.report(true);
                }
                if ui.add_enabled(has, egui::Button::new(tr("Export 3D model (STL / OBJ / GLB)…"))).clicked() {
                    self.export_model();
                }
                ui.separator();
                if ui.button(tr("Quit")).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button(tr("Edit"), |ui| {
                let (u, r) = self.doc.as_ref().map(|d| (d.can_undo(), d.can_redo())).unwrap_or_default();
                if ui.add_enabled(u, egui::Button::new(tr("Undo")).shortcut_text("Ctrl+Z")).clicked() {
                    self.undo();
                }
                if ui.add_enabled(r, egui::Button::new(tr("Redo")).shortcut_text("Ctrl+Y")).clicked() {
                    self.redo();
                }
                ui.separator();
                if ui.add_enabled(self.picked.is_some(), egui::Button::new(tr("Delete selected")).shortcut_text("Del")).clicked() {
                    self.delete_picked();
                }
            });
            ui.menu_button(tr("Language"), |ui| {
                let mut lang = e3d_i18n::get();
                if ui.radio_value(&mut lang, e3d_i18n::Lang::Es, "Español").changed() || ui.radio_value(&mut lang, e3d_i18n::Lang::En, "English").changed() {
                    e3d_i18n::set(lang);
                }
            });
            ui.menu_button(tr("Loads"), |ui| {
                let has = self.doc.is_some();
                if ui.add_enabled(has, egui::Button::new(tf("Generate self-weight (state {0})…", &[&STATE_SELF_WEIGHT]))).clicked() {
                    self.gen_ask = Some(GenKind::SelfWeight);
                }
                if ui.add_enabled(has, egui::Button::new(tf("Generate slab loads g, p (states {0}, {1})…", &[&STATE_DEAD, &STATE_LIVE]))).clicked() {
                    self.gen_ask = Some(GenKind::SlabLoads);
                }
            });
            ui.menu_button(tr("Calculate"), |ui| {
                if ui.add_enabled(self.doc.is_some(), egui::Button::new(tr("Calculate now"))).clicked() {
                    self.calculate();
                }
                if ui.add_enabled(self.calc_log.is_some(), egui::Button::new(tr("Show the calculation log"))).clicked() {
                    self.show_log = true;
                }
                ui.separator();
                ui.label(tr("Slab model"));
                ui.add_enabled_ui(!self.compat, |ui| {
                    let before = self.slab_model;
                    for k in SlabModel::ALL {
                        ui.radio_value(&mut self.slab_model, k, slab_label(k));
                    }
                    if self.slab_model != before {
                        self.invalidate();
                    }
                });
                if ui.add_enabled(self.doc.is_some() && !self.compat, egui::Button::new(tr("Compare slab models (report)…"))).clicked() {
                    self.compare_slab_models();
                }
                ui.separator();
                ui.label(tr("Solver"));
                ui.add_enabled_ui(!self.compat, |ui| {
                    let before = self.solver;
                    for k in SolverKind::ALL {
                        ui.radio_value(&mut self.solver, k, solver_label(k));
                    }
                    if self.solver != before {
                        self.invalidate();
                    }
                });
                ui.separator();
                if ui.checkbox(&mut self.compat, tr("Gambas-compatible (bugs included)")).changed() {
                    match self.doc.as_ref().and_then(|d| d.path.clone()).filter(|_| !self.dirty()) {
                        Some(p) => self.open(p), // the reader differs too
                        None => self.invalidate(),
                    }
                }
            });
        });
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        if self.doc.is_none() {
            ui.label(tr("No structure open."));
            return;
        }
        let lib = self.doc.as_ref().map(|d| d.library()).unwrap_or_else(|| self.lib.clone());
        self.modeler.ui(ui, &lib);
        ui.separator();
        let Some(d) = &self.doc else { return };
        let m = &d.model;
        if !d.warnings.is_empty() {
            egui::CollapsingHeader::new(tf("Read warnings ({0})", &[&d.warnings.len()])).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                    for w in d.warnings.iter().take(200) {
                        ui.label(RichText::new(w.to_string()).small());
                    }
                });
            });
        }
        let needs_calc = d.needs_calc;
        let no_bars = m.bars.is_empty();
        let levels = scene::floor_levels(m);
        let names = m.state_names.clone();
        let ncase = names.len() as i32;
        // the calculation never starts by itself: this button is the way
        ui.horizontal(|ui| {
            if ui.add_enabled(!no_bars, egui::Button::new(RichText::new(tr("Calculate")).strong()).min_size(egui::vec2(110.0, 26.0))).clicked() {
                self.calculate();
            }
            if needs_calc && !no_bars {
                ui.colored_label(Color32::YELLOW, tr("Not calculated, or the model changed since."));
            } else if self.calc_log.is_some() && ui.small_button(tr("Log")).on_hover_text(tr("Show the calculation log")).clicked() {
                self.show_log = true;
            }
        });
        if let Some(Err(e)) = &self.prep {
            if no_bars {
                ui.label(RichText::new(tr("Draw bars to calculate.")).weak());
            } else {
                ui.colored_label(Color32::LIGHT_RED, e);
            }
        }
        let label = |s: i32| if (1..=ncase).contains(&s) { format!("{s} {}", names[(s - 1) as usize]) } else { format!("{s} {}", tf("combination {0}", &[&(s - ncase)])) };
        egui::ComboBox::from_label(tr("Load state")).selected_text(label(self.state)).show_ui(ui, |ui| {
            for s in 1..=2 * ncase {
                let mark = if self.results.contains_key(&s) { "" } else { tr("  (no loads)") };
                ui.selectable_value(&mut self.state, s, format!("{}{mark}", label(s)));
            }
        });
        if let Some(Err(e)) = self.results.get(&self.state) {
            ui.colored_label(Color32::LIGHT_RED, e);
        }
        ui.separator();

        let sc = &mut self.scene;
        ui.label(RichText::new(tr("Display")).strong());
        ui.checkbox(&mut sc.show_nodes, tr("Nodes"));
        ui.checkbox(&mut sc.show_numbers, tr("Numbers"));
        ui.checkbox(&mut sc.show_supports, tr("Supports"));
        ui.checkbox(&mut sc.show_loads, tr("Loads"));
        ui.checkbox(&mut sc.show_reactions, tr("Reactions"));
        ui.checkbox(&mut sc.show_values, tr("Values in the drawing"));
        ui.horizontal(|ui| {
            ui.checkbox(&mut sc.show_deformed, tr("Deformed"));
            ui.add(egui::Slider::new(&mut sc.deform_mult, 0.05..=10.0).logarithmic(true).text("×"));
        });
        ui.horizontal(|ui| {
            ui.label(tr("Diagram"));
            egui::ComboBox::from_id_salt("diagram").selected_text(sc.diagram.map(|d| SOLIC[d]).unwrap_or(tr("none"))).show_ui(ui, |ui| {
                ui.selectable_value(&mut sc.diagram, None, tr("none"));
                for (i, s) in SOLIC.iter().enumerate() {
                    ui.selectable_value(&mut sc.diagram, Some(i), *s);
                }
            });
        });
        ui.add(egui::Slider::new(&mut sc.diagram_mult, 0.1..=10.0).logarithmic(true).text(tr("diagram ×")));
        ui.horizontal_wrapped(|ui| {
            use std::f32::consts::FRAC_PI_2;
            if ui.button(tr("Top")).clicked() {
                sc.set_view(0.0, FRAC_PI_2);
            }
            if ui.button(tr("Front")).clicked() {
                sc.set_view(0.0, 0.0);
            }
            if ui.button(tr("Side")).clicked() {
                sc.set_view(-FRAC_PI_2, 0.0);
            }
            if ui.button(tr("Iso")).clicked() {
                sc.set_view(-std::f32::consts::FRAC_PI_4, 0.6);
            }
            if ui.button(tr("Fit view")).clicked() {
                sc.refit_now();
            }
        });
        ui.checkbox(&mut sc.slab_map, tr("Slabs as a colour map"));
        ui.separator();
        ui.label(RichText::new(tr("Filter")).strong());
        ui.horizontal(|ui| {
            ui.label(tr("Floor"));
            let cur = sc.filter.floor.map(|y| format!("y = {y:.2}")).unwrap_or_else(|| tr("all floors").to_string());
            egui::ComboBox::from_id_salt("floor").selected_text(cur).show_ui(ui, |ui| {
                ui.selectable_value(&mut sc.filter.floor, None, tr("all floors"));
                for (k, y) in levels.iter().enumerate() {
                    ui.selectable_value(&mut sc.filter.floor, Some(*y), format!("{} {}: y = {y:.2}", tr("Floor"), k));
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut sc.filter.columns, tr("Columns"));
            ui.checkbox(&mut sc.filter.beams, tr("Beams"));
            ui.checkbox(&mut sc.filter.slabs, tr("Slabs"));
            ui.checkbox(&mut sc.filter.walls, tr("Walls"));
            ui.checkbox(&mut sc.filter.other, tr("Other"));
        });
        ui.separator();
        self.picked_info(ui);
    }

    fn picked_info(&self, ui: &mut egui::Ui) {
        let (Some(d), Some(pk)) = (&self.doc, self.picked) else {
            ui.label(RichText::new(tr("Click a node or a bar to select it.")).weak());
            return;
        };
        let m = &d.model;
        let r = if d.needs_calc { None } else { self.results.get(&self.state).and_then(|r| r.as_ref().ok()) };
        let fmt = |v: f64| format!("{v:.6e}");
        match pk {
            Picked::Node(i) if i < m.nodes.len() => {
                let n = &m.nodes[i];
                ui.label(RichText::new(tf("Node {0}", &[&n.handle])).strong());
                ui.label(format!("({}, {}, {})", n.x, n.y, n.z));
                if let Some(r) = r.filter(|r| r.displacements.len() == m.nodes.len()) {
                    egui::Grid::new("disp").striped(true).show(ui, |ui| {
                        for (k, name) in ["dx", "dy", "dz", "rx", "ry", "rz"].iter().enumerate() {
                            ui.label(*name);
                            ui.label(fmt(r.displacements[i][k]));
                            ui.end_row();
                        }
                    });
                    if let Some((_, re)) = r.reactions.iter().find(|(a, _)| *a == i) {
                        ui.label(RichText::new(tr("Reaction")).strong());
                        egui::Grid::new("reac").striped(true).show(ui, |ui| {
                            for (k, name) in ["Fx", "Fy", "Fz", "Mx", "My", "Mz"].iter().enumerate() {
                                ui.label(*name);
                                ui.label(fmt(re[k]));
                                ui.end_row();
                            }
                        });
                    }
                }
            }
            Picked::Bar(i) if i < m.bars.len() => {
                let b = &m.bars[i];
                ui.label(RichText::new(tf("Bar {0}  ({1} → {2})", &[&b.handle, &b.ni, &b.nf])).strong());
                let sec = m.section(b.section).map(|s| s.name.as_str()).unwrap_or("-");
                ui.label(format!("{} · {}", b.material, sec));
                ui.label(release_label(b.releases));
                if let Some(r) = r.filter(|r| r.end_forces.len() == m.bars.len()) {
                    let ef = r.end_forces[i];
                    egui::Grid::new("endf").striped(true).show(ui, |ui| {
                        ui.label("");
                        ui.label(tr("start"));
                        ui.label(tr("end"));
                        ui.end_row();
                        for (k, name) in SOLIC.iter().enumerate() {
                            ui.label(*name);
                            ui.label(fmt(ef.ni[k]));
                            ui.label(fmt(ef.nf[k]));
                            ui.end_row();
                        }
                    });
                }
            }
            _ => {}
        }
    }

    /// GenerarPesoPropio / GenerarSobrecargas: confirm (they clear the
    /// target states), run, then show what was generated.
    fn load_generation_dialogs(&mut self, ui: &mut egui::Ui) {
        if let (Some(kind), Some(d)) = (self.gen_ask, self.doc.as_ref()) {
            let states: Vec<i32> = match kind {
                GenKind::SelfWeight => vec![STATE_SELF_WEIGHT],
                GenKind::SlabLoads => vec![STATE_DEAD, STATE_LIVE],
            };
            let mut choice = None;
            egui::Modal::new(egui::Id::unique("gen_ask")).show(ui.ctx(), |ui| {
                ui.set_max_width(460.0);
                ui.heading(match kind {
                    GenKind::SelfWeight => tr("Generate self-weight"),
                    GenKind::SlabLoads => tr("Generate slab loads"),
                });
                ui.label(match kind {
                    GenKind::SelfWeight => tr("Self-weight: section area × material density on every bar (× lightening on slab bars), as a global uniform load."),
                    GenKind::SlabLoads => tr("Slab loads: dead load g and live load p of each slab onto its grid bars, by tributary area, so that each slab carries exactly g × area and p × area."),
                });
                if kind == GenKind::SlabLoads && self.compat {
                    ui.label(RichText::new(tr("Gambas-compatible: every slab bar gets 0.5 × its length as width (Gambas GenerarSobrecargas).")).color(Color32::from_rgb(200, 120, 0)));
                }
                ui.add_space(6.0);
                for &s in &states {
                    let name = d.model.state_names.get((s - 1) as usize).cloned().unwrap_or_default();
                    let n = d.model.loads_in_state(s);
                    if n > 0 {
                        ui.label(RichText::new(tf("State {0} ({1}) has {2} loads: they will be deleted and replaced.", &[&s, &name, &n])).strong());
                    } else {
                        ui.label(tf("State {0} ({1}) is empty.", &[&s, &name]));
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tr("Generate")).clicked() {
                        choice = Some(true);
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        choice = Some(false);
                    }
                });
            });
            match choice {
                Some(true) => {
                    self.gen_ask = None;
                    let compat = self.compat;
                    let d = self.doc.as_mut().unwrap();
                    let lib = &d.library();
                    let reps = match kind {
                        GenKind::SelfWeight => {
                            let f = e3d_core::units::UnitFactors::from_units(&d.model.units);
                            vec![d.model.generate_self_weight(lib, &f, STATE_SELF_WEIGHT, compat)]
                        }
                        GenKind::SlabLoads => d.model.generate_slab_loads(STATE_DEAD, STATE_LIVE, compat).to_vec(),
                    };
                    d.edited();
                    self.message = tr("Loads generated: undo with Ctrl+Z").into();
                    self.gen_done = Some(reps);
                }
                Some(false) => self.gen_ask = None,
                None => {}
            }
        }
        if let Some(reps) = &self.gen_done {
            let force = self.doc.as_ref().map(|d| d.model.units.force.clone()).unwrap_or_default();
            let mut close = false;
            egui::Modal::new(egui::Id::unique("gen_done")).show(ui.ctx(), |ui| {
                ui.set_max_width(560.0);
                ui.heading(tr("Generated loads"));
                for r in reps {
                    let what = match r.state {
                        STATE_SELF_WEIGHT if reps.len() == 1 => tr("self-weight"),
                        STATE_DEAD => tr("slab dead load g"),
                        _ => tr("slab live load p"),
                    };
                    ui.label(tf("State {0}, {1}: {2} loads removed, {3} added, total {4} {5}", &[&r.state, &what, &r.removed, &r.added, &format!("{:.3}", r.total), &force]));
                    if let Some(e) = r.expected.filter(|e| *e != 0.0) {
                        ui.label(tf("g × area = {0} ({1}%)", &[&format!("{e:.3}"), &format!("{:+.3}", 100.0 * (r.total - e) / e)]));
                    }
                    for w in r.warnings.iter().take(12) {
                        ui.label(RichText::new(format!("⚠ {w}")).color(Color32::from_rgb(200, 120, 0)));
                    }
                    if r.warnings.len() > 12 {
                        ui.label(format!("… +{}", r.warnings.len() - 12));
                    }
                    ui.separator();
                }
                if ui.button(tr("Close")).clicked() {
                    close = true;
                }
            });
            if close {
                self.gen_done = None;
            }
        }
    }

    /// The three slab models side by side, as an HTML report.
    fn compare_slab_models(&mut self) {
        let Some(d) = &self.doc else { return };
        match e3d_design::compare::compare(&d.model, &d.library(), &self.opts()) {
            Ok(c) => {
                let html = e3d_report::tables_html(&tr("Slab models compared"), d.path.as_ref().map(|p| p.display().to_string()), &e3d_design::compare::tables(&c));
                let path = match &d.path {
                    Some(p) => p.with_extension("losas.html"),
                    None => std::env::temp_dir().join("estru3d-losas.html"),
                };
                match std::fs::write(&path, html) {
                    Ok(()) => {
                        open_in_browser(&path);
                        self.message = tf("Comparison written to {0}", &[&path.display()]);
                    }
                    Err(e) => self.message = tf("Could not write {0}: {1}", &[&path.display(), &e]),
                }
            }
            Err(e) => self.message = tf("Comparison not done: {0}", &[&e]),
        }
    }

    fn load_error_dialog(&mut self, ui: &mut egui::Ui) {
        let Some(e) = self.load_error.clone() else { return };
        let mut close = false;
        egui::Modal::new(egui::Id::unique("load_error")).show(ui.ctx(), |ui| {
            ui.heading(tr("The file could not be opened"));
            ui.label(e);
            if ui.button(tr("Close")).clicked() {
                close = true;
            }
        });
        if close {
            self.load_error = None;
        }
    }

    fn import_dialog(&mut self, ui: &mut egui::Ui) {
        let Some(dlg) = &mut self.import_dlg else { return };
        let (mut go, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("import_units")).show(ui.ctx(), |ui| {
            ui.heading(tr("Units of the file to import"));
            ui.label(dlg.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
            ui.add_space(6.0);
            match (&dlg.declared.length, &dlg.declared.force) {
                (Some(l), Some(f)) => {
                    ui.label(tf("The file declares: UNIT {0} {1}", &[l, f]));
                }
                _ => {
                    ui.colored_label(egui::Color32::from_rgb(200, 120, 0), tr("The file does not declare its units. Choose the ones its numbers are in."));
                }
            }
            egui::Grid::new("import_units_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Length in the file"));
                egui::ComboBox::from_id_salt("fl").selected_text(&dlg.file_length).show_ui(ui, |ui| {
                    for n in e3d_core::staad::FILE_LENGTHS {
                        ui.selectable_value(&mut dlg.file_length, n.to_string(), *n);
                    }
                });
                ui.end_row();
                ui.label(tr("Force in the file"));
                egui::ComboBox::from_id_salt("ff").selected_text(&dlg.file_force).show_ui(ui, |ui| {
                    for n in e3d_core::staad::FILE_FORCES {
                        ui.selectable_value(&mut dlg.file_force, n.to_string(), *n);
                    }
                });
                ui.end_row();
            });
            ui.separator();
            ui.label(tr("Working units of the structure (everything is converted to them)"));
            egui::Grid::new("work_units_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Length"));
                egui::ComboBox::from_id_salt("wl").selected_text(&dlg.work.length).show_ui(ui, |ui| {
                    for n in e3d_core::staad::WORK_LENGTHS {
                        ui.selectable_value(&mut dlg.work.length, n.to_string(), *n);
                    }
                });
                ui.end_row();
                ui.label(tr("Force"));
                egui::ComboBox::from_id_salt("wf").selected_text(&dlg.work.force).show_ui(ui, |ui| {
                    for n in e3d_core::staad::WORK_FORCES {
                        ui.selectable_value(&mut dlg.work.force, n.to_string(), *n);
                    }
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.label(tf("1 {0} of the file = {1} {2} of the model", &[&dlg.file_length, &fmt_unit_ratio(&dlg.file_length, &dlg.work.length), &dlg.work.length]));
            ui.horizontal(|ui| {
                go = ui.button(tr("Import")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if cancel {
            self.import_dlg = None;
        } else if go {
            let Some(dlg) = self.import_dlg.take() else { return };
            let opts = e3d_core::staad::ImportOptions { file_units: Some((dlg.file_length, dlg.file_force)), work: dlg.work };
            match Doc::import_staad(&dlg.path, &self.lib, &opts) {
                Ok(d) => {
                    let msg = tf("{0} (STAAD import) — {1} nodes, {2} bars, {3} warnings", &[&dlg.path.display(), &d.model.nodes.len(), &d.model.bars.len(), &d.warnings.len()]);
                    self.set_doc(d, msg);
                }
                Err(e) => self.message = format!("{}: {e}", dlg.path.display()),
            }
        }
    }

    fn unsaved_dialog(&mut self, ui: &mut egui::Ui) {
        if self.pending.is_none() {
            return;
        }
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ui.ctx(), |ui| {
            ui.heading(tr("Unsaved changes"));
            ui.label(tr("Save the changes to the current structure?"));
            ui.horizontal(|ui| {
                if ui.button(tr("Save")).clicked() {
                    choice = Some(0);
                }
                if ui.button(tr("Discard")).clicked() {
                    choice = Some(1);
                }
                if ui.button(tr("Cancel")).clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                if self.save(false) {
                    if let Some(p) = self.pending.take() {
                        self.run(p);
                    }
                }
            }
            Some(1) => {
                if let Some(d) = &mut self.doc {
                    d.dirty = false;
                }
                if let Some(p) = self.pending.take() {
                    self.run(p);
                }
            }
            Some(2) => self.pending = None,
            _ => {}
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // closing the window with unsaved changes
        if ui.input(|i| i.viewport().close_requested()) && self.dirty() && !self.allow_close {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        if self.allow_close {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.into_iter().next() {
            self.request(Pending::Open(Some(p)));
        }
        self.shortcuts(ui);

        let title = self.doc.as_ref().map(|d| d.title()).unwrap_or_else(|| "estru3D".into());
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title));

        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(RichText::new(&self.message).small());
        });
        if let Some(d) = &mut self.doc {
            let (templates, state) = (&self.lib, self.state);
            let editors = &mut self.editors;
            let picked = &mut self.picked;
            egui::Panel::bottom("editors").resizable(true).default_size(280.0).show(ui, |ui| {
                let out = editors.ui(ui, &mut d.model, &mut d.materials, templates, state, picked);
                if out.changed {
                    d.edited();
                }
            });
        }
        egui::Panel::left("side").resizable(true).default_size(290.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.side_panel(ui));
        });
        let input = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let d = self.doc.as_ref()?;
                let results = match (&self.prep, self.results.get(&self.state)) {
                    (Some(Ok(p)), Some(Ok(r))) if !d.needs_calc => Some((p, r)),
                    _ => None,
                };
                // with plates the calculation model is drawn (read only)
                if let Some(shown) = self.shown.as_ref().filter(|_| !d.needs_calc) {
                    return Some((self.scene.ui(ui, shown, results, self.state, None, &Overlay::default()), true));
                }
                let overlay: Overlay = self.modeler.overlay(&d.model, self.hover.as_ref());
                Some((self.scene.ui(ui, &d.model, results, self.state, self.picked, &overlay), false))
            })
            .inner;
        if let Some((input, read_only)) = input {
            self.hover = input.hover;
            if input.secondary_click {
                self.modeler.cancel();
            }
            if read_only && input.click.is_some() {
                self.message = tr("Calculation model with plates: to edit, choose a grillage in Calculate > Slab model (the edit tables work in any case)").into();
            } else if let (Some(hit), Some(d)) = (input.click, self.doc.as_mut()) {
                if self.modeler.tool == Tool::Select {
                    self.picked = hit.node.map(Picked::Node).or(hit.bar.map(Picked::Bar));
                } else if let Some(msg) = self.modeler.click(&mut d.model, &hit, self.state) {
                    self.message = msg;
                    self.picked = None;
                    d.edited();
                }
            }
        }
        self.unsaved_dialog(ui);
        self.import_dialog(ui);
        self.load_error_dialog(ui);
        self.export_dialog(ui);
        self.load_generation_dialogs(ui);

        self.calc_window(ui);
    }
}
