//! Drawing, as Gambas sumi-e's `cadEntityBuilder` drives each class's `NewParameter`: the steps each shape asks for,
//! what the mouse gives at each (a point; a length, the distance from the first point; an angle around it, in the
//! plane), what is typed (a point, a number, a word) and Enter. The entity is made by `se_core::draw`.
//!
//! The steps, as the classes have them:
//! - Line: start, end. Rectangle: a corner, the opposite one.
//! - Polyline: points until Enter (ends it) or `C` (closes it); `U` takes the last point back.
//! - Circle: center, radius. Arc: center, radius [1], start angle [0], end angle [90] (counterclockwise).
//! - Parallelepiped: the top's offset from the base's center `dx,dy,dz` [0,1,0], the top's size to the base's [1]
//!   (1 a prism, 0 a pyramid), then the base's points until Enter or `C`.
//! - Sphere: center, radius [1], segments [24]. Torus: center, radius [2], tube radius [0.5], segments [24].
//!   Capsule: base point, radius [0.5], height [2], segments [24]. Tube: center, outer radius [1], wall [0.1],
//!   height [2], segments [24].
//!
//! The values in brackets are Enter's (the classes' `ParamDefault` by step; in Gambas Enter there did nothing).

use glam::DVec3;
use se_core::draw::{self, Shape, Spec};
use sumi_cad::xform;
use sumi_file::Entity;

/// What a step takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Want {
    Point,
    /// A distance from the first point (`lenght`).
    Length,
    /// Degrees around the first point, in the plane (`angle`).
    Angle,
    /// A number only typed (`float`): segments, a factor.
    Number,
    /// `dx,dy,dz` typed (`vec3`).
    Offset,
    /// What a 3D text says, typed.
    Text,
}

struct Step {
    prompt: &'static str,
    want: Want,
    default: Option<f64>,
}

macro_rules! st {
    ($p:expr, $w:ident, $d:expr) => {
        Step { prompt: $p, want: Want::$w, default: $d }
    };
}

/// The steps of a shape; the last one repeats for the shapes of many points.
fn steps(shape: Shape) -> &'static [Step] {
    match shape {
        Shape::Line => &[st!("Start point", Point, None), st!("End point", Point, None)],
        Shape::DimLinear | Shape::DimHorizontal | Shape::DimVertical | Shape::DimAligned => {
            &[st!("First point to measure", Point, None), st!("Second point", Point, None), st!("Where the dimension line goes", Point, None)]
        }
        Shape::DimRadius | Shape::DimDiameter => &[st!("Center of the circle", Point, None), st!("A point on the circle", Point, None), st!("Where the text goes", Point, None)],
        Shape::Ray => &[st!("Start point", Point, None), st!("A point on the ray", Point, None)],
        Shape::Face3d => &[st!("First corner", Point, None), st!("Next corner [Enter: end after 3 or 4]", Point, None)],
        Shape::Rectangle => &[st!("First corner", Point, None), st!("Diagonal point", Point, None)],
        Shape::Polyline => &[st!("First point", Point, None), st!("Next point [Enter: end, C: close, U: undo]", Point, None)],
        Shape::Polygon => &[st!("Center", Point, None), st!("Radius to a corner", Length, None), st!("Number of sides", Number, Some(6.0))],
        Shape::Circle => &[st!("Center", Point, None), st!("Radius", Length, None)],
        Shape::Ellipse => &[st!("Center", Point, None), st!("End of the major axis", Point, None), st!("Minor radius", Length, None)],
        Shape::Spline => &[st!("First point", Point, None), st!("Next point [Enter: end, C: close, U: undo]", Point, None)],
        Shape::Point => &[st!("Point", Point, None)],
        Shape::Nurbs => &[st!("Base point (a test patch; drag its control points afterwards)", Point, None)],
        Shape::Mesh => &[st!("First point", Point, None), st!("Next point [Enter or C: close, U: undo]", Point, None)],
        Shape::Text => &[
            st!("Insertion point", Point, None),
            st!("Angle", Angle, Some(0.0)),
            st!("Height of the capitals", Length, Some(0.25)),
            st!("Thickness, 0 = flat", Number, Some(0.05)),
            st!("Text (\\P: new line)", Text, None),
        ],
        Shape::Arc => &[st!("Center", Point, None), st!("Radius", Length, Some(1.0)), st!("Start angle", Angle, Some(0.0)), st!("End angle", Angle, Some(90.0))],
        Shape::Parallelepiped => &[
            st!("Offset of the top from the base's center dx,dy,dz", Offset, None),
            st!("Top size to the base's (1 prism, 0 pyramid)", Number, Some(1.0)),
            st!("Base points [Enter or C: close]", Point, None),
        ],
        Shape::Sphere => &[st!("Center", Point, None), st!("Radius", Length, Some(1.0)), st!("Segments around the axis", Number, Some(24.0))],
        Shape::Torus => &[
            st!("Center", Point, None),
            st!("Radius", Length, Some(2.0)),
            st!("Tube radius", Length, Some(0.5)),
            st!("Segments around the axis", Number, Some(24.0)),
        ],
        Shape::Capsule => &[
            st!("Base point", Point, None),
            st!("Radius", Length, Some(0.5)),
            st!("Total height", Length, Some(2.0)),
            st!("Segments around the axis", Number, Some(24.0)),
        ],
        Shape::Tube => &[
            st!("Center", Point, None),
            st!("Outer radius", Length, Some(1.0)),
            st!("Wall thickness", Length, Some(0.1)),
            st!("Height", Length, Some(2.0)),
            st!("Segments around the axis", Number, Some(24.0)),
        ],
    }
}

