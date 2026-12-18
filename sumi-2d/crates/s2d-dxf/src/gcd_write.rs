//! Las entidades como las escribe GambasCAD en su JSON (`JsonFile.EntityToJson` y el `SaveJsonData` de cada clase):
//! lo que el portapapeles lleva entre dibujos. `gcd::read_entities` las lee de vuelta.
//!
//! No se escriben: INSERT, TABLE, ATTDEF, ATTRIB, MULTILEADER, VIEWPORT (el portapapeles explota antes los inserts);
//! una LEADER pierde el texto al que apunta.

use glam::DVec3;
use serde_json::{json, Map, Value};

use s2d_core::entity::*;
use s2d_core::text::TextFrame;
use s2d_core::{geometry, Drawing, Entity, EntityKind};

/// x, y, z de cada punto, uno tras otro (`puntos.ToXYZ`).
fn xyz(points: &[DVec3]) -> Value {
    json!(points.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<f64>>())
}

/// El JSON de una entidad; None para las que no escribe.
pub fn entity_json(drw: &Drawing, e: &Entity) -> Option<Value> {
    // las propiedades comunes de toda entidad
    let mut j = Map::new();
    j.insert("entity".into(), json!(gender(&e.kind)?));
    j.insert("id".into(), json!(format!("{:X}", e.handle.0)));
    j.insert("layer".into(), json!(e.layer));
    j.insert("linetype".into(), json!(e.line_type));
    j.insert("color".into(), json!(e.color));
    j.insert("linewidth".into(), json!(e.line_width));
    if e.paper_space {
        j.insert("paperspace".into(), json!(true));
    }
    if !e.visible {
        j.insert("visible".into(), json!(false));
    }
    if e.extrusion != DVec3::Z {
        j.insert("extrusion".into(), json!([e.extrusion.x, e.extrusion.y, e.extrusion.z]));
    }
    // pts, fparam, iparam, sparam como los guarda cada clase
    let mut params = |pts: &[DVec3], fp: Vec<f64>, ip: Vec<i32>, sp: Vec<String>| {
        j.insert("pts".into(), xyz(pts));
        j.insert("fparam".into(), json!(fp));
        j.insert("iparam".into(), json!(ip));
        j.insert("sparam".into(), json!(sp));
    };
    // lo propio de cada clase
    match &e.kind {
        EntityKind::Line(l) => params(&[l.start, l.end], vec![], vec![], vec![]),
        EntityKind::Ray(r) => params(&[r.base, r.through], vec![], vec![], vec![]),
        EntityKind::Point(p) => params(&[p.at], vec![p.thickness], vec![], vec![]),
        EntityKind::Circle(c) => params(&[c.center], vec![c.radius], vec![], vec![]),
        EntityKind::Arc(a) => params(&[a.center], vec![a.radius, a.start_angle.to_degrees(), a.end_angle.to_degrees()], vec![], vec![]),
        EntityKind::Ellipse(el) => params(&[el.center, el.center + el.major_axis], vec![el.ratio, el.start_param.to_degrees(), el.end_param.to_degrees()], vec![], vec![]),
        EntityKind::LwPolyline(l) => {
            let (pts, fp, ip) = lwpolyline(l.vertices.iter().map(|v| (v.at, v.bulge)).collect(), l.closed, l.elevation);
            params(&pts, fp, ip, vec![]);
        }
        EntityKind::Solid(s) => params(&s.corners, vec![], vec![], vec![]),
        EntityKind::Face3d(f) => params(&f.corners, vec![], vec![f.invisible_edges], vec![]),
        EntityKind::Polyline(p) => {
            params(&[], vec![], vec![p.flags], vec![]);
            let vertices: Vec<Value> = p
                .vertices
                .iter()
                .map(|v| {
                    json!({
                        "entity": "VERTEX",
                        "pts": xyz(&[v.at]),
                        "fparam": [v.start_width, v.end_width, v.bulge, v.flags as f64, v.curve_direction.to_degrees(),
                                   v.face[0] as f64, v.face[1] as f64, v.face[2] as f64, v.face[3] as f64],
                    })
                })
                .collect();
            j.insert("vertices".into(), json!(vertices));
        }
        EntityKind::Spline(s) => {
            params(&[], vec![], vec![], vec![]);
            j.insert("spline".into(), spline(s));
        }
        EntityKind::MText(m) => {
            let t = &m.content;
            let dir = DVec3::new(t.rotation.cos(), t.rotation.sin(), 0.0);
            // los dos puntos de cada modo (`cadMText`): una caja de su extremo izquierdo al derecho
            let (mode, pts) = match &t.frame {
                TextFrame::Box { width } => {
                    let p0 = m.at - dir * *width * t.attach_col as f64 / 2.0;
                    (0, vec![p0, p0 + dir * *width])
                }
                TextFrame::Fit { end } => (5, vec![m.at, *end]),
                _ => (1, vec![m.at, m.at]),
            };
            j.insert("pts".into(), xyz(&pts));
            j.insert("text".into(), json!(t.to_codes(geometry::style_font(drw, &t.style))));
            j.insert("textstyle".into(), json!(t.style));
            j.insert("height".into(), json!(t.height));
            j.insert("angle".into(), json!(t.rotation));
            j.insert("attach".into(), json!(t.attachment()));
            j.insert("mode".into(), json!(mode));
            j.insert("direction".into(), json!(t.draw_direction));
            j.insert("backfill".into(), json!(t.background_fill));
            j.insert("backcolor".into(), json!(t.background_color));
        }
        EntityKind::Leader(l) => params(
            &l.points,
            vec![l.text_height, l.text_width],
            vec![l.arrow as i32, l.spline as i32, l.creation, l.hook_direction, l.hook],
            vec![String::new(), l.style.clone()],
        ),
        EntityKind::MLine(m) => params(&m.vertices.iter().map(|v| v.at).collect::<Vec<_>>(), vec![m.scale, m.justification as f64, m.flags as f64], vec![], vec![m.style.clone()]),
        EntityKind::Image(i) => {
            let (w, h) = (i.width_px as f64, i.height_px as f64);
            params(&[i.at, i.at + i.u * w, i.at + i.v * h], vec![], vec![i.width_px, i.height_px, i.flags], vec![i.path.clone()]);
        }
        EntityKind::Hatch(h) => {
            let fp = vec![h.solid as i32 as f64, h.associative as i32 as f64, h.loops.len() as f64, h.angle.to_degrees(), h.scale, h.style as f64, h.pattern_type as f64];
            params(&[], fp, vec![], vec![h.pattern.clone()]);
            let loops: Vec<Value> = h.loops.iter().map(|l| json!(l.edges.iter().map(hatch_edge).collect::<Vec<_>>())).collect();
            j.insert("loops".into(), json!(loops));
            j.insert("flag".into(), json!(h.loops.last().map_or(0, |l| l.flags)));
            j.insert("seedpoints".into(), json!(h.seed_points.iter().flat_map(|p| [p.x, p.y]).collect::<Vec<f64>>()));
            let patterns: Vec<Value> = h
                .pattern_lines
                .iter()
                .map(|p| json!({"AngleDeg": p.angle.to_degrees(), "BaseX": p.base.x, "BaseY": p.base.y, "OffsetX": p.offset.x, "OffsetY": p.offset.y, "DashLength": p.dashes}))
                .collect();
            j.insert("patterns".into(), json!(patterns));
        }
        EntityKind::Dimension(d) => {
            j.insert("dimstyle".into(), json!(d.style));
            j.insert("pts".into(), xyz(&d.points));
            // regen 1: GambasCAD arma su bloque; las otras lo llevan
            let keep = d.keep_file_block || d.kind == DimensionKind::LargeRadial;
            j.insert(
                "dim".into(),
                json!({
                    "rotation": d.rotation.to_degrees(), "oblique": d.oblique.to_degrees(), "measure": d.measure,
                    "textrotation": d.text_rotation.to_degrees(), "horizdir": d.horizontal_direction.to_degrees(),
                    "leaderlength": d.leader_length, "arcstart": d.arc_start, "arcend": d.arc_end, "jogangle": d.jog_angle,
                    "attachpoint": d.attachment, "textoverride": d.text_override, "usertext": d.user_text_position,
                    "ordinatex": d.ordinate_x, "regen": if keep { 0 } else { 1 },
                }),
            );
            if !d.overrides.is_empty() {
                let o: Map<String, Value> = d.overrides.iter().map(|(k, v)| (k.to_uppercase(), json!(v))).collect();
                j.insert("overrides".into(), Value::Object(o));
            }
            if let (true, Some(b)) = (keep, drw.blocks.get(&d.block)) {
                let entities: Vec<Value> = b.entities.values().filter_map(|x| entity_json(drw, x)).collect();
                j.insert("blockdata".into(), json!({"name": b.name, "x0": b.base.x, "y0": b.base.y, "z0": b.base.z, "Flags": b.flags, "entities": entities}));
            }
        }
        _ => return None,
    }
    Some(Value::Object(j))
}

