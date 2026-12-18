//! sumi-dims desktop application: open a sumi-struct3d model, pick a country's code set, see the reinforcement and the
//! joints, and export the DXF sheet and the bar schedule.
//!
//!   sumi-dims [model.struc3d-proj|.std|.ce5] [--code id|file.json] [--tab beams|slabs|columns|joints|schedule|notes]

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod figs;

use dims_core::analysis::{self, Analysis, Settings};
use dims_core::columns::ColumnDetail;
use dims_core::rebar::{BeamDetail, SlabDetail};
use dims_core::CodeSet;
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
}

const TABS: [(Tab, &str); 6] = [(Tab::Beams, "Beams"), (Tab::Slabs, "Slabs"), (Tab::Columns, "Columns"), (Tab::Joints, "Joints"), (Tab::Schedule, "Schedule"), (Tab::Notes, "Notes")];

struct App {
    file: Option<PathBuf>,
    code: CodeSet,
    settings: Settings,
    analysis: Option<Analysis>,
    running: Option<Receiver<Result<Analysis, String>>>,
    tab: Tab,
    selected: usize,
    message: String,
    /// A tab asked for on the command line stays when the first results arrive.
    pin_tab: bool,
}

fn code_of(arg: &str) -> Result<CodeSet, String> {
    if Path::new(arg).is_file() {
        let s = std::fs::read_to_string(arg).map_err(|e| format!("{arg}: {e}"))?;
        return CodeSet::from_json(&s).map_err(|e| format!("{arg}: {e}"));
    }
    CodeSet::by_id(arg).ok_or_else(|| format!("no code set '{arg}'"))
}

impl App {
    fn new(file: Option<PathBuf>, code: CodeSet, tab: Option<Tab>) -> App {
        let mut a = App { file: None, code, settings: Settings::default(), analysis: None, running: None, tab: Tab::Beams, selected: 0, pin_tab: false, message: "Open a sumi-struct3d model (.struc3d-proj, .std, .ce5)".into() };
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
        self.file = Some(path);
        self.calculate();
    }