/// The parallelepiped's offset when Enter is pressed at its first step (its class's defaults).
const BOX_OFFSET: [f64; 3] = [0.0, 1.0, 0.0];

/// What a step did.
#[derive(Debug)]
pub enum Done {
    /// Goes on.
    Next,
    /// The entity is ready.
    Entity(Entity),
    /// Not taken: why.
    Refused(String),
}

/// A shape being drawn.
#[derive(Debug, Clone)]
pub struct Builder {
    pub shape: Shape,
    pub spec: Spec,
    step: usize,
    /// Where the mouse is now, if over the view.
    pub cursor: Option<DVec3>,
    layer: String,
    linetype: String,
}

impl Builder {
    /// `normal`: the plane it is drawn in (`TakePlane`: the drawing plane, XZ).
    pub fn new(shape: Shape, normal: DVec3, layer: &str, linetype: &str) -> Builder {
        Builder {
            shape,
            spec: Spec { normal, ..Default::default() },
            step: 0,
            cursor: None,
            layer: layer.into(),
            linetype: linetype.into(),
        }
    }

    /// The plane under the mouse (`TakePlane`: the face's normal, else the drawing plane), taken by the shapes
    /// that lie in a plane (circle, arc, rectangle: `UsesPlane`) until their first point is given.
    pub fn take_plane(&mut self, normal: DVec3) {
        if matches!(self.shape, Shape::Circle | Shape::Arc | Shape::Rectangle | Shape::Polygon | Shape::Ellipse | Shape::Text | Shape::Nurbs) && self.spec.pts.is_empty() {
            self.spec.normal = normal;
        }
    }

