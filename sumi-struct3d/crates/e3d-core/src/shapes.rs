//! Sections from shapes: the user gives the dimensions of a rectangle, a circle, a tube or an I and the static
//! parameters come from formulas (estru3D's `FormSecciones` and its `formulas.estru3d-lib`), no CAD program needed.
//!
//! Axes as in estru3D: for a bar along x, `a` is the width (along local z), `b` the depth (along local y, the vertical
//! of a beam). `iz` = ∫y² dA is the strong inertia of a beam bending in the vertical plane, `iy` the weak one;
//! `wy`, `wz` are the elastic moduli, `ip` is the torsion constant. All formulas are homogeneous (area ∝ L², inertia
//! ∝ L⁴, modulus ∝ L³), so the result is in whatever length unit the dimensions are given in.
//!
//! Where estru3D's formulas differ from the textbook ones, these are the textbook ones: its rectangle moduli were
//! `a²b/8` and `ab²/8` (the elastic ones are `/6`), its annulus area missed the factor 1/4, and its torsion
//! constant was the polar inertia, which overstates a rectangle's.

use crate::model::Section;
use std::f64::consts::PI;

/// The static parameters of a section.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Props {
    pub area: f64,
    /// Torsion constant.
    pub ip: f64,
    pub iy: f64,
    pub iz: f64,
    /// Torsion modulus (0 when the shape has no simple one).
    pub wp: f64,
    pub wy: f64,
    pub wz: f64,
}

/// A parameter of a shape: its symbol in the formulas and what it is.
#[derive(Debug, Clone, Copy)]
pub struct Param {
    pub symbol: &'static str,
    pub label: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Shape {
    /// English name; it is also what the section's `kind` is written after "G-".
    pub name: &'static str,
    pub params: &'static [Param],
    pub props: fn(&[f64]) -> Props,
    /// Why the dimensions cannot be a section, if so.
    pub check: fn(&[f64]) -> Option<&'static str>,
}

const fn p(symbol: &'static str, label: &'static str) -> Param {
    Param { symbol, label }
}

/// J of a solid rectangle with sides `l` ≥ `s` (the usual series approximation, within 1 % for l/s ≥ 1).
fn rect_j(l: f64, s: f64) -> f64 {
    let (l, s) = if l >= s { (l, s) } else { (s, l) };
    l * s.powi(3) * (1.0 / 3.0 - 0.21 * (s / l) * (1.0 - s.powi(4) / (12.0 * l.powi(4))))
}

fn rect(w: f64, d: f64) -> Props {
    Props {
        area: w * d,
        ip: rect_j(w, d),
        iy: w.powi(3) * d / 12.0,
        iz: w * d.powi(3) / 12.0,
        wp: 0.0,
        wy: w * w * d / 6.0,
        wz: w * d * d / 6.0,
    }
}

fn positive(v: &[f64]) -> Option<&'static str> {
    v.iter().any(|x| !(*x > 0.0)).then_some("every dimension must be positive")
}

const RECT: [Param; 2] = [p("a", "width (local z)"), p("b", "depth (local y)")];
const SQUARE: [Param; 1] = [p("a", "side")];
const CIRCLE: [Param; 1] = [p("a", "diameter")];
const ANNULAR: [Param; 2] = [p("a", "outer diameter"), p("b", "inner diameter")];
const TUBE: [Param; 3] = [p("a", "width (local z)"), p("b", "depth (local y)"), p("c", "wall thickness")];
const ISEC: [Param; 4] = [p("a", "flange width"), p("b", "total depth"), p("c", "web thickness"), p("d", "flange thickness")];

