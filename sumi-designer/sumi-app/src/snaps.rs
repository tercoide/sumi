//! Object snaps in the plans, as Gambas' `clsMouseTracking` points of interest: end, mid, center, quadrant,
//! tangent, intersection, apparent intersection (where two lines would cross if they went on), perpendicular,
//! nearest, insert point, node and apparent center (a closed outline's centroid). Each one is turned on in the bar
//! over the view; the nearest point on screen wins, and Nearest only when nothing else is at hand. Also the grips of
//! what is selected: a square at each point, dragged to move it.

use glam::DVec3;
use sumi_file::data::ElementData;
use sumi_file::drawing::Drawing;
use sumi_file::Entity;

use crate::doc::Doc;

pub const END: u32 = 1;
pub const MID: u32 = 2;
pub const QUADRANT: u32 = 4;
pub const TANGENT: u32 = 8;
pub const CENTER: u32 = 16;
pub const INTERSECTION: u32 = 32;
pub const PERPENDICULAR: u32 = 64;
pub const NEAREST: u32 = 128;
pub const INSERT: u32 = 256;
pub const APPARENT_CENTER: u32 = 512;
pub const NODE: u32 = 1024;
pub const APPARENT_INTERSECTION: u32 = 2048;

/// On until the user changes them
pub const DEFAULT: u32 = END | MID | CENTER | INTERSECTION | PERPENDICULAR | INSERT | NODE;

/// The bar's buttons: (snap, icon, tooltip)
pub const BUTTONS: [(u32, &str, &str); 12] = [
    (APPARENT_INTERSECTION, "cad/snap-apparent_intersection.svg", "Snap apparent intersection"),
    (CENTER, "cad/snap-center_point.svg", "Snap center"),
    (END, "cad/snap-end_point.svg", "Snap end point"),
    (APPARENT_CENTER, "cad/snap-geometric_center.svg", "Snap apparent center"),
    (INSERT, "cad/snap-insert.svg", "Snap insert point"),
    (INTERSECTION, "cad/snap-intersection.svg", "Snap intersection"),
    (MID, "cad/snap-mid_point.svg", "Snap mid point"),
    (NEAREST, "cad/snap-nearest.svg", "Snap nearest"),
    (NODE, "cad/snap-node.svg", "Snap node"),
    (PERPENDICULAR, "cad/snap-perpendicular.svg", "Snap perpendicular"),
    (QUADRANT, "cad/snap-quadrant.svg", "Snap quadrant"),
    (TANGENT, "cad/snap-tangent.svg", "Snap tangent"),
];

/// The name shown by the snapped point
pub fn name(kind: u32) -> &'static str {
    match kind {
        END => "End point",
        MID => "Mid point",
        QUADRANT => "Quadrant",
        TANGENT => "Tangent",
        CENTER => "Center",
        INTERSECTION => "Intersection",
        APPARENT_INTERSECTION => "Apparent intersection",
        PERPENDICULAR => "Perpendicular",
        NEAREST => "Nearest",
        INSERT => "Insert point",
        APPARENT_CENTER => "Apparent center",
        NODE => "Node",
        _ => "",
    }
}

/// A circle or an arc in the plan: center, radius and, for an arc, its start and end angles (radians,
/// counterclockwise on screen: x right, its y toward -Z, as the arcs are drawn)
#[derive(Clone, Copy)]
pub struct Curve {
    pub c: DVec3,
    pub r: f64,
    pub span: Option<(f64, f64)>,
}

impl Curve {
    fn at(&self, t: f64) -> DVec3 {
        self.c + DVec3::new(t.cos(), 0.0, -t.sin()) * self.r
    }

    fn angle(&self, p: DVec3) -> f64 {
        (-(p.z - self.c.z)).atan2(p.x - self.c.x)
    }

    fn holds(&self, t: f64) -> bool {
        let Some((a0, a1)) = self.span else { return true };
        let tau = std::f64::consts::TAU;
        let len = (a1 - a0).rem_euclid(tau);
        let len = if len < 1e-9 { tau } else { len };
        (t - a0).rem_euclid(tau) <= len + 1e-9
    }
}

/// What an entity offers to snap to, in the plan (y is the plan's)
#[derive(Default)]
pub struct Shape {
    pub segs: Vec<(DVec3, DVec3)>,
    pub ends: Vec<DVec3>,
    pub curves: Vec<Curve>,
    pub inserts: Vec<DVec3>,
    pub nodes: Vec<DVec3>,
    pub centroid: Option<DVec3>,
}

/// What the plan's snaps and grips need from the design's tables: each wall type's faces, as offsets across its
/// axis (side B, side A: the whole thickness with the finishes, as the plan draws it), and each section's outline.
#[derive(Default)]
pub struct Sizes {
    pub walls: std::collections::HashMap<String, (f64, f64)>,
    pub sections: std::collections::HashMap<String, Vec<glam::DVec2>>,
}

impl Sizes {
    pub fn of(p: &sumi_file::model::Project) -> Sizes {
        let ctx = sumi_geom::Ctx::new(p);
        let walls = p
            .wall_types
            .iter()
            .filter_map(|t| {
                let (core, a, b) = sumi_geom::walls::type_thickness(&ctx, &t.name)?;
                Some((t.name.clone(), (-core / 2.0 - b, core / 2.0 + a)))
            })
            .collect();
        let sections = p.sections.iter().map(|s| (s.name.clone(), sumi_geom::elements::section_outline(&ctx, &s.name))).collect();
        Sizes { walls, sections }
    }

