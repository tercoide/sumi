//! LibreCAD's LFF stroke fonts (`fonts/lff`, from GambasCAD's resources; Hershey-based, public domain or GPL v2+
//! as each file says), as GambasCAD reads them (`glx.LoadFonts`). Each font is parsed the first time it is used.
//!
//! A glyph is polylines of "x,y" vertices separated by ";"; a vertex with "Ab" carries a bulge b for the segment
//! that ends in it; a line "Cxxxx" copies another glyph. Sizes: font units × 0.1125 × the text height.

use std::collections::HashMap;
use std::sync::OnceLock;

use glam::DVec2;

use crate::entity::LwVertex;
use crate::geometry::bulged;

/// Font units to text heights (`glx.FontScale`).
pub const SCALE: f64 = 0.1125;
/// Between letters and for a space, in font units (Gambas uses these for every font).
pub const LETTER_SPACING: f64 = 1.0;
pub const WORD_SPACING: f64 = 6.75;

const FONTS: &[(&str, &[u8])] = &[
    ("cursive", include_bytes!("../fonts/lff/cursive.lff")),
    ("cyrillic_ii", include_bytes!("../fonts/lff/cyrillic_ii.lff")),
    ("gothgbt", include_bytes!("../fonts/lff/gothgbt.lff")),
    ("gothgrt", include_bytes!("../fonts/lff/gothgrt.lff")),
    ("gothitt", include_bytes!("../fonts/lff/gothitt.lff")),
    ("greek_ol", include_bytes!("../fonts/lff/greek_ol.lff")),
    ("greekc", include_bytes!("../fonts/lff/greekc.lff")),
    ("greekcs", include_bytes!("../fonts/lff/greekcs.lff")),
    ("greekp", include_bytes!("../fonts/lff/greekp.lff")),
    ("greeks", include_bytes!("../fonts/lff/greeks.lff")),
    ("iso", include_bytes!("../fonts/lff/iso.lff")),
    ("iso3098", include_bytes!("../fonts/lff/iso3098.lff")),
    ("iso3098_i", include_bytes!("../fonts/lff/iso3098_i.lff")),
    ("italicc", include_bytes!("../fonts/lff/italicc.lff")),
    ("italiccs", include_bytes!("../fonts/lff/italiccs.lff")),
    ("italict", include_bytes!("../fonts/lff/italict.lff")),
    ("romanc", include_bytes!("../fonts/lff/romanc.lff")),
    ("romancs", include_bytes!("../fonts/lff/romancs.lff")),
    ("romand", include_bytes!("../fonts/lff/romand.lff")),
    ("romanp", include_bytes!("../fonts/lff/romanp.lff")),
    ("romans", include_bytes!("../fonts/lff/romans.lff")),
    ("romansi", include_bytes!("../fonts/lff/romansi.lff")),
    ("romant", include_bytes!("../fonts/lff/romant.lff")),
    ("scriptc", include_bytes!("../fonts/lff/scriptc.lff")),
    ("scripts", include_bytes!("../fonts/lff/scripts.lff")),
    ("simplex", include_bytes!("../fonts/lff/simplex.lff")),
    ("standard", include_bytes!("../fonts/lff/standard.lff")),
    ("syastro", include_bytes!("../fonts/lff/syastro.lff")),
    ("symap", include_bytes!("../fonts/lff/symap.lff")),
    ("symath", include_bytes!("../fonts/lff/symath.lff")),
    ("symbol", include_bytes!("../fonts/lff/symbol.lff")),
    ("symbol_misc1", include_bytes!("../fonts/lff/symbol_misc1.lff")),
    ("symbol_misc2", include_bytes!("../fonts/lff/symbol_misc2.lff")),
    ("symeteo", include_bytes!("../fonts/lff/symeteo.lff")),
    ("symusic", include_bytes!("../fonts/lff/symusic.lff")),
    ("unicode", include_bytes!("../fonts/lff/unicode.lff")),
];