pub const SHAPES: [Shape; 6] = [
    Shape { name: "Rectangular", params: &RECT, props: |v| rect(v[0], v[1]), check: positive },
    Shape { name: "Square", params: &SQUARE, props: |v| rect(v[0], v[0]), check: positive },
    Shape {
        name: "Circular",
        params: &CIRCLE,
        props: |v| {
            let d = v[0];
            Props { area: PI * d * d / 4.0, ip: PI * d.powi(4) / 32.0, iy: PI * d.powi(4) / 64.0, iz: PI * d.powi(4) / 64.0, wp: PI * d.powi(3) / 16.0, wy: PI * d.powi(3) / 32.0, wz: PI * d.powi(3) / 32.0 }
        },
        check: positive,
    },
    Shape {
        name: "Annular",
        params: &ANNULAR,
        props: |v| {
            let (d, i) = (v[0], v[1]);
            let inertia = PI * (d.powi(4) - i.powi(4)) / 64.0;
            Props { area: PI * (d * d - i * i) / 4.0, ip: 2.0 * inertia, iy: inertia, iz: inertia, wp: 4.0 * inertia / d, wy: 2.0 * inertia / d, wz: 2.0 * inertia / d }
        },
        check: |v| positive(v).or((v[1] >= v[0]).then_some("the inner diameter must be smaller than the outer one")),
    },
    Shape {
        name: "Rectangular tube",
        params: &TUBE,
        props: |v| {
            let (w, d, t) = (v[0], v[1], v[2]);
            let (o, i) = (rect(w, d), rect(w - 2.0 * t, d - 2.0 * t));
            // Bredt's thin-walled closed section, on the mid-line
            let (am, per) = ((w - t) * (d - t), 2.0 * ((w - t) + (d - t)));
            Props { area: o.area - i.area, ip: 4.0 * am * am * t / per, iy: o.iy - i.iy, iz: o.iz - i.iz, wp: 2.0 * am * t, wy: (o.iy - i.iy) / (w / 2.0), wz: (o.iz - i.iz) / (d / 2.0) }
        },
        check: |v| positive(v).or((2.0 * v[2] >= v[0].min(v[1])).then_some("the walls must leave a hollow: thickness under half of the smaller side")),
    },
    Shape {
        name: "I section",
        params: &ISEC,
        props: |v| {
            let (b, h, tw, tf) = (v[0], v[1], v[2], v[3]);
            let hw = h - 2.0 * tf;
            let area = 2.0 * b * tf + hw * tw;
            let iz = (b * h.powi(3) - (b - tw) * hw.powi(3)) / 12.0;
            let iy = (2.0 * tf * b.powi(3) + hw * tw.powi(3)) / 12.0;
            // open thin-walled section: sum of l·t³/3
            let j = (2.0 * b * tf.powi(3) + hw * tw.powi(3)) / 3.0;
            Props { area, ip: j, iy, iz, wp: 0.0, wy: iy / (b / 2.0), wz: iz / (h / 2.0) }
        },
        check: |v| positive(v).or((2.0 * v[3] >= v[1]).then_some("the flanges leave no web: flange thickness under half the depth")).or((v[2] > v[0]).then_some("the web is wider than the flange")),
    },
];

/// The shape a section's `kind` ("G-Rectangular") says it was made from.
pub fn of_kind(kind: &str) -> Option<&'static Shape> {
    let name = kind.strip_prefix("G-")?;
    SHAPES.iter().find(|s| s.name == name)
}

impl Shape {
    pub fn kind(&self) -> String {
        format!("G-{}", self.name)
    }

    /// The section of these dimensions (length unit of the model). `Err` says why it is not a section.
    pub fn section(&self, name: &str, v: &[f64]) -> Result<Section, String> {
        if v.len() != self.params.len() {
            return Err(format!("{} takes {} dimensions", self.name, self.params.len()));
        }
        if let Some(why) = (self.check)(v) {
            return Err(why.to_string());
        }
        let q = (self.props)(v);
        let mut dims = [0.0; 6];
        dims[..v.len()].copy_from_slice(v);
        Ok(Section {
            name: name.into(),
            kind: self.kind(),
            area: q.area,
            ip: q.ip,
            iy: q.iy,
            iz: q.iz,
            wp: q.wp,
            wy: q.wy,
            wz: q.wz,
            a: dims[0],
            b: dims[1],
            c: dims[2],
            d: dims[3],
            e: dims[4],
            f: dims[5],
            ..Default::default()
        })
    }
}

/// The dimensions a section made from `shape` holds.
pub fn dims_of(shape: &Shape, s: &Section) -> Vec<f64> {
    [s.a, s.b, s.c, s.d, s.e, s.f][..shape.params.len()].to_vec()
}

// ---------------------------------------------------------------------------------------------------------------
// the user's own shapes: estru3D's `formulas.estru3d-lib`, formulas in a, b, c, d, e, f
// ---------------------------------------------------------------------------------------------------------------

/// A shape defined by formula text, as in estru3D's library.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Formulas {
    pub name: String,
    pub area: String,
    pub ip: String,
    pub iy: String,
    pub iz: String,
    pub wp: String,
    pub wy: String,
    pub wz: String,
}

