//! Los íconos propios del escritorio para las acciones comunes (nuevo, abrir, guardar, deshacer...), buscados como dice
//! la especificación de temas de íconos de freedesktop: el tema del usuario (el ajuste de GNOME o KDE, o
//! SUMI_ICON_THEME), los temas que hereda, luego hicolor. Donde no hay ninguno (Windows, macOS, o un tema sin ese ícono)
//! se usa el ícono incluido.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// El nombre de freedesktop de un ícono incluido que tiene uno estándar.
pub fn standard_name(path: &str) -> Option<&'static str> {
    Some(match path {
        "actions/document-new.svg" => "document-new",
        "actions/document-open.svg" => "document-open",
        "actions/document-save.svg" => "document-save",
        "actions/document-save-as.svg" => "document-save-as",
        "actions/document-export.svg" => "document-export",
        "actions/configure.svg" => "preferences-system",
        "actions/zoom-fit-drawing.svg" => "zoom-fit-best",
        "actions/edit-undo.svg" => "edit-undo",
        "actions/edit-redo.svg" => "edit-redo",
        "actions/help-about.svg" => "help-about",
        "actions/list-add.svg" => "list-add",
        "actions/mail-attachment.svg" => "mail-attachment",
        "ui/padlock-closed.svg" => "changes-prevent",
        "ui/padlock-open.svg" => "changes-allow",
        _ => return None,
    })
}

/// Un ícono encontrado: su archivo y contenido.
#[derive(Clone)]
pub struct Found {
    pub file: PathBuf,
    pub bytes: std::sync::Arc<[u8]>,
}

/// El archivo de ícono para `name` (de tamaño cercano a `size` píxeles), una vez por nombre.
pub fn lookup(name: &str, size: u32) -> Option<Found> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Found>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(f) = cache.lock().ok()?.get(name) {
        return f.clone();
    }
    let found = find(name, size).and_then(|file| {
        let bytes = std::fs::read(&file).ok()?;
        Some(Found { file, bytes: bytes.into() })
    });
    cache.lock().ok()?.insert(name.to_string(), found.clone());
    found
}

/// Las carpetas donde hay temas: ~/.icons, luego los íconos de cada carpeta de datos XDG, luego /usr/share/pixmaps.
fn bases() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(h) = &home {
        v.push(h.join(".icons"));
    }
    match std::env::var_os("XDG_DATA_HOME") {
        Some(d) => v.push(PathBuf::from(d).join("icons")),
        None => {
            if let Some(h) = &home {
                v.push(h.join(".local/share/icons"));
            }
        }
    }
    let dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
    v.extend(dirs.split(':').map(|d| Path::new(d).join("icons")));
    v.retain(|p| p.is_dir());
    v
}

/// El tema de íconos del usuario.
fn user_theme() -> Option<String> {
    if let Ok(t) = std::env::var("SUMI_ICON_THEME") {
        return Some(t);
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let kde = || {
        let s = std::fs::read_to_string(home.join(".config/kdeglobals")).ok()?;
        ini_value(&s, "Icons", "Theme")
    };
    let gtk = || {
        let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "icon-theme"]).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
        if out.status.success() && !s.is_empty() {
            return Some(s);
        }
        let s = std::fs::read_to_string(home.join(".config/gtk-3.0/settings.ini")).ok()?;
        ini_value(&s, "Settings", "gtk-icon-theme-name")
    };
    if desktop.contains("kde") {
        kde().or_else(gtk)
    } else {
        gtk().or_else(kde)
    }
}

// Un valor de un archivo .ini / .theme dentro de su sección.
fn ini_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == format!("[{section}]");
        } else if inside {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// Las carpetas de un tema como las da su index.theme.
struct Theme {
    dirs: Vec<Dir>,
    inherits: Vec<String>,
}

struct Dir {
    path: String,
    size: u32,
    scale: u32,
    min: u32,
    max: u32,
    threshold: u32,
    kind: String,
}

impl Dir {
    /// Qué tan lejos están sus íconos de `size` (la DirectorySizeDistance de la especificación).
    fn distance(&self, size: u32) -> u32 {
        let (s, sc) = (size, 1);
        match self.kind.as_str() {
            "Fixed" => (self.size * self.scale).abs_diff(s * sc),
            "Scalable" => {
                if s * sc < self.min * self.scale {
                    self.min * self.scale - s * sc
                } else if s * sc > self.max * self.scale {
                    s * sc - self.max * self.scale
                } else {
                    0
                }
            }
            _ => {
                let lo = (self.size.saturating_sub(self.threshold)) * self.scale;
                let hi = (self.size + self.threshold) * self.scale;
                if s * sc < lo {
                    lo - s * sc
                } else if s * sc > hi {
                    s * sc - hi
                } else {
                    0
                }
            }
        }
    }
}

// Lee el index.theme de un tema desde las carpetas base.
fn read_theme(bases: &[PathBuf], name: &str) -> Option<Theme> {
    let text = bases.iter().find_map(|b| std::fs::read_to_string(b.join(name).join("index.theme")).ok())?;
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut cur = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            cur = s.to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            sections.entry(cur.clone()).or_default().insert(k.trim().into(), v.trim().into());
        }
    }
    let head = sections.get("Icon Theme")?;
    let list = |k: &str| head.get(k).map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_else(Vec::new);
    let mut names: Vec<String> = list("Directories");
    names.extend(list("ScaledDirectories"));
    let dirs = names
        .into_iter()
        .filter_map(|p| {
            let s = sections.get(&p)?;
            let num = |k: &str| s.get(k).and_then(|v| v.parse().ok());
            let size = num("Size")?;
            Some(Dir {
                size,
                scale: num("Scale").unwrap_or(1),
                min: num("MinSize").unwrap_or(size),
                max: num("MaxSize").unwrap_or(size),
                threshold: num("Threshold").unwrap_or(2),
                kind: s.get("Type").cloned().unwrap_or("Threshold".into()),
                path: p,
            })
        })
        .collect();
    Some(Theme { dirs, inherits: list("Inherits") })
}

