//! El registro (`AppLog`): líneas "hh:mm:ss NIVEL texto  [dónde]" a un archivo por día, a la salida de errores y a memoria.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Archivos de registro que se conservan (uno por día)
pub const KEEP_DAYS: usize = 7;
/// Líneas que se guardan en memoria para los informes
pub const RECENT_LINES: usize = 300;

// Los niveles del registro, de menor a mayor gravedad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warning,
    Error,
}

impl Level {
    /// Desde su nombre ("debug", "info", "warning", "error"); cualquier otro es Info.
    pub fn parse(s: &str) -> Level {
        match s.trim().to_lowercase().as_str() {
            "debug" => Level::Debug,
            "warning" => Level::Warning,
            "error" => Level::Error,
            _ => Level::Info,
        }
    }

    // La etiqueta de cinco caracteres que lleva cada línea.
    fn tag(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO ",
            Level::Warning => "WARN ",
            Level::Error => "ERROR",
        }
    }
}

// El estado global del registro: nivel, archivo del día, su ruta y las últimas líneas.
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
    // un panic mientras se registra no debe detener el registro
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Abre el archivo de hoy `<dir>/<prefix><aaaa-mm-dd>.log` (agregando) y borra los viejos. Una vez, al empezar;
/// `header` es la primera línea (programa, versión, sistema). Sin él (pruebas) no hay archivo, y sólo las
/// advertencias y errores van a la salida de errores.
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
    // los viejos: quedan los KEEP_DAYS más nuevos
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

/// "2026-11-30": sólo se limpian los archivos del prefijo propio (no los de otro programa que empiece igual)
fn is_date(s: &str) -> bool {
    s.len() == 10 && s.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })
}

// Cambia el nivel desde el que se escribe.
pub fn set_level(level: &str) {
    state().level = Level::parse(level);
}

// El nivel actual.
pub fn level() -> Level {
    state().level
}

// Atajos por nivel: `at` dice dónde ocurrió (módulo o función).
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

/// Una línea: "hh:mm:ss NIVEL texto  [dónde]"
pub fn write(level: Level, text: &str, at: &str) {
    let mut s = state();
    // debajo del nivel elegido no se escribe, salvo advertencias y errores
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

/// Las últimas `n` líneas
pub fn recent(n: usize) -> Vec<String> {
    let s = state();
    s.recent.iter().skip(s.recent.len().saturating_sub(n)).cloned().collect()
}

/// El archivo de hoy, una vez iniciado
pub fn path() -> Option<PathBuf> {
    state().path.clone()
}

/// El sistema operativo, para los informes ("Ubuntu 26.04 LTS", "windows x86_64")
pub fn system_name() -> String {
    if let Ok(s) = std::fs::read_to_string("/etc/os-release") {
        if let Some(l) = s.lines().find(|l| l.starts_with("PRETTY_NAME=")) {
            return l["PRETTY_NAME=".len()..].replace('"', "");
        }
    }
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}
