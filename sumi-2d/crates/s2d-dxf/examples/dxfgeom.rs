//! Imprime la geometría de cada entidad del Modelo que conoce el lector, una línea por entidad ordenada por handle, redondeada a
//! 6 decimales (ángulos en grados), para comparar con otro lector:
//!   cargo run --release -p s2d-dxf --example dxfgeom -- [--blocks] file.dxf|file.gcd
//! `--blocks`: las entidades de cada bloque, cada línea empezando con el nombre del bloque.

use s2d_core::EntityKind;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let all_blocks = args.iter().any(|a| a == "--blocks");
    args.retain(|a| a != "--blocks");
    let path = args.first().expect("a DXF file");
    let path = std::path::Path::new(path);
    let loaded = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gcd")) {
        s2d_dxf::read_gcd(path)
    } else {
        s2d_dxf::read_dxf(path)
    }
    .expect("readable");
    let mut lines: Vec<(String, u64, String)> = Vec::new();
    for b in loaded.drawing.blocks.values() {
        if !all_blocks && b.name != "*Model_Space" {
            continue;
        }
        let prefix = if all_blocks { format!("{} ", b.name.to_uppercase()) } else { String::new() };
        for e in b.entities.values() {
            if let Some(l) = line(&e.kind) {
                lines.push((prefix.clone(), e.handle.0, l));
            }
        }
    }
    lines.sort();
    for (p, h, l) in lines {
        println!("{p}{h:X} {l}");
    }
}

fn n(v: &[f64]) -> String {
    v.iter().map(|x| format!("{:.6}", x + 0.0)).collect::<Vec<_>>().join(" ")
}

