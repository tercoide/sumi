//! Las fuentes de trazos LFF de LibreCAD (`fonts/lff`, de los recursos de GambasCAD; basadas en Hershey, de
//! dominio público o GPL v2+ según dice cada archivo), como las lee GambasCAD (`glx.LoadFonts`). Cada fuente se
//! lee la primera vez que se usa.
//!
//! Un glifo son polilíneas de vértices "x,y" separados por ";"; un vértice con "Ab" lleva un bulge b para el
//! segmento que termina en él; un renglón "Cxxxx" copia otro glifo. Tamaños: unidades de la fuente × 0.1125 × la
//! altura del texto.

use std::collections::HashMap;
use std::sync::OnceLock;

use glam::DVec2;

use crate::entity::LwVertex;
use crate::geometry::bulged;

/// De unidades de la fuente a alturas de texto (`glx.FontScale`).
pub const SCALE: f64 = 0.1125;
/// Entre letras y para un espacio, en unidades de la fuente (Gambas usa estos para toda fuente).
pub const LETTER_SPACING: f64 = 1.0;
pub const WORD_SPACING: f64 = 6.75;

// Las fuentes incluidas dentro del ejecutable: nombre y contenido del archivo .lff.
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

// Un glifo (una letra) ya leído.
pub struct Glyph {
    /// Trazos en unidades de la fuente, con los arcos ya en segmentos
    pub strokes: Vec<Vec<DVec2>>,
    /// La x más a la derecha: el avance es esto más el espaciado entre letras
    pub x_max: f64,
}

// Una fuente: sus glifos por código Unicode.
pub struct Font {
    pub name: &'static str,
    pub glyphs: HashMap<u32, Glyph>,
}

/// Los nombres de las fuentes que hay.
pub fn names() -> impl Iterator<Item = &'static str> {
    FONTS.iter().map(|(n, _)| *n)
}

/// Una fuente por nombre (en minúsculas, sin extensión), leída una sola vez.
pub fn font(name: &str) -> Option<&'static Font> {
    // una caché estática: cada fuente se analiza la primera vez que se pide
    static CACHE: OnceLock<Vec<OnceLock<Font>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| FONTS.iter().map(|_| OnceLock::new()).collect());
    let i = FONTS.iter().position(|(n, _)| *n == name)?;
    Some(cache[i].get_or_init(|| parse(FONTS[i].0, FONTS[i].1)))
}

/// Un glifo de la fuente; si no lo tiene, el de la fuente unicode (`FontLetter`).
pub fn glyph(font: &Font, code: u32) -> Option<&'static Glyph> {
    // las fuentes viven en la caché estática, así que la referencia dura lo mismo que el programa
    let f: &'static Font = self::font(font.name)?;
    f.glyphs.get(&code).or_else(|| self::font("unicode").and_then(|u| u.glyphs.get(&code)))
}

// Lee el texto de un .lff: bloques `[código]` seguidos de sus renglones de trazos.
fn parse(name: &'static str, bytes: &[u8]) -> Font {
    let text = String::from_utf8_lossy(bytes);
    let mut glyphs: HashMap<u32, Glyph> = HashMap::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let line = line.trim();
        // sólo importan los renglones `[XXXX]` que abren un glifo
        if !line.starts_with('[') {
            continue;
        }
        // el código hexadecimal de cuatro cifras (algunos archivos traen `#` o `[[`)
        let code_text = line.replace('#', "").replace("[[", "[");
        let Some(code) = code_text.get(1..5).and_then(|h| u32::from_str_radix(h, 16).ok()) else { continue };
        let mut strokes: Vec<Vec<DVec2>> = Vec::new();
        let mut x_max: f64 = 0.0;
        // los renglones del glifo, hasta una línea vacía o el glifo siguiente
        while let Some(l) = lines.peek() {
            let l = l.trim();
            if l.is_empty() || l.starts_with('[') {
                break;
            }
            lines.next();
            // `Cxxxx`: el glifo copia los trazos de otro ya leído
            if let Some(copy) = l.strip_prefix('C') {
                if let Some(other) = u32::from_str_radix(copy.get(..4).unwrap_or(""), 16).ok().and_then(|c| glyphs.get(&c)) {
                    strokes.extend(other.strokes.iter().cloned());
                    x_max = x_max.max(other.x_max);
                }
                continue;
            }
            // cada vértice: x,y o x,y,Ab — el bulge pertenece al segmento que termina en este vértice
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
            // el avance del glifo es su x más a la derecha
            for v in &verts {
                x_max = x_max.max(v.at.x);
            }
            // los arcos (con bulge) se pasan a segmentos rectos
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
        // una letra que romans no tiene viene de la fuente unicode
        assert!(!f.glyphs.contains_key(&0xA2) && glyph(f, 0xA2).is_some(), "¢");
        assert!(glyph(f, 0x2205).is_some(), "∅, for %%c");
        assert!(font("nosuchfont").is_none());
    }
}
