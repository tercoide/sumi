//! Informes de error (`ErrorReport`): el gancho de panic, el informe en Markdown (se lee bien en GitHub), su archivo, la
//! dirección de la incidencia y la carpeta de recuperación.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::log;

/// Lo que cabe del informe en la dirección de una incidencia
pub const MAX_URL_REPORT: usize = 5000;

/// Un panic: su mensaje, dónde, y la traza
#[derive(Debug, Clone, Default)]
pub struct Crash {
    pub message: String,
    pub location: String,
    pub backtrace: Vec<String>,
}

// El último panic visto por el gancho, y los datos del programa que el gancho necesita para escribir un informe.
static LAST: Mutex<Option<Crash>> = Mutex::new(None);
static HOOK: Mutex<Option<HookInfo>> = Mutex::new(None);

struct HookInfo {
    program: String,
    version: String,
    reports: PathBuf,
}

// Cuántas guardas hay activas en este hilo: dentro de una, el programa mismo guarda lo que pueda.
thread_local! {
    static GUARDED: Cell<u32> = const { Cell::new(0) };
}

/// Instala el gancho de panic: todo panic se registra con su traza y se guarda para [`take_panic`]. Uno fuera de
/// [`guard`] (el programa no puede guardar nada entonces) también escribe su informe en `reports` por sí mismo.
pub fn install_panic_hook(program: &str, version: &str, reports: &Path) {
    *HOOK.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(HookInfo { program: program.into(), version: version.into(), reports: reports.into() });
    std::panic::set_hook(Box::new(|info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into());
        let location = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let backtrace = trim_backtrace(&std::backtrace::Backtrace::force_capture().to_string());
        log::error(&message, &location);
        if !backtrace.is_empty() {
            log::error(&format!("Backtrace: {}", backtrace.join(" < ")), &location);
        }
        let crash = Crash { message, location, backtrace };
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(crash.clone());
        if GUARDED.with(|g| g.get()) == 0 {
            if let Some(h) = &*HOOK.lock().unwrap_or_else(|e| e.into_inner()) {
                let text = build(&h.program, &h.version, Some(&crash), &[], 0);
                if let Some(f) = save(&h.reports, &text) {
                    log::info(&format!("Error report saved to {}", f.display()), "report::hook");
                }
            }
        }
    }));
}

/// Ejecuta `f` atrapando su panic (el programa guarda entonces lo que puede y muestra el informe): el panic, como lo
/// guardó el gancho, o None si terminó sin él.
pub fn guard<R>(f: impl FnOnce() -> R) -> Result<R, Crash> {
    GUARDED.with(|g| g.set(g.get() + 1));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    GUARDED.with(|g| g.set(g.get() - 1));
    r.map_err(|payload| {
        take_panic().unwrap_or_else(|| Crash {
            message: payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into()),
            ..Default::default()
        })
    })
}

/// El último panic que vio el gancho (se toma)
pub fn take_panic() -> Option<Crash> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Los cuadros que dicen algo: desde el código que hizo el panic (no la maquinaria del panic) hasta la guarda del
/// programa, a lo sumo 40 líneas.
fn trim_backtrace(bt: &str) -> Vec<String> {
    let lines: Vec<&str> = bt.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    let start = lines
        .iter()
        .position(|l| {
            let l = l.trim();
            l.contains(": ")
                && !["std::", "core::", "rust_begin_unwind", "__rustc", "sumi_report::"].iter().any(|k| l.contains(k))
                && !l.starts_with("at ")
        })
        .unwrap_or(0);
    // desde la guarda en adelante es el bucle del sistema de ventanas, igual para todo error
    let end = lines[start..].iter().position(|l| l.contains("sumi_report::report::guard")).map_or(lines.len(), |k| start + k);
    lines[start..end].iter().take(40).map(|l| l.trim().to_string()).collect()
}