    /// A wall's faces across its axis (side B, side A), if its type is known
    pub fn wall(&self, e: &Entity) -> Option<(f64, f64)> {
        match e.element()? {
            ElementData::Wall(w) => self.walls.get(&w.type_name).copied(),
            _ => None,
        }
    }
}

/// A wall's four corners in the plan, at height y: start on side B, start on side A, end on side B, end on side A
/// (grips 2 to 5). Side A is at +n, n = the axis turned a quarter (as the plan draws the band).
pub fn wall_corners(e: &Entity, sizes: &Sizes, y: f64) -> Option<[DVec3; 4]> {
    let (n0, n1) = sizes.wall(e)?;
    let p: Vec<DVec3> = e.points().map(|q| flat(q, y)).collect();
    if p.len() < 2 {
        return None;
    }
    let u = DVec3::new(p[1].x - p[0].x, 0.0, p[1].z - p[0].z).try_normalize()?;
    let n = DVec3::new(-u.z, 0.0, u.x);
    Some([p[0] + n * n0, p[0] + n * n1, p[1] + n * n0, p[1] + n * n1])
}

/// A column's outline in the plan at height y
fn column_outline(e: &Entity, sizes: &Sizes, y: f64) -> Option<Vec<DVec3>> {
    let ElementData::Member(m) = e.element()? else { return None };
    let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
    if p.len() < 2 {
        return None;
    }
    let [_, ya, za] = sumi_geom::elements::member_axes(p[0], p[1], m.rotation)?;
    let o = sizes.sections.get(&m.section)?;
    let mut q: Vec<DVec3> = o.iter().map(|v| p[0] + za * if m.flip != 0 { -v.x } else { v.x } + ya * v.y).collect();
    q.iter_mut().for_each(|v| v.y = y);
    (q.len() > 2).then_some(q)
}

fn flat(p: [f64; 3], y: f64) -> DVec3 {
    DVec3::new(p[0], y, p[2])
}

/// An entity's snap shape in the plan at height y: a wall also by its two faces and their four corners, a column
/// also by its outline
pub fn shape(e: &Entity, y: f64, sizes: &Sizes) -> Shape {
    let mut s = Shape::default();
    let p: Vec<DVec3> = e.points().map(|q| flat(q, y)).collect();
    if p.is_empty() {
        return s;
    }
    let chain = |s: &mut Shape, n: usize, closed: bool| {
        for i in 0..n.saturating_sub(1) {
            s.segs.push((p[i], p[i + 1]));
        }
        if closed && n > 2 {
            s.segs.push((p[n - 1], p[0]));
        }
        s.ends.extend_from_slice(&p[..n]);
    };
    match e.entity.as_str() {
        "WALL" if p.len() >= 2 => {
            chain(&mut s, 2, false);
            if let Some([b0, a0, b1, a1]) = wall_corners(e, sizes, y) {
                s.segs.extend([(b0, b1), (a0, a1), (b0, a0), (b1, a1)]);
                s.ends.extend([b0, a0, b1, a1]);
            }
        }
        "LINE" | "BEAM" | "SHEARWALL" | "STRIPFOOTING" if p.len() >= 2 => chain(&mut s, 2, false),
        // in a plan a column is its axis and its outline
        "COLUMN" => {
            s.ends.push(p[p.len() - 1]);
            if let Some(o) = column_outline(e, sizes, y) {
                for i in 0..o.len() {
                    s.segs.push((o[i], o[(i + 1) % o.len()]));
                }
                s.ends.extend(o);
            }
        }
        "POLYLINE" | "LWPOLYLINE" | "POLYGON" | "RECTANGLE" | "SPLINE" => {
            let closed = matches!(e.drawing(), Some(Drawing::Polyline { closed: true }));
            chain(&mut s, p.len(), closed);
            if closed && p.len() > 2 {
                s.centroid = centroid(&p);
            }
        }
        "CONDUIT" | "PIPE" | "AIRDUCT" => chain(&mut s, p.len(), false),
        "SLAB" if p.len() >= 4 => {
            chain(&mut s, 4, true);
            s.centroid = centroid(&p[..4]);
        }
        "CIRCLE" => {
            if let Some(Drawing::Circle { radius }) = e.drawing() {
                s.curves.push(Curve { c: p[0], r: radius, span: None });
            }
        }
        "ARC" => {
            if let Some(Drawing::Arc { radius, start, end }) = e.drawing() {
                let c = Curve { c: p[0], r: radius, span: Some((start.to_radians(), end.to_radians())) };
                s.ends.push(c.at(start.to_radians()));
                s.ends.push(c.at(end.to_radians()));
                s.curves.push(c);
            }
        }
        "NODE" | "POINT" => s.nodes.push(p[0]),
        "FOOTING" => s.nodes.push(p[0]),
        // a stair: the outline of its flights and landings, and its treads (their ends on the outline)
        "STAIR" => {
            if let Some(ElementData::Stair(d)) = e.element() {
                let sym = sumi_geom::stairs::plan_symbol(DVec3::new(p[0].x, p[0].y, p[0].z), &d);
                let at = |q: glam::DVec2| DVec3::new(q.x, y, q.y);
                for r in &sym.rings {
                    for i in 0..r.len() {
                        s.segs.push((at(r[i]), at(r[(i + 1) % r.len()])));
                    }
                    s.ends.extend(r.iter().map(|q| at(*q)));
                }
                for &(a, b) in &sym.treads {
                    s.segs.push((at(a), at(b)));
                }
            }
            s.inserts.push(p[0]);
        }
        "TEXT" | "INSERT" | "PLUMBFIX" | "ELECBOX" | "DUCT" | "LIFT" => s.inserts.push(p[0]),
        _ => {}
    }
    s
}