    fn cur(&self) -> &'static Step {
        let s = steps(self.shape);
        &s[self.step.min(s.len() - 1)]
    }

    pub fn want(&self) -> Want {
        self.cur().want
    }

    /// The prompt, with the step's default (`Draw ...` and the class's prompt, `[default]`).
    pub fn prompt(&self) -> String {
        let s = self.cur();
        let mut p = format!("{}: {}", self.shape.name(), s.prompt);
        match (s.want, s.default) {
            (Want::Offset, _) => p.push_str(" [0,1,0]"),
            (_, Some(d)) => p.push_str(&format!(" [{d}]")),
            _ => {}
        }
        if let Some(v) = self.live() {
            p.push_str(&format!("  {}", if s.want == Want::Angle { format!("{v:.2}°") } else { format!("{v:.3}") }));
        }
        p
    }

    /// The first point, the one lengths and angles are measured from (`MeasureBase`).
    fn base(&self) -> Option<DVec3> {
        self.spec.pts.first().copied()
    }

    /// The last point given, where the dynamic input and the orthogonal mode measure from.
    pub fn last_point(&self) -> Option<DVec3> {
        self.spec.pts.last().copied()
    }

    /// The line from the first point to the mouse, while a length or an angle is measured.
    pub fn rubber(&self) -> Option<(DVec3, DVec3)> {
        matches!(self.want(), Want::Length | Want::Angle).then_some((self.base()?, self.cursor?))
    }

    /// What the mouse gives the step now: a length or an angle.
    pub fn live(&self) -> Option<f64> {
        let (b, c) = (self.base()?, self.cursor?);
        match self.want() {
            Want::Length => Some(b.distance(c)),
            Want::Angle => angle_in_plane(c - b, self.spec.normal),
            _ => None,
        }
    }

    /// The point the mouse is at (`definitive` = clicked).
    pub fn point(&mut self, p: DVec3, definitive: bool) -> Done {
        self.cursor = Some(p);
        if !definitive {
            return Done::Next;
        }
        match self.want() {
            Want::Point => self.take_point(p),
            Want::Length | Want::Angle => match self.live() {
                Some(v) => self.value(v),
                None => Done::Next,
            },
            Want::Number | Want::Offset | Want::Text => Done::Refused("Type the value".into()),
        }
    }

    fn take_point(&mut self, p: DVec3) -> Done {
        if self.many() && self.spec.pts.last().is_some_and(|q| q.distance(p) < 1e-9) {
            return Done::Next;
        }
        self.spec.pts.push(p);
        if self.shape == Shape::Face3d && self.spec.pts.len() == 4 {
            return self.finish();
        }
        if self.many() {
            if self.step < steps(self.shape).len() - 1 {
                self.step += 1;
            }
            return Done::Next;
        }
        self.advance()
    }

    /// Takes points until it is told to end.
    fn many(&self) -> bool {
        matches!(self.shape, Shape::Polyline | Shape::Spline | Shape::Face3d | Shape::Parallelepiped | Shape::Mesh) && self.want() == Want::Point
    }

    fn advance(&mut self) -> Done {
        self.step += 1;
        if self.step >= steps(self.shape).len() {
            return self.finish();
        }
        Done::Next
    }

    /// A number typed, or measured with the mouse (`NewParameter "float"`).
    pub fn value(&mut self, v: f64) -> Done {
        let want = self.want();
        let v = match want {
            Want::Length => {
                let v = v.abs();
                // the tube's wall must leave a hole (`cadTube`)
                if v <= 0.0 || (self.shape == Shape::Tube && self.spec.vals.len() == 1 && v >= self.spec.vals[0]) {
                    return Done::Refused(format!("Not a valid size: {v}"));
                }
                v
            }
            Want::Number if !matches!(self.shape, Shape::Parallelepiped | Shape::Text) => density(v),
            Want::Number | Want::Angle => v,
            Want::Point | Want::Offset => return Done::Refused("Expected a point".into()),
            Want::Text => return self.say(&v.to_string()),
        };
        self.spec.vals.push(v);
        self.advance()
    }

    /// Enter alone, or the right button: the step's default, or the end of the points (`_END` / `_CLOSE`).
    pub fn enter(&mut self) -> Done {
        let s = self.cur();
        match s.want {
            Want::Offset => {
                self.spec.vals.extend(BOX_OFFSET);
                self.advance()
            }
            Want::Point if matches!(self.shape, Shape::Polyline | Shape::Spline | Shape::Face3d | Shape::Mesh) => self.finish(),
            Want::Point if self.shape == Shape::Parallelepiped => {
                self.spec.closed = true;
                self.finish()
            }
            _ => match s.default {
                Some(d) => self.value(d),
                None => Done::Next,
            },
        }
    }

    /// Text sent with Enter: a point `x,y[,z]` (`@` from `last`), a number, `dx,dy,dz` for an offset, or a word
    /// (`C` closes, `U` takes the last point back).
    pub fn typed(&mut self, text: &str, last: DVec3) -> Done {
        let t = text.trim();
        // a text takes whatever is typed, commas and numbers too
        if self.want() == Want::Text && !t.is_empty() {
            return self.say(t);
        }
        if t.is_empty() {
            return self.enter();
        }
        if self.want() == Want::Offset {
            let v: Option<Vec<f64>> = t.split(',').map(|x| x.trim().parse().ok()).collect();
            return match v {
                Some(v) if v.len() == 3 => {
                    self.spec.vals.extend(v);
                    self.advance()
                }
                _ => Done::Refused("Expected dx,dy,dz".into()),
            };
        }
        if t.contains(',') {
            return match crate::edit::parse_point(t, last) {
                Some(p) if self.want() == Want::Point => self.take_point(p),
                Some(_) => Done::Refused("Expected a number".into()),
                None => Done::Refused("Bad input, expected a point like 12.4,9.5,0 or @12.34,10.5,0".into()),
            };
        }
        if let Ok(v) = t.parse::<f64>() {
            return self.value(v);
        }
        match t.to_lowercase().as_str() {
            "c" | "_close" if self.many() => {
                self.spec.closed = true;
                self.finish()
            }
            "u" | "_undo" if self.many() => {
                self.spec.pts.pop();
                if self.spec.pts.is_empty() && matches!(self.shape, Shape::Polyline | Shape::Spline | Shape::Mesh) {
                    self.step = 0;
                }
                Done::Next
            }
            _ => Done::Refused(format!("Bad input: {t}")),
        }
    }

    fn say(&mut self, text: &str) -> Done {
        self.spec.text = text.to_string();
        self.finish()
    }

    fn finish(&mut self) -> Done {
        match draw::make(self.shape, &self.spec, &self.layer, &self.linetype) {
            Some(e) => Done::Entity(e),
            None => Done::Refused(match self.shape {
                Shape::Polyline => "A polyline needs two points".into(),
                Shape::Spline => "A spline needs three points".into(),
                Shape::Face3d => "A face needs three or four corners".into(),
                Shape::Mesh => "A mesh needs three points".into(),
                Shape::Parallelepiped => "The base needs three points".into(),
                _ => "Nothing to draw with these values".into(),
            }),
        }
    }

    /// What it would be if the mouse gave the step now (`Draw`: the entity as it is being built).
    pub fn preview(&self) -> Option<Entity> {
        let mut s = self.spec.clone();
        let step = self.cur();
        match step.want {
            Want::Point => {
                if let Some(c) = self.cursor {
                    if !s.pts.is_empty() || matches!(self.shape, Shape::Line | Shape::Ray | Shape::Rectangle) {
                        s.pts.push(c);
                    }
                }
                if self.shape == Shape::Parallelepiped && s.pts.len() >= 3 {
                    s.closed = true;
                }
            }
            Want::Length | Want::Angle => s.vals.push(self.live().or(step.default)?),
            Want::Number | Want::Offset => {}
            // the values asked before are in: the text shows with a sample until it is typed
            Want::Text => {}
        }
        if self.shape == Shape::Text && s.text.is_empty() {
            s.text = "Text".into();
        }
        // the values still to come, at their defaults, so the shape shows
        for later in &steps(self.shape)[(s.vals.len() + 1).min(steps(self.shape).len())..] {
            if let Some(d) = later.default {
                if later.want != Want::Point {
                    s.vals.push(d);
                }
            }
        }
        if self.shape == Shape::Tube && s.vals.len() >= 2 && s.vals[1] >= s.vals[0] {
            s.vals[1] = s.vals[0] / 10.0;
        }
        if self.shape == Shape::Parallelepiped && s.vals.len() < 4 {
            return None;
        }
        draw::make(self.shape, &s, &self.layer, &self.linetype)
    }
}