/// El informe. `context`: lo que hacía el programa (la herramienta, el diseño), una línea "- " cada una; `saved`: las
/// copias de recuperación escritas.
pub fn build(program: &str, version: &str, crash: Option<&Crash>, context: &[String], saved: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    if let Some(c) = crash {
        out.push("### Error".into());
        out.push(format!("`{}` at `{}`", c.message, c.location));
        out.push(String::new());
        if !c.backtrace.is_empty() {
            out.push("### Backtrace".into());
            out.push("```".into());
            out.extend(c.backtrace.iter().cloned());
            out.push("```".into());
            out.push(String::new());
        }
    }
    out.push("### Context".into());
    out.extend(context.iter().map(|l| format!("- {l}")));
    if saved > 0 {
        out.push(format!("- Recovery copies: {saved}"));
    }
    out.push(String::new());
    out.push("### System".into());
    out.push(format!("- {program} {version} (Rust)"));
    out.push(format!("- {} ({})", log::system_name(), std::env::consts::ARCH));
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    if cfg!(target_os = "linux") {
        out.push(format!("- Desktop: {}, {}", env("XDG_CURRENT_DESKTOP"), env("XDG_SESSION_TYPE")));
    }
    out.push(String::new());
    out.push("### Recent log".into());
    out.push("```".into());
    out.extend(log::recent(80));
    out.push("```".into());
    out.join("\n")
}

/// Guarda el informe como `<dir>/report-<aaaammdd-hhmmss>.txt`: el archivo, si se pudo.
pub fn save(dir: &Path, text: &str) -> Option<PathBuf> {
    let _ = std::fs::create_dir_all(dir);
    let f = dir.join(format!("report-{}.txt", stamp()));
    std::fs::write(&f, text).ok().map(|_| f)
}

/// "20261130-153012", para nombres de archivo
pub fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// La dirección de una incidencia nueva con el título y el informe ("" sin página de incidencias). Un informe
/// demasiado largo para una dirección se corta, diciendo que el entero está en el portapapeles (el programa lo pone allí).
pub fn issue_url(issues: &str, title: &str, report: &str, clipboard_note: &str) -> String {
    let issues = issues.trim();
    if issues.is_empty() {
        return String::new();
    }
    let mut body = report.to_string();
    if body.len() > MAX_URL_REPORT {
        let mut cut = MAX_URL_REPORT;
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        body = format!("{}\n...\n({clipboard_note})", &body[..cut]);
    }
    let sep = if issues.contains('?') { '&' } else { '?' };
    format!("{issues}{sep}title={}&body={}", url_encode(title), url_encode(&body))
}

/// Un texto para una dirección: UTF-8, %XX salvo los caracteres no reservados
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Los diseños recuperados que esperan en `dir` con esa extensión, el más viejo primero
pub fn recovered_files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == ext)).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encoding_and_the_issue_address() {
        assert_eq!(url_encode("a b/ñ"), "a%20b%2F%C3%B1");
        assert_eq!(issue_url("", "t", "r", "n"), "");
        assert_eq!(issue_url("https://example.org/issues/new", "Fallo", "x", "n"), "https://example.org/issues/new?title=Fallo&body=x");
        assert!(issue_url("https://e.org/new?labels=bug", "t", "r", "n").starts_with("https://e.org/new?labels=bug&title=t"));
        let long = "é".repeat(MAX_URL_REPORT);
        assert!(issue_url("https://e.org/new", "t", &long, "in the clipboard").ends_with(&url_encode("\n...\n(in the clipboard)")));
    }

    #[test]
    fn a_guarded_panic_comes_back_with_its_report() {
        install_panic_hook("test", "0", &std::env::temp_dir().join("sumi-report-test"));
        log::warning("before", "test");
        let r: Result<(), Crash> = guard(|| panic!("boom {}", 7));
        let c = r.unwrap_err();
        assert_eq!(c.message, "boom 7");
        assert!(c.location.contains("report.rs"));
        let text = build("sumi-test", "0.1", Some(&c), &["Active tool: Wall".into()], 1);
        for s in ["### Error", "`boom 7` at", "- Active tool: Wall", "- Recovery copies: 1", "### Recent log", "before"] {
            assert!(text.contains(s), "{s} missing in\n{text}");
        }
        assert_eq!(guard(|| 3).unwrap(), 3);
        let _ = std::panic::take_hook();
    }

    #[test]
    fn levels() {
        assert_eq!(log::Level::parse(" Debug "), log::Level::Debug);
        assert_eq!(log::Level::parse("nonsense"), log::Level::Info);
        assert!(log::Level::Warning > log::Level::Info);
    }
}