/// Los nombres de clase (`Gender`).
fn gender(k: &EntityKind) -> Option<&'static str> {
    Some(match k {
        EntityKind::Line(_) => "LINE",
        EntityKind::Ray(_) => "RAY",
        EntityKind::Point(_) => "POINT",
        EntityKind::Circle(_) => "CIRCLE",
        EntityKind::Arc(_) => "ARC",
        EntityKind::Ellipse(_) => "ELLIPSE",
        EntityKind::LwPolyline(_) => "LWPOLYLINE",
        EntityKind::Solid(_) => "SOLID",
        EntityKind::Face3d(_) => "3DFACE",
        EntityKind::Polyline(_) => "POLYLINE",
        EntityKind::Spline(_) => "SPLINE",
        EntityKind::MText(_) => "MTEXT",
        EntityKind::Leader(_) => "LEADER",
        EntityKind::MLine(_) => "MLINE",
        EntityKind::Image(_) => "IMAGE",
        EntityKind::Hatch(_) => "HATCH",
        EntityKind::Dimension(d) => match d.kind {
            DimensionKind::Linear => "DIMENSION_LINEAR",
            DimensionKind::Aligned => "DIMENSION_ALIGNED",
            DimensionKind::Angular3Point => "DIMENSION_ANG3PT",
            DimensionKind::Radius => "DIMENSION_RADIUS",
            DimensionKind::Diameter => "DIMENSION_DIAMETER",
            DimensionKind::Ordinate => "DIMENSION_ORDINATE",
            DimensionKind::Arc => "ARC_DIMENSION",
            DimensionKind::LargeRadial => "LARGE_RADIAL_DIMENSION",
        },
        _ => return None,
    })
}