/// The area centroid of a flat outline in the plan
fn centroid(p: &[DVec3]) -> Option<DVec3> {
    let (mut a, mut cx, mut cz) = (0.0, 0.0, 0.0);
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        let w = u.x * v.z - v.x * u.z;
        a += w;
        cx += (u.x + v.x) * w;
        cz += (u.z + v.z) * w;
    }
    if a.abs() < 1e-12 {
        return None;
    }
    Some(DVec3::new(cx / (3.0 * a), p[0].y, cz / (3.0 * a)))
}

/// The foot of the perpendicular from p to segment ab, inside it
fn foot(p: DVec3, a: DVec3, b: DVec3) -> Option<DVec3> {
    let d = b - a;
    let l2 = d.x * d.x + d.z * d.z;
    if l2 < 1e-12 {
        return None;
    }
    let t = ((p.x - a.x) * d.x + (p.z - a.z) * d.z) / l2;
    (-1e-6..=1.0 + 1e-6).contains(&t).then(|| a + d * t)
}

/// Where the lines through ab and cd cross, with their parameters along each
fn cross(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> Option<(DVec3, f64, f64)> {
    let (u, v) = (b - a, d - c);
    let den = u.x * v.z - u.z * v.x;
    let (lu, lv) = ((u.x * u.x + u.z * u.z).sqrt(), (v.x * v.x + v.z * v.z).sqrt());
    if lu < 1e-9 || lv < 1e-9 || den.abs() < 1e-9 * lu * lv {
        return None;
    }
    let t = ((c.x - a.x) * v.z - (c.z - a.z) * v.x) / den;
    let s = ((c.x - a.x) * u.z - (c.z - a.z) * u.x) / den;
    Some((a + u * t, t, s))
}

/// Where segment ab meets a curve
fn seg_curve(a: DVec3, b: DVec3, k: &Curve) -> Vec<DVec3> {
    let d = b - a;
    let f = a - k.c;
    let qa = d.x * d.x + d.z * d.z;
    let qb = 2.0 * (f.x * d.x + f.z * d.z);
    let qc = f.x * f.x + f.z * f.z - k.r * k.r;
    let disc = qb * qb - 4.0 * qa * qc;
    if qa < 1e-12 || disc < 0.0 {
        return vec![];
    }
    let sq = disc.sqrt();
    [(-qb - sq) / (2.0 * qa), (-qb + sq) / (2.0 * qa)]
        .into_iter()
        .filter(|t| (-1e-6..=1.0 + 1e-6).contains(t))
        .map(|t| a + d * t)
        .filter(|p| k.holds(k.angle(*p)))
        .collect()
}

/// Where two curves meet
fn curve_curve(a: &Curve, b: &Curve) -> Vec<DVec3> {
    let dx = b.c.x - a.c.x;
    let dz = b.c.z - a.c.z;
    let d = (dx * dx + dz * dz).sqrt();
    if d < 1e-9 || d > a.r + b.r + 1e-9 || d < (a.r - b.r).abs() - 1e-9 {
        return vec![];
    }
    let l = (a.r * a.r - b.r * b.r + d * d) / (2.0 * d);
    let h = (a.r * a.r - l * l).max(0.0).sqrt();
    let m = DVec3::new(a.c.x + dx * l / d, a.c.y, a.c.z + dz * l / d);
    let n = DVec3::new(-dz / d, 0.0, dx / d) * h;
    [m + n, m - n].into_iter().filter(|p| a.holds(a.angle(*p)) && b.holds(b.angle(*p))).collect()
}

/// A snap found: the point, its kind and its distance on screen
pub type Hit = (DVec3, u32, f32);

/// Looks for the snap nearest `cursor` on screen (pixels, through `screen`) within `tol` pixels, among the shapes,
/// those enabled in `mask`. `base` is the tool's last point (perpendicular and tangent from it).
pub fn find(
    shapes: &[Shape],
    mask: u32,
    cursor: egui::Pos2,
    tol: f32,
    base: Option<DVec3>,
    screen: &dyn Fn(DVec3) -> Option<egui::Pos2>,
) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    let offer = |p: DVec3, kind: u32, best: &mut Option<Hit>| {
        if mask & kind == 0 {
            return;
        }
        let Some(s) = screen(p) else { return };
        let d = s.distance(cursor);
        if d <= tol && best.is_none_or(|b| d < b.2) {
            *best = Some((p, kind, d));
        }
    };
    // the segments and curves under the cursor (for intersections, perpendicular and nearest)
    let near_seg = |a: DVec3, b: DVec3| -> Option<f32> {
        let (sa, sb) = (screen(a)?, screen(b)?);
        let ab = sb - sa;
        let l2 = ab.length_sq();
        let t = if l2 < 1e-6 { 0.0 } else { ((cursor - sa).dot(ab) / l2).clamp(0.0, 1.0) };
        Some((sa + ab * t).distance(cursor))
    };
    let mut segs: Vec<(usize, DVec3, DVec3)> = Vec::new();
    let mut lines: Vec<(usize, DVec3, DVec3, f32)> = Vec::new();
    let mut curves: Vec<(usize, Curve)> = Vec::new();
    for (k, s) in shapes.iter().enumerate() {
        for &q in &s.ends {
            offer(q, END, &mut best);
        }
        for &q in &s.nodes {
            offer(q, NODE, &mut best);
        }
        for &q in &s.inserts {
            offer(q, INSERT, &mut best);
        }
        if let Some(q) = s.centroid {
            offer(q, APPARENT_CENTER, &mut best);
        }
        for &(a, b) in &s.segs {
            offer((a + b) * 0.5, MID, &mut best);
            if near_seg(a, b).is_some_and(|d| d <= tol) {
                segs.push((k, a, b));
            }
            // the line through it passes by the cursor: for apparent intersections
            if mask & APPARENT_INTERSECTION != 0 {
                if let (Some(sa), Some(sb)) = (screen(a), screen(b)) {
                    let ab = sb - sa;
                    let l = ab.length();
                    if l > 1e-3 {
                        let d = ((cursor - sa).x * ab.y - (cursor - sa).y * ab.x).abs() / l;
                        if d <= tol {
                            lines.push((k, a, b, d));
                        }
                    }
                }
            }
        }
        for c in &s.curves {
            offer(c.c, CENTER, &mut best);
            for i in 0..4 {
                let t = i as f64 * std::f64::consts::FRAC_PI_2;
                if c.holds(t) {
                    offer(c.at(t), QUADRANT, &mut best);
                }
            }
            if let Some(sc) = screen(c.c) {
                let r_px = screen(c.c + DVec3::X * c.r).map(|q| q.distance(sc)).unwrap_or(0.0);
                if (cursor.distance(sc) - r_px).abs() <= tol {
                    curves.push((k, *c));
                }
            }
            // tangent from the tool's last point
            if let Some(b) = base {
                let v = DVec3::new(b.x - c.c.x, 0.0, b.z - c.c.z);
                let d = v.length();
                if d > c.r + 1e-9 {
                    let a0 = (-v.z).atan2(v.x);
                    let da = (c.r / d).acos();
                    for t in [a0 + da, a0 - da] {
                        if c.holds(t) {
                            offer(c.at(t), TANGENT, &mut best);
                        }
                    }
                }
            }
        }
    }
    // intersections of what is under the cursor, of different entities or not touching segments of one
    segs.truncate(24);
    curves.truncate(12);
    for i in 0..segs.len() {
        for j in i + 1..segs.len() {
            let (ki, a, b) = segs[i];
            let (kj, c, d) = segs[j];
            if let Some((p, t, s)) = cross(a, b, c, d) {
                let e = 1e-6;
                let shared_end = ki == kj && ((t.abs() < e || (t - 1.0).abs() < e) && (s.abs() < e || (s - 1.0).abs() < e));
                if !shared_end && (-e..=1.0 + e).contains(&t) && (-e..=1.0 + e).contains(&s) {
                    offer(p, INTERSECTION, &mut best);
                }
            }
        }
        for (_, k) in &curves {
            for p in seg_curve(segs[i].1, segs[i].2, k) {
                offer(p, INTERSECTION, &mut best);
            }
        }
    }
    for i in 0..curves.len() {
        for j in i + 1..curves.len() {
            for p in curve_curve(&curves[i].1, &curves[j].1) {
                offer(p, INTERSECTION, &mut best);
            }
        }
    }
    // apparent intersections: where the lines passing by the cursor would cross
    lines.sort_by(|a, b| a.3.total_cmp(&b.3));
    lines.truncate(12);
    for i in 0..lines.len() {
        for j in i + 1..lines.len() {
            if lines[i].0 == lines[j].0 {
                continue;
            }
            if let Some((p, _, _)) = cross(lines[i].1, lines[i].2, lines[j].1, lines[j].2) {
                offer(p, APPARENT_INTERSECTION, &mut best);
            }
        }
    }
    // the foot of the perpendicular from the tool's last point
    if let Some(b) = base {
        for &(_, a, c) in &segs {
            if let Some(p) = foot(b, a, c) {
                if (p - b).length() > 1e-4 {
                    offer(p, PERPENDICULAR, &mut best);
                }
            }
        }
        for (_, k) in &curves {
            let v = DVec3::new(b.x - k.c.x, 0.0, b.z - k.c.z);
            if v.length() > 1e-9 {
                for t in [k.angle(b), k.angle(b) + std::f64::consts::PI] {
                    if k.holds(t) {
                        offer(k.at(t), PERPENDICULAR, &mut best);
                    }
                }
            }
        }
    }
    if best.is_some() || mask & NEAREST == 0 {
        return best;
    }
    // nearest: the point of what is under the cursor nearest it, only when no other snap is at hand
    let mut near: Option<Hit> = None;
    let pick = |q: DVec3, near: &mut Option<Hit>| {
        if let Some(s) = screen(q) {
            let d = s.distance(cursor);
            if d <= tol && near.is_none_or(|n| d < n.2) {
                *near = Some((q, NEAREST, d));
            }
        }
    };
    // the cursor in the world: from the nearest segment's screen projection
    for &(_, a, b) in &segs {
        if let (Some(sa), Some(sb)) = (screen(a), screen(b)) {
            let ab = sb - sa;
            let l2 = ab.length_sq();
            let t = if l2 < 1e-6 { 0.0 } else { ((cursor - sa).dot(ab) / l2).clamp(0.0, 1.0) } as f64;
            pick(a + (b - a) * t, &mut near);
        }
    }
    for (_, k) in &curves {
        if let Some(sc) = screen(k.c) {
            let v = cursor - sc;
            // screen y down is -Z up... the angle on screen equals the angle in the plan (x right, -Z up)
            let t = (-v.y as f64).atan2(v.x as f64);
            if k.holds(t) {
                pick(k.at(t), &mut near);
            }
        }
    }
    near
}

