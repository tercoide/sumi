//! sumi launcher: lists the suite's programs (`apps.json`), shows when each one's latest build is from, opens
//! it (never blocking the launcher) and builds it (`cargo build --release -p <package>`) with the output shown.
//!
//!   sumi-launcher            (SUMI_ROOT=<repository> if it is not found from the executable or the folder)
//!
//! A different list: `apps.json` in the repository's root is used instead of the built-in one if it exists.
//! The language is `SUMI_LANG` if set, else the system's: Spanish by default, English with `en`.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use sumi_launcher::{find_root, format_time, parse_apps, pending, status, App, Status};

fn english() -> bool {
    let l = std::env::var("SUMI_LANG").or_else(|_| std::env::var("LC_ALL")).or_else(|_| std::env::var("LANG")).unwrap_or_default();
    l.to_lowercase().starts_with("en")
}

/// Text in the interface's language: (Spanish, English).
fn t(en: bool, es: &'static str, e: &'static str) -> &'static str {
    if en { e } else { es }
}

/// Seconds east of UTC of the local zone (`date +%z`), 0 if it can't be read.
fn local_offset() -> i64 {
    let out = Command::new("date").arg("+%z").output().ok().and_then(|o| String::from_utf8(o.stdout).ok()).unwrap_or_default();
    let s = out.trim();
    if s.len() != 5 {
        return 0;
    }
    let sign = if s.starts_with('-') { -1 } else { 1 };
    let (h, m): (i64, i64) = (s[1..3].parse().unwrap_or(0), s[3..5].parse().unwrap_or(0));
    sign * (h * 3600 + m * 60)
}

/// The cargo to run: `$CARGO`, else `~/.cargo/bin/cargo`, else the one in PATH. A program started from the dock
/// or the applications menu doesn't get the terminal's PATH (rustup's folder is added by the shell's profile).
fn cargo_path() -> PathBuf {
    if let Some(c) = std::env::var_os("CARGO") {
        return PathBuf::from(c);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let exe = if cfg!(windows) { "cargo.exe" } else { "cargo" };
    home.map(|h| h.join(".cargo").join("bin").join(exe)).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("cargo"))
}

/// A cargo build running (or finished) in the background.
struct BuildJob {
    app: String,
    lines: Arc<Mutex<Vec<String>>>,
    /// None while running, then the exit success.
    done: Arc<Mutex<Option<bool>>>,
}

struct Launcher {
    root: PathBuf,
    apps: Vec<App>,
    statuses: Vec<Status>,
    offset: i64,
    en: bool,
    job: Option<BuildJob>,
    message: String,
    last_scan: std::time::Instant,
    was_focused: bool,
    /// Programs still to build by "Compilar todo", in order, and how many it began with.
    queue: std::collections::VecDeque<usize>,
    queue_total: usize,
}

impl Launcher {
    fn new(root: PathBuf) -> Self {
        let en = english();
        let custom = std::fs::read_to_string(root.join("apps.json")).ok();
        let (apps, message) = match parse_apps(custom.as_deref().unwrap_or(include_str!("../apps.json"))) {
            Ok(a) => (a, String::new()),
            Err(e) => (parse_apps(include_str!("../apps.json")).unwrap_or_default(), format!("apps.json: {e}")),
        };
        let mut l = Launcher { root, apps, statuses: vec![], offset: local_offset(), en, job: None, message, last_scan: std::time::Instant::now(), was_focused: true, queue: Default::default(), queue_total: 0 };
        l.rescan();
        l
    }

    fn rescan(&mut self) {
        self.statuses = self.apps.iter().map(|a| status(&self.root, a)).collect();
        self.last_scan = std::time::Instant::now();
    }

