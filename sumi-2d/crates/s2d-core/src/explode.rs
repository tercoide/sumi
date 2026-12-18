//! Explotar: una entidad reemplazada por sus partes (el `cadExplode` de Gambas).
//!
//! - INSERT: copias de las entidades de su bloque donde el insert las pone (cada celda de un MINSERT), y sus
//!   ATTRIB visibles como textos. Un nivel: los inserts dentro del bloque siguen siendo inserts (a la manera de
//!   AutoCAD; Gambas los aplana todos). Las partes de la capa "0" toman la del insert, y el color, ancho y tipo de
//!   línea PorBloque toman los del insert (la regla con que este programa los dibuja; Gambas pone cada parte en la
//!   capa del insert y deja PorBloque como está). Un insert escalado distinto en X e Y se rechaza: sus arcos y
//!   textos no pueden seguir siendo lo que son.
//! - DIMENSION: copias de las partes de su bloque, en su capa, con color y ancho PorBloque como los suyos.
//! - LWPOLYLINE: líneas y arcos. MLINE: las líneas con que se dibuja. HATCH: sus contornos como polilíneas cerradas
//!   y las líneas de su patrón (una línea de largo cero es un POINT).
//! - LEADER y MULTILEADER: sus líneas, flecha y texto (las partes de `MakePolyLine`), con color y ancho de la guía.

use glam::{DAffine2, DVec2};

use crate::drawing::Block;
use crate::entity::{Line, LwPolyline, LwVertex, Point};
use crate::transform::{self, Similarity};
use crate::{curves, geometry, lineweights, Drawing, Entity, EntityKind};

/// Las partes de una entidad explotada, con handles nuevos, y los bloques que traen (los propios de las cotas
/// copiadas).
#[derive(Debug, Default)]
pub struct Exploded {
    pub parts: Vec<Entity>,
    pub blocks: Vec<Block>,
}

/// Las partes en que se explota `e`; el error dice por qué no se puede.
pub fn explode(drw: &mut Drawing, e: &Entity) -> Result<Exploded, String> {
    let mut out = Exploded::default();
    // una parte: copia de la entidad con handle nuevo y otro género
    let part = |drw: &mut Drawing, kind: EntityKind| {
        let mut p = e.clone();
        p.handle = drw.new_handle();
        p.kind = kind;
        p
    };
    match &e.kind {
        // un INSERT: se necesita su bloque y una escala igual en X e Y
        EntityKind::Insert(i) => {
            let Some(block) = drw.blocks.get(&i.block).cloned() else { return Err(format!("The block {} isn't in the drawing", i.block)) };
            let (sx, sy) = (i.scale.x, i.scale.y);
            if sx == 0.0 || sy == 0.0 || (sx.abs() - sy.abs()).abs() > 1e-9 * sx.abs().max(sy.abs()) {
                return Err("Can't explode an insert scaled differently in X and Y".into());
            }
            // cada celda (un MINSERT repite el bloque en filas y columnas)
            for row in 0..i.rows.max(1) {
                for col in 0..i.columns.max(1) {
                    let offset = DVec2::new(col as f64 * i.column_spacing, row as f64 * i.row_spacing);
                    // la matriz del bloque al dibujo: base al origen, escala, desplazamiento de la celda, giro y punto de inserción
                    let m = DAffine2::from_translation(i.at.truncate())
                        * DAffine2::from_angle(i.rotation)
                        * DAffine2::from_translation(offset)
                        * DAffine2::from_scale(DVec2::new(sx, sy))
                        * DAffine2::from_translation(-block.base.truncate());
                    let t = Similarity { m };
                    // se copian las entidades visibles del bloque (los ATTDEF no)
                    for be in block.entities.values() {
                        if !be.visible || matches!(be.kind, EntityKind::Attdef(_)) {
                            continue;
                        }
                        let (mut p, own_block) = drw.duplicate(be);
                        transform::transform(&mut p, &t);
                        if let Some(mut b) = own_block {
                            for x in b.entities.values_mut() {
                                transform::transform(x, &t);
                            }
                            out.blocks.push(b);
                        }
                        // las de capa "0" toman la capa del insert
                        if p.layer == "0" {
                            p.layer = e.layer.clone();
                        }
                        by_block(&mut p, e);
                        p.paper_space = e.paper_space;
                        out.parts.push(p);
                    }
                }
            }
            // los ATTRIB visibles pasan a textos
            for a in &i.attribs {
                if let EntityKind::Attrib(at) = &a.kind {
                    if at.flags & 1 == 0 {
                        let mut p = a.clone();
                        p.handle = drw.new_handle();
                        p.kind = EntityKind::MText(at.to_mtext());
                        p.paper_space = e.paper_space;
                        out.parts.push(p);
                    }
                }
            }
        }
        // una cota: las partes de su bloque, con color y ancho PorBloque de la cota
        EntityKind::Dimension(d) => {
            let Some(block) = drw.blocks.get(&d.block).cloned() else { return Err("The dimension has nothing drawn".into()) };
            for be in block.entities.values() {
                let (mut p, own_block) = drw.duplicate(be);
                out.blocks.extend(own_block);
                p.layer = e.layer.clone();
                if p.color == 0 {
                    p.color = e.color;
                }
                if p.line_width == lineweights::BY_BLOCK {
                    p.line_width = e.line_width;
                }
                p.paper_space = e.paper_space;
                out.parts.push(p);
            }
        }
        // una polilínea: sus tramos rectos y sus arcos
        EntityKind::LwPolyline(pl) => {
            for (_, kind) in curves::polyline_parts(pl) {
                out.parts.push(part(drw, kind));
            }
        }
        // una MLINE: cada segmento de las líneas con que se dibuja
        EntityKind::MLine(_) => {
            for s in geometry::entity_shapes(drw, e).strokes {
                for w in s.points.windows(2) {
                    out.parts.push(part(drw, segment(w[0], w[1])));
                }
            }
        }
        // un achurado: sus contornos como polilíneas cerradas, sin vértices repetidos
        EntityKind::Hatch(h) => {
            let loops: Vec<Vec<DVec2>> = h.loops.iter().map(|l| l.edges.iter().flat_map(geometry::hatch_edge).collect()).collect();
            for l in &loops {
                let mut pts: Vec<DVec2> = Vec::new();
                for p in l {
                    if pts.last() != Some(p) {
                        pts.push(*p);
                    }
                }
                if pts.len() > 2 && pts.first() == pts.last() {
                    pts.pop();
                }
                if pts.len() < 2 {
                    continue;
                }
                let vertices = pts.into_iter().map(|at| LwVertex { at, ..Default::default() }).collect();
                out.parts.push(part(drw, EntityKind::LwPolyline(LwPolyline { vertices, closed: true, elevation: 0.0, constant_width: 0.0 })));
            }
            // y las líneas de su patrón, si no es sólido
            if !h.solid {
                for l in geometry::pattern_lines(&loops, &h.pattern_lines).unwrap_or_default() {
                    for w in l.windows(2) {
                        out.parts.push(part(drw, segment(w[0], w[1])));
                    }
                }
            }
        }
        // sus líneas, flecha y texto, como se dibujan; PorBloque toma el de la guía
        EntityKind::Leader(_) | EntityKind::MultiLeader(_) => {
            for mut p in crate::dimension::leader_parts(drw, e) {
                p.handle = drw.new_handle();
                p.layer = e.layer.clone();
                p.paper_space = e.paper_space;
                by_block(&mut p, e);
                out.parts.push(p);
            }
        }
        _ => return Err(format!("A {} doesn't explode", e.kind.gender())),
    }
    Ok(out)
}