/// The points of an entity a grip can take, in the plan: (index of its point, where). A column: its head alone.
pub fn grips(e: &Entity, sizes: &Sizes) -> Vec<(usize, DVec3)> {
    let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
    match e.entity.as_str() {
        // a wall: its axis' ends, and its four corners (to put a face where it goes)
        "WALL" if p.len() >= 2 => {
            let mut g: Vec<(usize, DVec3)> = vec![(0, p[0]), (1, p[1])];
            if let Some(c) = wall_corners(e, sizes, p[0].y) {
                g.extend(c.into_iter().enumerate().map(|(j, q)| (2 + j, q)));
            }
            g
        }
        "COLUMN" if p.len() >= 2 => {
            let k = if p[1].y >= p[0].y { 1 } else { 0 };
            vec![(k, p[k])]
        }
        "SLAB" => p.iter().copied().enumerate().take(4).collect(),
        // their pieces are built from them, not drawn by points
        "STAIR" | "LIFT" | "MESH" | "TERRAIN" => vec![],
        _ => p.into_iter().enumerate().collect(),
    }
}

/// The node an element's point k stands on, if it has one there
fn node_of(e: &Entity, k: usize) -> Option<String> {
    let id = match e.element()? {
        ElementData::Member(m) => match k {
            0 => m.node_i,
            1 => m.node_j,
            _ => return None,
        },
        ElementData::Slab(s) => match k {
            0 => s.node1,
            1 => s.node2,
            2 => s.node3,
            3 => s.node4,
            _ => return None,
        },
        ElementData::Footing(f) if k == 0 => f.node,
        _ => return None,
    };
    (!id.is_empty()).then_some(id)
}

