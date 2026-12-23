//! sumi-dims desktop application: open a sumi-struct3d model, pick a country's code set, see the reinforcement and the
//! joints, and export the DXF sheet and the bar schedule.
//!
//!   sumi-dims [project.dims-proj|model.struc3d-proj|.std|.ce5] [--code id|file.json] [--tab beams|slabs|columns|joints|schedule|notes|history]

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod figs;
mod forces;

use dims_core::analysis::{self, Analysis, Settings};
use dims_core::CodeSet;
use dims_i18n::{t as tl, tr};
use eframe::egui::{self, Color32, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Beams,
    Slabs,
    Columns,
    Joints,
    Schedule,
    Notes,
    History,
}

const TABS: [(Tab, &str); 7] = [(Tab::Beams, "Beams"), (Tab::Slabs, "Slabs"), (Tab::Columns, "Columns"), (Tab::Joints, "Joints"), (Tab::Schedule, "Schedule"), (Tab::Notes, "Notes"), (Tab::History, "History")];

struct App {
    /// The model.
    file: Option<PathBuf>,
    /// The `.dims-proj` it was opened from or saved to, and what was in it then (to see what changed).
    project: Option<PathBuf>,
    saved: String,
    code: CodeSet,
    settings: Settings,
    analysis: Option<Analysis>,
    running: Option<Receiver<Result<Analysis, String>>>,
    tab: Tab,
    selected: usize,
    /// The schedule shown: the whole project (`None`) or one storey.
    sched: Option<Option<usize>>,
    /// What the force diagrams show.
    diag: forces::State,
    message: String,
    /// A tab asked for on the command line stays when the first results arrive.
    pin_tab: bool,
    /// The revisions kept in the project, oldest first; the comment for the next one; what differs from the last.
    revisions: Vec<dims_core::revision::Revision>,
    comment: String,
    stale: Vec<String>,
}

fn code_of(arg: &str) -> Result<CodeSet, String> {
    if Path::new(arg).is_file() {
        let s = std::fs::read_to_string(arg).map_err(|e| format!("{arg}: {e}"))?;
        return CodeSet::from_json(&s).map_err(|e| format!("{arg}: {e}"));
    }
    CodeSet::by_id(arg).ok_or_else(|| tr!("no code set '{}'", arg))
}

impl App {
    fn new(file: Option<PathBuf>, code: CodeSet, tab: Option<Tab>) -> App {
        let mut a = App { file: None, project: None, saved: String::new(), code, settings: Settings::default(), analysis: None, running: None, tab: Tab::Beams, selected: 0, sched: None, diag: Default::default(), pin_tab: false, revisions: Vec::new(), comment: String::new(), stale: Vec::new(), message: tl("Open a sumi-struct3d model (.struc3d-proj, .std, .ce5)").into() };
        if let Some(t) = tab {
            a.tab = t;
            a.pin_tab = true;
        }
        if let Some(f) = file {
            a.open(f);
        }
        a
    }

    fn open(&mut self, path: PathBuf) {
        if dims_core::project::is_project_path(&path) {
            match dims_core::project::Project::load(&path).and_then(|p| p.code().map(|c| (p, c))) {
                Ok((p, code)) => {
                    self.file = Some(p.model_path(&path));
                    self.code = code;
                    self.settings = p.settings.clone();
                    self.revisions = p.revisions.clone();
                    self.project = Some(path);
                    self.saved = self.project_json();
                    self.calculate();
                }
                Err(e) => self.message = e,
            }
            return;
        }
        self.file = Some(path);
        self.project = None;
        self.revisions.clear();
        self.calculate();
    }

    /// The project as it would be saved now.
    fn project_json(&self) -> String {
        match (&self.file, &self.project) {
            (Some(m), Some(p)) => {
                let mut pr = dims_core::project::Project::new(p, m, &self.code, &self.settings);
                pr.revisions = self.revisions.clone();
                pr.to_json()
            }
            _ => String::new(),
        }
    }

