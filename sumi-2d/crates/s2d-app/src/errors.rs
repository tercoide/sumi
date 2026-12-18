//! El registro y los errores inesperados, como los tiene GambasCAD (`AppLog`, `ErrorReport`, `FErrorReport`), sobre el
//! `sumi-report` de la suite:
//! - el registro en la carpeta `logs` de la carpeta de configuración de sumi-2d (un archivo por día, los últimos 7),
//!   desde el nivel del `LogLevel` de config.json (Configuración › Pantalla › Nivel de registro);
//! - un panic en un cuadro se atrapa: el dibujo, si tiene cambios sin guardar, se copia a la carpeta `recovery` como
//!   hace el autoguardado (así el próximo inicio lo ofrece), el informe se escribe en `reports` y se muestra (copiar,
//!   guardar, o una incidencia nueva en el `IssuesUrl` de config.json), y cerrar esa ventana cierra sumi-2d;
//! - Ayuda › Informar un problema muestra la misma ventana sin un error (`ShowManual`).
//!
//! `SUMI_CRASH_TEST=1` marca el dibujo abierto como cambiado y hace un panic, para probar todo esto.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sumi_report::{log, report};

use crate::app::App;
use crate::i18n::{tf, tr};

pub const PROGRAM: &str = "sumi-2d";
pub const VERSION: &str = env!("SUMI_BUILD_VERSION");

/// La ventana del informe (`FErrorReport`)
#[derive(Default)]
pub struct ReportWin {
    report: String,
    /// El texto del error ("" para un informe sin él): el título de la incidencia
    error: String,
    /// Lo que el usuario estaba haciendo (`txtDescription`)
    description: String,
    saved: usize,
    /// Tras un panic: cerrar la ventana cierra sumi-2d
    pub crash: bool,
    note: String,
}

// La carpeta de trabajo de los registros e informes: la de configuración, o una temporal si no hay.
fn root() -> PathBuf {
    crate::settings::config_dir().unwrap_or_else(|| std::env::temp_dir().join(PROGRAM))
}

fn reports_dir() -> PathBuf {
    root().join("reports")
}

/// Dónde se abre una incidencia nueva (el `IssuesUrl` de config.json); sin él no existe ese botón.
fn issues_url() -> String {
    crate::settings::config_dir()
        .and_then(|c| std::fs::read_to_string(c.join("config.json")).ok())
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["IssuesUrl"].as_str().map(|s| s.trim().to_string()))
        .unwrap_or_default()
}

/// Al comenzar: el registro y el gancho de panic (`AppLog.Start`, `Application_Error`)
pub fn start(level: &str) {
    log::start(&root().join("logs"), "sumi-2d-", level, &format!("{PROGRAM} {VERSION} - {}", log::system_name()));
    report::install_panic_hook(PROGRAM, VERSION, &reports_dir());
}

/// El informe con lo que escribió el usuario (`FullReport`)
fn full(w: &ReportWin) -> String {
    if w.description.trim().is_empty() {
        w.report.clone()
    } else {
        format!("### What I was doing\n{}\n\n{}", w.description.trim(), w.report)
    }
}

/// El título de la incidencia: el error, si no el comienzo de lo que escribió el usuario (`btnGitHub_Click`)
fn issue_title(w: &ReportWin) -> String {
    if !w.error.is_empty() {
        return w.error.clone();
    }
    let d: String = w.description.trim().chars().take(80).collect();
    if d.is_empty() { tr("Problem report") } else { d }
}

impl App {
    /// Un panic en un cuadro (`ErrorReport.Handle`): se guarda lo que se pueda, y se muestra el informe.
    pub(crate) fn crashed(&mut self, c: report::Crash) {
        if self.report_win.as_ref().is_some_and(|w| w.crash) {
            return;
        }
        // el dibujo puede estar a medio cambiar: guardado tal cual, aún se puede abrir (y es una copia)
        let saved = report::guard(|| self.save_recovery()).unwrap_or(false);
        let ctx = report::guard(|| self.report_context()).unwrap_or_default();
        let text = report::build(PROGRAM, VERSION, Some(&c), &ctx, saved as usize);
        if let Some(f) = report::save(&reports_dir(), &text) {
            log::info(&format!("Error report saved to {}", f.display()), "errors::crashed");
        }
        self.report_win = Some(ReportWin { report: text, error: c.message, saved: saved as usize, crash: true, ..Default::default() });
    }

    /// Ayuda › Informar un problema (`ShowManual`)
    pub(crate) fn manual_report(&mut self) {
        let text = report::build(PROGRAM, VERSION, None, &self.report_context(), 0);
        self.report_win = Some(ReportWin { report: text, ..Default::default() });
    }

