//! The points the mouse catches in the Models tab (`clsMouseTracking.CheckPOI3D`): end points (a line's ends, a
//! polyline's or rectangle's vertices, the corners of a mesh's faces), midpoints (of those segments and of the
//! faces' edges), centers (of circles and arcs), and the nearest point of an edge when nothing else is near. Each
//! is on or off (`sumi.SnapMode`); the one nearest the mouse on the screen, within a few pixels, wins.

use glam::{DVec2, DVec3};
use sumi_cad::select::Screen;
use sumi_file::Entity;

pub const END: u16 = 1;
pub const MID: u16 = 2;
pub const CENTER: u16 = 4;
pub const NEAREST: u16 = 8;
/// Where two outlines cross.
pub const INTERSECTION: u16 = 16;
/// The foot of the perpendicular from the last point to an outline.
pub const PERPENDICULAR: u16 = 32;
/// The four points of a circle, arc or ellipse at 0, 90, 180 and 270 degrees.
pub const QUADRANT: u16 = 64;
/// Where a line from the last point touches a circle.
pub const TANGENT: u16 = 128;
/// A POINT entity.
pub const NODE: u16 = 256;
/// On when sumi-e starts.
pub const DEFAULT: u16 = END | MID | CENTER;

/// The bar's buttons: the snap, its name.
#[allow(dead_code)]
pub const ALL: [(u16, &str); 9] = [
    (END, "End"),
    (MID, "Mid"),
    (CENTER, "Center"),
    (NEAREST, "Nearest"),
    (INTERSECTION, "Intersection"),
    (PERPENDICULAR, "Perpendicular"),
    (QUADRANT, "Quadrant"),
    (TANGENT, "Tangent"),
    (NODE, "Node"),
];

/// The name shown by the cursor.
pub fn name(mode: u16) -> &'static str {
    match mode {
        INTERSECTION => "Intersection",
        PERPENDICULAR => "Perpendicular",
        QUADRANT => "Quadrant",
        TANGENT => "Tangent",
        NODE => "Node",
        END => "End point",
        MID => "Midpoint",
        CENTER => "Center",
        _ => "Nearest",
    }
}

fn v3(q: &[f64]) -> DVec3 {
    DVec3::new(q[0], q[1], q[2])
}

/// An entity's outline: its segments, and its points that end them.
fn segments(e: &Entity) -> Vec<(DVec3, DVec3)> {
    let pts: Vec<DVec3> = e.pts.chunks_exact(3).map(v3).collect();
    let mut out = Vec::new();
    match e.entity.as_str() {
        "LINE" if pts.len() >= 2 => out.push((pts[0], pts[1])),
        "POLYLINE" | "LWPOLYLINE" | "RECTANGLE" | "3DFACE" => {
            let closed = e.entity != "POLYLINE" && e.entity != "LWPOLYLINE" || e.iparam.as_ref().and_then(|a| a.first()).is_some_and(|i| i & 1 == 1);
            for w in pts.windows(2) {
                out.push((w[0], w[1]));
            }
            if closed && pts.len() > 2 {
                out.push((pts[pts.len() - 1], pts[0]));
            }
        }
        "MESH" => {
            for f in faces(e) {
                for i in 0..f.len() {
                    out.push((f[i], f[(i + 1) % f.len()]));
                }
            }
        }
        _ => {}
    }
    out
}

/// A MESH's faces, as the file has them (x, y, z of each corner).
pub fn faces(e: &Entity) -> Vec<Vec<DVec3>> {
    let Some(a) = e.extra.get("faces").and_then(|f| f.as_array()) else { return Vec::new() };
    a.iter()
        .filter_map(|f| f.as_array())
        .map(|f| f.iter().filter_map(|x| x.as_f64()).collect::<Vec<f64>>().chunks_exact(3).map(v3).collect())
        .collect()
}