/// pts (el primer punto otra vez al final cuando es cerrada, como Gambas), fparam los bulges, iparam si es cerrada.
fn lwpolyline(v: Vec<(glam::DVec2, f64)>, closed: bool, z: f64) -> (Vec<DVec3>, Vec<f64>, Vec<i32>) {
    let mut pts: Vec<DVec3> = v.iter().map(|(p, _)| p.extend(z)).collect();
    let mut fp: Vec<f64> = v.iter().map(|(_, b)| *b).collect();
    if closed && pts.len() > 1 {
        pts.push(pts[0]);
        fp.push(0.0);
    }
    (pts, fp, vec![closed as i32])
}

/// El objeto `SPline` de Gambas.
fn spline(s: &Spline) -> Value {
    let flat = |p: &[DVec3]| p.iter().flat_map(|q| [q.x, q.y, q.z]).collect::<Vec<f64>>();
    let tangent = |t: Option<DVec3>| t.map_or(vec![], |q| vec![q.x, q.y, q.z]);
    json!({
        "Dims": 3, "Degree": s.degree, "Periodic": s.flags, "KnotValues": s.knots, "KnotTolerance": s.knot_tolerance,
        "ControlPoints": flat(&s.control_points), "ControlTolerance": s.control_tolerance, "Weigths": s.weights,
        "FitPoints": flat(&s.fit_points), "FitTolerance": s.fit_tolerance,
        "TangentInitial": tangent(s.start_tangent), "TangentFinal": tangent(s.end_tangent),
    })
}

