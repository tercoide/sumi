//! Explode: an entity replaced by its parts (Gambas' `cadExplode`).
//!
//! - INSERT: copies of its block's entities where the insert puts them (each cell of a MINSERT), and its visible
//!   ATTRIBs as texts. One level: inserts inside the block stay inserts (AutoCAD's way; Gambas flattens them all).
//!   Parts on layer "0" take the insert's layer, ByBlock colour, width and line type take the insert's (the rule
//!   this program draws them with; Gambas puts every part on the insert's layer and leaves ByBlock as it is). An
//!   insert scaled differently in X and Y is refused: its arcs and texts can't stay what they are.
//! - DIMENSION: copies of its block's parts, on its layer, ByBlock colour and width as its own.
//! - LWPOLYLINE: lines and arcs. MLINE: the lines it is drawn with. HATCH: its boundaries as closed polylines and
//!   its pattern's lines (a line of no length is a POINT).
//! - LEADER and MULTILEADER: their lines, arrow and text (`MakePolyLine`'s parts), colour and width as the leader's.

use glam::{DAffine2, DVec2};

use crate::drawing::Block;
use crate::entity::{Line, LwPolyline, LwVertex, Point};
use crate::transform::{self, Similarity};
use crate::{curves, geometry, lineweights, Drawing, Entity, EntityKind};

/// The parts of an exploded entity, with new handles, and the blocks they bring (copied dimensions' own blocks).
#[derive(Debug, Default)]
pub struct Exploded {
    pub parts: Vec<Entity>,
    pub blocks: Vec<Block>,
}

/// The parts `e` explodes into; the error says why it doesn't.
pub fn explode(drw: &mut Drawing, e: &Entity) -> Result<Exploded, String> {
    let mut out = Exploded::default();
    let part = |drw: &mut Drawing, kind: EntityKind| {
        let mut p = e.clone();
        p.handle = drw.new_handle();
        p.kind = kind;
        p
    };
    match &e.kind {
        EntityKind::Insert(i) => {
            let Some(block) = drw.blocks.get(&i.block).cloned() else { return Err(format!("The block {} isn't in the drawing", i.block)) };
            let (sx, sy) = (i.scale.x, i.scale.y);
            if sx == 0.0 || sy == 0.0 || (sx.abs() - sy.abs()).abs() > 1e-9 * sx.abs().max(sy.abs()) {
                return Err("Can't explode an insert scaled differently in X and Y".into());
            }
            for row in 0..i.rows.max(1) {
                for col in 0..i.columns.max(1) {
                    let offset = DVec2::new(col as f64 * i.column_spacing, row as f64 * i.row_spacing);
                    let m = DAffine2::from_translation(i.at.truncate())
                        * DAffine2::from_angle(i.rotation)
                        * DAffine2::from_translation(offset)
                        * DAffine2::from_scale(DVec2::new(sx, sy))
                        * DAffine2::from_translation(-block.base.truncate());
                    let t = Similarity { m };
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
                        if p.layer == "0" {
                            p.layer = e.layer.clone();
                        }
                        by_block(&mut p, e);
                        p.paper_space = e.paper_space;
                        out.parts.push(p);
                    }
                }
            }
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
        EntityKind::LwPolyline(pl) => {
            for (_, kind) in curves::polyline_parts(pl) {
                out.parts.push(part(drw, kind));
            }
        }
        EntityKind::MLine(_) => {
            for s in geometry::entity_shapes(drw, e).strokes {
                for w in s.points.windows(2) {
                    out.parts.push(part(drw, segment(w[0], w[1])));
                }
            }
        }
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
            if !h.solid {
                for l in geometry::pattern_lines(&loops, &h.pattern_lines).unwrap_or_default() {
                    for w in l.windows(2) {
                        out.parts.push(part(drw, segment(w[0], w[1])));
                    }
                }
            }
        }
        // its lines, arrow and text, as they are drawn; ByBlock takes the leader's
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

/// A line from a to b, or a point if they are the same (the dots of hatch patterns).
fn segment(a: DVec2, b: DVec2) -> EntityKind {
    if a == b {
        EntityKind::Point(Point { at: a.extend(0.0), thickness: 0.0 })
    } else {
        EntityKind::Line(Line { start: a.extend(0.0), end: b.extend(0.0) })
    }
}

/// What a part takes ByBlock comes from the insert.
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
        // the line from the base point, 4 long, turned up
        let EntityKind::Line(l) = &x.parts[0].kind else { panic!() };
        assert!(l.start.truncate().distance(DVec2::new(10.0, 10.0)) < 1e-9 && l.end.truncate().distance(DVec2::new(10.0, 14.0)) < 1e-9, "{l:?}");
        // layer 0 and ByBlock take the insert's; the arc keeps its own
        assert_eq!((x.parts[0].layer.as_str(), x.parts[0].color), ("ins", 4));
        assert_eq!((x.parts[1].layer.as_str(), x.parts[1].color), ("mine", 1));
        let EntityKind::Arc(a) = &x.parts[1].kind else { panic!() };
        assert!((a.radius - 2.0).abs() < 1e-12);
        // scaled differently in X and Y: refused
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
        // the line to the landing, the arrow, the dogleg, the text
        assert_eq!(kinds, ["LINE", "SOLID", "LINE", "MTEXT"]);
    }
}