    fn save_project(&mut self, as_new: bool) {
        let Some(model) = self.file.clone() else { return };
        let path = match (&self.project, as_new) {
            (Some(p), false) => p.clone(),
            _ => {
                let name = model.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "project".into());
                let mut dlg = rfd::FileDialog::new().add_filter("sumi-dims", &["dims-proj"]).set_file_name(format!("{name}.dims-proj"));
                if let Some(d) = model.parent() {
                    dlg = dlg.set_directory(d);
                }
                let Some(mut p) = dlg.save_file() else { return };
                if p.extension().is_none() {
                    p.set_extension("dims-proj");
                }
                p
            }
        };
        let mut proj = dims_core::project::Project::new(&path, &model, &self.code, &self.settings);
        proj.revisions = self.revisions.clone();
        self.message = match proj.save(&path) {
            Ok(()) => {
                self.project = Some(path.clone());
                self.saved = self.project_json();
                tr!("saved {}", path.display())
            }
            Err(e) => e,
        };
    }

    /// What differs from the last revision, so the History tab can say a new one is due.
    fn refresh_stale(&mut self) {
        self.stale.clear();
        let (Some(last), Some(model)) = (self.revisions.last(), self.file.as_ref()) else { return };
        match std::fs::read(model) {
            Ok(bytes) => self.stale = dims_core::revision::what_changed(last, &bytes, &self.code, &serde_json::to_string(&self.settings).unwrap_or_default()),
            Err(e) => self.stale.push(format!("{}: {e}", model.display())),
        }
    }

    /// Keeps the results on screen as a revision of the project (the project is saved with it).
    fn record_revision(&mut self) {
        if self.project.is_none() {
            self.save_project(true);
        }
        let (Some(model), Some(a)) = (self.file.clone(), self.analysis.as_ref()) else { return };
        if self.project.is_none() {
            return;
        }
        let bytes = match std::fs::read(&model) {
            Ok(b) => b,
            Err(e) => {
                self.message = format!("{}: {e}", model.display());
                return;
            }
        };
        let json = serde_json::to_string(&self.settings).unwrap_or_default();
        let number = self.revisions.last().map_or(1, |r| r.number + 1);
        let r = dims_core::revision::snapshot(number, self.comment.trim(), &bytes, &self.code, &json, a);
        self.revisions.push(r);
        self.comment.clear();
        self.save_project(false);
        self.refresh_stale();
    }

    fn history(&mut self, ui: &mut egui::Ui) {
        if self.analysis.is_none() {
            ui.label(tl("Nothing to record yet: calculate first."));
            return;
        }
        match self.revisions.last() {
            None => {
                ui.label(tl("No revisions yet. A revision keeps what this dimensioning gave, to compare it with the next one."));
            }
            Some(_) if self.stale.is_empty() => {
                ui.label(tl("Nothing changed since the last revision."));
            }
            Some(_) => {
                for s in &self.stale {
                    ui.colored_label(egui::Color32::from_rgb(200, 120, 0), format!("! {s}"));
                }
            }
        }
        ui.horizontal(|ui| {
            ui.label(tl("Comment:"));
            ui.text_edit_singleline(&mut self.comment);
            let due = self.revisions.is_empty() || !self.stale.is_empty();
            if ui.add_enabled(due, egui::Button::new(tl("Record revision"))).clicked() {
                self.record_revision();
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for l in dims_core::revision::lines(&self.revisions).iter() {
                ui.label(RichText::new(l).monospace());
            }
        });
    }

    fn dirty(&self) -> bool {
        self.project.is_some() && self.project_json() != self.saved
    }

    /// Loads and calculates in a thread: a model of a few hundred bars takes seconds.
    fn calculate(&mut self) {
        let Some(path) = self.file.clone() else { return };
        let (code, settings) = (self.code.clone(), self.settings.clone());
        let (tx, rx) = channel();
        self.running = Some(rx);
        self.message = tr!("calculating {} ...", path.display());
        std::thread::spawn(move || {
            let r = analysis::load(&path).map(|(m, lib)| analysis::analyze(&m, &lib, &code, &settings));
            let _ = tx.send(r);
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.running else { return };
        match rx.try_recv() {
            Ok(Ok(a)) => {
                self.message = tr!(
                    "{}: {} beam spans, {} slabs, {} columns, {} joints, {:.0} kg of steel",
                    self.file.as_ref().map(|f| f.display().to_string()).unwrap_or_default(),
                    a.beams.len(),
                    a.slabs.len(),
                    a.columns.len(),
                    a.joints.as_ref().map_or(0, |j| j.tabs.len() + j.bases.len()),
                    a.schedule.total_weight()
                );
                if self.pin_tab {
                    self.pin_tab = false;
                } else {
                    let j = a.joints.as_ref().map_or(0, |j| j.tabs.len() + j.bases.len());
                    self.tab = [(Tab::Beams, a.beams.len()), (Tab::Slabs, a.slabs.len()), (Tab::Columns, a.columns.len()), (Tab::Joints, j)].into_iter().find(|x| x.1 > 0).map_or(Tab::Notes, |x| x.0);
                }
                self.analysis = Some(a);
                self.refresh_stale();
                self.selected = 0;
                self.running = None;
            }
            Ok(Err(e)) => {
                self.message = e;
                self.analysis = None;
                self.running = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(_) => {
                self.message = tl("the calculation stopped unexpectedly").into();
                self.running = None;
            }
        }
    }

    fn export_dxf(&mut self) {
        let Some(a) = &self.analysis else { return };
        let Some(path) = rfd::FileDialog::new().add_filter("DXF", &["dxf"]).set_file_name("sumi-dims.dxf").save_file() else { return };
        let sheet = dims_core::draw::sheet(&self.code, &a.beams, &a.slabs, &a.columns, a.joints.as_ref());
        self.message = match std::fs::write(&path, sheet.finish()) {
            Ok(()) => tr!("{}: {} entities", path.display(), sheet.entity_count()),
            Err(e) => format!("{}: {e}", path.display()),
        };
    }

    fn export_csv(&mut self) {
        let Some(a) = &self.analysis else { return };
        let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("bar-schedule.csv").save_file() else { return };
        self.message = match std::fs::write(&path, a.schedule.csv()) {
            Ok(()) => tr!("{}: {} marks", path.display(), a.schedule.marks.len()),
            Err(e) => format!("{}: {e}", path.display()),
        };
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(tl("Open…")).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter(tl("sumi-dims project, model"), &["dims-proj", "struc3d-proj", "struc3d-projz", "std", "ce5"]).pick_file() {
                    self.open(p);
                }
            }
            ui.add_enabled_ui(self.file.is_some() && self.running.is_none(), |ui| {
                if ui.button(tl("Recalculate")).clicked() {
                    self.calculate();
                }
            });
            ui.add_enabled_ui(self.file.is_some(), |ui| {
                if ui.button(tl("Save project")).clicked() {
                    self.save_project(false);
                }
                if ui.button(tl("Save project as…")).clicked() {
                    self.save_project(true);
                }
            });
            ui.separator();
            ui.label(tl("Code set:"));
            let mut chosen = None;
            egui::ComboBox::from_id_salt("code").selected_text(format!("{} ({})", self.code.country, self.code.id)).show_ui(ui, |ui| {
                for c in CodeSet::builtin() {
                    if ui.selectable_label(c.id == self.code.id, format!("{} ({})", c.country, c.id)).clicked() {
                        chosen = Some(c);
                    }
                }
            });
            if ui.button(tl("Load JSON…")).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("code set", &["json"]).pick_file() {
                    match code_of(&p.to_string_lossy()) {
                        Ok(c) => chosen = Some(c),
                        Err(e) => self.message = e,
                    }
                }
            }
            if let Some(c) = chosen {
                self.code = c;
                self.calculate();
            }
            ui.separator();
            let mut lang = dims_i18n::get();
            egui::ComboBox::from_id_salt("lang").selected_text(if lang == dims_i18n::Lang::Es { "Español" } else { "English" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut lang, dims_i18n::Lang::Es, "Español");
                ui.selectable_value(&mut lang, dims_i18n::Lang::En, "English");
            });
            if lang != dims_i18n::get() {
                dims_i18n::set(lang);
                // the notes of the calculation are written in the language of the moment: calculate again
                self.calculate();
            }
            ui.separator();
            let has = self.analysis.is_some();
            ui.add_enabled_ui(has, |ui| {
                if ui.button(tl("Export DXF…")).clicked() {
                    self.export_dxf();
                }
                if ui.button(tl("Export schedule (CSV)…")).clicked() {
                    self.export_csv();
                }
            });
        });
        egui::CollapsingHeader::new(tl("Options")).show(ui, |ui| {
            let s = &mut self.settings;
            ui.horizontal_wrapped(|ui| {
                ui.label(tl("bolts"));
                egui::ComboBox::from_id_salt("grade").selected_text(&s.steel.grade).show_ui(ui, |ui| {
                    for g in ["A307", "A325", "A490"] {
                        ui.selectable_value(&mut s.steel.grade, g.to_string(), g);
                    }
                });
                ui.label(tl("shear tab e (mm)"));
                ui.add(egui::DragValue::new(&mut s.steel.e).range(30.0..=100.0));
                ui.label(tl("footing f'c (MPa)"));
                ui.add(egui::DragValue::new(&mut s.steel.pedestal_fc).range(8.0..=60.0));
                ui.checkbox(&mut s.steel.moment, tl("moment end plates"));
                ui.label(tl("above Mu/Mp"));
                ui.add(egui::DragValue::new(&mut s.steel.moment_ratio).range(0.0..=1.0).speed(0.01));
                ui.separator();
                ui.label(tl("columns: f'c if not named (MPa)"));
                ui.add(egui::DragValue::new(&mut s.columns.fc_default).range(8.0..=60.0));
                ui.label("βd");
                ui.add(egui::DragValue::new(&mut s.columns.beta_d).range(0.0..=1.0).speed(0.01));
                ui.separator();
                ui.checkbox(&mut s.do_columns, tl("design columns"));
                ui.checkbox(&mut s.do_joints, tl("design joints"));
            });
            ui.label(RichText::new(tl("Press Recalculate after changing them.")).small().weak());
            ui.separator();
            // storeys: which floor levels count; applied at once, nothing is calculated again
            let mut changed = false;
            ui.horizontal(|ui| {
                use dims_core::analysis::Floors;
                ui.label(tl("Storeys:"));
                let (mut all, mut auto, mut list) = (s.floors == Floors::All, s.floors == Floors::Auto, matches!(s.floors, Floors::List(_)));
                if ui.radio_value(&mut all, true, tl("every level")).clicked() {
                    s.floors = Floors::All;
                    changed = true;
                }
                if ui.radio_value(&mut auto, true, tl("levels with slabs or beams")).clicked() {
                    s.floors = Floors::Auto;
                    changed = true;
                }
                if ui.radio_value(&mut list, true, tl("chosen")).clicked() {
                    if let Some(a) = &self.analysis {
                        s.floors = Floors::List(a.levels.iter().filter(|l| l.floor).map(|l| l.y).collect());
                    }
                    changed = true;
                }
            });
            if let Some(a) = &mut self.analysis {
                egui::ScrollArea::vertical().max_height(180.0).id_salt("levels").show(ui, |ui| {
                    let mut flags: Vec<bool> = a.levels.iter().map(|l| l.floor).collect();
                    for (k, l) in a.levels.iter().enumerate() {
                        let label = tr!("y = {:.2} m: {} beams, {} slabs, {} columns", l.y / 1000.0, l.beams, l.slabs, l.columns);
                        if ui.checkbox(&mut flags[k], label).changed() {
                            s.floors = dims_core::analysis::Floors::List(a.levels.iter().zip(&flags).filter(|x| *x.1).map(|x| x.0.y).collect());
                            changed = true;
                        }
                    }
                });
                if changed {
                    a.set_floors(&s.floors, &self.code);
                }
            }
        });
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &self.analysis else { return };
        let mut sel = self.selected;
        ui.set_min_width(250.0);
        egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
            Tab::Beams => {
                for (i, b) in a.beams.iter().enumerate() {
                    let warn = !b.notes.is_empty();
                    let t = format!("{} span {} ({:.0} x {:.0}){}", b.beam, b.span, b.b, b.h, if warn { " !" } else { "" });
                    ui.selectable_value(&mut sel, i, t);
                }
            }
            Tab::Slabs => {
                for (i, s) in a.slabs.iter().enumerate() {
                    ui.selectable_value(&mut sel, i, format!("{} ({:.0} x {:.0}, h {:.0})", s.name, s.x.span, s.z.span, s.h));
                }
            }
            Tab::Columns => {
                for (i, c) in a.columns.iter().enumerate() {
                    let t = format!("{}: {:.0} x {:.0}, {} Ø{:.0}, {:.0} %", c.bar, c.dy, c.dz, c.bars.len(), c.db, 100.0 * c.ratio);
                    ui.selectable_value(&mut sel, i, t);
                }
            }
            Tab::Joints => {
                if let Some(j) = &a.joints {
                    for (i, t) in j.tabs.iter().enumerate() {
                        let kind = if t.moment.is_some() { tl("moment") } else { tl("shear") };
                        ui.selectable_value(&mut sel, i, tr!("{} {} ({})", t.beam, tl(t.end), kind));
                    }
                    for (i, b) in j.bases.iter().enumerate() {
                        ui.selectable_value(&mut sel, j.tabs.len() + i, tr!("base of {}", b.column));
                    }
                }
            }
            Tab::Schedule | Tab::Notes | Tab::History => {}
        });
        self.selected = sel;
    }

    fn detail(&mut self, ui: &mut egui::Ui) {
        if self.tab == Tab::History {
            self.history(ui);
            return;
        }
        if self.analysis.is_none() {
            ui.label(tl("No results yet."));
            return;
        };
        let cover = self.code.cover_beam;
        let mut view = self.sched;
        let mut diag = std::mem::take(&mut self.diag);
        let n = self.count();
        if self.selected >= n.max(1) {
            self.selected = 0;
        }
        self.nav(ui);
        ui.separator();
        let Some(a) = &self.analysis else { return };
        let sel = self.selected;
        egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
            Tab::Beams => match a.beams.get(sel) {
                Some(b) => {
                    figs::beam(ui, b, cover);
                    lines(ui, &dims_core::report::beam_lines(b));
                    egui::CollapsingHeader::new(RichText::new(tl("Forces for every load case")).strong()).default_open(true).show(ui, |ui| forces::show(ui, &a.cases, &b.diagram, &mut diag, Some(&dims_core::bending::capacity(&self.code, &a.cases, b))));
                    rules_form(ui, &dims_core::rules::beam(&self.code, &a.cases, b));
                }
                None => {
                    ui.label(tl("No concrete beams."));
                }
            },
            Tab::Slabs => match a.slabs.get(sel) {
                Some(s) => {
                    figs::slab(ui, s);
                    ui.horizontal(|ui| {
                        ui.colored_label(Color32::from_rgb(230, 70, 60), tl("bottom x"));
                        ui.colored_label(Color32::from_rgb(200, 90, 200), tl("bottom z"));
                        ui.colored_label(Color32::from_rgb(90, 140, 255), tl("top"));
                    });
                    lines(ui, &dims_core::report::slab_lines(s));
                    egui::CollapsingHeader::new(RichText::new(tl("Forces for every load case")).strong()).default_open(true).show(ui, |ui| forces::slab_map(ui, &a.cases, &s.plates, &mut diag));
                    rules_form(ui, &dims_core::rules::slab(&self.code, s));
                }
                None => {
                    ui.label(tl("No slabs."));
                }
            },
            Tab::Columns => match a.columns.get(sel) {
                Some(c) => {
                    figs::column(ui, c, cover);
                    lines(ui, &dims_core::report::column_lines(c));
                    egui::CollapsingHeader::new(RichText::new(tl("Forces for every load case")).strong()).default_open(true).show(ui, |ui| forces::show(ui, &a.cases, &c.diagram, &mut diag, None));
                    rules_form(ui, &dims_core::rules::column(&self.code, c));
                }
                None => {
                    ui.label(tl("No rectangular concrete columns."));
                }
            },
            Tab::Joints => match &a.joints {
                Some(j) => {
                    if let Some(t) = j.tabs.get(sel) {
                        lines(ui, &dims_core::report::tab_lines(t));
                    } else if let Some(b) = j.bases.get(sel - j.tabs.len().min(sel)) {
                        lines(ui, &dims_core::report::base_lines(b));
                    }
                }
                None => {
                    ui.label(tl("Joints were not designed."));
                }
            },
            Tab::Schedule => schedule(ui, a, &mut view),
            Tab::History => {}
            Tab::Notes => {
                if a.notes.is_empty() && a.checks.is_empty() && a.skipped.is_empty() {
                    ui.label(tl("Nothing to report."));
                }
                for n in a.checks.iter().chain(&a.skipped) {
                    ui.label(n);
                }
                for n in &a.notes {
                    ui.label(format!("• {n}"));
                }
            }
        });
        self.sched = view;
        self.diag = diag;
    }

    /// How many items the current tab lists.
    fn count(&self) -> usize {
        let Some(a) = &self.analysis else { return 0 };
        match self.tab {
            Tab::Beams => a.beams.len(),
            Tab::Slabs => a.slabs.len(),
            Tab::Columns => a.columns.len(),
            Tab::Joints => a.joints.as_ref().map_or(0, |j| j.tabs.len() + j.bases.len()),
            Tab::Schedule | Tab::Notes | Tab::History => 0,
        }
    }

    /// The storey of every item of the current tab, where the items have one.
    fn storeys(&self) -> Vec<Option<usize>> {
        let Some(a) = &self.analysis else { return vec![] };
        match self.tab {
            Tab::Beams => a.beams.iter().map(|b| a.storey_of_level(b.storey)).collect(),
            Tab::Slabs => a.slabs.iter().map(|b| a.storey_of_level(b.storey)).collect(),
            Tab::Columns => a.columns.iter().map(|b| a.storey_of_level(b.storey)).collect(),
            _ => vec![],
        }
    }

    /// Walks the structure: previous and next item of the tab, first item of the storey below and of the storey above.
    fn nav(&mut self, ui: &mut egui::Ui) {
        let n = self.count();
        let st = self.storeys();
        let cur = st.get(self.selected).copied().flatten();
        let mut go: Option<usize> = None;
        ui.horizontal(|ui| {
            let below = cur.and_then(|c| st.iter().flatten().copied().filter(|&s| s < c).max());
            let above = cur.and_then(|c| st.iter().flatten().copied().filter(|&s| s > c).min());
            let first_of = |s: usize| st.iter().position(|x| *x == Some(s));
            if ui.add_enabled(below.is_some(), egui::Button::new(tl("⏮ Lower storey"))).clicked() {
                go = below.and_then(first_of);
            }
            if ui.add_enabled(self.selected > 0, egui::Button::new(tl("◀ Prev"))).clicked() {
                go = Some(self.selected - 1);
            }
            ui.label(tr!("{} / {}", if n == 0 { 0 } else { self.selected + 1 }, n));
            if ui.add_enabled(self.selected + 1 < n, egui::Button::new(tl("Next ▶"))).clicked() {
                go = Some(self.selected + 1);
            }
            if ui.add_enabled(above.is_some(), egui::Button::new(tl("Upper storey ⏭"))).clicked() {
                go = above.and_then(first_of);
            }
            if let (Some(a), Some(c)) = (&self.analysis, cur) {
                ui.label(RichText::new(a.schedule.storey_name(Some(c))).strong());
            }
        });
        if let Some(i) = go {
            self.selected = i;
        }
    }
}

