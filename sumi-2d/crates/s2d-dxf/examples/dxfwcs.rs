//! Puntos del mundo de las entidades que pueden verse desde abajo, para verificar la conversión OCS contra otro lector:
//! puntos inicial / final de arcos y elipses, centros de círculos, vértices de LWPOLYLINE, sólo el Modelo, ordenados por handle.
//!   cargo run --release -p s2d-dxf --example dxfwcs -- file.dxf

use s2d_core::EntityKind;

fn main() {
    let path = std::env::args().nth(1).expect("a DXF file");
    let d = s2d_dxf::read_dxf(std::path::Path::new(&path)).expect("readable").drawing;
    let f = |v: f64| format!("{:.5}", v + 0.0);
    let mut out = Vec::new();
    for e in d.blocks["*Model_Space"].entities.values() {
        let line = match &e.kind {
            EntityKind::Circle(c) => format!("CIRCLE {} {}", f(c.center.x), f(c.center.y)),
            EntityKind::Arc(a) => {
                let p = |t: f64| (a.center.x + a.radius * t.cos(), a.center.y + a.radius * t.sin());
                let (s, e2) = (p(a.start_angle), p(a.end_angle));
                format!("ARC {} {} {} {}", f(s.0), f(s.1), f(e2.0), f(e2.1))
            }
            EntityKind::Ellipse(el) => {
                let minor = glam::DVec3::Z.cross(el.major_axis) * el.ratio;
                let p = |t: f64| el.center + el.major_axis * t.cos() + minor * t.sin();
                let (s, e2) = (p(el.start_param), p(el.end_param));
                format!("ELLIPSE {} {} {} {}", f(s.x), f(s.y), f(e2.x), f(e2.y))
            }
            EntityKind::LwPolyline(p) => {
                let v: Vec<String> = p.vertices.iter().flat_map(|v| [f(v.at.x), f(v.at.y)]).collect();
                format!("LWPOLYLINE {}", v.join(" "))
            }
            _ => continue,
        };
        out.push((e.handle.0, line));
    }
    out.sort();
    for (h, l) in out {
        println!("{h:X} {l}");
    }
}
