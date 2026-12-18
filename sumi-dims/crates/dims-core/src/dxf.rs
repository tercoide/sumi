//! A small DXF writer (AutoCAD R12 ASCII: LINE, CIRCLE, ARC, TEXT on layers), which every CAD program reads, and
//! sumi-2d among them.

use std::fmt::Write;

pub const WHITE: i32 = 7;
pub const RED: i32 = 1;
pub const YELLOW: i32 = 2;
pub const GREEN: i32 = 3;
pub const CYAN: i32 = 4;
pub const BLUE: i32 = 5;
pub const MAGENTA: i32 = 6;
pub const GREY: i32 = 8;

#[derive(Default)]
pub struct Dxf {
    layers: Vec<(String, i32)>,
    ents: String,
    layer: String,
}

fn n(x: f64) -> String {
    if x.is_finite() && x != 0.0 {
        format!("{x:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        "0".into()
    }
}

impl Dxf {
    pub fn new() -> Dxf {
        Dxf { layer: "0".into(), ..Default::default() }
    }

    /// Declares a layer and makes it the current one.
    pub fn layer(&mut self, name: &str, color: i32) -> &mut Self {
        if !self.layers.iter().any(|(l, _)| l == name) {
            self.layers.push((name.to_string(), color));
        }
        self.layer = name.to_string();
        self
    }

    fn head(&mut self, kind: &str) {
        let _ = write!(self.ents, "  0\n{kind}\n  8\n{}\n", self.layer);
    }

    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        self.head("LINE");
        let _ = write!(self.ents, " 10\n{}\n 20\n{}\n 30\n0\n 11\n{}\n 21\n{}\n 31\n0\n", n(x1), n(y1), n(x2), n(y2));
    }

    pub fn circle(&mut self, x: f64, y: f64, r: f64) {
        self.head("CIRCLE");
        let _ = write!(self.ents, " 10\n{}\n 20\n{}\n 30\n0\n 40\n{}\n", n(x), n(y), n(r));
    }

    /// Counter-clockwise arc, angles in degrees.
    pub fn arc(&mut self, x: f64, y: f64, r: f64, a0: f64, a1: f64) {
        self.head("ARC");
        let _ = write!(self.ents, " 10\n{}\n 20\n{}\n 30\n0\n 40\n{}\n 50\n{}\n 51\n{}\n", n(x), n(y), n(r), n(a0), n(a1));
    }

    pub fn text(&mut self, x: f64, y: f64, height: f64, s: &str) {
        self.head("TEXT");
        // R12 text is one line of ASCII-ish text; the DXF is read as the file's code page, so keep to Latin
        let clean: String = s
            .chars()
            .map(|c| match c {
                'Ø' => '%',
                'φ' => 'f',
                'µ' | 'μ' => 'u',
                'á' | 'à' | 'â' => 'a',
                'é' | 'è' | 'ê' => 'e',
                'í' => 'i',
                'ó' | 'ô' => 'o',
                'ú' | 'ü' => 'u',
                'ñ' => 'n',
                'Á' => 'A',
                'É' => 'E',
                'Í' => 'I',
                'Ó' => 'O',
                'Ú' => 'U',
                'Ñ' => 'N',
                '·' => '-',
                '²' => '2',
                c if c.is_ascii() => c,
                _ => '?',
            })
            .collect();
        let clean = clean.replace('%', "%%c"); // AutoCAD's diameter sign
        let _ = write!(self.ents, " 10\n{}\n 20\n{}\n 30\n0\n 40\n{}\n  1\n{}\n", n(x), n(y), n(height), clean);
    }

    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.line(x, y, x + w, y);
        self.line(x + w, y, x + w, y + h);
        self.line(x + w, y + h, x, y + h);
        self.line(x, y + h, x, y);
    }

    pub fn polygon(&mut self, pts: &[(f64, f64)]) {
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            self.line(a.0, a.1, b.0, b.1);
        }
    }

    pub fn entity_count(&self) -> usize {
        self.ents.matches("\n  0\n").count() + usize::from(self.ents.starts_with("  0\n"))
    }

    pub fn finish(&self) -> String {
        let mut s = String::new();
        s.push_str("  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1009\n  0\nENDSEC\n");
        s.push_str("  0\nSECTION\n  2\nTABLES\n  0\nTABLE\n  2\nLTYPE\n 70\n1\n  0\nLTYPE\n  2\nCONTINUOUS\n 70\n0\n  3\nSolid line\n 72\n65\n 73\n0\n 40\n0\n  0\nENDTAB\n");
        let _ = write!(s, "  0\nTABLE\n  2\nLAYER\n 70\n{}\n", self.layers.len() + 1);
        s.push_str("  0\nLAYER\n  2\n0\n 70\n0\n 62\n7\n  6\nCONTINUOUS\n");
        for (name, color) in &self.layers {
            let _ = write!(s, "  0\nLAYER\n  2\n{name}\n 70\n0\n 62\n{color}\n  6\nCONTINUOUS\n");
        }
        s.push_str("  0\nENDTAB\n  0\nENDSEC\n  0\nSECTION\n  2\nENTITIES\n");
        s.push_str(&self.ents);
        s.push_str("  0\nENDSEC\n  0\nEOF\n");
        s
    }
}
