//! HATCH (`cadHatch.ImportDXF`): sus lazos de aristas, líneas de patrón y puntos semilla, leídos en el orden en que
//! los escribe el DXF. Gambas buscaba hacia adelante cada código; aquí un cursor recorre la secuencia: los valores
//! obligatorios saltan hasta su código, los opcionales se toman sólo cuando vienen a continuación.

use glam::{DVec2, DVec3};
use s2d_core::entity::{Hatch, HatchEdge, HatchLoop, LwVertex, PatternLine, Spline};
use s2d_core::Handle;

use crate::tags::{self, Record, Tag};

// El cursor: los tags del registro y la posición actual.
struct Cursor<'a> {
    tags: &'a [Tag],
    at: usize,
}

impl<'a> Cursor<'a> {
    /// El próximo tag con este código, saltando los otros; None al final.
    fn seek(&mut self, code: i32) -> Option<&'a Tag> {
        let i = self.tags[self.at..].iter().position(|t| t.code == code)? + self.at;
        self.at = i + 1;
        Some(&self.tags[i])
    }

    // Lectores tipados: real y entero (0 si falta), buscando hacia adelante.
    fn f64(&mut self, code: i32) -> f64 {
        self.seek(code).map_or(0.0, Tag::f64)
    }

    fn i32(&mut self, code: i32) -> i32 {
        self.seek(code).map_or(0, Tag::i32)
    }

    /// El próximo tag sólo si tiene este código.
    fn next_if(&mut self, code: i32) -> Option<&'a Tag> {
        let t = self.tags.get(self.at).filter(|t| t.code == code)?;
        self.at += 1;
        Some(t)
    }

    // Un punto 2D: X con el código y Y con el código + 10 (como en el DXF).
    fn xy(&mut self, code: i32) -> DVec2 {
        DVec2::new(self.f64(code), self.f64(code + 10))
    }

    /// `n` valores de un código repetido; una cuenta mayor que los datos se detiene al final.
    fn many(&mut self, code: i32, n: i32) -> Vec<f64> {
        (0..n.max(0)).map_while(|_| self.seek(code).map(Tag::f64)).collect()
    }
}

// Lee un HATCH: primero el nombre del patrón y las marcas, luego los lazos, después el patrón y por último las semillas.
pub fn read(r: &Record) -> Hatch {
    let mut c = Cursor { tags: r.tags, at: 0 };
    let mut h = Hatch {
        pattern: c.seek(2).map_or(String::new(), |t| t.value.clone()),
        solid: c.i32(70) != 0,
        associative: c.i32(71) != 0,
        angle: 0.0,
        scale: 1.0,
        pattern_type: 1,
        style: 0,
        loops: Vec::new(),
        pattern_lines: Vec::new(),
        seed_points: Vec::new(),
    };
    // los lazos de contorno (91 es su cantidad)
    let loops = c.i32(91);
    for _ in 0..loops.max(0) {
        let Some(l) = read_loop(&mut c) else { break };
        h.loops.push(l);
    }
    h.style = c.i32(75);
    h.pattern_type = c.i32(76);
    // las líneas de patrón sólo existen si no es sólido
    if !h.solid {
        h.angle = c.f64(52).to_radians();
        h.scale = c.f64(41);
        c.next_if(77);
        let lines = c.i32(78);
        for _ in 0..lines.max(0) {
            let mut p = PatternLine {
                angle: c.f64(53).to_radians(),
                base: DVec2::new(c.f64(43), c.f64(44)),
                offset: DVec2::new(c.f64(45), c.f64(46)),
                dashes: Vec::new(),
            };
            let n = c.i32(79);
            p.dashes = c.many(49, n);
            h.pattern_lines.push(p);
        }
    }
    // los puntos semilla
    let seeds = c.i32(98);
    for _ in 0..seeds.max(0) {
        h.seed_points.push(c.xy(10));
    }
    h
}

// Un lazo del contorno: una polilínea (flag 2) o una lista de aristas (línea, arco, elipse, spline).
fn read_loop(c: &mut Cursor) -> Option<HatchLoop> {
    let flags = c.seek(92)?.i32();
    let mut l = HatchLoop { flags, edges: Vec::new(), sources: Vec::new() };
    if flags & 2 != 0 {
        // una polilínea: bulges (72), cerrada (73), sus vértices
        let has_bulge = c.i32(72) != 0;
        let closed = c.i32(73) != 0;
        let n = c.i32(93);
        let mut vertices = Vec::new();
        for _ in 0..n.max(0) {
            let at = c.xy(10);
            let bulge = if has_bulge { c.next_if(42).map_or(0.0, Tag::f64) } else { 0.0 };
            vertices.push(LwVertex { at, bulge, ..Default::default() });
        }
        l.edges.push(HatchEdge::Polyline { vertices, closed });
    } else {
        let n = c.i32(93);
        for _ in 0..n.max(0) {
            match c.i32(72) {
                1 => l.edges.push(HatchEdge::Line { start: c.xy(10), end: c.xy(11) }),
                2 => l.edges.push(HatchEdge::Arc {
                    center: c.xy(10),
                    radius: c.f64(40),
                    start_angle: c.f64(50).to_radians(),
                    end_angle: c.f64(51).to_radians(),
                    ccw: c.i32(73) != 0,
                }),
                3 => l.edges.push(HatchEdge::Ellipse {
                    center: c.xy(10),
                    major_axis: c.xy(11),
                    ratio: c.f64(40),
                    start_angle: c.f64(50).to_radians(),
                    end_angle: c.f64(51).to_radians(),
                    ccw: c.i32(73) != 0,
                }),
                4 => l.edges.push(HatchEdge::Spline(spline_edge(c))),
                // 0 no es una arista
                _ => {}
            }
        }
    }
    // las entidades de las que se hizo (hatches asociativos)
    if let Some(n) = c.next_if(97).map(Tag::i32) {
        for _ in 0..n.max(0) {
            if let Some(t) = c.next_if(330) {
                l.sources.push(Handle(tags::handle(&t.value)));
            }
        }
    }
    Some(l)
}