    /// Loads and calculates in a thread: a model of a few hundred bars takes seconds.
    fn calculate(&mut self) {
        let Some(path) = self.file.clone() else { return };
        let (code, settings) = (self.code.clone(), self.settings.clone());
        let (tx, rx) = channel();
        self.running = Some(rx);
        self.message = format!("calculating {} ...", path.display());
        std::thread::spawn(move || {
            let r = analysis::load(&path).map(|(m, lib)| analysis::analyze(&m, &lib, &code, &settings));
            let _ = tx.send(r);
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.running else { return };
        match rx.try_recv() {
            Ok(Ok(a)) => {
                self.message = format!(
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
                self.message = "the calculation stopped unexpectedly".into();
                self.running = None;
            }
        }
    }

    fn export_dxf(&mut self) {
        let Some(a) = &self.analysis else { return };
        let Some(path) = rfd::FileDialog::new().add_filter("DXF", &["dxf"]).set_file_name("sumi-dims.dxf").save_file() else { return };
        let sheet = dims_core::draw::sheet(&self.code, &a.beams, &a.slabs, &a.columns, a.joints.as_ref());
        self.message = match std::fs::write(&path, sheet.finish()) {
            Ok(()) => format!("{}: {} entities", path.display(), sheet.entity_count()),
            Err(e) => format!("{}: {e}", path.display()),
        };
    }

    fn export_csv(&mut self) {
        let Some(a) = &self.analysis else { return };
        let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("bar-schedule.csv").save_file() else { return };
        self.message = match std::fs::write(&path, a.schedule.csv()) {
            Ok(()) => format!("{}: {} marks", path.display(), a.schedule.marks.len()),
            Err(e) => format!("{}: {e}", path.display()),
        };
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("sumi-struct3d / STAAD / estru3D", &["struc3d-proj", "struc3d-projz", "std", "ce5"]).pick_file() {
                    self.open(p);
                }
            }
            ui.add_enabled_ui(self.file.is_some() && self.running.is_none(), |ui| {
                if ui.button("Recalculate").clicked() {
                    self.calculate();
                }
            });
            ui.separator();
            ui.label("Code set:");
            let mut chosen = None;
            egui::ComboBox::from_id_salt("code").selected_text(format!("{} ({})", self.code.country, self.code.id)).show_ui(ui, |ui| {
                for c in CodeSet::builtin() {
                    if ui.selectable_label(c.id == self.code.id, format!("{} ({})", c.country, c.id)).clicked() {
                        chosen = Some(c);
                    }
                }
            });
            if ui.button("Load JSON…").clicked() {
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
            let has = self.analysis.is_some();
            ui.add_enabled_ui(has, |ui| {
                if ui.button("Export DXF…").clicked() {
                    self.export_dxf();
                }
                if ui.button("Export schedule (CSV)…").clicked() {
                    self.export_csv();
                }
            });
        });
        egui::CollapsingHeader::new("Options").show(ui, |ui| {
            let s = &mut self.settings;
            ui.horizontal_wrapped(|ui| {
                ui.label("bolts");
                egui::ComboBox::from_id_salt("grade").selected_text(&s.steel.grade).show_ui(ui, |ui| {
                    for g in ["A307", "A325", "A490"] {
                        ui.selectable_value(&mut s.steel.grade, g.to_string(), g);
                    }
                });
                ui.label("shear tab e (mm)");
                ui.add(egui::DragValue::new(&mut s.steel.e).range(30.0..=100.0));
                ui.label("footing f'c (MPa)");
                ui.add(egui::DragValue::new(&mut s.steel.pedestal_fc).range(8.0..=60.0));
                ui.checkbox(&mut s.steel.moment, "moment end plates");
                ui.label("above Mu/Mp");
                ui.add(egui::DragValue::new(&mut s.steel.moment_ratio).range(0.0..=1.0).speed(0.01));
                ui.separator();
                ui.label("columns: f'c if not named (MPa)");
                ui.add(egui::DragValue::new(&mut s.columns.fc_default).range(8.0..=60.0));
                ui.label("βd");
                ui.add(egui::DragValue::new(&mut s.columns.beta_d).range(0.0..=1.0).speed(0.01));
                ui.separator();
                ui.checkbox(&mut s.do_columns, "design columns");
                ui.checkbox(&mut s.do_joints, "design joints");
            });
            ui.label(RichText::new("Press Recalculate after changing them.").small().weak());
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
                        let kind = if t.moment.is_some() { "moment" } else { "shear" };
                        ui.selectable_value(&mut sel, i, format!("{} {} ({kind})", t.beam, t.end));
                    }
                    for (i, b) in j.bases.iter().enumerate() {
                        ui.selectable_value(&mut sel, j.tabs.len() + i, format!("base of {}", b.column));
                    }
                }
            }
            Tab::Schedule | Tab::Notes => {}
        });
        self.selected = sel;
    }

    fn detail(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &self.analysis else {
            ui.label("No results yet.");
            return;
        };
        let cover = self.code.cover_beam;
        let sel = self.selected;
        egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
            Tab::Beams => match a.beams.get(sel) {
                Some(b) => {
                    figs::beam(ui, b, cover);
                    lines(ui, &beam_lines(b));
                }
                None => {
                    ui.label("No concrete beams.");
                }
            },
            Tab::Slabs => match a.slabs.get(sel) {
                Some(s) => {
                    figs::slab(ui, s);
                    ui.horizontal(|ui| {
                        ui.colored_label(Color32::from_rgb(230, 70, 60), "bottom x");
                        ui.colored_label(Color32::from_rgb(200, 90, 200), "bottom z");
                        ui.colored_label(Color32::from_rgb(90, 140, 255), "top");
                    });
                    lines(ui, &slab_lines(s));
                }
                None => {
                    ui.label("No slabs.");
                }
            },
            Tab::Columns => match a.columns.get(sel) {
                Some(c) => {
                    figs::column(ui, c, cover);
                    lines(ui, &column_lines(c));
                }
                None => {
                    ui.label("No rectangular concrete columns.");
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
                    ui.label("Joints were not designed.");
                }
            },
            Tab::Schedule => schedule(ui, a),
            Tab::Notes => {
                if a.notes.is_empty() {
                    ui.label("Nothing to report.");
                }
                for n in &a.notes {
                    ui.label(format!("• {n}"));
                }
            }
        });
    }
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

