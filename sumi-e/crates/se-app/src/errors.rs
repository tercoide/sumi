//! Error control as the Gambas program has it (`ErrorReport`, `FErrorReport`, `OfferRecovery`, `AppLog`), over the
//! suite's `sumi-report`, as sumi-designer does: the log in `<config>/logs`; a panic in a frame is caught, the open design
//! (if it has unsaved work) is saved to `<config>/recovery`, the report is written to `<config>/reports` and shown (copy,
//! save, or a new issue at config.json's `IssuesUrl`), and closing that window closes the program; at the next start the
//! recovered design is offered. File > Report a problem shows the same window without an error.
//!
//! `SUMI_CRASH_TEST=1` marks the open design changed and panics, to try all this.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sumi_report::{log, report};

use crate::app::{config_dir, App};

const PROGRAM: &str = "sumi-e";
const VERSION: &str = env!("SUMI_BUILD_VERSION");
const EXT: &str = "sumi-proj";

#[derive(Default)]
pub struct ReportWin {
    report: String,
    error: String,
    description: String,
    saved: usize,
    pub crash: bool,
    note: String,
}

fn root() -> PathBuf {
    config_dir().unwrap_or_else(|| std::env::temp_dir().join(PROGRAM))
}

pub fn recovery_dir() -> PathBuf {
    root().join("recovery")
}

fn reports_dir() -> PathBuf {
    root().join("reports")
}

