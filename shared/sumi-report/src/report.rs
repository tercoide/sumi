//! Error reports (`ErrorReport`): the panic hook, the report in Markdown (it reads well on GitHub), its file, the
//! issue's address and the recovery folder.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::log;

/// What fits of the report in an issue's address
pub const MAX_URL_REPORT: usize = 5000;

/// A panic: its message, where, and the backtrace
#[derive(Debug, Clone, Default)]
pub struct Crash {
    pub message: String,
    pub location: String,
    pub backtrace: Vec<String>,
}

static LAST: Mutex<Option<Crash>> = Mutex::new(None);
static HOOK: Mutex<Option<HookInfo>> = Mutex::new(None);

struct HookInfo {
    program: String,
    version: String,
    reports: PathBuf,
}

thread_local! {
    static GUARDED: Cell<u32> = const { Cell::new(0) };
}

/// Installs the panic hook: every panic is logged with its backtrace and kept for [`take_panic`]. One outside
/// [`guard`] (the program can't save anything then) also writes its report to `reports` by itself.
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

/// Runs `f` catching its panic (the program then saves what it can and shows the report): the panic, as the hook
/// kept it, or None if it ran through.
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

/// The last panic the hook saw (taken)
pub fn take_panic() -> Option<Crash> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The frames that say something: from the code that panicked (not the panic machinery) up to the program's
/// guard, at most 40 lines.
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
    // from the guard on it is the window system's loop, the same for every error
    let end = lines[start..].iter().position(|l| l.contains("sumi_report::report::guard")).map_or(lines.len(), |k| start + k);
    lines[start..end].iter().take(40).map(|l| l.trim().to_string()).collect()
}

/// The report. `context`: what the program was doing (the tool, the design), one "- " line each; `saved`: the
/// recovery copies written.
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

/// Saves the report as `<dir>/report-<yyyymmdd-hhmmss>.txt`: the file, if it could.
pub fn save(dir: &Path, text: &str) -> Option<PathBuf> {
    let _ = std::fs::create_dir_all(dir);
    let f = dir.join(format!("report-{}.txt", stamp()));
    std::fs::write(&f, text).ok().map(|_| f)
}

/// "20261130-153012", for file names
pub fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// The address of a new issue with the title and the report ("" without an issues page). A report too long for
/// an address is cut, saying the whole one is in the clipboard (the program puts it there).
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

/// A text for an address: UTF-8, %XX but for the unreserved characters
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

/// The recovered designs waiting in `dir` with that extension, oldest first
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