fn beam_lines(d: &BeamDetail) -> Vec<String> {
    let bars = |b: &Option<dims_core::rebar::Bars>| b.as_ref().map(|x| x.label()).filter(|s| !s.is_empty()).unwrap_or_else(|| "-".into());
    let mut v = vec![
        format!("{} span {}: {:.0} x {:.0} mm, L {:.0} mm", d.beam, d.span, d.b, d.h, d.length),
        format!("bottom {} (anchorage {:.0} mm)", bars(&d.bottom), d.bottom_anchor),
        format!("top at the start {} for {:.0} mm; at the end {} for {:.0} mm", bars(&d.top_i), d.top_len_i, bars(&d.top_f), d.top_len_f),
        format!("stirrups {} for {:.0} mm at the start, {} in the middle, {} for {:.0} mm at the end", d.stirrup_i.label(), d.zone_i, d.stirrup_mid.label(), d.stirrup_f.label(), d.zone_f),
    ];
    v.extend(d.notes.iter().map(|n| format!("! {n}")));
    v
}

fn slab_lines(s: &SlabDetail) -> Vec<String> {
    let lab = |b: &Option<dims_core::rebar::SlabBars>| b.map(|b| b.label()).unwrap_or_else(|| "-".into());
    let mut v = vec![format!("{}: {:.0} x {:.0} mm, h {:.0} mm, f'c {:.0} MPa", s.name, s.x.span, s.z.span, s.h, s.fc)];
    for (n, d) in [("x", &s.x), ("z", &s.z)] {
        v.push(format!("{n}: bottom {}; top {} past the face {:.0} mm / {} {:.0} mm; Vu/φVc {:.2}", lab(&d.bottom), lab(&d.top_i), d.ext_i, lab(&d.top_f), d.ext_f, d.shear_ratio));
    }
    v.push(format!("top bars: ld {:.0} mm, with a hook {:.0} mm", s.ld_top, s.ldh));
    v.extend(s.notes.iter().map(|n| format!("! {n}")));
    v
}

fn column_lines(d: &ColumnDetail) -> Vec<String> {
    let mut v = vec![
        format!("{} ({}-{}): {:.0} x {:.0} mm, f'c {:.0} MPa, lu {:.0} mm", d.bar, d.nodes.0, d.nodes.1, d.dy, d.dz, d.fc, d.lu),
        format!("{} Ø{:.0} ({:.0} mm², {:.2} %), ties Ø{:.0} c/{:.0} + {} cross-tie(s) in y, {} in z", d.bars.len(), d.db, d.ast, 100.0 * d.rho, d.ties.db, d.ties.s, d.ties.cross_y, d.ties.cross_z),
        format!("Pu {:.0} kN, Mz {:.1} / My {:.1} kN·m magnified (δ {:.2} / {:.2}{}), demand/capacity {:.2} ({})", d.pu / 1e3, d.mz / 1e6, d.my / 1e6, d.delta_z, d.delta_y, if d.slender { ", slender" } else { "" }, d.ratio, d.combo),
        format!("laps: compression {:.0} mm, tension (class B) {:.0} mm", d.lap_compression, d.lap_tension),
    ];
    v.extend(d.notes.iter().map(|n| format!("! {n}")));
    v
}

fn schedule(ui: &mut egui::Ui, a: &Analysis) {
    let s = &a.schedule;
    egui::Grid::new("marks").striped(true).num_columns(7).show(ui, |ui| {
        for h in ["mark", "shape", "Ø", "length (mm)", "quantity", "total (m)", "weight (kg)"] {
            ui.label(RichText::new(h).strong());
        }
        ui.end_row();
        for k in &s.marks {
            ui.label(k.mark.to_string());
            ui.label(k.shape.name());
            ui.label(format!("{:.0}", k.db));
            ui.label(format!("{:.0}", k.length));
            ui.label(k.n.to_string());
            ui.label(format!("{:.1}", k.n as f64 * k.length / 1000.0));
            ui.label(format!("{:.1}", k.weight()));
            ui.end_row();
        }
    });
    ui.separator();
    ui.label(RichText::new("By diameter").strong());
    for (d, l, w) in s.by_diameter() {
        ui.label(format!("Ø{d}: {l:.1} m, {w:.1} kg"));
    }
    ui.label(RichText::new(format!("Total: {:.1} kg", s.total_weight())).strong());
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        if self.running.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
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
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (t, name) in TABS {
                    if ui.selectable_label(self.tab == t, name).clicked() {
                        self.tab = t;
                        self.selected = 0;
                    }
                }
            });
        });
        if !matches!(self.tab, Tab::Schedule | Tab::Notes) {
            egui::Panel::left("list").resizable(true).default_size(260.0).show(ui, |ui| self.list(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.detail(ui));
    }
}

fn main() -> eframe::Result {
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
