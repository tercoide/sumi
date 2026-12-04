//! Selection by a window or a polygon on the screen, Gambas sumi-e's `ScreenSelect`: what is seen of each entity
//! (its segments, triangles and points, in the world) is projected with the camera and compared with the polygon.
//! A window takes the entities with everything inside; a crossing also those with something inside, a segment or
//! an edge that cuts the polygon, or a triangle that covers it. What is behind the camera is not inside. Every
//! entity counts, also the ones hidden behind others, as in a CAD.
//!
//! Screen coordinates are the view's (any origin, any y direction: the polygon and the projection agree).

use glam::{DMat4, DVec2, DVec3};

/// What is seen of an entity, in world coordinates.
#[derive(Debug, Default, Clone, Copy)]
pub struct Shape<'a> {
    /// Two per segment.
    pub lines: &'a [DVec3],
    /// Three per triangle.
    pub tris: &'a [DVec3],
    pub points: &'a [DVec3],
}

/// Where the view is on the screen: its corner and size, and the projection times view.
#[derive(Debug, Clone, Copy)]
pub struct Screen {
    pub vp: DMat4,
    /// The point of the screen at NDC (-1, +1): the view's top left corner.
    pub origin: DVec2,
    pub size: DVec2,
}

impl Screen {
    /// A world point on the screen (y down), None behind the camera (`ProjectAll`).
    pub fn project(&self, p: DVec3) -> Option<DVec2> {
        let c = self.vp * p.extend(1.0);
        if c.w <= 1e-12 {
            return None;
        }
        let (x, y) = (c.x / c.w, c.y / c.w);
        Some(self.origin + DVec2::new((x + 1.0) / 2.0 * self.size.x, (1.0 - y) / 2.0 * self.size.y))
    }
}

/// The rectangle between two corners as a polygon (`Rect`).
pub fn rect(a: DVec2, b: DVec2) -> Vec<DVec2> {
    vec![a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)]
}

