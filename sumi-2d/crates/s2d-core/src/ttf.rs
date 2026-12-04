//! System fonts (TTF, OTF): each letter's outline, flattened, in units of the font's "H" height, as Gambas'
//! `TTFGlyphs` (which lets Cairo flatten them); texts fill them.
//!
//! A font is looked for by file name in the system's font folders ("arial.ttf", "Arial"), then by family name;
//! the usual Windows fonts fall back to their metric twins (Arial → Liberation Sans...). Fonts and letters are read
//! once and kept for the whole run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use glam::DVec2;

/// A letter: its closed contours and how far it advances, in "H" heights.
#[derive(Debug, Clone, Default)]
pub struct Glyph {
    pub contours: Vec<Vec<DVec2>>,
    pub advance: f64,
}

pub struct TtfFont {
    face: ttf_parser::Face<'static>,
    /// Font units in an "H" height
    cap: f64,
    glyphs: Mutex<HashMap<char, &'static Glyph>>,
}

impl std::fmt::Debug for TtfFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TtfFont").field("cap", &self.cap).finish()
    }
}

/// Windows fonts that Linux has under another name with the same metrics.
const TWINS: [(&str, &str); 8] = [
    ("arial", "liberationsans-regular"),
    ("arialbd", "liberationsans-bold"),
    ("ariali", "liberationsans-italic"),
    ("times", "liberationserif-regular"),
    ("timesbd", "liberationserif-bold"),
    ("cour", "liberationmono-regular"),
    ("courbd", "liberationmono-bold"),
    ("arialn", "liberationsansnarrow-regular"),
];

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
        PathBuf::from("/Library/Fonts"),
        PathBuf::from("/System/Library/Fonts"),
        PathBuf::from("C:\\Windows\\Fonts"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/share/fonts"));
        dirs.push(home.join(".fonts"));
        dirs.push(home.join("Library/Fonts"));
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(w).join("Fonts"));
    }
    dirs
}

/// Every font file of the system, by lowercase file name without extension.
fn files() -> &'static HashMap<String, PathBuf> {
    static FILES: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    FILES.get_or_init(|| {
        let mut out = HashMap::new();
        let mut stack = font_dirs();
        let mut seen = 0;
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                seen += 1;
                if seen > 50_000 {
                    return out;
                }
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf")) {
                    if let Some(stem) = p.file_stem() {
                        out.entry(stem.to_string_lossy().to_lowercase()).or_insert(p);
                    }
                }
            }
        }
        out
    })
}

/// Family names of the system's fonts (lowercase, spaces removed) → file, read only when a name isn't a file.
fn families() -> &'static HashMap<String, PathBuf> {
    static FAMILIES: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut out = HashMap::new();
        for p in files().values() {
            let Ok(data) = std::fs::read(p) else { continue };
            let Ok(face) = ttf_parser::Face::parse(&data, 0) else { continue };
            for n in face.names() {
                if n.name_id == ttf_parser::name_id::FULL_NAME || n.name_id == ttf_parser::name_id::FAMILY {
                    if let Some(s) = n.to_string() {
                        out.entry(key(&s)).or_insert_with(|| p.clone());
                    }
                }
            }
        }
        out
    })
}

fn key(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '_').collect::<String>().to_lowercase()
}

/// The file of a font name ("arial.ttf", "Arial", "C:\Windows\Fonts\arial.ttf").
fn find(name: &str) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let path = Path::new(name);
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s).to_lowercase();
    if let Some(p) = files().get(&stem) {
        return Some(p.clone());
    }
    if let Some((_, twin)) = TWINS.iter().find(|(w, _)| *w == stem) {
        if let Some(p) = files().get(*twin) {
            return Some(p.clone());
        }
    }
    families().get(&key(&stem)).cloned()
}

