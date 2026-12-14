//! 3D text (`cadText`): system fonts (TTF, OTF), filled letters and, with a thickness, extruded along the
//! plane's normal. The font lookup and outlines are sumi-2d's `s2d_core::ttf` (letters in "H" heights); the layout
//! and the walls follow `cadText.BuildGeometry`.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use glam::{DVec2, DVec3};
use sumi_file::drawing::Drawing;
use sumi_file::Entity;
use sumi_geom::builder::{triangulate, Geo};
use sumi_geom::Item;

/// A letter: its closed contours and how far it advances, in "H" heights.
#[derive(Debug, Clone, Default)]
struct Glyph {
    pub contours: Vec<Vec<DVec2>>,
    pub advance: f64,
}

struct TtfFont {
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
fn font(name: &str) -> Option<&'static TtfFont> {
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
    fn glyph(&self, c: char) -> &'static Glyph {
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

/// The font new texts get.
pub const DEFAULT_FONT: &str = "DejaVu Sans";

/// The font of a text: "DejaVu Serif,Bold,Italic" as Gambas writes it; else the default, else one most systems have.
fn font_for(spec: &str) -> Option<&'static TtfFont> {
    let mut parts = spec.split(',').map(str::trim);
    let family = parts.next().unwrap_or("");
    let styles: Vec<&str> = parts.collect();
    if !family.is_empty() {
        if !styles.is_empty() {
            let full = format!("{family} {}", styles.join(" "));
            if let Some(f) = font(&full).or_else(|| font(&full.replace("Italic", "Oblique"))) {
                return Some(f);
            }
        }
        if let Some(f) = font(family) {
            return Some(f);
        }
    }
    [DEFAULT_FONT, "Liberation Sans", "Arial", "Helvetica"].iter().find_map(|n| font(n))
}

fn inside(p: DVec2, c: &[DVec2]) -> bool {
    let mut odd = false;
    for (i, a) in c.iter().enumerate() {
        let b = c[(i + 1) % c.len()];
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

fn area(c: &[DVec2]) -> f64 {
    c.iter().enumerate().map(|(i, a)| a.perp_dot(c[(i + 1) % c.len()])).sum::<f64>() / 2.0
}

/// A letter's contours, the outer ones counterclockwise and the holes clockwise, with how deep each is nested.
fn oriented(contours: &[Vec<DVec2>]) -> Vec<(Vec<DVec2>, usize)> {
    contours
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let depth = contours.iter().enumerate().filter(|(j, o)| *j != i && inside(c[0], o)).count();
            let mut c = c.clone();
            if (area(&c) > 0.0) != (depth % 2 == 0) {
                c.reverse();
            }
            (c, depth)
        })
        .collect()
}