/// Una arista de achurado como la entidad que Gambas guarda para ella.
fn hatch_edge(e: &HatchEdge) -> Value {
    let p3 = |p: glam::DVec2| p.extend(0.0);
    match e {
        HatchEdge::Line { start, end } => json!({"entity": "LINE", "pts": xyz(&[p3(*start), p3(*end)])}),
        HatchEdge::Arc { center, radius, start_angle, end_angle, ccw } => json!({
            "entity": "ARC", "pts": xyz(&[p3(*center)]),
            "fparam": [radius, start_angle.to_degrees(), end_angle.to_degrees()], "iparam": [if *ccw { 0 } else { 1 }],
        }),
        HatchEdge::Ellipse { center, major_axis, ratio, start_angle, end_angle, .. } => json!({
            "entity": "ELLIPSE", "pts": xyz(&[p3(*center), p3(*center + *major_axis)]), "fparam": [ratio, start_angle, end_angle],
        }),
        HatchEdge::Spline(s) => json!({"entity": "SPLINE", "spline": spline(s)}),
        HatchEdge::Polyline { vertices, closed } => {
            let (pts, fp, ip) = lwpolyline(vertices.iter().map(|v| (v.at, v.bulge)).collect(), *closed, 0.0);
            json!({"entity": "LWPOLYLINE", "pts": xyz(&pts), "fparam": fp, "iparam": ip})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;
    use s2d_core::text::RichText;
    use s2d_core::Handle;

    fn ent(kind: EntityKind) -> Entity {
        Entity {
            handle: Handle(0x2A),
            layer: "0".into(),
            color: 3,
            line_width: 25,
            line_type: "CONTINUOUS".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        }
    }

    #[test]
    fn written_and_read_back() {
        let drw = Drawing::blank();
        let mut content = RichText { height: 2.5, rotation: 0.5, ..RichText::new() };
        content.set_attachment(5);
        content.load("Hello\\Pworld", false);
        content.frame = TextFrame::Box { width: 30.0 };
        let kinds = vec![
            EntityKind::Line(Line { start: DVec3::new(1.0, 2.0, 0.0), end: DVec3::new(3.0, 4.0, 0.0) }),
            EntityKind::Arc(Arc { center: DVec3::ZERO, radius: 2.0, start_angle: 0.25, end_angle: 2.0 }),
            EntityKind::LwPolyline(LwPolyline {
                vertices: vec![LwVertex { at: DVec2::ZERO, bulge: 0.5, ..Default::default() }, LwVertex { at: DVec2::X, ..Default::default() }, LwVertex { at: DVec2::ONE, ..Default::default() }],
                closed: true,
                elevation: 0.0,
                constant_width: 0.0,
            }),
            EntityKind::MText(MText { at: DVec3::new(5.0, 5.0, 0.0), content }),
        ];
        let list: Vec<Value> = kinds.iter().map(|k| entity_json(&drw, &ent(k.clone())).unwrap()).collect();
        // por texto, como lo lleva el portapapeles
        let text = serde_json::to_string(&list).unwrap();
        let list: Vec<Value> = serde_json::from_str(&text).unwrap();
        let (back, _) = crate::gcd::read_entities(&drw, &list);
        assert_eq!(back.len(), 4);
        for (a, b) in kinds.iter().zip(&back) {
            assert_eq!((b.color, b.line_width, b.layer.as_str()), (3, 25, "0"));
            match (a, &b.kind) {
                (EntityKind::MText(x), EntityKind::MText(y)) => {
                    assert!((x.at - y.at).length() < 1e-9);
                    assert_eq!(x.content.plain(), y.content.plain());
                    let (TextFrame::Box { width: w1 }, TextFrame::Box { width: w2 }) = (&x.content.frame, &y.content.frame) else { panic!("not a box") };
                    assert!((w1 - w2).abs() < 1e-9);
                    assert!((x.content.rotation - y.content.rotation).abs() < 1e-12);
                }
                (EntityKind::Arc(x), EntityKind::Arc(y)) => assert!((x.start_angle - y.start_angle).abs() < 1e-12 && (x.end_angle - y.end_angle).abs() < 1e-12),
                (x, y) => assert_eq!(x, y),
            }
        }
    }
}