/// Evaluates `+ - * / ^`, parentheses, unary minus, numbers, `pi` and the variables a..f.
pub fn eval(text: &str, vars: &[f64; 6]) -> Result<f64, String> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
        v: &'a [f64; 6],
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
        }
        fn peek(&mut self) -> Option<u8> {
            self.ws();
            self.s.get(self.i).copied()
        }
        fn sum(&mut self) -> Result<f64, String> {
            let mut x = self.prod()?;
            while let Some(c @ (b'+' | b'-')) = self.peek() {
                self.i += 1;
                let y = self.prod()?;
                x = if c == b'+' { x + y } else { x - y };
            }
            Ok(x)
        }
        fn prod(&mut self) -> Result<f64, String> {
            let mut x = self.unary()?;
            while let Some(c @ (b'*' | b'/')) = self.peek() {
                self.i += 1;
                let y = self.unary()?;
                x = if c == b'*' { x * y } else { x / y };
            }
            Ok(x)
        }
        fn unary(&mut self) -> Result<f64, String> {
            match self.peek() {
                Some(b'-') => {
                    self.i += 1;
                    Ok(-self.unary()?)
                }
                Some(b'+') => {
                    self.i += 1;
                    self.unary()
                }
                _ => self.power(),
            }
        }
        fn power(&mut self) -> Result<f64, String> {
            let base = self.atom()?;
            if self.peek() == Some(b'^') {
                self.i += 1;
                let e = self.unary()?;
                return Ok(base.powf(e));
            }
            Ok(base)
        }
        fn atom(&mut self) -> Result<f64, String> {
            match self.peek() {
                Some(b'(') => {
                    self.i += 1;
                    let x = self.sum()?;
                    if self.peek() != Some(b')') {
                        return Err("missing )".into());
                    }
                    self.i += 1;
                    Ok(x)
                }
                Some(c) if c.is_ascii_digit() || c == b'.' => {
                    let st = self.i;
                    while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.') {
                        self.i += 1;
                    }
                    std::str::from_utf8(&self.s[st..self.i]).unwrap_or("").parse().map_err(|_| "bad number".to_string())
                }
                Some(c) if c.is_ascii_alphabetic() => {
                    let st = self.i;
                    while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
                        self.i += 1;
                    }
                    let w = std::str::from_utf8(&self.s[st..self.i]).unwrap_or("").to_lowercase();
                    match w.as_str() {
                        "pi" => Ok(PI),
                        "a" | "b" | "c" | "d" | "e" | "f" => Ok(self.v[(w.as_bytes()[0] - b'a') as usize]),
                        _ => Err(format!("unknown name '{w}'")),
                    }
                }
                Some(c) => Err(format!("unexpected '{}'", c as char)),
                None => Err("the formula ends too soon".into()),
            }
        }
    }
    if text.trim().is_empty() {
        return Ok(0.0);
    }
    let mut p = P { s: text.as_bytes(), i: 0, v: vars };
    let x = p.sum()?;
    if p.peek().is_some() {
        return Err(format!("unexpected '{}'", p.s[p.i] as char));
    }
    Ok(x)
}

impl Formulas {
    pub fn props(&self, v: &[f64; 6]) -> Result<Props, String> {
        let f = |t: &str, what: &str| eval(t, v).map_err(|e| format!("{what}: {e}"));
        Ok(Props { area: f(&self.area, "Area")?, ip: f(&self.ip, "Ip")?, iy: f(&self.iy, "Iy")?, iz: f(&self.iz, "Iz")?, wp: f(&self.wp, "Wp")?, wy: f(&self.wy, "Wy")?, wz: f(&self.wz, "Wz")? })
    }
}