pub struct Glyph {
    /// Strokes in font units, arcs already in segments
    pub strokes: Vec<Vec<DVec2>>,
    /// The rightmost x: the advance is this plus the letter spacing
    pub x_max: f64,
}

pub struct Font {
    pub name: &'static str,
    pub glyphs: HashMap<u32, Glyph>,
}

/// The names of the fonts there are.
pub fn names() -> impl Iterator<Item = &'static str> {
    FONTS.iter().map(|(n, _)| *n)
}

/// A font by name (lower case, no extension), parsed once.
pub fn font(name: &str) -> Option<&'static Font> {
    static CACHE: OnceLock<Vec<OnceLock<Font>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| FONTS.iter().map(|_| OnceLock::new()).collect());
    let i = FONTS.iter().position(|(n, _)| *n == name)?;
    Some(cache[i].get_or_init(|| parse(FONTS[i].0, FONTS[i].1)))
}

/// A glyph of the font, else of the unicode font (`FontLetter`).
pub fn glyph(font: &Font, code: u32) -> Option<&'static Glyph> {
    // SAFETY of lifetimes: fonts live in a static cache
    let f: &'static Font = self::font(font.name)?;
    f.glyphs.get(&code).or_else(|| self::font("unicode").and_then(|u| u.glyphs.get(&code)))
}

fn parse(name: &'static str, bytes: &[u8]) -> Font {
    let text = String::from_utf8_lossy(bytes);
    let mut glyphs: HashMap<u32, Glyph> = HashMap::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if !line.starts_with('[') {
            continue;
        }
        let code_text = line.replace('#', "").replace("[[", "[");
        let Some(code) = code_text.get(1..5).and_then(|h| u32::from_str_radix(h, 16).ok()) else { continue };
        let mut strokes: Vec<Vec<DVec2>> = Vec::new();
        let mut x_max: f64 = 0.0;
        while let Some(l) = lines.peek() {
            let l = l.trim();
            if l.is_empty() || l.starts_with('[') {
                break;
            }
            lines.next();
            if let Some(copy) = l.strip_prefix('C') {
                if let Some(other) = u32::from_str_radix(copy.get(..4).unwrap_or(""), 16).ok().and_then(|c| glyphs.get(&c)) {
                    strokes.extend(other.strokes.iter().cloned());
                    x_max = x_max.max(other.x_max);
                }
                continue;
            }
            // each vertex: x,y or x,y,Ab — the bulge belongs to the segment that ends in this vertex
            let mut verts: Vec<LwVertex> = Vec::new();
            for v in l.split(';') {
                let mut xy = Vec::new();
                let mut bulge = 0.0;
                for part in v.split(',') {
                    let part = part.trim();
                    match part.find('A') {
                        Some(p) => bulge = part[p + 1..].parse().unwrap_or(0.0),
                        None => {
                            if let Ok(x) = part.parse::<f64>() {
                                xy.push(x)
                            }
                        }
                    }
                }
                if xy.len() >= 2 {
                    if let Some(prev) = verts.last_mut() {
                        if f64::abs(bulge) > 0.001 {
                            prev.bulge = bulge;
                        }
                    }
                    verts.push(LwVertex { at: DVec2::new(xy[0], xy[1]), ..Default::default() });
                }
            }
            for v in &verts {
                x_max = x_max.max(v.at.x);
            }
            if verts.len() > 1 {
                strokes.push(bulged(&verts, false));
            }
        }
        glyphs.insert(code, Glyph { strokes, x_max });
    }
    Font { name, glyphs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn romans_has_its_letters() {
        let f = font("romans").unwrap();
        let a = f.glyphs.get(&0x41).expect("A");
        assert!(!a.strokes.is_empty());
        assert!(a.x_max > 5.0 && a.x_max < 10.0);
        // a letter romans lacks comes from the unicode font
        assert!(!f.glyphs.contains_key(&0xA2) && glyph(f, 0xA2).is_some(), "¢");
        assert!(glyph(f, 0x2205).is_some(), "∅, for %%c");
        assert!(font("nosuchfont").is_none());
    }
}