/// The point of segment a-b nearest the ray (o, unit d).
fn nearest_on_segment(o: DVec3, d: DVec3, a: DVec3, b: DVec3) -> DVec3 {
    let u = b - a;
    let w = a - o;
    let (uu, ud, uw, dw) = (u.dot(u), u.dot(d), u.dot(w), d.dot(w));
    let den = uu - ud * ud;
    if uu < 1e-18 {
        return a;
    }
    let t = if den.abs() < 1e-12 { 0.0 } else { (ud * dw - uw) / den };
    a + u * t.clamp(0.0, 1.0)
}

/// The point the mouse catches, and its kind; `skip` leaves entities out (the ones a tool is moving).
pub fn find(entities: &[Entity], skip: &dyn Fn(usize) -> bool, screen: &Screen, mouse: DVec2, ray: (DVec3, DVec3), modes: u16, pixels: f64, from: Option<DVec3>) -> Option<(DVec3, u16)> {
    let mut best: Option<(f64, DVec3, u16)> = None;
    let mut near = |p: DVec3, kind: u16| {
        if modes & kind == 0 {
            return;
        }
        if let Some(q) = screen.project(p) {
            let dist = (q - mouse).length();
            if dist <= pixels && best.is_none_or(|(b, _, _)| dist < b) {
                best = Some((dist, p, kind));
            }
        }
    };
    let mut nearest: Option<(f64, DVec3)> = None;
    for (i, e) in entities.iter().enumerate() {
        if !e.visible || skip(i) {
            continue;
        }
        let segs = segments(e);
        match e.entity.as_str() {
            "CIRCLE" | "ARC" | "ELLIPSE" => {
                if e.pts.len() >= 3 {
                    near(v3(&e.pts), CENTER);
                    if let Some((c, u, v, r)) = round(e) {
                        for q in [c + u * r, c + v * r, c - u * r, c - v * r] {
                            near(q, QUADRANT);
                        }
                        if let Some(f) = from {
                            for q in tangents(c, u, v, r, f) {
                                near(q, TANGENT);
                            }
                        }
                    }
                }
            }
            "POINT" => {
                if e.pts.len() >= 3 {
                    near(v3(&e.pts), NODE);
                }
            }
            "MESH" => {}
            _ if segs.is_empty() => e.pts.chunks_exact(3).for_each(|q| near(v3(q), END)),
            _ => {}
        }
        for &(a, b) in &segs {
            near(a, END);
            near(b, END);
            near((a + b) / 2.0, MID);
            if let Some(f) = from {
                let u = b - a;
                if u.length_squared() > 1e-18 {
                    let t = (f - a).dot(u) / u.length_squared();
                    if (0.0..=1.0).contains(&t) {
                        near(a + u * t, PERPENDICULAR);
                    }
                }
            }
            if modes & NEAREST != 0 {
                let p = nearest_on_segment(ray.0, ray.1, a, b);
                if let Some(q) = screen.project(p) {
                    let dist = (q - mouse).length();
                    if dist <= pixels && nearest.is_none_or(|(b, _)| dist < b) {
                        nearest = Some((dist, p));
                    }
                }
            }
        }
    }
    // where two outlines cross, among those near the mouse
    if modes & INTERSECTION != 0 {
        let mut close: Vec<(DVec3, DVec3)> = Vec::new();
        for (i, e) in entities.iter().enumerate() {
            if !e.visible || skip(i) {
                continue;
            }
            for (a, b) in segments(e) {
                if let (Some(pa), Some(pb)) = (screen.project(a), screen.project(b)) {
                    if dist_to_segment(mouse, pa, pb) <= pixels * 4.0 {
                        close.push((a, b));
                    }
                }
            }
            if close.len() > 400 {
                break;
            }
        }
        for i in 0..close.len() {
            for j in i + 1..close.len() {
                if let Some(p) = crossing(close[i], close[j]) {
                    near(p, INTERSECTION);
                }
            }
        }
    }
    best.map(|(_, p, k)| (p, k)).or(nearest.map(|(_, p)| (p, NEAREST)))
}