fn config() -> Value {
    std::fs::read_to_string(root().join("config.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

fn issues_url() -> String {
    config()["IssuesUrl"].as_str().unwrap_or("").trim().to_string()
}

/// At start: the log and the panic hook (`AppLog.Start`, `Application_Error`).
pub fn start() {
    let level = config()["LogLevel"].as_str().unwrap_or("info").to_string();
    log::start(&root().join("logs"), "sumi-e-rs-", &level, &format!("{PROGRAM} {VERSION} (Rust) - {}", log::system_name()));
    report::install_panic_hook(PROGRAM, VERSION, &reports_dir());
}

impl App {
    fn context_lines(&self) -> Vec<String> {
        let mut v = vec![format!("Tab: {:?}", self.tab)];
        if let Some(d) = &self.design {
            let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "-".into());
            v.push(format!(
                "Design: {name}, {} Models, {} scenes{}",
                d.project.models.len(),
                d.scenes.scenes.len(),
                if d.dirty { ", unsaved changes" } else { "" }
            ));
        }
        v
    }

    /// A copy of the open design in the recovery folder if it has work to lose (`SaveRecovery`).
    fn save_recovery(&self) -> Vec<PathBuf> {
        let Some(d) = &self.design else { return vec![] };
        if !d.dirty {
            return vec![];
        }
        let dir = recovery_dir();
        let _ = std::fs::create_dir_all(&dir);
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "new".into());
        let f = dir.join(format!("{stem}-{}.{EXT}", report::stamp()));
        match d.save(&f) {
            Ok(()) => {
                log::info(&format!("Recovery copy of {stem} saved to {}", f.display()), "errors::save_recovery");
                vec![f]
            }
            Err(e) => {
                log::error(&format!("Could not save a recovery copy of {stem}: {e}"), "errors::save_recovery");
                vec![]
            }
        }
    }

    /// A frame panicked (`ErrorReport.Handle`).
    pub(crate) fn crashed(&mut self, c: report::Crash) {
        if self.report_win.as_ref().is_some_and(|w| w.crash) {
            return;
        }
        let saved = report::guard(|| self.save_recovery()).unwrap_or_default();
        let ctx = report::guard(|| self.context_lines()).unwrap_or_default();
        let text = report::build(PROGRAM, VERSION, Some(&c), &ctx, saved.len());
        if let Some(f) = report::save(&reports_dir(), &text) {
            log::info(&format!("Error report saved to {}", f.display()), "errors::crashed");
        }
        self.report_win = Some(ReportWin { report: text, error: c.message, saved: saved.len(), crash: true, ..Default::default() });
    }

    /// File > Report a problem.
    pub(crate) fn manual_report(&mut self) {
        let text = report::build(PROGRAM, VERSION, None, &self.context_lines(), 0);
        self.report_win = Some(ReportWin { report: text, ..Default::default() });
    }

    pub(crate) fn crash_mode(&self) -> bool {
        self.report_win.as_ref().is_some_and(|w| w.crash)
    }

    /// The report window (`FErrorReport`) over the program, or after a panic the whole of it.
    pub(crate) fn report_window(&mut self, ctx: &egui::Context, whole: Option<&mut egui::Ui>) {
        if self.crash_mode() != whole.is_some() {
            return;
        }
        let Some(w) = &mut self.report_win else { return };
        let crash = w.crash;
        let full = |w: &ReportWin| {
            if w.description.trim().is_empty() {
                w.report.clone()
            } else {
                format!("### What I was doing\n{}\n\n{}", w.description.trim(), w.report)
            }
        };
        let issues = issues_url();
        let mut close = false;
        let mut open = true;
        let title = if crash { "sumi-e - Unexpected error" } else { "Report a problem" };
        let body = |ui: &mut egui::Ui, w: &mut ReportWin, close: &mut bool| {
            ui.set_max_width(640.0);
            if crash {
                ui.label("sumi-e found an unexpected error and has to close.");
                if w.saved > 0 {
                    ui.label(format!("{} open design(s) were saved and will be offered the next time you start sumi-e.", w.saved));
                }
                ui.label("Please report it: the report below tells us what failed.");
            } else {
                ui.label("Describe the problem below. The report adds the program version, your system and the recent log.");
            }
            ui.label("What I was doing");
            ui.add(egui::TextEdit::multiline(&mut w.description).desired_rows(3).desired_width(f32::INFINITY));
            ui.label("Report");
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                let mut shown = w.report.as_str();
                ui.add(egui::TextEdit::multiline(&mut shown).code_editor().desired_width(f32::INFINITY));
            });
            ui.horizontal(|ui| {
                if !issues.is_empty() && ui.button("Open an issue").clicked() {
                    let text = full(w);
                    let title = if !w.error.is_empty() {
                        w.error.clone()
                    } else {
                        let d = w.description.trim().chars().take(80).collect::<String>();
                        if d.is_empty() { "Problem report".to_string() } else { d }
                    };
                    ui.ctx().copy_text(text.clone());
                    let url = report::issue_url(&issues, &title, &text, "The full report is in the clipboard: paste it here.");
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    w.note = "Opening the issue page; the report is in the clipboard too".into();
                }
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(full(w));
                    w.note = "Copied".into();
                }
                if ui.button("Save...").clicked() {
                    let name = format!("sumi-e-report-{}.txt", report::stamp());
                    let mut dlg = rfd::FileDialog::new().set_title("Save report").add_filter("Text files", &["txt"]).set_file_name(&name);
                    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
                        dlg = dlg.set_directory(Path::new(&home));
                    }
                    if let Some(p) = dlg.save_file() {
                        w.note = match std::fs::write(&p, full(w)) {
                            Ok(()) => format!("Saved {}", p.display()),
                            Err(e) => format!("Could not save the report\n{e}"),
                        };
                    }
                }
                if ui.button(if crash { "Close sumi-e" } else { "Close" }).clicked() {
                    *close = true;
                }
            });
            if !w.note.is_empty() {
                ui.weak(&w.note);
            }
        };
        if let Some(ui) = whole {
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading(title);
                    ui.separator();
                    body(ui, w, &mut close);
                });
            });
            if ctx.input(|i| i.viewport().close_requested()) {
                close = true;
            }
        } else {
            egui::Window::new(title).open(&mut open).default_width(640.0).show(ctx, |ui| body(ui, w, &mut close));
        }
        if close || !open {
            self.report_win = None;
            if crash {
                log::info("sumi-e closed after an error", "errors::report_window");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// At start: a design saved by the last crash is offered (`OfferRecovery`).
    pub(crate) fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some(files) = self.recovered.clone() else { return };
        if files.is_empty() {
            self.recovered = None;
            return;
        }
        let mut answer = 0;
        egui::Modal::new(egui::Id::unique("recovery")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(format!("sumi-e closed unexpectedly last time. {} design(s) were saved before closing. Open the last one now?", files.len()));
            ui.horizontal(|ui| {
                if ui.button("Open it").clicked() {
                    answer = 1;
                }
                if ui.button("Discard").clicked() {
                    answer = 2;
                }
                if ui.button("Later").clicked() {
                    answer = 3;
                }
            });
        });
        match answer {
            1 => {
                let last = files.last().unwrap().clone();
                log::info(&format!("Opening recovered design {}", last.display()), "errors::recovery_window");
                self.open(&last);
                // it is a copy: saving asks for a name
                self.path = None;
                if let Some(d) = &mut self.design {
                    d.dirty = true;
                }
                for f in &files {
                    let _ = std::fs::remove_file(f);
                    let _ = std::fs::remove_file(se_core::project::Design::figures_path(f));
                }
                self.recovered = None;
            }
            2 => {
                for f in &files {
                    let _ = std::fs::remove_file(f);
                    let _ = std::fs::remove_file(se_core::project::Design::figures_path(f));
                }
                log::info("Recovered designs discarded", "errors::recovery_window");
                self.recovered = None;
            }
            3 => self.recovered = None,
            _ => {}
        }
    }
}

/// `SUMI_CRASH_TEST=1`: once a design is open, marks it changed (so a recovery copy is due) and panics, once.
pub fn crash_test(design: Option<&mut se_core::Design>) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(d) = design else { return };
    if std::env::var_os("SUMI_CRASH_TEST").is_some() && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        d.dirty = true;
        panic!("SUMI_CRASH_TEST: a test panic");
    }
}