/// 94 grado, 73 racional, 74 periódica, 95 nudos, 96 puntos de control, 40 × nudos, 10/20 (+ 42 peso) × puntos de
/// control, 97 puntos de ajuste, 11/21 × puntos de ajuste, 12/22 y 13/23 tangentes.
fn spline_edge(c: &mut Cursor) -> Spline {
    let degree = c.i32(94);
    let rational = c.i32(73) != 0;
    let periodic = c.i32(74) != 0;
    let n_knots = c.i32(95);
    let n_control = c.i32(96);
    let knots = c.many(40, n_knots);
    // cada punto de control puede ir seguido de su peso (splines racionales)
    let mut control_points = Vec::new();
    let mut weights = Vec::new();
    for _ in 0..n_control.max(0) {
        control_points.push(c.xy(10).extend(0.0));
        if let Some(w) = c.next_if(42) {
            weights.push(w.f64());
        }
    }
    let mut fit_points = Vec::new();
    // el 97 es también la cantidad de entidades fuente del lazo, que sigue a la última arista: es la cantidad de
    // puntos de ajuste sólo cuando le siguen puntos de ajuste (11), o cuando es 0
    let fit_count = match (c.tags.get(c.at), c.tags.get(c.at + 1)) {
        (Some(t), next) if t.code == 97 && (t.i32() == 0 || next.is_some_and(|n| n.code == 11)) => c.next_if(97).map(Tag::i32),
        _ => None,
    };
    if let Some(n) = fit_count {
        for _ in 0..n.max(0) {
            let (Some(x), Some(y)) = (c.next_if(11), c.next_if(21)) else { break };
            fit_points.push(DVec3::new(x.f64(), y.f64(), 0.0));
        }
    }
    let tangent = |c: &mut Cursor, code: i32| {
        let x = c.next_if(code)?.f64();
        let y = c.next_if(code + 10).map_or(0.0, Tag::f64);
        Some(DVec3::new(x, y, 0.0))
    };
    let start_tangent = tangent(c, 12);
    let end_tangent = tangent(c, 13);
    Spline {
        degree,
        flags: if rational { 4 } else { 0 } | if periodic { 2 } else { 0 },
        knots,
        knot_tolerance: 1e-6,
        control_points,
        control_tolerance: 1e-6,
        weights,
        fit_points,
        fit_tolerance: 1e-6,
        start_tangent,
        end_tangent,
    }
}

#[cfg(test)]
mod tests {
    use crate::tags::{records, Tag};
    use s2d_core::entity::HatchEdge;

    #[test]
    fn edges_patterns_and_interleaved_weights() {
        let pairs = [
            (0, "HATCH"), (2, "ANSI31"), (70, "0"), (71, "1"), (91, "1"),
            (92, "1"), (93, "2"),
            (72, "2"), (10, "0"), (20, "0"), (40, "5"), (50, "180"), (51, "270"), (73, "0"),
            (72, "4"), (94, "2"), (73, "1"), (74, "0"), (95, "6"), (96, "3"),
            (40, "0"), (40, "0"), (40, "0"), (40, "1"), (40, "1"), (40, "1"),
            (10, "0"), (20, "0"), (42, "1"), (10, "1"), (20, "1"), (42, "0.7"), (10, "2"), (20, "0"), (42, "1"),
            (97, "1"), (330, "AB"),
            (75, "1"), (76, "1"), (52, "45"), (41, "2"), (77, "0"), (78, "1"),
            (53, "45"), (43, "0"), (44, "0"), (45, "-1"), (46, "1"), (79, "2"), (49, "3"), (49, "-1"),
            (98, "1"), (10, "4"), (20, "5"),
        ];
        let tags: Vec<Tag> = pairs.iter().map(|(c, v)| Tag { code: *c, value: v.to_string() }).collect();
        let h = super::read(&records(&tags)[0]);
        assert_eq!(h.loops.len(), 1);
        let l = &h.loops[0];
        assert!(matches!(l.edges[0], HatchEdge::Arc { ccw: false, radius, .. } if radius == 5.0));
        let HatchEdge::Spline(sp) = &l.edges[1] else { panic!() };
        assert_eq!(sp.control_points.len(), 3);
        assert_eq!(sp.weights, vec![1.0, 0.7, 1.0], "each control point's weight follows it");
        assert!(sp.rational());
        assert_eq!(l.sources, vec![s2d_core::Handle(0xAB)]);
        assert_eq!(h.pattern_lines[0].dashes, vec![3.0, -1.0]);
        assert!((h.angle - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
        assert_eq!(h.seed_points, vec![glam::DVec2::new(4.0, 5.0)]);
    }
}