/// The rules of an item as a form: verdict, clause, title, formula and the item's numbers.
fn rules_form(ui: &mut egui::Ui, f: &dims_core::rules::Form) {
    use dims_core::rules::Verdict;
    egui::CollapsingHeader::new(RichText::new(tl("Dimensioning rules")).strong()).default_open(true).show(ui, |ui| {
        for h in &f.header {
            ui.label(RichText::new(h).small().weak());
        }
        ui.label(RichText::new(&f.title).strong());
        let ok = f.rules.iter().filter(|r| r.verdict == Verdict::Ok).count();
        let bad = f.rules.iter().filter(|r| r.verdict == Verdict::Fail).count();
        ui.label(tr!("{} checks: {} pass, {} fail", f.rules.iter().filter(|r| r.verdict != Verdict::Info).count(), ok, bad));
        ui.separator();
        for r in &f.rules {
            let (mark, col) = match r.verdict {
                Verdict::Ok => ("✔", Color32::from_rgb(80, 190, 90)),
                Verdict::Near => ("⚠", Color32::from_rgb(230, 170, 60)),
                Verdict::Fail => ("✘", Color32::from_rgb(230, 70, 60)),
                Verdict::Info => ("ℹ", Color32::GRAY),
            };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(col, mark);
                ui.label(RichText::new(format!("{} — {}", r.clause, r.title)).strong());
            });
            ui.label(RichText::new(&r.formula).italics().weak());
            ui.colored_label(if r.verdict == Verdict::Fail { col } else { ui.visuals().text_color() }, &r.values);
            ui.add_space(4.0);
        }
    });
}