/// The system font of that name, read the first time (None when there is none).
pub fn font(name: &str) -> Option<&'static TtfFont> {
    static FONTS: OnceLock<Mutex<HashMap<String, Option<&'static TtfFont>>>> = OnceLock::new();
    let fonts = FONTS.get_or_init(Default::default);
    let k = name.trim().to_lowercase();
    if let Some(f) = fonts.lock().ok()?.get(&k) {
        return *f;
    }
    let loaded = find(name).and_then(|p| load(&p));
    fonts.lock().ok()?.insert(k, loaded);
    loaded
}

fn load(path: &Path) -> Option<&'static TtfFont> {
    let data: &'static [u8] = Box::leak(std::fs::read(path).ok()?.into_boxed_slice());
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    // the "H" height: from the table, else the H's box, else 70 % of the em
    let cap = face
        .capital_height()
        .filter(|h| *h > 0)
        .map(f64::from)
        .or_else(|| face.glyph_index('H').and_then(|g| face.glyph_bounding_box(g)).map(|b| f64::from(b.y_max)))
        .filter(|h| *h > 0.0)
        .unwrap_or(f64::from(face.units_per_em()) * 0.7);
    Some(Box::leak(Box::new(TtfFont { face, cap, glyphs: Mutex::new(HashMap::new()) })))
}

/// Flattens an outline: curves in a few straight pieces (enough at text sizes; Gambas' are at 200 pixels).
struct Flatten {
    contours: Vec<Vec<DVec2>>,
    cur: Vec<DVec2>,
    scale: f64,
}

const CURVE_STEPS: usize = 8;

impl Flatten {
    fn p(&self, x: f32, y: f32) -> DVec2 {
        DVec2::new(x as f64, y as f64) / self.scale
    }

    fn last(&self) -> DVec2 {
        self.cur.last().copied().unwrap_or(DVec2::ZERO)
    }

    fn end(&mut self) {
        let mut c = std::mem::take(&mut self.cur);
        while c.len() > 1 && c.first() == c.last() {
            c.pop();
        }
        if c.len() >= 3 {
            self.contours.push(c);
        }
    }
}

impl ttf_parser::OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        self.end();
        let p = self.p(x, y);
        self.cur.push(p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.cur.push(p);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.last(), self.p(x1, y1), self.p(x, y));
        for i in 1..=CURVE_STEPS {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            self.cur.push(a * u * u + b * 2.0 * u * t + c * t * t);
        }
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.last(), self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        for i in 1..=CURVE_STEPS {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            self.cur.push(a * u * u * u + b * 3.0 * u * u * t + c * 3.0 * u * t * t + d * t * t * t);
        }
    }

    fn close(&mut self) {
        self.end();
    }
}

impl TtfFont {
    /// A letter (a missing one is the font's "missing" glyph, as Cairo draws it).
    pub fn glyph(&self, c: char) -> &'static Glyph {
        if let Some(g) = self.glyphs.lock().ok().and_then(|m| m.get(&c).copied()) {
            return g;
        }
        let id = self.face.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0));
        let mut f = Flatten { contours: Vec::new(), cur: Vec::new(), scale: self.cap };
        self.face.outline_glyph(id, &mut f);
        f.end();
        let advance = self.face.glyph_hor_advance(id).map_or(0.0, |a| f64::from(a) / self.cap);
        let g: &'static Glyph = Box::leak(Box::new(Glyph { contours: f.contours, advance }));
        if let Ok(mut m) = self.glyphs.lock() {
            m.insert(c, g);
        }
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_one_h_high() {
        // any font of the system will do; a machine without fonts has nothing to test
        let Some(name) = files().keys().find(|k| k.contains("dejavusans") || k.contains("liberationsans")).cloned() else { return };
        let f = font(&name).expect("readable");
        let h = f.glyph('H');
        let top = h.contours.iter().flatten().map(|p| p.y).fold(f64::MIN, f64::max);
        assert!((top - 1.0).abs() < 0.02, "{top}");
        assert!(h.advance > 0.3 && h.advance < 1.5);
        // an O is two contours (outside and the hole)
        assert_eq!(f.glyph('O').contours.len(), 2);
    }
}