/// The shapes of an estru3D `formulas.estru3d-lib` text: `[FormulaN]` blocks with `Name`, `Area`, `Ip`, `Iy`, `Iz`,
/// `Wp`, `Wy`, `Wz`.
pub fn parse_library(text: &str) -> Vec<Formulas> {
    let mut out: Vec<Formulas> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("[Formula") {
            out.push(Formulas::default());
            continue;
        }
        let (Some(cur), Some((k, v))) = (out.last_mut(), line.split_once('=')) else { continue };
        let v = v.trim().to_string();
        match k.trim().to_lowercase().as_str() {
            "name" => cur.name = v,
            "area" => cur.area = v,
            "ip" => cur.ip = v,
            "iy" => cur.iy = v,
            "iz" => cur.iz = v,
            "wp" => cur.wp = v,
            "wy" => cur.wy = v,
            "wz" => cur.wz = v,
            _ => {}
        }
    }
    out.retain(|f| !f.name.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * b.abs().max(1e-12)
    }

    #[test]
    fn rectangle_by_hand() {
        // 0.20 x 0.50 m beam
        let s = SHAPES[0].section("V20x50", &[0.2, 0.5]).unwrap();
        assert!(close(s.area, 0.1));
        assert!(close(s.iz, 0.2 * 0.5f64.powi(3) / 12.0)); // 2.0833e-3: strong, vertical bending
        assert!(close(s.iy, 0.5 * 0.2f64.powi(3) / 12.0)); // 3.333e-4: weak
        assert!(close(s.wz, 0.2 * 0.25 / 6.0));
        assert!(close(s.wy, 0.5 * 0.04 / 6.0));
        assert_eq!(s.kind, "G-Rectangular");
        assert!(s.ip > 0.0 && s.ip < s.iy + s.iz, "J of a rectangle is under its polar inertia");
        assert!(close(rect_j(0.3, 0.3), 0.1406 * 0.3f64.powi(4)) || (rect_j(0.3, 0.3) / 0.3f64.powi(4) - 0.1406).abs() < 1e-3);
    }

    #[test]
    fn circle_tube_and_i() {
        let c = SHAPES[2].section("c", &[0.4]).unwrap();
        assert!(close(c.area, PI * 0.04) && close(c.iz, PI * 0.4f64.powi(4) / 64.0) && close(c.ip, 2.0 * c.iz));
        let a = SHAPES[3].section("a", &[0.4, 0.3]).unwrap();
        assert!(close(a.area, PI * (0.16 - 0.09) / 4.0));
        let t = SHAPES[4].section("t", &[0.2, 0.3, 0.01]).unwrap();
        assert!(close(t.area, 0.2 * 0.3 - 0.18 * 0.28));
        assert!(close(t.iz, (0.2 * 0.3f64.powi(3) - 0.18 * 0.28f64.powi(3)) / 12.0));
        // IPE 200: b 100, h 200, tw 5.6, tf 8.5 mm -> A 28.5 cm², Iz 1943 cm⁴ (table values, the fillets are left out)
        let i = SHAPES[5].section("i", &[0.1, 0.2, 0.0056, 0.0085]).unwrap();
        assert!((i.area * 1e4 - 27.2).abs() < 0.2 && (i.iz * 1e8 - 1860.0).abs() < 60.0, "{} {}", i.area * 1e4, i.iz * 1e8);
    }

    #[test]
    fn impossible_dimensions_are_refused() {
        assert!(SHAPES[0].section("x", &[0.2, 0.0]).is_err());
        assert!(SHAPES[3].section("x", &[0.2, 0.3]).is_err());
        assert!(SHAPES[4].section("x", &[0.2, 0.3, 0.1]).is_err());
        assert!(SHAPES[5].section("x", &[0.1, 0.2, 0.2, 0.01]).is_err());
        assert!(SHAPES[0].section("x", &[0.2]).is_err());
    }

    #[test]
    fn kind_round_trip() {
        let s = SHAPES[4].section("t", &[0.2, 0.3, 0.01]).unwrap();
        let sh = of_kind(&s.kind).unwrap();
        assert_eq!(sh.name, "Rectangular tube");
        assert_eq!(dims_of(sh, &s), vec![0.2, 0.3, 0.01]);
        assert!(of_kind("Perfil").is_none());
    }

    #[test]
    fn estru3d_formulas_evaluate() {
        let v = [0.2, 0.5, 0.0, 0.0, 0.0, 0.0];
        assert!(close(eval("a*b", &v).unwrap(), 0.1));
        assert!(close(eval("a*b^3/12", &v).unwrap(), 0.2 * 0.125 / 12.0));
        assert!(close(eval("(3.1416*a*a*a*a)/64*2", &v).unwrap(), 3.1416 * 0.0016 / 64.0 * 2.0));
        assert!(close(eval("-a + 2^-1", &v).unwrap(), 0.3));
        assert_eq!(eval("", &v).unwrap(), 0.0);
        assert!(eval("a*", &v).is_err() && eval("x+1", &v).is_err() && eval("(a", &v).is_err());
        let lib = "[Formula1]\nName =  Rectangular   \nArea=   a*b\nIp=     a^3*b/12+a*b^3/12\nIy=     a^3*b/12\nIz=     a*b^3/12\nWp=\nWy=     a^2*b/8\nWz=     a*b^2/8\n";
        let f = parse_library(lib);
        assert_eq!(f.len(), 1);
        let q = f[0].props(&v).unwrap();
        assert!(close(q.area, 0.1) && close(q.iz, 0.2 * 0.125 / 12.0) && q.wp == 0.0);
    }
}