fn lines(ui: &mut egui::Ui, v: &[String]) {
    for l in v {
        if l.trim_start().starts_with('!') {
            ui.colored_label(Color32::from_rgb(230, 170, 60), l);
        } else {
            ui.label(l);
        }
    }
}

fn schedule(ui: &mut egui::Ui, a: &Analysis, view: &mut Option<Option<usize>>) {
    let s = &a.schedule;
    let storeys = s.storeys();
    // a view that no longer exists (after recalculating another model) falls back to the whole project
    if view.is_some_and(|v| !storeys.contains(&v)) {
        *view = None;
    }
    ui.horizontal(|ui| {
        ui.label(tl("Show:"));
        let shown = match view {
            None => tl("Whole project").to_string(),
            Some(st) => s.storey_name(*st),
        };
        egui::ComboBox::from_id_salt("storey").width(260.0).selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(view, None, tl("Whole project"));
            for st in &storeys {
                ui.selectable_value(view, Some(*st), s.storey_name(*st));
            }
        });
    });
    egui::Grid::new("marks").striped(true).num_columns(7).show(ui, |ui| {
        for h in [tl("mark"), tl("shape"), "Ø", tl("length (mm)"), tl("quantity"), tl("total (m)"), tl("weight (kg)")] {
            ui.label(RichText::new(h).strong());
        }
        ui.end_row();
        let rows: Vec<(&dims_core::schedule::Mark, u32)> = match view {
            None => s.marks.iter().map(|k| (k, k.n)).collect(),
            Some(st) => s.storey_rows(*st),
        };
        for (k, n) in rows {
            ui.label(k.mark.to_string());
            ui.label(k.shape.name());
            ui.label(format!("{:.0}", k.db));
            ui.label(format!("{:.0}", k.length));
            ui.label(n.to_string());
            ui.label(format!("{:.1}", n as f64 * k.length / 1000.0));
            ui.label(format!("{:.1}", n as f64 * k.length / 1000.0 * dims_core::schedule::Mark::kg_per_m(k.db)));
            ui.end_row();
        }
    });
    ui.separator();
    ui.label(RichText::new(tl("By diameter")).strong());
    let (by_d, total) = match view {
        None => (s.by_diameter(), s.total_weight()),
        Some(st) => (s.storey_by_diameter(*st), s.storey_weight(*st)),
    };
    for (d, l, w) in by_d {
        ui.label(tr!("Ø{}: {:.1} m, {:.1} kg", d, l, w));
    }
    ui.label(RichText::new(tr!("Total: {:.1} kg", total)).strong());
    if view.is_none() && storeys.len() > 1 {
        ui.separator();
        ui.label(RichText::new(tl("By storey")).strong());
        for st in storeys {
            ui.label(tr!("{}: {:.0} kg", s.storey_name(st), s.storey_weight(st)));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        if self.running.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        let title = match (&self.project, &self.file) {
            (Some(p), _) => format!("{}{} — sumi-dims", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), if self.dirty() { " *" } else { "" }),
            (None, Some(f)) => format!("{} — sumi-dims", f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
            _ => format!("sumi-dims {}", env!("SUMI_BUILD_VERSION")),
        };
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title));
        // a file dropped on the window
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(p) = dropped {
            self.open(p);
        }
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.running.is_some() {
                    ui.spinner();
                }
                ui.label(RichText::new(&self.message).small());
            });
        });
        egui::Panel::top("rules").show(ui, |ui| {
            // every result below follows this rule set: it is always in sight
            ui.label(RichText::new(dims_core::report::header(&self.code).join("  ·  ")).small().weak());
        });
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (t, name) in TABS {
                    if ui.selectable_label(self.tab == t, tl(name)).clicked() {
                        self.tab = t;
                        self.selected = 0;
                    }
                }
            });
        });
        if !matches!(self.tab, Tab::Schedule | Tab::Notes | Tab::History) {
            egui::Panel::left("list").resizable(true).default_size(260.0).show(ui, |ui| self.list(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.detail(ui));
    }
}

fn main() -> eframe::Result {
    dims_i18n::init_from_env();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.iter().position(|a| a == "--code") {
        Some(i) if i + 1 < args.len() => {
            let c = args[i + 1].clone();
            args.drain(i..i + 2);
            c
        }
        _ => "ar".into(),
    };
    let code = match code_of(&code) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let tab = match args.iter().position(|a| a == "--tab") {
        Some(i) if i + 1 < args.len() => {
            let t = args[i + 1].to_lowercase();
            args.drain(i..i + 2);
            TABS.iter().find(|x| x.1.to_lowercase() == t).map(|x| x.0)
        }
        _ => None,
    };
    let file = args.first().map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1250.0, 800.0]).with_title(format!("sumi-dims {}", env!("SUMI_BUILD_VERSION"))),
        ..Default::default()
    };
    eframe::run_native("sumi-dims", options, Box::new(move |_cc| Ok(Box::new(App::new(file, code, tab)))))
}