    /// Starts the latest build of the program without waiting for it.
    fn open(&mut self, i: usize) {
        // look again: a build may have just finished
        self.statuses[i] = status(&self.root, &self.apps[i]);
        let Some(b) = self.statuses[i].build() else { return };
        match Command::new(&b.path).current_dir(&self.root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(mut child) => {
                self.message = format!("{} ({})", self.apps[i].name, b.profile);
                // reap it when it ends, so it doesn't stay a zombie
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(e) => self.message = format!("{}: {e}", b.path.display()),
        }
    }

    fn build(&mut self, i: usize, ctx: &egui::Context, keep_log: bool) {
        let prev = if keep_log { self.job.as_ref().map(|j| j.lines.lock().unwrap().clone()) } else { None };
        let app = &self.apps[i];
        let mut cmd = Command::new(cargo_path());
        if let Some(dir) = cargo_path().parent().filter(|d| !d.as_os_str().is_empty()) {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![dir.to_path_buf()];
            paths.extend(std::env::split_paths(&path));
            if let Ok(p) = std::env::join_paths(paths) {
                cmd.env("PATH", p);
            }
        }
        cmd.args(["build", "--release", "-p", &app.package]).current_dir(&self.root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut first = prev.unwrap_or_default();
        first.push(format!("$ cargo build --release -p {}", app.package));
        let lines = Arc::new(Mutex::new(first));
        let done = Arc::new(Mutex::new(None));
        match cmd.spawn() {
            Ok(mut child) => {
                let (l2, d2, ctx) = (lines.clone(), done.clone(), ctx.clone());
                let stderr = child.stderr.take();
                std::thread::spawn(move || {
                    if let Some(s) = stderr {
                        for line in BufReader::new(s).lines().map_while(Result::ok) {
                            l2.lock().unwrap().push(line);
                            ctx.request_repaint();
                        }
                    }
                    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
                    *d2.lock().unwrap() = Some(ok);
                    ctx.request_repaint();
                });
            }
            Err(e) => {
                lines.lock().unwrap().push(format!("cargo: {e}"));
                *done.lock().unwrap() = Some(false);
            }
        }
        self.job = Some(BuildJob { app: app.name.clone(), lines, done });
    }

    fn building(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.done.lock().unwrap().is_none())
    }
}

impl eframe::App for Launcher {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let en = self.en;
        // look at the files when the window is activated (a build made in a terminal shows up then)
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if focused && !self.was_focused {
            self.rescan();
        }
        self.was_focused = focused;
        let building = self.building();
        let (mut open, mut build, mut build_all) = (None, None, false);