/// A circle, arc or ellipse as its centre, its two axes in its plane and its radius.
fn round(e: &Entity) -> Option<(DVec3, DVec3, DVec3, f64)> {
    let r = *e.fparam.as_ref()?.first()?;
    let n = e.extrusion.map(|x| DVec3::new(x[0], x[1], x[2])).unwrap_or(DVec3::Y);
    let n = if n.length() > 1e-9 { n.normalize() } else { DVec3::Y };
    let (u, v) = sumi_geom::builder::plane_axes(n);
    (r > 0.0).then(|| (v3(&e.pts), u, v, r))
}

/// The two points of a circle where a line from `f` touches it.
fn tangents(c: DVec3, u: DVec3, v: DVec3, r: f64, f: DVec3) -> Vec<DVec3> {
    let d = f - c;
    let (x, y) = (d.dot(u), d.dot(v));
    let l = (x * x + y * y).sqrt();
    if l <= r * 1.0000001 {
        return Vec::new();
    }
    let base = y.atan2(x);
    let off = (r / l).acos();
    [base + off, base - off].iter().map(|a| c + (u * a.cos() + v * a.sin()) * r).collect()
}

fn dist_to_segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = if ab.length_squared() < 1e-12 { 0.0 } else { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
    (p - (a + ab * t)).length()
}