fn line(k: &EntityKind) -> Option<String> {
    Some(match k {
        EntityKind::Line(l) => format!("LINE {}", n(&[l.start.x, l.start.y, l.end.x, l.end.y])),
        EntityKind::Circle(c) => format!("CIRCLE {}", n(&[c.center.x, c.center.y, c.radius])),
        EntityKind::Arc(a) => format!(
            "ARC {}",
            n(&[a.center.x, a.center.y, a.radius, a.start_angle.to_degrees(), a.end_angle.to_degrees()])
        ),
        EntityKind::Ellipse(e) => format!(
            "ELLIPSE {}",
            n(&[e.center.x, e.center.y, e.major_axis.x, e.major_axis.y, e.ratio, e.start_param, e.end_param])
        ),
        EntityKind::LwPolyline(p) => {
            let mut v = vec![if p.closed { 1.0 } else { 0.0 }];
            for x in &p.vertices {
                v.extend([x.at.x, x.at.y, x.bulge]);
            }
            format!("LWPOLYLINE {}", n(&v))
        }
        EntityKind::Point(p) => format!("POINT {}", n(&[p.at.x, p.at.y])),
        EntityKind::Polyline(p) => {
            let mut v = vec![p.flags as f64];
            for x in &p.vertices {
                v.extend([x.at.x, x.at.y, x.at.z, x.bulge]);
            }
            format!("POLYLINE {}", n(&v))
        }
        EntityKind::Spline(sp) => {
            let mut v = vec![sp.degree as f64, sp.flags as f64];
            v.extend(&sp.knots);
            for c in &sp.control_points {
                v.extend([c.x, c.y]);
            }
            v.extend(&sp.weights);
            format!("SPLINE {}", n(&v))
        }
        EntityKind::Insert(i) => {
            let mut s = format!(
                "INSERT {} {}",
                i.block,
                n(&[i.at.x, i.at.y, i.scale.x, i.scale.y, i.rotation.to_degrees()])
            );
            for a in &i.attribs {
                if let EntityKind::Attrib(a) = &a.kind {
                    s += &format!(" [{}={}]", a.tag, a.text);
                }
            }
            s
        }
        EntityKind::MText(m) => {
            let t = &m.content;
            let width = match t.frame {
                s2d_core::text::TextFrame::Box { width } => width,
                _ => 0.0,
            };
            format!(
                "MTEXT {} {} |{}|",
                n(&[m.at.x, m.at.y, t.height, t.rotation.to_degrees(), width]),
                t.attachment(),
                t.plain().replace('\n', "/").replace('\u{a0}', " ")
            )
        }
        EntityKind::Dimension(d) => {
            use s2d_core::entity::DimensionKind as K;
            let kind = match d.kind {
                K::Linear => 0,
                K::Aligned => 1,
                K::Angular3Point => 5,
                K::Diameter => 3,
                K::Radius => 4,
                K::Ordinate => 6,
                K::Arc => 8,
                K::LargeRadial => 9,
            };
            let mut v = vec![d.measure, d.rotation.to_degrees()];
            for p in &d.points[..7] {
                v.extend([p.x, p.y]);
            }
            let ov: Vec<String> = d.overrides.iter().map(|(n, x)| format!("{}={}", n.to_uppercase(), x.trim())).collect();
            format!(
                "DIMENSION {kind} {}|{}|{} {} |{}| {}",
                d.style,
                d.block.to_uppercase(),
                n(&v),
                d.attachment,
                d.text_override,
                ov.join(",")
            )
        }
        EntityKind::Hatch(h) => {
            use s2d_core::entity::HatchEdge as E;
            let mut s = format!(
                "HATCH {}|{}|{} {} {}",
                h.pattern,
                h.solid as i32,
                h.style,
                h.pattern_type,
                n(&[h.angle.to_degrees(), h.scale])
            );
            for l in &h.loops {
                s += &format!(" L{}", l.flags);
                for e in &l.edges {
                    s += &match e {
                        E::Polyline { vertices, closed } => {
                            let v: Vec<f64> = vertices.iter().flat_map(|v| [v.at.x, v.at.y, v.bulge]).collect();
                            format!(" P{} {}", *closed as i32, n(&v))
                        }
                        E::Line { start, end } => format!(" l {}", n(&[start.x, start.y, end.x, end.y])),
                        E::Arc { center, radius, start_angle, end_angle, ccw } => format!(
                            " a{} {}",
                            *ccw as i32,
                            n(&[center.x, center.y, *radius, start_angle.to_degrees(), end_angle.to_degrees()])
                        ),
                        E::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => format!(
                            " e{} {}",
                            *ccw as i32,
                            n(&[center.x, center.y, major_axis.x, major_axis.y, *ratio, start_angle.to_degrees(), end_angle.to_degrees()])
                        ),
                        E::Spline(sp) => {
                            let mut v = vec![sp.degree as f64, sp.flags as f64];
                            v.extend(&sp.knots);
                            v.extend(sp.control_points.iter().flat_map(|p| [p.x, p.y]));
                            v.extend(&sp.weights);
                            v.extend(sp.fit_points.iter().flat_map(|p| [p.x, p.y]));
                            format!(" s {}", n(&v))
                        }
                    };
                }
                s += &format!(" src{}", l.sources.len());
            }
            for p in &h.pattern_lines {
                let mut v = vec![p.angle.to_degrees(), p.base.x, p.base.y, p.offset.x, p.offset.y];
                v.extend(&p.dashes);
                s += &format!(" pl {}", n(&v));
            }
            for p in &h.seed_points {
                s += &format!(" seed {}", n(&[p.x, p.y]));
            }
            s
        }
        EntityKind::Leader(l) => {
            let v: Vec<f64> = l.points.iter().flat_map(|p| [p.x, p.y]).collect();
            format!("LEADER {} {}{} {} {}", l.style, l.arrow as i32, l.spline as i32, l.annotation.0, n(&v))
        }
        EntityKind::MultiLeader(m) => {
            let mut s = format!(
                "MULTILEADER |{}| {} {}",
                m.text,
                m.text_attachment,
                n(&[m.text_at.x, m.text_at.y, m.text_height, m.text_direction.x, m.text_direction.y, m.arrow_size, m.landing_gap, m.scale])
            );
            for b in &m.branches {
                s += &format!(" B {}", n(&[b.connection.x, b.connection.y, b.dogleg_direction.x, b.dogleg_direction.y, b.dogleg_length]));
                for l in &b.lines {
                    s += &format!(" L {}", n(&l.iter().flat_map(|p| [p.x, p.y]).collect::<Vec<_>>()));
                }
            }
            s
        }
        EntityKind::MLine(m) => {
            let mut s = format!("MLINE {} {} {} {}", m.style.to_uppercase(), m.justification, m.flags, n(&[m.scale]));
            for v in &m.vertices {
                s += &format!(" V {}", n(&[v.at.x, v.at.y, v.direction.x, v.direction.y, v.miter.x, v.miter.y]));
                for e in &v.element_params {
                    s += &format!(" e {}", n(e));
                }
            }
            s
        }
        EntityKind::Image(i) => format!(
            "IMAGE {} {}x{} {}",
            i.path,
            i.width_px,
            i.height_px,
            n(&[i.at.x, i.at.y, i.u.x, i.u.y, i.v.x, i.v.y])
        ),
        EntityKind::Table(i) => format!("ACAD_TABLE {} {}", i.block, n(&[i.at.x, i.at.y, i.rotation.to_degrees()])),
        EntityKind::Solid(s) => format!("SOLID {}", n(&s.corners.iter().flat_map(|c| [c.x, c.y]).collect::<Vec<_>>())),
        _ => return None,
    })
}