        egui::Panel::top("head").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("sumi");
                if ui.add_enabled(!building, egui::Button::new(t(en, "Compilar todo", "Build all"))).clicked() {
                    build_all = true;
                }
                ui.label(self.root.display().to_string());
                if ui.button(t(en, "Actualizar", "Refresh")).clicked() {
                    self.rescan();
                }
            });
        });
        if self.job.is_some() {
            egui::Panel::bottom("log").resizable(true).default_size(180.0).show(ui, |ui| {
                let job = self.job.as_ref().unwrap();
                let state = match *job.done.lock().unwrap() {
                    None => t(en, "compilando…", "building…"),
                    Some(true) => t(en, "terminó bien", "finished"),
                    Some(false) => t(en, "falló", "failed"),
                };
                let step = if self.queue_total > 0 && !self.queue.is_empty() || building && self.queue_total > 0 {
                    format!(" ({}/{})", self.queue_total - self.queue.len(), self.queue_total)
                } else {
                    String::new()
                };
                ui.label(format!("{}{step}: {state}", job.app));
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    for l in job.lines.lock().unwrap().iter() {
                        ui.add(egui::Label::new(egui::RichText::new(l).monospace()).wrap_mode(egui::TextWrapMode::Extend));
                    }
                });
            });
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| { egui::Grid::new("apps").num_columns(5).spacing([16.0, 8.0]).striped(true).show(ui, |ui| {
                for (i, (app, st)) in self.apps.iter().zip(&self.statuses).enumerate() {
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&app.name).strong()).wrap_mode(egui::TextWrapMode::Extend));
                        let d = if en && !app.description_en.is_empty() { &app.description_en } else { &app.description };
                        ui.add(egui::Label::new(egui::RichText::new(d.as_str()).weak()).wrap_mode(egui::TextWrapMode::Extend));
                    });
                    let (text, color) = match st {
                        Status::Missing => (t(en, "sin compilar", "not built").to_string(), egui::Color32::LIGHT_RED),
                        Status::UpToDate(b) => (format_time(b.modified, self.offset), egui::Color32::LIGHT_GREEN),
                        Status::Stale(b) => (format_time(b.modified, self.offset), egui::Color32::GOLD),
                    };
                    ui.colored_label(color, text);
                    match st {
                        Status::Missing => {
                            ui.label("");
                        }
                        Status::UpToDate(_) => {
                            ui.label(t(en, "al día", "up to date"));
                        }
                        Status::Stale(b) => {
                            // what is in the code but not in the program
                            let p = pending(b, &self.root, app);
                            let name = |f: &std::path::Path| f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let head = match p.first() {
                                Some((f, tm)) => format!(
                                    "{}: {} · {} ({})",
                                    t(en, "sin compilar", "not built"),
                                    p.len(),
                                    name(f),
                                    format_time(*tm, self.offset)
                                ),
                                None => t(en, "desactualizado", "out of date").to_string(),
                            };
                            let r = ui.add(egui::Label::new(egui::RichText::new(head).color(egui::Color32::GOLD)).wrap_mode(egui::TextWrapMode::Extend));
                            r.on_hover_ui(|ui| {
                                ui.label(t(en, "Cambios en el código posteriores a la compilación:", "Changes in the code after the build:"));
                                for (f, tm) in p.iter().take(25) {
                                    let rel = f.strip_prefix(&self.root).unwrap_or(f);
                                    ui.monospace(format!("{}  {}", format_time(*tm, self.offset), rel.display()));
                                }
                                if p.len() > 25 {
                                    ui.label(format!("… +{}", p.len() - 25));
                                }
                            });
                        }
                    }
                    ui.label(st.build().map(|b| b.profile.as_str()).unwrap_or(""));
                    ui.horizontal(|ui| {
                        if app.gui && ui.add_enabled(st.build().is_some(), egui::Button::new(t(en, "Abrir", "Open"))).clicked() {
                            open = Some(i);
                        }
                        if ui.add_enabled(!building, egui::Button::new(t(en, "Compilar", "Build"))).clicked() {
                            build = Some(i);
                        }
                    });
                    ui.end_row();
                }
            }); });
            if !self.message.is_empty() {
                ui.separator();
                ui.weak(&self.message);
            }
        });
        if let Some(i) = open {
            self.open(i);
        }
        if let Some(i) = build {
            self.queue.clear();
            self.queue_total = 0;
            self.build(i, &ctx, false);
        }
        if build_all && !building {
            self.queue = (0..self.apps.len()).collect();
            self.queue_total = self.queue.len();
            self.job = None;
        }
        // "Compilar todo": the next one when the one before finished well; a failure stops the rest
        if !self.building() && !self.queue.is_empty() {
            let failed = self.job.as_ref().is_some_and(|j| *j.done.lock().unwrap() == Some(false));
            if failed {
                self.queue.clear();
            } else if let Some(i) = self.queue.pop_front() {
                self.build(i, &ctx, self.job.is_some());
            }
        }
        // a finished build changes the dates: look once
        if self.job.as_ref().is_some_and(|j| j.done.lock().unwrap().is_some()) && !building && self.last_scan.elapsed().as_millis() > 500 {
            self.rescan();
        }
    }
}

fn main() -> eframe::Result {
    let Some(root) = find_root() else {
        eprintln!("sumi-launcher: repository not found (set SUMI_ROOT)");
        std::process::exit(1);
    };
    // the window's icon, the same as the menu's
    let icon = image::load_from_memory(include_bytes!("../data/sumi-launcher.png")).ok().map(|i| {
        let i = i.to_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut viewport = egui::ViewportBuilder::default().with_inner_size([760.0, 520.0]).with_title(format!("sumi launcher {}", env!("SUMI_BUILD_VERSION")));
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native("sumi-launcher", options, Box::new(move |_| Ok(Box::new(Launcher::new(root)))))
}
