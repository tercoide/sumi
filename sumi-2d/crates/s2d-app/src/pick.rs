//! Picking entities with the mouse: the nearest stroke or the fill under the cursor (Gambas does it on the GPU,
//! `PickBuffer`; here the strokes are few enough to test on the CPU), and window selection: from left to right
//! what is wholly inside, from right to left what crosses it (as GambasCAD's `cadSelection`).

use std::collections::{BTreeSet, HashMap};

use glam::DVec2;
use s2d_core::geometry::Shapes;
use s2d_core::Handle;

fn segment_distance(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

fn in_triangle(p: DVec2, t: &[DVec2; 3]) -> bool {
    let s = |a: DVec2, b: DVec2| (b - a).perp_dot(p - a);
    let (d1, d2, d3) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}

/// The entity nearest to `p` within `tolerance` (drawing units): strokes first, then fills under the point.
#[cfg(test)]
pub fn nearest(shapes: &Shapes, p: DVec2, tolerance: f64) -> Option<Handle> {
    nearest_in(&[shapes], p, tolerance)
}

/// `nearest` over a drawing in parts (chunks, in drawing order)
pub fn nearest_in(parts: &[&Shapes], p: DVec2, tolerance: f64) -> Option<Handle> {
    let mut best: Option<(f64, Handle)> = None;
    for s in parts.iter().flat_map(|sh| sh.strokes.iter()) {
        for w in s.points.windows(2) {
            let d = segment_distance(p, w[0], w[1]);
            if d <= tolerance && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, s.owner));
            }
        }
    }
    for d in parts.iter().flat_map(|sh| sh.dots.iter()) {
        let dist = d.at.distance(p);
        if dist <= tolerance && best.is_none_or(|(bd, _)| dist < bd) {
            best = Some((dist, d.owner));
        }
    }
    if let Some((_, h)) = best {
        return Some(h);
    }
    // the last fill drawn is on top
    parts.iter().rev().flat_map(|sh| sh.fills.iter().rev()).find(|f| f.triangles.iter().any(|t| in_triangle(p, t))).map(|f| f.owner)
}

/// The entities a window selects: `crossing` takes any that touch it, else only those wholly inside.
pub fn window(shapes: &Shapes, lo: DVec2, hi: DVec2, crossing: bool) -> BTreeSet<Handle> {
    let inside = |p: &DVec2| p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y;
    // per entity: all its points inside, any point inside
    let mut state: HashMap<Handle, (bool, bool)> = HashMap::new();
    let mut note = |h: Handle, pts: &mut dyn Iterator<Item = &DVec2>| {
        let e = state.entry(h).or_insert((true, false));
        for p in pts {
            let i = inside(p);
            e.0 &= i;
            e.1 |= i;
        }
    };
    for s in &shapes.strokes {
        note(s.owner, &mut s.points.iter());
    }
    for f in &shapes.fills {
        note(f.owner, &mut f.triangles.iter().flatten());
    }
    for d in &shapes.dots {
        note(d.owner, &mut std::iter::once(&d.at));
    }
    let mut out: BTreeSet<Handle> = state.into_iter().filter(|(_, (all, any))| if crossing { *any } else { *all }).map(|(h, _)| h).collect();
    if crossing {
        // a stroke can cross the window with no point inside it
        for s in &shapes.strokes {
            if out.contains(&s.owner) {
                continue;
            }
            if s.points.windows(2).any(|w| segment_crosses_box(w[0], w[1], lo, hi)) {
                out.insert(s.owner);
            }
        }
    }
    out
}