/// The nodes an element refers to
fn nodes_of(e: &Entity) -> Vec<String> {
    (0..4).filter_map(|k| node_of(e, k)).collect()
}

/// Moves point k of entity i to `to` in the plan (its height stays). A column moves whole, staying vertical. A
/// point on a structural node moves the node and the points of every element standing on it, so they stay joined,
/// but for what is locked: it and its nodes stay, and the point leaves them.
/// The changes as one undo step; false if nothing moved.
pub fn grip_edit(d: &mut Doc, hist: &mut crate::tools::History, i: usize, k: usize, to: DVec3) -> bool {
    // a wall's corner: its end goes where that face's corner lands on `to` (the wall's other end stays)
    if k >= 2 {
        let Some(e) = d.entities().get(i) else { return false };
        if e.entity == "WALL" {
            let Some((n0, n1)) = Sizes::of(&d.project).wall(e) else { return false };
            let (end, off) = ((k - 2) / 2, if (k - 2) % 2 == 0 { n0 } else { n1 });
            let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
            let other = q[1 - end];
            let mut at = DVec3::new(to.x, q[end].y, to.z);
            for _ in 0..4 {
                let (a, b) = if end == 0 { (at, other) } else { (other, at) };
                let Some(u) = DVec3::new(b.x - a.x, 0.0, b.z - a.z).try_normalize() else { return false };
                at = DVec3::new(to.x, q[end].y, to.z) - DVec3::new(-u.z, 0.0, u.x) * off;
            }
            return grip_edit(d, hist, i, end, at);
        }
    }
    let ents = d.entities();
    let Some(e) = ents.get(i) else { return false };
    let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
    let Some(&from) = pts.get(k) else { return false };
    let delta = DVec3::new(to.x - from.x, 0.0, to.z - from.z);
    if delta.length() < 1e-9 {
        return false;
    }
    // the points that move: (where, its node)
    let column = e.entity == "COLUMN";
    let moving: Vec<(DVec3, Option<String>)> = if column {
        pts.iter().enumerate().map(|(j, &p)| (p, node_of(e, j))).collect()
    } else {
        vec![(from, node_of(e, k))]
    };
    let close = |a: DVec3, b: DVec3| (a - b).length() < 1e-3;
    // what is locked stays, and so do the nodes it stands on: what moved leaves them (the sync gives it new ones)
    let locked = crate::parts::locked_entities(d);
    let held: std::collections::HashSet<String> = locked.iter().flat_map(|&j| nodes_of(&ents[j])).collect();
    let mut step = Vec::new();
    for (j, x) in ents.iter().enumerate() {
        let mine = j == i;
        if !mine && (locked.contains(&j) || (x.entity == "NODE" && held.contains(&x.id))) {
            continue;
        }
        let refs = nodes_of(x);
        let mut new = x.clone();
        let mut changed = false;
        for c in new.pts.chunks_exact_mut(3) {
            let p = DVec3::new(c[0], c[1], c[2]);
            let hit = moving.iter().any(|(at, node)| {
                close(p, *at)
                    && (mine
                        || node.as_ref().is_some_and(|n| (x.entity == "NODE" && &x.id == n) || refs.contains(n)))
            });
            if hit {
                c[0] += delta.x;
                c[2] += delta.z;
                changed = true;
            }
        }
        if !changed {
            continue;
        }
        // a wall's doors and windows stay where they are (they are measured from its start), and fit in it: one the
        // shortened wall cuts is pulled in from the end, one longer than the wall goes
        if mine && x.entity == "WALL" {
            if let Some(ElementData::Wall(mut w)) = new.element() {
                let q: Vec<DVec3> = new.points().map(DVec3::from).collect();
                let flat = DVec3::new(q[1].x - q[0].x, 0.0, q[1].z - q[0].z);
                let (len, axis) = (flat.length(), flat.normalize_or_zero());
                let shift = if k == 0 { (from - q[0]).dot(axis) } else { 0.0 };
                if !w.openings.trim().is_empty() && w.openings != "none" {
                    let width = |ty: &str| {
                        d.project.opening_types.iter().find(|t| t["Name"].as_str() == Some(ty)).and_then(|t| t["Width"].as_f64()).unwrap_or(0.9)
                    };
                    let kept: Vec<String> = w
                        .openings
                        .split('|')
                        .filter_map(|o| {
                            let mut v: Vec<String> = o.split(';').map(String::from).collect();
                            let Some(at) = v.get(1).and_then(|a| a.trim().parse::<f64>().ok()) else { return Some(o.to_string()) };
                            let wd = width(&v[0]);
                            if wd > len + 1e-9 {
                                return None;
                            }
                            let at = (at + shift).min(len - wd).max(0.0);
                            v[1] = format!("{}", (at * 1e4).round() / 1e4);
                            Some(v.join(";"))
                        })
                        .collect();
                    w.openings = if kept.is_empty() { String::new() } else { kept.join("|") };
                    new.set_element(&ElementData::Wall(w));
                }
            }
        }
        if let Some(data) = new.data.as_mut() {
            // copies of the position some data keep (fixtures, boxes)
            if x.pts.len() == 3 {
                for (key, v) in [("X", delta.x), ("Z", delta.z)] {
                    if let Some(q) = data.get(key).and_then(|q| q.as_f64()) {
                        data.insert(key.into(), sumi_file::data::number(q + v));
                    }
                }
            }
        }
        step.push(crate::tools::Change::Set { at: j, old: Box::new(x.clone()), new: Box::new(new) });
    }
    if step.is_empty() {
        return false;
    }
    crate::tools::apply(d, &step);
    hist.push(step);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(p: DVec3) -> Option<egui::Pos2> {
        // 100 px a meter, x right, -Z up
        Some(egui::pos2((p.x * 100.0) as f32, (p.z * 100.0) as f32))
    }

    fn seg(a: [f64; 2], b: [f64; 2]) -> Shape {
        Shape { segs: vec![(DVec3::new(a[0], 0.0, a[1]), DVec3::new(b[0], 0.0, b[1]))], ..Default::default() }
    }

    #[test]
    fn perpendicular_intersection_and_others() {
        let all = u32::MAX;
        // a wall from (0,0) to (4,0); from (1,2) the perpendicular falls at (1,0)
        let shapes = vec![seg([0.0, 0.0], [4.0, 0.0])];
        let h = find(&shapes, all, egui::pos2(103.0, 2.0), 10.0, Some(DVec3::new(1.0, 0.0, 2.0)), &screen).unwrap();
        assert_eq!(h.1, PERPENDICULAR);
        assert!((h.0 - DVec3::new(1.0, 0.0, 0.0)).length() < 1e-9);
        // off: nearest instead, on the segment under the cursor
        let h = find(&shapes, NEAREST, egui::pos2(103.0, 2.0), 10.0, Some(DVec3::new(1.0, 0.0, 2.0)), &screen).unwrap();
        assert_eq!(h.1, NEAREST);
        assert!((h.0 - DVec3::new(1.03, 0.0, 0.0)).length() < 1e-6);
        // the mid point
        let h = find(&shapes, all, egui::pos2(198.0, 1.0), 10.0, None, &screen).unwrap();
        assert_eq!(h.1, MID);
        // two crossing segments
        let shapes = vec![seg([0.0, 0.0], [4.0, 0.0]), seg([3.0, -1.0], [3.0, 2.0])];
        let h = find(&shapes, all, egui::pos2(302.0, 3.0), 10.0, None, &screen).unwrap();
        assert_eq!(h.1, INTERSECTION);
        assert!((h.0 - DVec3::new(3.0, 0.0, 0.0)).length() < 1e-9);
        // apparent: two segments that would cross at (5,0) if they went on
        let shapes = vec![seg([0.0, 0.0], [4.0, 0.0]), seg([5.0, 1.0], [5.0, 3.0])];
        let h = find(&shapes, APPARENT_INTERSECTION, egui::pos2(501.0, 1.0), 10.0, None, &screen).unwrap();
        assert_eq!(h.1, APPARENT_INTERSECTION);
        assert!((h.0 - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-9);
        // a circle: center, quadrant and tangent from a point outside
        let c = Shape { curves: vec![Curve { c: DVec3::ZERO, r: 1.0, span: None }], ..Default::default() };
        let shapes = vec![c];
        assert_eq!(find(&shapes, all, egui::pos2(1.0, 1.0), 10.0, None, &screen).unwrap().1, CENTER);
        let h = find(&shapes, all, egui::pos2(99.0, 0.0), 10.0, None, &screen).unwrap();
        assert_eq!(h.1, QUADRANT);
        let b = DVec3::new(2.0, 0.0, 0.0);
        // tangent points from (2,0): at 60 degrees, (0.5, -+0.866)
        let h = find(&shapes, TANGENT, egui::pos2(50.0, -86.0), 10.0, Some(b), &screen).unwrap();
        assert_eq!(h.1, TANGENT);
        assert!((h.0 - DVec3::new(0.5, 0.0, -0.75f64.sqrt())).length() < 1e-9);
    }

    /// Columns locked: a beam's end dragged off a column head leaves it (a new node for it); the column and its
    /// node stay
    #[test]
    fn a_grip_leaves_what_is_locked() {
        let Some(f) = crate::app::config_dir().map(|c| c.join("base/base.designer-proj")).filter(|p| p.exists()) else { return };
        let mut d = Doc::open(&f, None).unwrap();
        d.project.parts.get_or_insert_with(Default::default).locked.push("Structure/Columns".into());
        let mut h = crate::tools::History::default();
        let ents = d.entities();
        let col_nodes: std::collections::HashSet<String> = ents.iter().filter(|e| e.entity == "COLUMN").flat_map(nodes_of).collect();
        let bi = ents.iter().position(|e| e.entity == "BEAM" && node_of(e, 1).is_some_and(|n| col_nodes.contains(&n))).expect("a beam on a column");
        let nid = node_of(&ents[bi], 1).unwrap();
        let cols: Vec<(usize, Vec<f64>)> = ents.iter().enumerate().filter(|(_, e)| e.entity == "COLUMN").map(|(i, e)| (i, e.pts.clone())).collect();
        let node_at = ents.iter().find(|e| e.id == nid).unwrap().pts.clone();
        let end = DVec3::from(ents[bi].points().nth(1).unwrap());
        assert!(grip_edit(&mut d, &mut h, bi, 1, end + DVec3::new(0.4, 0.0, 0.3)));
        let beam = &d.entities()[bi];
        let p = DVec3::from(beam.points().nth(1).unwrap());
        assert!(p.distance(end + DVec3::new(0.4, 0.0, 0.3)) < 1e-9, "the beam's end moved");
        let new = node_of(beam, 1).unwrap();
        assert_ne!(new, nid, "it left the column's node");
        assert!(DVec3::from(d.entities().iter().find(|e| e.id == new).unwrap().points().next().unwrap()).distance(p) < 1e-9);
        assert_eq!(d.entities().iter().find(|e| e.id == nid).unwrap().pts, node_at, "the column's node stayed");
        for (i, pts) in &cols {
            assert_eq!(&d.entities()[*i].pts, pts, "a locked column moved");
        }
    }

    #[test]
    fn grips_stretch_a_wall_and_keep_a_beam_on_its_node() {
        use crate::tools;
        let Some(f) = crate::app::config_dir().map(|c| c.join("base/base.designer-proj")).filter(|p| p.exists()) else { return };
        let mut d = Doc::open(&f, None).unwrap();
        let mut h = tools::History::default();
        let level = d.levels.iter().position(|l| l.name == "Level 1").unwrap();
        let y = d.levels[level].elevation;
        // a wall's end, dragged 1 m further: the wall is 1 m longer, its start where it was; undo puts it back
        let w = tools::wall(&mut d, level, DVec3::new(40.0, 0.0, 40.0), DVec3::new(44.0, 0.0, 40.0));
        let wi = *tools::append(&mut d, &mut h, w).last().unwrap();
        assert!(grip_edit(&mut d, &mut h, wi, 1, DVec3::new(45.0, 0.0, 40.0)));
        let q: Vec<[f64; 3]> = d.entities()[wi].points().collect();
        assert_eq!((q[0], q[1]), ([40.0, y, 40.0], [45.0, y, 40.0]));
        h.undo(&mut d);
        assert_eq!(d.entities()[wi].points().nth(1).unwrap(), [44.0, y, 40.0]);
        // the slabs' floors follow a wall moved on them (their finishes go around it), as a full rebuild has them
        let slab_tris = |d: &Doc| -> Vec<usize> {
            d.entities().iter().enumerate().filter(|(_, e)| e.entity == "SLAB").map(|(i, _)| d.items[d.by_entity[i].unwrap()].geo.tris.len()).collect()
        };
        let on = d.entities().iter().position(|e| e.entity == "WALL" && e.points().next().is_some_and(|p| (p[1] - y).abs() < 1e-6) && !e.id.contains('~')).unwrap();
        let q: Vec<DVec3> = d.entities()[on].points().map(DVec3::from).collect();
        assert!(grip_edit(&mut d, &mut h, on, 1, q[1] - (q[1] - q[0]).normalize() * 0.6));
        let incremental = slab_tris(&d);
        d.rebuild_all();
        assert_eq!(incremental, slab_tris(&d));
        h.undo(&mut d);
        // a door 1 m from its start: the start dragged 0.5 m back, the door now 1.5 m from it, where it was
        let mut e = d.entities()[wi].clone();
        let Some(ElementData::Wall(mut w)) = e.element() else { panic!() };
        w.openings = "D1;1;0".into();
        e.set_element(&ElementData::Wall(w));
        let old = d.entities()[wi].clone();
        tools::apply(&mut d, &[tools::Change::Set { at: wi, old: Box::new(old), new: Box::new(e) }]);
        assert!(grip_edit(&mut d, &mut h, wi, 0, DVec3::new(39.5, 0.0, 40.0)));
        let Some(ElementData::Wall(w)) = d.entities()[wi].element() else { panic!() };
        assert_eq!(w.openings, "D1;1.5;0");
        // the wall shortened to 1.2 m: the door (0.9 m, unknown type) is pulled in from the end; to 0.5 m: it goes
        assert!(grip_edit(&mut d, &mut h, wi, 1, DVec3::new(40.7, 0.0, 40.0)));
        let Some(ElementData::Wall(w)) = d.entities()[wi].element() else { panic!() };
        assert_eq!(w.openings, "D1;0.3;0");
        assert!(grip_edit(&mut d, &mut h, wi, 1, DVec3::new(40.0, 0.0, 40.0)));
        let Some(ElementData::Wall(w)) = d.entities()[wi].element() else { panic!() };
        assert_eq!(w.openings, "");
        // two beams on one node: dragging one's end takes the node and the other beam's end along
        let b1 = tools::beam(&mut d, level, DVec3::new(50.0, 0.0, 50.0), DVec3::new(55.0, 0.0, 50.0));
        tools::append(&mut d, &mut h, b1);
        let b2 = tools::beam(&mut d, level, DVec3::new(55.0, 0.0, 50.0), DVec3::new(55.0, 0.0, 55.0));
        let i2 = *tools::append(&mut d, &mut h, b2).last().unwrap();
        let i1 = d.entities().iter().position(|e| e.entity == "BEAM" && e.points().next() == Some([50.0, y, 50.0])).unwrap();
        assert!(grip_edit(&mut d, &mut h, i1, 1, DVec3::new(56.0, 0.0, 50.0)));
        assert_eq!(d.entities()[i1].points().nth(1).unwrap(), [56.0, y, 50.0]);
        assert_eq!(d.entities()[i2].points().next().unwrap(), [56.0, y, 50.0]);
        let node = node_of(&d.entities()[i1], 1).unwrap();
        let n = d.entities().iter().find(|e| e.id == node).unwrap();
        assert_eq!(n.points().next().unwrap(), [56.0, y, 50.0]);
    }

    #[test]
    fn centroid_of_a_square() {
        let p = [DVec3::new(0.0, 0.0, 0.0), DVec3::new(2.0, 0.0, 0.0), DVec3::new(2.0, 0.0, 2.0), DVec3::new(0.0, 0.0, 2.0)];
        assert!((centroid(&p).unwrap() - DVec3::new(1.0, 0.0, 1.0)).length() < 1e-9);
    }

    /// A wall's four corners are grips and snaps: a corner dragged onto a point puts that face's corner there (the
    /// wall's axis half its thickness away), the other end staying; a column snaps by its outline too.
    #[test]
    fn a_wall_is_placed_by_a_face_corner() {
        use crate::tools;
        let Some(f) = crate::app::config_dir().map(|c| c.join("base/base.designer-proj")).filter(|p| p.exists()) else { return };
        let mut d = Doc::open(&f, None).unwrap();
        let mut h = tools::History::default();
        let level = d.levels.iter().position(|l| l.name == "Level 1").unwrap();
        let y = d.levels[level].elevation;
        let w = tools::wall(&mut d, level, DVec3::new(40.0, 0.0, 40.0), DVec3::new(44.0, 0.0, 40.0));
        let wi = *tools::append(&mut d, &mut h, w).last().unwrap();
        let sizes = Sizes::of(&d.project);
        let e = d.entities()[wi].clone();
        let (n0, n1) = sizes.wall(&e).expect("the current wall type is known");
        assert!(n1 > 0.0 && n0 < 0.0);
        let g = grips(&e, &sizes);
        assert_eq!(g.len(), 6);
        // drawn along +X, side A (+n) is +Z: corner 5 is the end on side A
        assert!((g[5].1 - DVec3::new(44.0, y, 40.0 + n1)).length() < 1e-9);
        let sh = shape(&e, y, &sizes);
        assert!(sh.ends.iter().any(|q| (*q - DVec3::new(40.0, y, 40.0 + n0)).length() < 1e-9));
        assert_eq!(sh.segs.len(), 5);
        // the end-A corner dragged to (45, 41): the axis end goes to (45, 41 - n1), the start stays
        assert!(grip_edit(&mut d, &mut h, wi, 5, DVec3::new(45.0, 0.0, 41.0)));
        let q: Vec<DVec3> = d.entities()[wi].points().map(DVec3::from).collect();
        assert!((q[0] - DVec3::new(40.0, y, 40.0)).length() < 1e-9);
        let c = wall_corners(&d.entities()[wi], &sizes, y).unwrap();
        assert!((c[3] - DVec3::new(45.0, y, 41.0)).length() < 1e-6, "{:?}", c[3]);
        // a column snaps by its outline: four corners besides its axis
        if let Some(col) = d.entities().iter().find(|e| e.entity == "COLUMN") {
            let sh = shape(col, y, &sizes);
            assert!(sh.ends.len() >= 5 && sh.segs.len() >= 4);
        }
    }
}
