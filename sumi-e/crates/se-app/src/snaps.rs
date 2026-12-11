//! The points the mouse catches in the Models tab (`clsMouseTracking.CheckPOI3D`): end points (a line's ends, a
//! polyline's or rectangle's vertices, the corners of a mesh's faces), midpoints (of those segments and of the
//! faces' edges), centers (of circles and arcs), and the nearest point of an edge when nothing else is near. Each
//! is on or off (`sumi.SnapMode`); the one nearest the mouse on the screen, within a few pixels, wins.

use glam::{DVec2, DVec3};
use sumi_cad::select::Screen;
use sumi_file::Entity;

pub const END: u8 = 1;
pub const MID: u8 = 2;
pub const CENTER: u8 = 4;
pub const NEAREST: u8 = 8;
/// On when sumi-e starts.
pub const DEFAULT: u8 = END | MID | CENTER;

/// The bar's buttons: the snap, its name.
#[allow(dead_code)]
pub const ALL: [(u8, &str); 4] = [(END, "End"), (MID, "Mid"), (CENTER, "Center"), (NEAREST, "Nearest")];

/// The name shown by the cursor.
pub fn name(mode: u8) -> &'static str {
    match mode {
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
pub fn find(entities: &[Entity], skip: &dyn Fn(usize) -> bool, screen: &Screen, mouse: DVec2, ray: (DVec3, DVec3), modes: u8, pixels: f64) -> Option<(DVec3, u8)> {
    let mut best: Option<(f64, DVec3, u8)> = None;
    let mut near = |p: DVec3, kind: u8| {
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
    best.map(|(_, p, k)| (p, k)).or(nearest.map(|(_, p)| (p, NEAREST)))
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
        assert_eq!(find(&es, &none, &s, m, r, DEFAULT, 10.0), Some((DVec3::new(0.8, 0.0, 0.0), END)));
        let (m, r) = at(0.41, 0.0);
        assert_eq!(find(&es, &none, &s, m, r, DEFAULT, 10.0).map(|x| x.1), Some(MID));
        let (m, r) = at(-0.47, 0.5);
        assert_eq!(find(&es, &none, &s, m, r, DEFAULT, 10.0).map(|x| x.1), Some(CENTER));
        // between: nothing, unless Nearest is on
        let (m, r) = at(0.2, 0.02);
        assert_eq!(find(&es, &none, &s, m, r, DEFAULT, 10.0), None);
        let (p, k) = find(&es, &none, &s, m, r, DEFAULT | NEAREST, 10.0).unwrap();
        assert!(k == NEAREST && (p - DVec3::new(0.2, 0.0, 0.0)).length() < 1e-9, "{p}");
        // off, or skipped
        let (m, r) = at(0.78, 0.0);
        assert_eq!(find(&es, &none, &s, m, r, MID, 10.0), None);
        assert_eq!(find(&es, &|i| i == 0, &s, m, r, DEFAULT, 10.0), None);
    }
}