/// Where two segments meet (within a hair), if they do.
fn crossing(s: (DVec3, DVec3), t: (DVec3, DVec3)) -> Option<DVec3> {
    let (d1, d2) = (s.1 - s.0, t.1 - t.0);
    let n = d1.cross(d2);
    let den = n.length_squared();
    if den < 1e-18 {
        return None;
    }
    let w = t.0 - s.0;
    let a = w.cross(d2).dot(n) / den;
    let b = w.cross(d1).dot(n) / den;
    if !(0.0..=1.0).contains(&a) || !(0.0..=1.0).contains(&b) {
        return None;
    }
    let (p, q) = (s.0 + d1 * a, t.0 + d2 * b);
    ((p - q).length() < 1e-6 * (1.0 + d1.length() + d2.length())).then_some((p + q) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DMat4;

    /// Looking down at the ground from above: x right, -z up the screen, 100 px a meter, the origin at (100, 100).
    fn screen() -> Screen {
        let vp = DMat4::orthographic_rh(-1.0, 1.0, -1.0, 1.0, 0.1, 100.0) * DMat4::look_at_rh(DVec3::new(0.0, 10.0, 0.0), DVec3::ZERO, DVec3::NEG_Z);
        Screen { vp, origin: DVec2::ZERO, size: DVec2::splat(200.0) }
    }

    fn ent(j: serde_json::Value) -> Entity {
        serde_json::from_value(j).unwrap()
    }

    #[test]
    fn end_mid_center_nearest() {
        let s = screen();
        let es = vec![
            ent(serde_json::json!({"entity": "LINE", "pts": [0, 0, 0, 0.8, 0, 0]})),
            ent(serde_json::json!({"entity": "CIRCLE", "pts": [-0.5, 0, 0.5], "fparam": [0.2]})),
        ];
        let at = |x: f64, z: f64| {
            let m = s.project(DVec3::new(x, 0.0, z)).unwrap();
            (m, (DVec3::new(x, 10.0, z), DVec3::NEG_Y))
        };
        let none = |_: usize| false;
        let (m, r) = at(0.78, 0.01);
        assert_eq!(find(&es, &none, &s, m, r, DEFAULT, 10.0, None), Some((DVec3::new(0.8, 0.0, 0.0), END)));
        let (m, r) = at(0.41, 0.0);
        assert_eq!(find(&es, &none, &s, m, r, DEFAULT, 10.0, None).map(|x| x.1), Some(MID));
        let (m, r) = at(-0.47, 0.5);
        assert_eq!(find(&es, &none, &s, m, r, DEFAULT, 10.0, None).map(|x| x.1), Some(CENTER));
        // between: nothing, unless Nearest is on
        let (m, r) = at(0.2, 0.02);
        assert_eq!(find(&es, &none, &s, m, r, DEFAULT, 10.0, None), None);
        let (p, k) = find(&es, &none, &s, m, r, DEFAULT | NEAREST, 10.0, None).unwrap();
        assert!(k == NEAREST && (p - DVec3::new(0.2, 0.0, 0.0)).length() < 1e-9, "{p}");
        // off, or skipped
        let (m, r) = at(0.78, 0.0);
        assert_eq!(find(&es, &none, &s, m, r, MID, 10.0, None), None);
        assert_eq!(find(&es, &|i| i == 0, &s, m, r, DEFAULT, 10.0, None), None);
    }

    #[test]
    fn the_other_snaps() {
        let s = screen();
        let es = vec![
            ent(serde_json::json!({"entity": "LINE", "pts": [-0.8, 0, 0, 0.8, 0, 0]})),
            ent(serde_json::json!({"entity": "LINE", "pts": [0.3, 0, -0.5, 0.3, 0, 0.5]})),
            ent(serde_json::json!({"entity": "CIRCLE", "pts": [-0.5, 0, 0.6], "fparam": [0.2]})),
            ent(serde_json::json!({"entity": "POINT", "pts": [0.6, 0, 0.6]})),
        ];
        let none = |_: usize| false;
        let at = |x: f64, z: f64| {
            let m = s.project(DVec3::new(x, 0.0, z)).unwrap();
            (m, (DVec3::new(x, 10.0, z), DVec3::NEG_Y))
        };
        let (m, r) = at(0.31, 0.01);
        let (p, k) = find(&es, &none, &s, m, r, INTERSECTION, 10.0, None).unwrap();
        assert!(k == INTERSECTION && (p - DVec3::new(0.3, 0.0, 0.0)).length() < 1e-9, "{p}");
        let (m, r) = at(0.6, 0.6);
        assert_eq!(find(&es, &none, &s, m, r, NODE, 10.0, None).map(|x| x.1), Some(NODE));
        // a quadrant of the circle: its point at 0 or 180 degrees along its plane's first axis
        let (m, r) = at(-0.3, 0.6);
        let q = find(&es, &none, &s, m, r, QUADRANT, 10.0, None);
        let q2 = { let (m, r) = at(-0.7, 0.6); find(&es, &none, &s, m, r, QUADRANT, 10.0, None) };
        let q3 = { let (m, r) = at(-0.5, 0.8); find(&es, &none, &s, m, r, QUADRANT, 10.0, None) };
        let q4 = { let (m, r) = at(-0.5, 0.4); find(&es, &none, &s, m, r, QUADRANT, 10.0, None) };
        assert!([q, q2, q3, q4].iter().all(|x| x.is_some_and(|x| x.1 == QUADRANT)), "{q:?} {q2:?} {q3:?} {q4:?}");
        // the foot of the perpendicular from (0.5, 0, 0.7) to the first line is (0.5, 0, 0)
        let (m, r) = at(0.5, 0.01);
        let (p, k) = find(&es[..1], &none, &s, m, r, PERPENDICULAR, 10.0, Some(DVec3::new(0.5, 0.0, 0.7))).unwrap();
        assert!(k == PERPENDICULAR && (p - DVec3::new(0.5, 0.0, 0.0)).length() < 1e-9);
        // tangent from (0.5, 0, 0.6): the touching points are 90 degrees from the radius to them
        let f = DVec3::new(0.5, 0.0, 0.6);
        let c = DVec3::new(-0.5, 0.0, 0.6);
        let t = tangents(c, DVec3::X, DVec3::Z, 0.2, f);
        assert_eq!(t.len(), 2);
        for p in t {
            assert!(((p - c).dot(p - f)).abs() < 1e-9);
        }
    }
}