/// The entities a polygon selects (Gambas' `SelectionPoly`, `SelFullPoly`, `SelPartialPoly`): `crossing` takes
/// any that touch it, else only those wholly inside (no point outside and no piece crossing its sides).
pub fn polygon(shapes: &Shapes, poly: &[DVec2], crossing: bool) -> BTreeSet<Handle> {
    if poly.len() < 3 {
        return BTreeSet::new();
    }
    let inside = |p: &DVec2| inside_polygon(*p, poly);
    let crosses = |a: DVec2, b: DVec2| (0..poly.len()).any(|i| segments_cross(a, b, poly[i], poly[(i + 1) % poly.len()]));
    let mut state: HashMap<Handle, (bool, bool)> = HashMap::new();
    let mut note = |h: Handle, pts: &mut dyn Iterator<Item = &DVec2>| {
        let e = state.entry(h).or_insert((true, false));
        for p in pts {
            let i = inside(p);
            e.0 &= i;
            e.1 |= i;
        }
    };
    for s in &shapes.strokes {
        note(s.owner, &mut s.points.iter());
    }
    for f in &shapes.fills {
        note(f.owner, &mut f.triangles.iter().flatten());
    }
    for d in &shapes.dots {
        note(d.owner, &mut std::iter::once(&d.at));
    }
    // a piece crossing a side: the entity touches the polygon, and is not wholly inside a concave one
    for s in &shapes.strokes {
        if s.points.windows(2).any(|w| crosses(w[0], w[1])) {
            if let Some(e) = state.get_mut(&s.owner) {
                e.0 = false;
                e.1 = true;
            }
        }
    }
    state.into_iter().filter(|(_, (all, any))| if crossing { *any } else { *all }).map(|(h, _)| h).collect()
}

/// Even-odd rule
fn inside_polygon(p: DVec2, poly: &[DVec2]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn segment_crosses_box(a: DVec2, b: DVec2, lo: DVec2, hi: DVec2) -> bool {
    let corners = [lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y)];
    (0..4).any(|i| segments_cross(a, b, corners[i], corners[(i + 1) % 4]))
}

fn segments_cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let o = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2d_core::geometry::Stroke;

    fn shapes() -> Shapes {
        Shapes {
            strokes: vec![
                Stroke { points: vec![DVec2::ZERO, DVec2::new(10.0, 0.0)], rgb: [255; 3], owner: Handle(1), width: 0.25, pen: 0.0 },
                Stroke { points: vec![DVec2::new(2.0, 2.0), DVec2::new(3.0, 3.0)], rgb: [255; 3], owner: Handle(2), width: 0.25, pen: 0.0 },
            ],
            fills: vec![],
            dots: vec![],
            pictures: vec![],
        }
    }

    #[test]
    fn a_polygon_selects_inside_or_crossing() {
        // an L: line 2 inside, line 1 crosses its sides
        let l = [DVec2::new(1.0, 1.0), DVec2::new(5.0, 1.0), DVec2::new(5.0, 4.0), DVec2::new(1.5, 4.0)];
        assert_eq!(polygon(&shapes(), &l, false), BTreeSet::from([Handle(2)]));
        let low = [DVec2::new(1.0, -1.0), DVec2::new(5.0, -1.0), DVec2::new(5.0, 1.0)];
        assert_eq!(polygon(&shapes(), &low, true), BTreeSet::from([Handle(1)]));
        // concave: both ends inside, the middle out
        let u = [DVec2::new(-1.0, -1.0), DVec2::new(11.0, -1.0), DVec2::new(11.0, 1.0), DVec2::new(9.0, 1.0), DVec2::new(5.0, -0.5), DVec2::new(1.0, 1.0), DVec2::new(-1.0, 1.0)];
        assert!(polygon(&shapes(), &u, false).is_empty());
        assert!(polygon(&shapes(), &u[..2], true).is_empty());
    }

    #[test]
    fn picks_the_nearest_within_tolerance() {
        assert_eq!(nearest(&shapes(), DVec2::new(5.0, 0.2), 0.5), Some(Handle(1)));
        assert_eq!(nearest(&shapes(), DVec2::new(5.0, 5.0), 0.5), None);
    }

    #[test]
    fn windows_inside_and_crossing() {
        let lo = DVec2::new(1.0, -1.0);
        let hi = DVec2::new(4.0, 4.0);
        assert_eq!(window(&shapes(), lo, hi, false), BTreeSet::from([Handle(2)]));
        assert_eq!(window(&shapes(), lo, hi, true), BTreeSet::from([Handle(1), Handle(2)]));
    }
}