/// `cadSphere.Density`: whole, below 1 the default, between 6 and 256.
fn density(v: f64) -> f64 {
    let n = v as i64;
    let n = if n < 1 { 24 } else { n };
    n.clamp(6, 256) as f64
}

/// `Xform.AngleInPlane`: degrees from the plane's local X, counterclockwise around its normal.
fn angle_in_plane(v: DVec3, normal: DVec3) -> Option<f64> {
    let ax = xform::local_axes(normal)?;
    let (x, y) = (v.dot(ax[0]), v.dot(ax[1]));
    (x.abs() + y.abs() > 1e-12).then(|| y.atan2(x).to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(shape: Shape) -> Builder {
        Builder::new(shape, DVec3::Y, "0", "CONTINUOUS")
    }

    fn entity(d: Done) -> Entity {
        match d {
            Done::Entity(e) => e,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn line_circle_and_arc_by_the_mouse() {
        let mut l = b(Shape::Line);
        assert!(matches!(l.point(DVec3::ZERO, true), Done::Next));
        l.point(DVec3::new(1.0, 0.0, 0.0), false);
        assert_eq!(l.preview().unwrap().pts, [0.0, 0.0, 0.0, 1.0, 0.0, 0.0], "the line follows the mouse");
        let e = entity(l.point(DVec3::new(2.0, 0.0, 0.0), true));
        assert_eq!(e.entity, "LINE");
        // a circle: the radius is the mouse's distance from the center
        let mut c = b(Shape::Circle);
        c.point(DVec3::ZERO, true);
        let e = entity(c.point(DVec3::new(0.0, 0.0, -3.0), true));
        assert_eq!(e.fparam, Some(vec![3.0]));
        // an arc: angles in the plane around the center, +X = 0, -Z = 90 (counterclockwise from above)
        let mut a = b(Shape::Arc);
        a.point(DVec3::ZERO, true);
        a.typed("2", DVec3::ZERO);
        a.point(DVec3::new(0.0, 0.0, -1.0), true);
        assert!(a.prompt().starts_with("Arc: End angle [90]"), "{}", a.prompt());
        let e = entity(a.enter());
        assert_eq!(e.fparam, Some(vec![2.0, 90.0, 90.0]));
    }

    #[test]
    fn polyline_and_parallelepiped() {
        let mut p = b(Shape::Polyline);
        for q in [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, -1.0], [5.0, 0.0, 5.0]] {
            p.point(DVec3::from(q), true);
        }
        p.typed("U", DVec3::ZERO);
        let e = entity(p.typed("c", DVec3::ZERO));
        assert_eq!((e.entity.as_str(), e.iparam.clone()), ("POLYLINE", Some(vec![1])));
        assert_eq!(e.pts.len(), 9);
        // a box: Enter takes the offset 0,1,0 and the factor 1, three points and Enter close the base
        let mut x = b(Shape::Parallelepiped);
        x.typed("", DVec3::ZERO);
        x.enter();
        for q in [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, -1.0]] {
            x.point(DVec3::from(q), true);
        }
        let e = entity(x.enter());
        assert_eq!(e.entity, "MESH");
        assert_eq!(e.fparam, Some(vec![0.0, 1.0, 0.0, 1.0]));
        assert_eq!(e.extra["faces"].as_array().unwrap().len(), 5, "a triangular prism");
    }

    #[test]
    fn solids_with_defaults_and_refusals() {
        let mut s = b(Shape::Sphere);
        s.point(DVec3::ZERO, true);
        assert!(s.preview().is_none() || s.cursor.is_some());
        s.point(DVec3::new(0.5, 0.0, 0.0), false);
        assert!(s.preview().is_some(), "a sphere of the mouse's radius shows");
        s.enter();
        let e = entity(s.typed("0", DVec3::ZERO));
        assert_eq!(e.fparam, Some(vec![1.0, 24.0]), "Enter: radius 1; 0 segments: the default");
        let mut t = b(Shape::Tube);
        t.point(DVec3::ZERO, true);
        t.typed("1", DVec3::ZERO);
        assert!(matches!(t.typed("1.5", DVec3::ZERO), Done::Refused(_)), "the wall is thinner than the radius");
        t.typed("0.2", DVec3::ZERO);
        t.enter();
        let e = entity(t.typed("3", DVec3::ZERO));
        assert_eq!(e.fparam, Some(vec![1.0, 0.2, 2.0, 6.0]));
        let mut c = b(Shape::Circle);
        c.point(DVec3::ZERO, true);
        assert!(matches!(c.typed("0", DVec3::ZERO), Done::Refused(_)));
        assert!(matches!(c.typed("abc", DVec3::ZERO), Done::Refused(_)));
    }
}
