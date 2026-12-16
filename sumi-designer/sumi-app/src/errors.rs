//! Error control as the Gambas program has it (`ErrorReport`, `FErrorReport`, `OfferRecovery`, `AppLog`), over
//! the suite's `sumi-report`:
//! - the log in `<config>/logs` (one file per day, the last 7), from the level in config.json's `LogLevel`;
//! - a panic in a frame is caught: the open design is saved to `<config>/recovery` (when it has unsaved work),
//!   the report is written to `<config>/reports` and shown (copy, save, or a new issue at config.json's
//!   `IssuesUrl`), and closing that window closes the program;
//! - at the next start the recovered design is offered (open, discard, later);
//! - the toolbar's "Report a problem" shows the same window without an error.
//!
//! `SUMI_CRASH_TEST=1` marks the open design changed and panics, to try all this.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sumi_i18n::{t, tf};
use sumi_report::{log, report};

use super::{config_dir, App};

const PROGRAM: &str = "sumi-designer";
const VERSION: &str = env!("SUMI_BUILD_VERSION");

/// The report window (`FErrorReport`)
#[derive(Default)]
pub struct ReportWin {
    report: String,
    /// The error's text ("" for a report without one), the issue's title
    error: String,
    description: String,
    saved: usize,
    /// After a panic: closing the window closes the program
    crash: bool,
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

/// The Gambas program's config.json (`LogLevel`, `IssuesUrl` are there)
fn config() -> Value {
    config_dir()
        .and_then(|c| std::fs::read_to_string(c.join("config.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null)
}

fn issues_url() -> String {
    config()["IssuesUrl"].as_str().unwrap_or("").trim().to_string()
}

/// At start: the log and the panic hook (`AppLog.Start`, `Application_Error`)
pub fn start() {
    let level = config()["LogLevel"].as_str().unwrap_or("info").to_string();
    log::start(
        &root().join("logs"),
        "sumi-designer-rs-",
        &level,
        &format!("{PROGRAM} {VERSION} (Rust) - {}", log::system_name()),
    );
    report::install_panic_hook(PROGRAM, VERSION, &reports_dir());
}

impl App {
    /// What the report says the program was doing
    fn context_lines(&self) -> Vec<String> {
        let mut v = vec![format!("Active tool: {}", self.tool.label())];
        if let Some(d) = &self.doc {
            let name = d.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "-".into());
            let model = d.project.models.get(d.model).map(|m| m.name.as_str()).unwrap_or("-");
            v.push(format!(
                "Design: {name}, Model {model}, {} entities, {} selected, {} Models{}",
                d.entities().len(),
                self.selection.len(),
                d.project.models.len(),
                if d.dirty { ", unsaved changes" } else { "" }
            ));
        }
        v.push(format!("View: {:?}", self.view));
        v
    }

    /// A copy of the open design in the recovery folder, if it has work to lose (`SaveRecovery`): unsaved changes,
    /// or new and not empty. The files written.
    fn save_recovery(&self) -> Vec<PathBuf> {
        let Some(d) = &self.doc else { return vec![] };
        let on_disk = d.path.as_ref().is_some_and(|p| p.exists());
        if !d.dirty && (on_disk || d.entities().is_empty()) {
            return vec![];
        }
        let dir = recovery_dir();
        let _ = std::fs::create_dir_all(&dir);
        let stem = d.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "new".into());
        let f = dir.join(format!("{stem}-{}.{}", report::stamp(), sumi_file::FILE_EXTENSION));
        match sumi_file::save(&f, &d.project) {
            Ok(()) => {
                log::info(&format!("Recovery copy of {} saved to {}", stem, f.display()), "errors::save_recovery");
                vec![f]
            }
            Err(e) => {
                log::error(&format!("Could not save a recovery copy of {stem}: {e}"), "errors::save_recovery");
                vec![]
            }
        }
    }

    /// A frame panicked (`ErrorReport.Handle`): what can be saved is, and the report is shown.
    pub(super) fn crashed(&mut self, c: report::Crash) {
        if self.report_win.as_ref().is_some_and(|w| w.crash) {
            return;
        }
        // the design may be half changed: saved as it is, it can still be opened (and it's a copy)
        let saved = report::guard(|| self.save_recovery()).unwrap_or_default();
        let ctx = report::guard(|| self.context_lines()).unwrap_or_default();
        let text = report::build(PROGRAM, VERSION, Some(&c), &ctx, saved.len());
        if let Some(f) = report::save(&reports_dir(), &text) {
            log::info(&format!("Error report saved to {}", f.display()), "errors::crashed");
        }
        self.report_win = Some(ReportWin { report: text, error: c.message, saved: saved.len(), crash: true, ..Default::default() });
    }

    /// "Report a problem" (`ShowManual`)
    pub(super) fn manual_report(&mut self) {
        let text = report::build(PROGRAM, VERSION, None, &self.context_lines(), 0);
        self.report_win = Some(ReportWin { report: text, ..Default::default() });
    }

    /// After a panic only this window is drawn.
    pub(super) fn crash_mode(&self) -> bool {
        self.report_win.as_ref().is_some_and(|w| w.crash)
    }

    /// The report window (`FErrorReport`): a window over the program, or after a panic the whole of it (`ui`).
    pub(super) fn report_window(&mut self, ctx: &egui::Context) {
        if !self.crash_mode() {
            self.report_ui(ctx, None);
        }
    }

    /// After a panic: the report fills the program
    pub(super) fn crash_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.report_ui(&ctx, Some(ui));
    }

    fn report_ui(&mut self, ctx: &egui::Context, whole: Option<&mut egui::Ui>) {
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
        let title = if crash { t("sumi-designer - Unexpected error") } else { t("Report a problem") };
        let body = |ui: &mut egui::Ui, w: &mut ReportWin, close: &mut bool| {
            ui.set_max_width(640.0);
            if crash {
                ui.label(t("sumi-designer found an unexpected error and has to close."));
                if w.saved > 0 {
                    ui.label(tf("{0} open design(s) were saved and will be offered the next time you start sumi-designer.", &[&w.saved]));
                }
                ui.label(t("Please report it: the report below tells us what failed."));
            } else {
                ui.label(t("Describe the problem below. The report adds the program version, your system and the recent log."));
            }
            ui.add_space(4.0);
            ui.label(t("What I was doing"));
            ui.add(egui::TextEdit::multiline(&mut w.description).desired_rows(3).desired_width(f32::INFINITY));
            ui.label(t("Report"));
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                let mut shown = w.report.as_str();
                ui.add(egui::TextEdit::multiline(&mut shown).code_editor().desired_width(f32::INFINITY));
            });
            ui.horizontal(|ui| {
                if !issues.is_empty() && ui.button(t("Open an issue")).clicked() {
                    let text = full(w);
                    let title = if !w.error.is_empty() {
                        w.error.clone()
                    } else {
                        let d = w.description.trim().chars().take(80).collect::<String>();
                        if d.is_empty() { t("Problem report").to_string() } else { d }
                    };
                    // the whole report in the clipboard too, in case it doesn't fit in the address
                    ui.ctx().copy_text(text.clone());
                    let url = report::issue_url(&issues, &title, &text, t("The full report is in the clipboard: paste it here."));
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    w.note = t("Opening the issue page; the report is in the clipboard too").to_string();
                }
                if ui.button(t("Copy")).clicked() {
                    ui.ctx().copy_text(full(w));
                    w.note = t("Copied").to_string();
                }
                if ui.button(t("Save...")).clicked() {
                    let name = format!("sumi-designer-report-{}.txt", report::stamp());
                    let mut dlg = rfd::FileDialog::new().set_title(t("Save report")).add_filter(t("Text files"), &["txt"]).set_file_name(&name);
                    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
                        dlg = dlg.set_directory(Path::new(&home));
                    }
                    if let Some(p) = dlg.save_file() {
                        w.note = match std::fs::write(&p, full(w)) {
                            Ok(()) => tf("Saved {0}", &[&p.display()]),
                            Err(e) => format!("{}\n{e}", t("Could not save the report")),
                        };
                    }
                }
                let label = if crash { t("Close sumi-designer") } else { t("Close") };
                if ui.button(label).clicked() {
                    *close = true;
                }
            });
            if !w.note.is_empty() {
                ui.weak(&w.note);
            }
        };
        if let Some(ui) = whole {
            // nothing else is drawn: the report fills the program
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
                log::info("sumi-designer closed after an error", "errors::report_window");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// At start: a design saved by the last crash is offered (`OfferRecovery`): Open the last one, Discard them,
    /// or Later (they wait).
    pub(super) fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some(files) = self.recovered.clone() else { return };
        if files.is_empty() {
            self.recovered = None;
            return;
        }
        let mut answer = 0;
        egui::Modal::new(egui::Id::unique("recovery")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(tf("sumi-designer closed unexpectedly last time. {0} design(s) were saved before closing. Open the last one now?", &[&files.len()]));
            ui.horizontal(|ui| {
                if ui.button(t("Open it")).clicked() {
                    answer = 1;
                }
                if ui.button(t("Discard")).clicked() {
                    answer = 2;
                }
                if ui.button(t("Later")).clicked() {
                    answer = 3;
                }
            });
        });
        match answer {
            1 => {
                let last = files.last().unwrap().clone();
                log::info(&format!("Opening recovered design {}", last.display()), "errors::recovery_window");
                self.open(&last);
                if let Some(d) = &mut self.doc {
                    if d.path.as_deref() == Some(last.as_path()) {
                        // saved with "save as", not into the recovery folder
                        d.path = None;
                        d.dirty = true;
                        for f in &files {
                            let _ = std::fs::remove_file(f);
                        }
                    }
                }
                self.recovered = None;
            }
            2 => {
                for f in &files {
                    let _ = std::fs::remove_file(f);
                }
                log::info("Recovered designs discarded", "errors::recovery_window");
                self.recovered = None;
            }
            3 => self.recovered = None,
            _ => {}
        }
    }
}

/// `SUMI_CRASH_TEST=1`: once a design is open, marks it changed (so a recovery copy is due) and panics, once
pub(super) fn crash_test(doc: Option<&mut crate::doc::Doc>) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(d) = doc else { return };
    if std::env::var_os("SUMI_CRASH_TEST").is_some() && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        d.dirty = true;
        panic!("SUMI_CRASH_TEST: a test panic");
    }
}