    /// Tras un panic sólo se dibuja el informe.
    pub(crate) fn crash_mode(&self) -> bool {
        self.report_win.as_ref().is_some_and(|w| w.crash)
    }

    /// La ventana del informe sobre el programa (`FErrorReport`); tras un panic, entera (`whole`).
    pub(crate) fn report_window(&mut self, ctx: &egui::Context, whole: Option<&mut egui::Ui>) {
        let Some(w) = &mut self.report_win else { return };
        let crash = w.crash;
        let issues = issues_url();
        let mut close = false;
        let mut open = true;
        let title = if crash { tr("sumi-2d - Unexpected error") } else { tr("sumi-2d - Report a problem") };
        let body = |ui: &mut egui::Ui, w: &mut ReportWin, close: &mut bool| {
            ui.set_max_width(680.0);
            if crash {
                ui.label(tr("sumi-2d found an unexpected error and has to close."));
                if w.saved > 0 {
                    ui.label(tf("{0} open drawing(s) were saved and will be offered the next time you start sumi-2d.", &[&w.saved]));
                }
                ui.label(tr("Please report it: the report below tells us what failed."));
            } else {
                ui.label(tr("Describe the problem below. The report adds the program version, your system and the recent log."));
            }
            ui.add_space(4.0);
            ui.label(tr("What were you doing? (optional, it helps a lot)"));
            ui.add(egui::TextEdit::multiline(&mut w.description).desired_rows(3).desired_width(f32::INFINITY));
            ui.label(tr("Report (this is what will be sent, nothing is sent without you)"));
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                let mut shown = w.report.as_str();
                ui.add(egui::TextEdit::multiline(&mut shown).code_editor().desired_width(f32::INFINITY));
            });
            ui.horizontal(|ui| {
                if !issues.is_empty() && ui.button(tr("Report on GitHub…")).clicked() {
                    // el informe entero también en el portapapeles, por si no cabe en la dirección
                    let text = full(w);
                    ui.ctx().copy_text(text.clone());
                    let url = report::issue_url(&issues, &issue_title(w), &text, &tr("The full report is in the clipboard: paste it here."));
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    w.note = tr("Opening the issue page; the report is in the clipboard too");
                }
                if ui.button(tr("Copy report")).clicked() {
                    ui.ctx().copy_text(full(w));
                    w.note = tr("Copied");
                }
                if ui.button(tr("Save report…")).clicked() {
                    let name = format!("sumi-2d-report-{}.txt", report::stamp());
                    let mut dlg = rfd::FileDialog::new().set_title(tr("Save report")).add_filter(tr("Text files"), &["txt"]).set_file_name(&name);
                    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
                        dlg = dlg.set_directory(Path::new(&home));
                    }
                    if let Some(p) = dlg.save_file() {
                        w.note = match std::fs::write(&p, full(w)) {
                            Ok(()) => tf("Saved {0}", &[&p.display()]),
                            Err(e) => format!("{}\n{e}", tr("Could not save the report")),
                        };
                    }
                }
                let label = if crash { tr("Close sumi-2d") } else { tr("Close") };
                if ui.button(label).clicked() {
                    *close = true;
                }
            });
            if !w.note.is_empty() {
                ui.weak(&w.note);
            }
        };
        if let Some(ui) = whole {
            // no se dibuja nada más: el informe llena el programa
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading(&title);
                    ui.separator();
                    body(ui, w, &mut close);
                });
            });
            if ctx.input(|i| i.viewport().close_requested()) {
                close = true;
            }
        } else {
            egui::Window::new(&title).open(&mut open).collapsible(false).default_width(680.0).show(ctx, |ui| body(ui, w, &mut close));
        }
        if close || !open {
            self.report_win = None;
            if crash {
                log::info("sumi-2d closed after an error", "errors::report_window");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

/// `SUMI_CRASH_TEST=1`: una vez abierto un dibujo, lo marca cambiado (así corresponde una copia de recuperación) y hace un panic, una sola vez.
pub fn crash_test(doc: Option<&mut crate::doc::Doc>) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(d) = doc else { return };
    if std::env::var_os("SUMI_CRASH_TEST").is_some() && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        d.saved = false;
        panic!("SUMI_CRASH_TEST: a test panic");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_report_and_title() {
        let mut w = ReportWin { report: "### Context\n- x".into(), ..Default::default() };
        assert_eq!(full(&w), w.report);
        assert_eq!(issue_title(&w), "Problem report");
        w.description = "  drawing a hatch\n".into();
        assert_eq!(full(&w), "### What I was doing\ndrawing a hatch\n\n### Context\n- x");
        assert_eq!(issue_title(&w), "drawing a hatch");
        w.error = "index out of bounds".into();
        assert_eq!(issue_title(&w), "index out of bounds");
    }
}