/// Even-odd: the point is inside the polygon (`InsidePoly`).
pub fn inside_poly(p: DVec2, poly: &[DVec2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn segments_cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let d1 = (d.x - c.x) * (a.y - c.y) - (d.y - c.y) * (a.x - c.x);
    let d2 = (d.x - c.x) * (b.y - c.y) - (d.y - c.y) * (b.x - c.x);
    let d3 = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let d4 = (b.x - a.x) * (d.y - a.y) - (b.y - a.y) * (d.x - a.x);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

fn segment_crosses_poly(a: DVec2, b: DVec2, poly: &[DVec2]) -> bool {
    (0..poly.len()).any(|i| segments_cross(a, b, poly[i], poly[(i + 1) % poly.len()]))
}

/// A polygon to select with, and its box.
pub struct Window {
    poly: Vec<DVec2>,
    lo: DVec2,
    hi: DVec2,
    pub crossing: bool,
}

impl Window {
    pub fn new(poly: Vec<DVec2>, crossing: bool) -> Window {
        let lo = poly.iter().fold(DVec2::splat(f64::MAX), |a, p| a.min(*p));
        let hi = poly.iter().fold(DVec2::splat(f64::MIN), |a, p| a.max(*p));
        Window { poly, lo, hi, crossing }
    }

    fn inside(&self, p: DVec2) -> bool {
        p.x >= self.lo.x && p.x <= self.hi.x && p.y >= self.lo.y && p.y <= self.hi.y && inside_poly(p, &self.poly)
    }

    /// The entity falls inside (or crosses, for a crossing) (`Hit`).
    pub fn hit(&self, s: &Screen, shape: Shape) -> bool {
        if self.poly.len() < 3 || shape.lines.len() + shape.tris.len() + shape.points.len() == 0 {
            return false;
        }
        let all = shape.lines.iter().chain(shape.tris).chain(shape.points);
        if !self.crossing {
            return all.map(|p| s.project(*p)).all(|q| q.is_some_and(|q| self.inside(q)));
        }
        if all.filter_map(|p| s.project(*p)).any(|q| self.inside(q)) {
            return true;
        }
        for l in shape.lines.chunks_exact(2) {
            if let (Some(a), Some(b)) = (s.project(l[0]), s.project(l[1])) {
                if segment_crosses_poly(a, b, &self.poly) {
                    return true;
                }
            }
        }
        for t in shape.tris.chunks_exact(3) {
            let (Some(a), Some(b), Some(c)) = (s.project(t[0]), s.project(t[1]), s.project(t[2])) else { continue };
            if segment_crosses_poly(a, b, &self.poly) || segment_crosses_poly(b, c, &self.poly) || segment_crosses_poly(c, a, &self.poly) {
                return true;
            }
            // the triangle covers the polygon
            if inside_poly(self.poly[0], &[a, b, c]) {
                return true;
            }
        }
        false
    }
}

/// How a new selection meets the one there was (`clsEntities.SelectionCombine`): New replaces it, Add (Ctrl)
/// adds, Remove (Shift) takes away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Combine {
    New,
    Add,
    Remove,
}

impl Combine {
    /// Shift removes; Ctrl adds (and wins when both are held, as in Gambas).
    pub fn of(shift: bool, ctrl: bool) -> Combine {
        if ctrl {
            Combine::Add
        } else if shift {
            Combine::Remove
        } else {
            Combine::New
        }
    }

    /// The selection after `new` comes, in the order things were picked.
    pub fn apply(self, current: &mut Vec<usize>, new: &[usize]) {
        match self {
            Combine::New => {
                current.clear();
                current.extend_from_slice(new);
            }
            Combine::Add => {
                for &i in new {
                    if !current.contains(&i) {
                        current.push(i);
                    }
                }
            }
            Combine::Remove => current.retain(|i| !new.contains(i)),
        }
        current.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looking down -Z at the origin, a 100 x 100 px view; the world's x, y in -1..1 fill it.
    fn screen() -> Screen {
        let vp = DMat4::orthographic_rh(-1.0, 1.0, -1.0, 1.0, 0.1, 10.0) * DMat4::look_at_rh(DVec3::Z * 5.0, DVec3::ZERO, DVec3::Y);
        Screen { vp, origin: DVec2::ZERO, size: DVec2::splat(100.0) }
    }

    #[test]
    fn window_and_crossing() {
        let s = screen();
        assert!((s.project(DVec3::new(-1.0, 1.0, 0.0)).unwrap() - DVec2::ZERO).length() < 1e-9, "top left");
        // a segment from (-0.5, 0) to (0.5, 0): screen 25..75 at y 50
        let seg = [DVec3::new(-0.5, 0.0, 0.0), DVec3::new(0.5, 0.0, 0.0)];
        let line = Shape { lines: &seg, ..Default::default() };
        let w = |a: (f64, f64), b: (f64, f64), crossing| Window::new(rect(DVec2::new(a.0, a.1), DVec2::new(b.0, b.1)), crossing);
        assert!(w((20.0, 40.0), (80.0, 60.0), false).hit(&s, line), "all inside");
        assert!(!w((30.0, 40.0), (80.0, 60.0), false).hit(&s, line), "an end outside");
        assert!(w((30.0, 40.0), (80.0, 60.0), true).hit(&s, line), "crossing: something inside");
        assert!(w((40.0, 40.0), (60.0, 45.0), false).hit(&s, Shape::default()) == false);
        assert!(w((45.0, 40.0), (55.0, 48.0), true).hit(&s, line) == false, "above it");
        assert!(w((45.0, 40.0), (55.0, 60.0), true).hit(&s, Shape { lines: &[seg[0], DVec3::new(0.5, 0.0, 0.0)], ..Default::default() }), "the segment cuts it");
        // a big triangle covering a small window, no corner inside, no edge across
        let tri = [DVec3::new(-1.0, -1.0, 0.0), DVec3::new(1.0, -1.0, 0.0), DVec3::new(0.0, 1.0, 0.0)];
        assert!(w((48.0, 60.0), (52.0, 62.0), true).hit(&s, Shape { tris: &tri, ..Default::default() }));
        // behind the camera (in perspective) is never inside
        let vp = DMat4::perspective_rh(1.0, 1.0, 0.1, 100.0) * DMat4::look_at_rh(DVec3::Z * 5.0, DVec3::ZERO, DVec3::Y);
        let p = Screen { vp, ..s };
        let behind = [DVec3::new(0.0, 0.0, 20.0)];
        assert!(!w((0.0, 0.0), (100.0, 100.0), true).hit(&p, Shape { points: &behind, ..Default::default() }));
        assert!(w((0.0, 0.0), (100.0, 100.0), false).hit(&p, Shape { points: &[DVec3::ZERO], ..Default::default() }));
    }

    #[test]
    fn combining() {
        let mut sel = vec![1, 2];
        Combine::of(false, true).apply(&mut sel, &[2, 3]);
        assert_eq!(sel, [1, 2, 3]);
        Combine::of(true, false).apply(&mut sel, &[1]);
        assert_eq!(sel, [2, 3]);
        Combine::of(false, false).apply(&mut sel, &[7]);
        assert_eq!(sel, [7]);
    }
}