/// Una línea de a a b, o un punto si son iguales (los puntos de los patrones de achurado).
fn segment(a: DVec2, b: DVec2) -> EntityKind {
    if a == b {
        EntityKind::Point(Point { at: a.extend(0.0), thickness: 0.0 })
    } else {
        EntityKind::Line(Line { start: a.extend(0.0), end: b.extend(0.0) })
    }
}

/// Lo que una parte toma PorBloque viene del insert.
fn by_block(p: &mut Entity, from: &Entity) {
    if p.color == 0 {
        p.color = from.color;
    }
    if p.line_width == lineweights::BY_BLOCK {
        p.line_width = from.line_width;
    }
    if p.line_type == "BYBLOCK" {
        p.line_type = from.line_type.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Arc, Insert};
    use glam::DVec3;

    fn ent(drw: &mut Drawing, layer: &str, color: i32, kind: EntityKind) -> Entity {
        Entity {
            handle: drw.new_handle(),
            layer: layer.into(),
            color,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        }
    }

    #[test]
    fn a_polyline_into_lines_and_arcs() {
        let mut drw = Drawing::blank();
        let pl = ent(
            &mut drw,
            "a",
            5,
            EntityKind::LwPolyline(LwPolyline {
                vertices: vec![
                    LwVertex { at: DVec2::ZERO, ..Default::default() },
                    LwVertex { at: DVec2::new(10.0, 0.0), bulge: 1.0, ..Default::default() },
                    LwVertex { at: DVec2::new(10.0, 10.0), ..Default::default() },
                ],
                closed: true,
                elevation: 0.0,
                constant_width: 0.0,
            }),
        );
        let x = explode(&mut drw, &pl).unwrap();
        let kinds: Vec<&str> = x.parts.iter().map(|p| p.kind.gender()).collect();
        assert_eq!(kinds, ["LINE", "ARC", "LINE"]);
        assert!(x.parts.iter().all(|p| p.layer == "a" && p.color == 5 && p.handle != pl.handle));
        let EntityKind::Arc(a) = &x.parts[1].kind else { panic!() };
        assert!(a.center.truncate().distance(DVec2::new(10.0, 5.0)) < 1e-9 && (a.radius - 5.0).abs() < 1e-9);
    }

    #[test]
    fn an_insert_into_its_blocks_entities() {
        let mut drw = Drawing::blank();
        let mut b = Block { name: "B".into(), base: DVec3::new(1.0, 0.0, 0.0), ..Default::default() };
        let l = ent(&mut drw, "0", 0, EntityKind::Line(Line { start: DVec3::new(1.0, 0.0, 0.0), end: DVec3::new(3.0, 0.0, 0.0) }));
        let a = ent(&mut drw, "mine", 1, EntityKind::Arc(Arc { center: DVec3::new(1.0, 0.0, 0.0), radius: 1.0, start_angle: 0.0, end_angle: 1.0 }));
        b.entities.insert(l.handle, l);
        b.entities.insert(a.handle, a);
        drw.blocks.insert("B".into(), b);
        let insert = |scale: DVec3| Insert { block: "B".into(), at: DVec3::new(10.0, 10.0, 0.0), scale, rotation: std::f64::consts::FRAC_PI_2, attribs: vec![], columns: 1, rows: 1, column_spacing: 0.0, row_spacing: 0.0 };
        let i = ent(&mut drw, "ins", 4, EntityKind::Insert(insert(DVec3::new(2.0, 2.0, 1.0))));
        let x = explode(&mut drw, &i).unwrap();
        assert_eq!(x.parts.len(), 2);
        // la línea desde el punto base, de 4 de largo, girada hacia arriba
        let EntityKind::Line(l) = &x.parts[0].kind else { panic!() };
        assert!(l.start.truncate().distance(DVec2::new(10.0, 10.0)) < 1e-9 && l.end.truncate().distance(DVec2::new(10.0, 14.0)) < 1e-9, "{l:?}");
        // la capa 0 y PorBloque toman los del insert; el arco conserva los suyos
        assert_eq!((x.parts[0].layer.as_str(), x.parts[0].color), ("ins", 4));
        assert_eq!((x.parts[1].layer.as_str(), x.parts[1].color), ("mine", 1));
        let EntityKind::Arc(a) = &x.parts[1].kind else { panic!() };
        assert!((a.radius - 2.0).abs() < 1e-12);
        // escalado distinto en X e Y: se rechaza
        let i = ent(&mut drw, "ins", 4, EntityKind::Insert(insert(DVec3::new(2.0, 1.0, 1.0))));
        assert!(explode(&mut drw, &i).is_err());
    }

    #[test]
    fn leaders_into_lines_arrow_and_text() {
        use crate::entity::{Leader, LeaderBranch, MultiLeader};
        use glam::DVec2;
        let mut drw = Drawing::blank();
        let l = ent(&mut drw, "notes", 3, EntityKind::Leader(Leader {
            points: vec![DVec3::ZERO, DVec3::new(10.0, 10.0, 0.0), DVec3::new(20.0, 10.0, 0.0)],
            style: "standard".into(),
            arrow: true,
            spline: false,
            creation: 3,
            hook_direction: -1,
            hook: -1,
            text_height: 0.0,
            text_width: 0.0,
            annotation: crate::Handle(0),
        }));
        let x = explode(&mut drw, &l).unwrap();
        let lines = x.parts.iter().filter(|p| matches!(p.kind, EntityKind::Line(_))).count();
        let arrows = x.parts.iter().filter(|p| matches!(p.kind, EntityKind::Solid(_))).count();
        assert_eq!((lines, arrows), (2, 1));
        assert!(x.parts.iter().all(|p| p.layer == "notes" && p.color == 3));

        let m = ent(&mut drw, "0", 1, EntityKind::MultiLeader(MultiLeader {
            style: "Standard".into(),
            text_at: DVec3::new(25.0, 12.0, 0.0),
            text: "Note".into(),
            text_height: 2.5,
            text_attachment: 4,
            text_direction: DVec2::X,
            arrow_size: 2.5,
            landing_gap: 1.0,
            dogleg_length: 4.0,
            scale: 1.0,
            has_dogleg: true,
            has_landing: true,
            leader_type: 1,
            branches: vec![LeaderBranch { connection: DVec3::new(20.0, 10.0, 0.0), dogleg_direction: DVec2::X, dogleg_length: 4.0, lines: vec![vec![DVec3::ZERO]] }],
        }));
        let x = explode(&mut drw, &m).unwrap();
        let kinds: Vec<&str> = x.parts.iter().map(|p| p.kind.gender()).collect();
        // la línea hasta el descanso, la flecha, el codo, el texto
        assert_eq!(kinds, ["LINE", "SOLID", "LINE", "MTEXT"]);
    }
}