/// The triangles and edges of a TEXT entity; empty when the system has no font at all.
pub fn geometry(e: &Entity) -> Geo {
    let mut g = Geo::default();
    let (Some(Drawing::Text(t)), Some(o)) = (e.drawing(), e.points().next().map(DVec3::from)) else { return g };
    let Some(font) = font_for(&t.font) else { return g };
    let h = if t.height > 0.0 { t.height } else { 1.0 };
    let wf = if t.width_factor > 0.0 { t.width_factor } else { 1.0 };
    let shear = t.oblique.tan();
    let step = if t.line_spacing > 0.0 { t.line_spacing } else { 5.0 / 3.0 } * h;
    // the axes: u along the line, v up the letters, n the thickness
    let [ax, ay, n] = sumi_cad::xform::local_axes(e.extrusion.map(DVec3::from).unwrap_or(DVec3::Z)).unwrap_or([DVec3::X, DVec3::Y, DVec3::Z]);
    let (sin, cos) = t.rotation.sin_cos();
    let (u, v) = (ax * cos + ay * sin, ay * cos - ax * sin);
    let top = n * t.thickness;
    let text = t.text.replace("\\P", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let descent = (-f64::from(font.face.descender()) / font.cap).max(0.0) * h;
    let count = lines.len() as f64;
    // where the first line's baseline goes
    let dy = match t.v_justify {
        1 => (count - 1.0) * step + descent,
        2 => ((count - 1.0) * step - h) / 2.0,
        3 => -h,
        _ => 0.0,
    };
    let ink = [0.82, 0.82, 0.84, 1.0];
    let edge = [0.25, 0.25, 0.28, 1.0];
    for (line, content) in lines.iter().enumerate() {
        let glyphs: Vec<&Glyph> = content.chars().map(|c| font.glyph(c)).collect();
        let width: f64 = glyphs.iter().map(|g| g.advance).sum::<f64>() * h * wf;
        let mut x = match t.h_justify {
            1 => -width / 2.0,
            2 => -width,
            _ => 0.0,
        };
        let y = dy - line as f64 * step;
        for glyph in glyphs {
            let place = |p: DVec2| o + u * (x + (p.x * wf + p.y * shear) * h) + v * (y + p.y * h);
            let contours = oriented(&glyph.contours);
            for (outer, depth) in contours.iter().filter(|(_, d)| d % 2 == 0) {
                let holes: Vec<Vec<DVec2>> = contours.iter().filter(|(c, d)| *d == depth + 1 && inside(c[0], outer)).map(|(c, _)| c.clone()).collect();
                let (pts, tris) = triangulate(outer, &holes);
                for [a, b, c] in tris {
                    let (a, b, c) = (place(pts[a]), place(pts[b]), place(pts[c]));
                    g.tri(a + top, b + top, c + top, ink);
                    if t.thickness != 0.0 {
                        g.tri(c, b, a, ink);
                    }
                }
            }
            for (c, _) in &contours {
                for j in 0..c.len() {
                    let (a, b) = (place(c[j]), place(c[(j + 1) % c.len()]));
                    g.line(a, b, edge);
                    if t.thickness == 0.0 {
                        continue;
                    }
                    g.line(a + top, b + top, edge);
                    g.quad(a, b, b + top, a + top, ink);
                    // an upright edge only where the outline turns sharply (30 degrees)
                    let prev = c[(j + c.len() - 1) % c.len()];
                    let (e1, e2) = (c[j] - prev, c[(j + 1) % c.len()] - c[j]);
                    if e1.length() > 0.0 && e2.length() > 0.0 && e1.normalize().dot(e2.normalize()) < 0.866 {
                        g.line(a, a + top, edge);
                    }
                }
            }
            x += glyph.advance * h * wf;
        }
    }
    g
}

/// The items of the visible texts of a Model, to add to what `sumi_geom` builds (which draws no text).
pub fn items(entities: &[Entity]) -> Vec<Item> {
    entities
        .iter()
        .enumerate()
        .filter(|(_, e)| e.visible && e.entity == "TEXT")
        .filter_map(|(i, e)| {
            let geo = geometry(e);
            let (lo, hi) = geo.bounds()?;
            Some(Item { entity: i, gender: e.entity.clone(), id: e.id.clone(), layer: e.layer.clone(), level: None, is_2d: false, geo, lo, hi })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_text_is_as_high_and_thick_as_said() {
        // a machine without fonts has nothing to test
        if font_for("").is_none() {
            return;
        }
        let e: Entity = serde_json::from_value(json!({"entity": "TEXT", "pts": [1, 0, 0], "extrusion": [0, 1, 0],
            "fparam": [0.5, 0, 0.1, 1, 0, 0, 0, 1.6667], "sparam": ["HO", ""]}))
        .unwrap();
        let (lo, hi) = geometry(&e).bounds().unwrap();
        // on the floor: along +X, the letters' up toward -Z, thick upwards
        assert!((hi.y - lo.y - 0.1).abs() < 1e-6, "{lo} {hi}");
        assert!((hi.z - lo.z - 0.5).abs() < 0.03, "{lo} {hi}");
        assert!(lo.x >= 1.0 && hi.x - lo.x > 0.4, "{lo} {hi}");
        assert_eq!(items(std::slice::from_ref(&e)).len(), 1);
    }
}