// Busca un ícono por nombre: el tema del usuario y lo que hereda, a lo ancho, luego hicolor.
fn find(name: &str, size: u32) -> Option<PathBuf> {
    let bases = bases();
    if bases.is_empty() {
        return None;
    }
    // el tema del usuario y lo que hereda, a lo ancho primero, luego hicolor
    let mut queue: Vec<String> = user_theme().into_iter().collect();
    let mut i = 0;
    let mut seen = std::collections::HashSet::new();
    while i < queue.len() {
        let t = queue[i].clone();
        i += 1;
        if !seen.insert(t.clone()) {
            continue;
        }
        let Some(theme) = read_theme(&bases, &t) else { continue };
        if let Some(f) = in_theme(&bases, &t, &theme, name, size) {
            return Some(f);
        }
        queue.extend(theme.inherits);
    }
    for t in ["hicolor", "Adwaita"] {
        if !seen.contains(t) {
            if let Some(f) = read_theme(&bases, t).and_then(|th| in_theme(&bases, t, &th, name, size)) {
                return Some(f);
            }
        }
    }
    None
}

/// El tamaño más cercano del ícono (o su versión simbólica) en un tema.
fn in_theme(bases: &[PathBuf], theme: &str, th: &Theme, name: &str, size: u32) -> Option<PathBuf> {
    let symbolic = format!("{name}-symbolic");
    for n in [name, symbolic.as_str()] {
        let mut best: Option<(u32, PathBuf)> = None;
        for d in &th.dirs {
            for b in bases {
                for ext in ["svg", "png"] {
                    let f = b.join(theme).join(&d.path).join(format!("{n}.{ext}"));
                    if f.is_file() {
                        let dist = d.distance(size);
                        if best.as_ref().is_none_or(|(bd, _)| dist < *bd) {
                            best = Some((dist, f));
                        }
                    }
                }
            }
        }
        if let Some((_, f)) = best {
            return Some(f);
        }
    }
    None
}

/// Un ícono simbólico (un color, gris en el archivo) dibujado en `hex`, como los dibuja GTK en el color del texto.
pub fn recolor(svg: &str, hex: &str) -> String {
    let mut s = svg.to_string();
    for c in ["#808080", "gray", "#666666", "#666", "#2e3436", "#2E3436", "#222222", "#232323", "#474747", "#bebebe", "#BEBEBE", "currentColor"] {
        for (a, b) in [("fill=\"", "\""), ("stroke=\"", "\""), ("fill:", ";"), ("stroke:", ";"), ("fill:", "\""), ("stroke:", "\"")] {
            s = s.replace(&format!("{a}{c}{b}"), &format!("{a}{hex}{b}"));
        }
    }
    // lo que no tiene color propio es negro: el relleno de la raíz lo hace del color
    s.replacen("<svg ", &format!("<svg fill=\"{hex}\" "), 1)
}

pub fn is_symbolic(f: &Found) -> bool {
    f.file.file_stem().is_some_and(|n| n.to_string_lossy().ends_with("-symbolic")) && f.file.extension().is_some_and(|e| e == "svg")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_size_wins() {
        let d = |size, kind: &str| Dir { path: String::new(), size, scale: 1, min: 8, max: 512, threshold: 2, kind: kind.into() };
        assert_eq!(d(48, "Fixed").distance(48), 0);
        assert!(d(24, "Fixed").distance(48) > d(32, "Fixed").distance(48));
        assert_eq!(d(16, "Scalable").distance(48), 0);
    }

    #[test]
    fn a_symbolic_icon_takes_the_colour() {
        let s = recolor("<svg viewBox=\"0 0 16 16\"><path fill=\"#808080\" d=\"m0 0\"/><path d=\"m1 1\"/></svg>", "#ffffff");
        assert!(s.contains("fill=\"#ffffff\" d=\"m0 0\"") && s.starts_with("<svg fill=\"#ffffff\""));
    }

    #[test]
    fn ini_values_are_read_in_their_section() {
        let s = "[General]\nTheme=x\n[Icons]\nTheme=breeze-dark\n";
        assert_eq!(ini_value(s, "Icons", "Theme").as_deref(), Some("breeze-dark"));
        assert_eq!(ini_value(s, "Other", "Theme"), None);
    }
}
