//! The log (`AppLog`): "hh:mm:ss LEVEL text  [where]" lines to a file per day, stderr and memory.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Log files kept (one per day)
pub const KEEP_DAYS: usize = 7;
/// Lines kept in memory for the reports
pub const RECENT_LINES: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warning,
    Error,
}

impl Level {
    /// From its name ("debug", "info", "warning", "error"); anything else is Info.
    pub fn parse(s: &str) -> Level {
        match s.trim().to_lowercase().as_str() {
            "debug" => Level::Debug,
            "warning" => Level::Warning,
            "error" => Level::Error,
            _ => Level::Info,
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO ",
            Level::Warning => "WARN ",
            Level::Error => "ERROR",
        }
    }
}

struct State {
    level: Level,
    file: Option<File>,
    path: Option<PathBuf>,
    started: bool,
    recent: VecDeque<String>,
}

static STATE: Mutex<State> =
    Mutex::new(State { level: Level::Info, file: None, path: None, started: false, recent: VecDeque::new() });

fn state() -> std::sync::MutexGuard<'static, State> {
    // a panic while logging must not stop the log
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens today's file `<dir>/<prefix><yyyy-mm-dd>.log` (appending) and deletes the old ones. Once, at start;
/// `header` is the first line (program, version, system). Without it (tests) there is no file, and only warnings
/// and errors go to stderr.
pub fn start(dir: &Path, prefix: &str, level: &str, header: &str) {
    {
        let mut s = state();
        s.level = Level::parse(level);
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join(format!("{prefix}{}.log", chrono::Local::now().format("%Y-%m-%d")));
        s.file = OpenOptions::new().create(true).append(true).open(&path).ok();
        s.path = Some(path);
        s.started = true;
    }
    // the old ones: the newest KEEP_DAYS stay
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut old: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.starts_with(prefix) && n.ends_with(".log") && is_date(&n[prefix.len()..n.len() - 4])
                })
            })
            .collect();
        old.sort();
        old.reverse();
        for p in old.into_iter().skip(KEEP_DAYS) {
            let _ = std::fs::remove_file(p);
        }
    }
    info(header, "log::start");
}

/// "2026-11-30": only the prefix's own files are cleaned (not another program's that starts the same)
fn is_date(s: &str) -> bool {
    s.len() == 10 && s.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })
}

pub fn set_level(level: &str) {
    state().level = Level::parse(level);
}

pub fn level() -> Level {
    state().level
}

pub fn debug(text: &str, at: &str) {
    write(Level::Debug, text, at);
}

pub fn info(text: &str, at: &str) {
    write(Level::Info, text, at);
}

pub fn warning(text: &str, at: &str) {
    write(Level::Warning, text, at);
}

pub fn error(text: &str, at: &str) {
    write(Level::Error, text, at);
}

/// One line: "hh:mm:ss LEVEL text  [where]"
pub fn write(level: Level, text: &str, at: &str) {
    let mut s = state();
    if level < s.level && level < Level::Warning {
        return;
    }
    let mut line = format!("{} {} {}", chrono::Local::now().format("%H:%M:%S"), level.tag(), text);
    if !at.is_empty() {
        line.push_str(&format!("  [{at}]"));
    }
    s.recent.push_back(line.clone());
    while s.recent.len() > RECENT_LINES {
        s.recent.pop_front();
    }
    if let Some(f) = &mut s.file {
        let _ = writeln!(f, "{line}");
        let _ = f.flush();
    }
    if s.started || level >= Level::Warning {
        eprintln!("{line}");
    }
}

/// The last `n` lines
pub fn recent(n: usize) -> Vec<String> {
    let s = state();
    s.recent.iter().skip(s.recent.len().saturating_sub(n)).cloned().collect()
}

/// Today's file, once started
pub fn path() -> Option<PathBuf> {
    state().path.clone()
}

/// The operating system, for the reports ("Ubuntu 26.04 LTS", "windows x86_64")
pub fn system_name() -> String {
    if let Ok(s) = std::fs::read_to_string("/etc/os-release") {
        if let Some(l) = s.lines().find(|l| l.starts_with("PRETTY_NAME=")) {
            return l["PRETTY_NAME=".len()..].replace('"', "");
        }
    }
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}
