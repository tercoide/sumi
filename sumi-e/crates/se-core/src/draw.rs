//! The entities sumi-e draws, as they are saved once drawn (`cadEntityBuilder.Finish`, and Cmd `ADD`, which makes
//! the same): a LINE; a polyline (`LWPOLYLINE`) becomes a `POLYLINE`; CIRCLE, ARC and RECTANGLE stay what they
//! are, in their plane (`extrusion`); the solids (PARALLELEPIPED, SPHERE, TORUS, CAPSULE, TUBE) become a MESH of
//! faces that keeps their values in `fparam`. Each has the current layer and line type, colour 0 (by layer) and
//! line width 1, as Gambas gives them.
//!
//! Gambas' builder leaves one more 0 at the end of a drawn circle's and arc's `fparam` and gives a rectangle's an
//! `fparam` of `[0]`; here they are as `ADD` makes them (they read the same).

use glam::DVec3;
use serde_json::{json, Map, Value};
use sumi_cad::history::{self, Change, History};
use sumi_cad::xform;
use sumi_file::Entity;
use sumi_geom::imprint;
use sumi_geom::solids::{Plane, Solid};

use crate::Design;

/// What can be drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Line,
    Ray,
    Polyline,
    Face3d,
    /// Dimensions: by the way it measures (auto from where the line goes, horizontal, vertical, aligned with the points).
    DimLinear,
    DimHorizontal,
    DimVertical,
    DimAligned,
    /// Radius and diameter: the centre, a point on the circle and where the text goes.
    DimRadius,
    DimDiameter,
    Rectangle,
    Polygon,
    /// Centre, the end of the major axis and the minor radius: stored as a closed polyline of 72 points.
    Ellipse,
    /// Points the curve goes through (Catmull-Rom), stored as the sampled curve.
    Spline,
    /// One point, drawn as a small cross.
    Point,
    /// A NURBS surface, as its test patch at a base point; its control points are dragged afterwards.
    Nurbs,
    /// A MESH of one face by its corners.
    Mesh,
    /// 3D text: the insertion point, its angle, height, thickness and the text.
    Text,
    Circle,
    Arc,
    Parallelepiped,
    Sphere,
    Torus,
    Capsule,
    Tube,
}

impl Shape {
    pub const ALL: [Shape; 25] = [
        Shape::Line,
        Shape::Ray,
        Shape::Polyline,
        Shape::Face3d,
        Shape::DimLinear,
        Shape::DimHorizontal,
        Shape::DimVertical,
        Shape::DimAligned,
        Shape::DimRadius,
        Shape::DimDiameter,
        Shape::Rectangle,
        Shape::Polygon,
        Shape::Ellipse,
        Shape::Spline,
        Shape::Point,
        Shape::Text,
        Shape::Nurbs,
        Shape::Mesh,
        Shape::Circle,
        Shape::Arc,
        Shape::Parallelepiped,
        Shape::Sphere,
        Shape::Torus,
        Shape::Capsule,
        Shape::Tube,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Shape::Line => "Line",
            Shape::Ray => "Ray",
            Shape::Face3d => "3D face",
            Shape::DimLinear => "Linear dimension",
            Shape::DimHorizontal => "Horizontal dimension",
            Shape::DimVertical => "Vertical dimension",
            Shape::DimAligned => "Aligned dimension",
            Shape::DimRadius => "Radius dimension",
            Shape::DimDiameter => "Diameter dimension",
            Shape::Polyline => "Polyline",
            Shape::Rectangle => "Rectangle",
            Shape::Polygon => "Polygon",
            Shape::Ellipse => "Ellipse",
            Shape::Spline => "Spline",
            Shape::Point => "Point",
            Shape::Text => "3D text",
            Shape::Nurbs => "NURBS surface",
            Shape::Mesh => "Mesh",
            Shape::Circle => "Circle",
            Shape::Arc => "Arc",
            Shape::Parallelepiped => "Parallelepiped",
            Shape::Sphere => "Sphere",
            Shape::Torus => "Torus",
            Shape::Capsule => "Capsule",
            Shape::Tube => "Tube",
        }
    }

    /// The class it is drawn with (Gambas' `Gender`).
    pub fn gender(self) -> &'static str {
        match self {
            Shape::Line => "LINE",
            Shape::Ray => "RAY",
            Shape::Face3d => "3DFACE",
            Shape::DimLinear | Shape::DimHorizontal | Shape::DimVertical => "DIMENSION_LINEAR",
            Shape::DimAligned => "DIMENSION_ALIGNED",
            Shape::DimRadius => "DIMENSION_RADIUS",
            Shape::DimDiameter => "DIMENSION_DIAMETER",
            Shape::Polyline => "LWPOLYLINE",
            Shape::Rectangle => "RECTANGLE",
            Shape::Polygon => "POLYGON",
            Shape::Ellipse => "POLYLINE",
            Shape::Spline => "SPLINE",
            Shape::Point => "POINT",
            Shape::Text => "TEXT",
            Shape::Nurbs => "NURBSSURFACE",
            Shape::Mesh => "MESH",
            Shape::Circle => "CIRCLE",
            Shape::Arc => "ARC",
            Shape::Parallelepiped => "PARALLELEPIPED",
            Shape::Sphere => "SPHERE",
            Shape::Torus => "TORUS",
            Shape::Capsule => "CAPSULE",
            Shape::Tube => "TUBE",
        }
    }

    pub fn is_solid(self) -> bool {
        matches!(self, Shape::Parallelepiped | Shape::Sphere | Shape::Torus | Shape::Capsule | Shape::Tube)
    }
}

/// What the user gave: the points, the values in the class's order (`fparam`), the plane's normal, closed.
#[derive(Debug, Clone, Default)]
pub struct Spec {
    pub pts: Vec<DVec3>,
    pub vals: Vec<f64>,
    pub normal: DVec3,
    pub closed: bool,
    /// What a 3D text says (`\P` or a line break separates its lines).
    pub text: String,
}

/// The rectangle's four corners from two opposite ones, along its plane's axes (`cadRectangle.MakePolyline`).
pub fn rectangle_corners(a: DVec3, c: DVec3, normal: DVec3) -> [DVec3; 4] {
    let ax = xform::local_axes(normal).unwrap_or([DVec3::X, DVec3::NEG_Z, DVec3::Y]);
    let d = c - a;
    let (x, y) = (d.dot(ax[0]), d.dot(ax[1]));
    [a, a + ax[0] * x, c, a + ax[1] * y]
}

fn flat(pts: &[DVec3]) -> Vec<f64> {
    pts.iter().flat_map(|p| [p.x, p.y, p.z]).collect()
}

/// The entity, without its handle; None when its values make nothing (a radius of 0, a base of two points...).
pub fn make(shape: Shape, s: &Spec, layer: &str, linetype: &str) -> Option<Entity> {
    let mut j = json!({"entity": shape.gender(), "layer": layer, "linetype": linetype, "color": 0, "linewidth": 1,
        "fparam": [], "iparam": [], "sparam": []});
    let v = |i: usize, d: f64| s.vals.get(i).copied().unwrap_or(d);
    let normal = s.normal.try_normalize().unwrap_or(DVec3::Y);
    let p0 = *s.pts.first()?;
    match shape {
        Shape::DimLinear | Shape::DimHorizontal | Shape::DimVertical | Shape::DimAligned => {
            // the two points measured and where the dimension line goes
            if s.pts.len() < 3 || s.pts[0].distance(s.pts[1]) < 1e-9 {
                return None;
            }
            let (a, b, p) = (s.pts[0], s.pts[1], s.pts[2]);
            // a linear one measures along X (rotation 0) or along Z (90), by where its line is, unless told
            let mid = (a + b) / 2.0;
            let rotation = match shape {
                Shape::DimHorizontal => 0.0,
                Shape::DimVertical => 90.0,
                _ if (p.z - mid.z).abs() >= (p.x - mid.x).abs() => 0.0,
                _ => 90.0,
            };
            j["pts"] = json!(flat(&[p, (a + b) / 2.0, p, a, b]));
            j["dimstyle"] = json!("standard");
            j["dim"] = json!({"rotation": rotation});
        }
        Shape::DimRadius | Shape::DimDiameter => {
            if s.pts.len() < 3 || s.pts[0].distance(s.pts[1]) < 1e-9 {
                return None;
            }
            let (c, q, p) = (s.pts[0], s.pts[1], s.pts[2]);
            j["pts"] = json!(flat(&[p, c, p, c, q]));
            j["dimstyle"] = json!("standard");
            j["dim"] = json!({"rotation": 0.0});
        }
        Shape::Face3d => {
            // three or four corners: a flat face (a fourth like the third makes a triangle)
            if s.pts.len() < 3 {
                return None;
            }
            j["pts"] = json!(flat(&s.pts[..s.pts.len().min(4)]));
        }
        Shape::Line | Shape::Ray => {
            if s.pts.len() < 2 {
                return None;
            }
            j["pts"] = json!(flat(&s.pts[..2]));
        }
        Shape::Polyline => {
            let mut pts = s.pts.clone();
            pts.dedup_by(|a, b| a.distance(*b) < 1e-9);
            if s.closed && pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-9 {
                pts.pop();
            }
            if pts.len() < 2 {
                return None;
            }
            j["entity"] = json!("POLYLINE");
            j["pts"] = json!(flat(&pts));
            j["iparam"] = json!([i64::from(s.closed)]);
        }
        Shape::Polygon => {
            // a regular polygon round the centre, its first corner towards the plane's x: a closed polyline
            let (r, n) = (v(0, 0.0).abs(), v(1, 6.0).round() as usize);
            if r <= 0.0 || n < 3 {
                return None;
            }
            let ax = xform::local_axes(normal).unwrap_or([DVec3::X, DVec3::NEG_Z, DVec3::Y]);
            let pts: Vec<DVec3> = (0..n)
                .map(|k| {
                    let a = std::f64::consts::TAU * k as f64 / n as f64;
                    p0 + (ax[0] * a.cos() + ax[1] * a.sin()) * r
                })
                .collect();
            j["entity"] = json!("POLYLINE");
            j["pts"] = json!(flat(&pts));
            j["iparam"] = json!([1]);
            j["extrusion"] = json!([normal.x, normal.y, normal.z]);
        }
        Shape::Ellipse => {
            let major = *s.pts.get(1)? - p0;
            let minor = v(0, 0.0).abs();
            if major.length() < 1e-9 || minor <= 0.0 {
                return None;
            }
            let n = if normal.length() > 1e-9 { normal.normalize() } else { DVec3::Y };
            let across = n.cross(major).normalize_or_zero() * minor;
            if across == DVec3::ZERO {
                return None;
            }
            let pts: Vec<DVec3> = (0..72)
                .map(|k| {
                    let a = std::f64::consts::TAU * k as f64 / 72.0;
                    p0 + major * a.cos() + across * a.sin()
                })
                .collect();
            j["entity"] = json!("POLYLINE");
            j["pts"] = json!(flat(&pts));
            j["iparam"] = json!([1]);
            j["extrusion"] = json!([n.x, n.y, n.z]);
        }
        Shape::Spline => {
            let mut c = s.pts.clone();
            if c.len() < 3 {
                return None;
            }
            let closed = s.closed;
            let at = |i: i64| -> DVec3 {
                let n = c.len() as i64;
                if closed {
                    c[i.rem_euclid(n) as usize]
                } else {
                    c[i.clamp(0, n - 1) as usize]
                }
            };
            let segs = if closed { c.len() } else { c.len() - 1 };
            let mut out = Vec::new();
            for i in 0..segs as i64 {
                let (a, b, cc, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
                for k in 0..10 {
                    let t = k as f64 / 10.0;
                    let (t2, t3) = (t * t, t * t * t);
                    out.push(0.5 * ((2.0 * b) + (cc - a) * t + (2.0 * a - 5.0 * b + 4.0 * cc - d) * t2 + (3.0 * b - a - 3.0 * cc + d) * t3));
                }
            }
            if !closed {
                out.push(*c.last()?);
            }
            c.clear();
            j["pts"] = json!(flat(&out));
            j["iparam"] = json!([i64::from(closed)]);
        }
        Shape::Point => {
            j["pts"] = json!(flat(&[p0]));
        }
        Shape::Nurbs => {
            j["pts"] = json!(flat(&[p0]));
            j["nurbs"] = json!(crate::nurbs::test_patch(p0, normal));
        }
        Shape::Mesh => {
            let mut c = s.pts.clone();
            c.dedup_by(|a, b| a.distance(*b) < 1e-9);
            if c.len() > 2 && c[0].distance(c[c.len() - 1]) < 1e-9 {
                c.pop();
            }
            if c.len() < 3 {
                return None;
            }
            j["pts"] = json!(flat(&c[..1]));
            j["faces"] = json!([flat(&c)]);
        }
        Shape::Text => {
            // vals: the angle in degrees, the capitals' height, the thickness (0 = flat)
            let (angle, height, thickness) = (v(0, 0.0), v(1, 0.25).abs(), v(2, 0.0));
            if s.text.trim().is_empty() || height <= 0.0 {
                return None;
            }
            j["pts"] = json!(flat(&[p0]));
            j["fparam"] = json!([height, angle.to_radians(), thickness, 1.0, 0.0, 0.0, 0.0, 1.6667]);
            j["sparam"] = json!([s.text, crate::text3d::DEFAULT_FONT]);
            j["extrusion"] = json!([normal.x, normal.y, normal.z]);
        }
        Shape::Rectangle => {
            let c = *s.pts.get(1)?;
            let q = rectangle_corners(p0, c, normal);
            if q[0].distance(q[1]) < 1e-9 || q[0].distance(q[3]) < 1e-9 {
                return None;
            }
            j["pts"] = json!(flat(&q));
            j["iparam"] = json!([0, 0]);
            j["extrusion"] = json!([normal.x, normal.y, normal.z]);
        }
        Shape::Circle | Shape::Arc => {
            let r = v(0, 0.0).abs();
            if r <= 0.0 {
                return None;
            }
            j["pts"] = json!(flat(&[p0]));
            j["fparam"] = if shape == Shape::Circle { json!([r]) } else { json!([r, v(1, 0.0), v(2, 90.0)]) };
            if shape == Shape::Arc {
                j["iparam"] = json!([0]);
            }
            j["extrusion"] = json!([normal.x, normal.y, normal.z]);
        }
        _ => {
            // the solids: their values by name, as ADD takes them
            let names: &[&str] = match shape {
                Shape::Parallelepiped => &["dx", "dy", "dz", "topScale"],
                Shape::Sphere => &["radius", "segments"],
                Shape::Torus => &["radius", "tube", "segments"],
                Shape::Capsule => &["radius", "height", "segments"],
                _ => &["radius", "thickness", "height", "segments"],
            };
            let props: Map<String, Value> = names.iter().zip(&s.vals).map(|(k, x)| (k.to_string(), json!(x))).collect();
            let solid = Solid::from_json(shape.gender(), &s.pts, &props, Plane::XZ)?;
            let faces = solid.faces();
            if faces.is_empty() {
                return None;
            }
            j["entity"] = json!("MESH");
            j["pts"] = json!(flat(&s.pts));
            j["fparam"] = json!(s.vals);
            j["faces"] = json!(faces.iter().map(|f| flat(f)).collect::<Vec<_>>());
        }
    }
    serde_json::from_value(j).ok()
}

/// What adding a drawn entity did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    /// It is in the Model, at this index.
    Entity(usize),
    /// It was a curve on a face of this MESH, which it divided, and it was used up.
    Divided(usize),
}

/// Adds a drawn entity to the Model, one Undo step ("Draw a ..."). With `divide` (`Config.AutoDivide`), a curve
/// drawn on a face of a visible MESH (closed inside it, or open from edge to edge) divides the face instead and
/// is used up, in the same step (`MeshImprint.AutoDivide`, which runs `DIVIDE` and groups it with the drawing).
pub fn add(d: &mut Design, hist: &mut History, mut e: Entity, divide: bool) -> Added {
    if divide {
        if let Some(i) = auto_divide(d, hist, &e) {
            return Added::Divided(i);
        }
    }
    e.id = d.new_id();
    let at = d.entities().len();
    let step = vec![Change::Insert { at, e: Box::new(e) }];
    history::apply(d, &step);
    hist.push(step);
    Added::Entity(at)
}

/// `DIVIDE` with a curve that is already in the Model: the face it lies on is divided and, unless `keep`, the curve
/// is used up; the mesh's index.
pub fn divide_by(d: &mut Design, hist: &mut History, i: usize, keep: bool) -> Result<usize, String> {
    let e = d.entities().get(i).cloned().ok_or("No such entity")?;
    let mesh = auto_divide(d, hist, &e).ok_or("The curve doesn't lie on a face of a mesh (a closed one inside it, an open one from edge to edge)")?;
    if !keep {
        crate::edit::delete(d, hist, &[i]);
        return Ok(mesh - usize::from(mesh > i));
    }
    Ok(mesh)
}

/// The face the curve lies on is divided by it: the mesh's index.
fn auto_divide(d: &mut Design, hist: &mut History, e: &Entity) -> Option<usize> {
    let (curve, closed) = imprint::curve_points(e)?;
    // `FindFace` skips meshes that aren't shown
    let meshes: Vec<(usize, Vec<Vec<DVec3>>)> =
        d.entities().iter().enumerate().filter(|(_, m)| m.entity == "MESH" && m.visible).map(|(i, m)| (i, imprint::mesh_of(m).0)).collect();
    let (mi, f) = imprint::find_face(meshes.iter().map(|(i, f)| (*i, f.as_slice())), &curve, closed)?;
    let old = d.entities()[mi].clone();
    let (faces, looks) = imprint::mesh_of(&old);
    let mut m = imprint::Mesh::new(&faces, &looks);
    m.imprint(f, &curve, closed).ok()?;
    let new = imprint::mesh_with(&old, &mut m);
    let step = vec![Change::Set { at: mi, old: Box::new(old), new: Box::new(new) }];
    history::apply(d, &step);
    hist.push(step);
    Some(mi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi_file::library;

    fn spec(pts: &[[f64; 3]], vals: &[f64]) -> Spec {
        Spec { pts: pts.iter().map(|p| DVec3::from(*p)).collect(), vals: vals.to_vec(), normal: DVec3::Y, ..Default::default() }
    }

    /// The commands of `cmds.jsonl` (the oracle's input), as drawing gives them.
    fn drawn() -> Vec<Entity> {
        let mk = |s: Shape, sp: Spec| make(s, &sp, "0", "CONTINUOUS").unwrap();
        let mut poly = spec(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, -1.0]], &[]);
        poly.closed = true;
        vec![
            mk(Shape::Line, spec(&[[0.0, 0.0, 0.0], [2.0, 0.0, -1.0]], &[])),
            mk(Shape::Circle, spec(&[[1.0, 0.0, 1.0]], &[0.5])),
            mk(Shape::Arc, spec(&[[1.0, 0.0, 1.0]], &[0.5, 30.0, 120.0])),
            mk(Shape::Rectangle, spec(&[[0.0, 0.0, 0.0], [2.0, 0.0, -1.0]], &[])),
            mk(Shape::Polyline, poly),
            mk(Shape::Sphere, spec(&[[5.0, 0.0, 0.0]], &[1.0, 8.0])),
            mk(Shape::Torus, spec(&[[8.0, 0.0, 0.0]], &[2.0, 0.5, 8.0])),
            mk(Shape::Capsule, spec(&[[12.0, 0.0, 0.0]], &[0.5, 2.0, 8.0])),
            mk(Shape::Tube, spec(&[[15.0, 0.0, 0.0]], &[1.0, 0.1, 2.0, 8.0])),
            mk(Shape::Parallelepiped, spec(&[[20.0, 0.0, 0.0], [21.0, 0.0, 0.0], [21.0, 0.0, -1.0], [20.0, 0.0, -1.0]], &[0.0, 2.0, 0.0, 1.0])),
        ]
    }

    #[test]
    fn a_polygon_is_a_closed_polyline_of_equal_sides() {
        let e = make(Shape::Polygon, &spec(&[[1.0, 0.0, 1.0]], &[2.0, 6.0]), "0", "CONTINUOUS").unwrap();
        assert_eq!(e.entity, "POLYLINE");
        assert_eq!(e.pts.len(), 18);
        assert_eq!(e.iparam.as_deref(), Some(&[1][..]));
        let p = |k: usize| DVec3::new(e.pts[k * 3], e.pts[k * 3 + 1], e.pts[k * 3 + 2]);
        for k in 0..6 {
            assert!((p(k).distance(DVec3::new(1.0, 0.0, 1.0)) - 2.0).abs() < 1e-9);
            assert!((p(k).distance(p((k + 1) % 6)) - 2.0).abs() < 1e-9);
        }
        assert!(make(Shape::Polygon, &spec(&[[0.0; 3]], &[1.0, 2.0]), "0", "CONTINUOUS").is_none());
    }

    #[test]
    fn a_face_and_a_ray_are_made_from_their_points() {
        let f = make(Shape::Face3d, &spec(&[[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]], &[]), "0", "CONTINUOUS").unwrap();
        assert_eq!((f.entity.as_str(), f.pts.len()), ("3DFACE", 9));
        assert!(make(Shape::Face3d, &spec(&[[0.0; 3], [1.0, 0.0, 0.0]], &[]), "0", "CONTINUOUS").is_none());
        let r = make(Shape::Ray, &spec(&[[0.0; 3], [0.0, 2.0, 0.0]], &[]), "0", "CONTINUOUS").unwrap();
        assert_eq!((r.entity.as_str(), r.pts.len()), ("RAY", 6));
    }

    #[test]
    fn ellipse_spline_and_point() {
        let e = make(Shape::Ellipse, &spec(&[[0.0; 3], [2.0, 0.0, 0.0]], &[1.0]), "0", "CONTINUOUS").unwrap();
        let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
        assert_eq!(p.len(), 72);
        assert!(p.iter().all(|q| (q.x / 2.0).powi(2) + (q.z.powi(2)) < 1.0 + 1e-9 && (q.x / 2.0).powi(2) + q.z.powi(2) > 1.0 - 1e-9));
        assert!(make(Shape::Ellipse, &spec(&[[0.0; 3], [2.0, 0.0, 0.0]], &[0.0]), "0", "CONTINUOUS").is_none());
        let sp = make(Shape::Spline, &spec(&[[0.0; 3], [1.0, 0.0, 1.0], [2.0, 0.0, 0.0]], &[]), "0", "CONTINUOUS").unwrap();
        let q: Vec<DVec3> = sp.points().map(DVec3::from).collect();
        assert_eq!(q.len(), 21);
        assert!(q.iter().any(|x| (x.x - 1.0).abs() < 1e-9 && (x.z - 1.0).abs() < 1e-9), "goes through the middle point");
        assert!(make(Shape::Spline, &spec(&[[0.0; 3], [1.0; 3]], &[]), "0", "CONTINUOUS").is_none());
        let pt = make(Shape::Point, &spec(&[[1.0, 2.0, 3.0]], &[]), "0", "CONTINUOUS").unwrap();
        assert_eq!(pt.entity, "POINT");
    }

    #[test]
    fn radius_and_diameter_dimensions_measure_the_circle() {
        use sumi_geom::elements::{dim_value, dimension};
        let pts = [[0.0; 3], [1.5, 0.0, 0.0], [2.0, 0.0, 1.0]];
        for (shape, want) in [(Shape::DimRadius, 1.5), (Shape::DimDiameter, 3.0)] {
            let e = make(shape, &spec(&pts, &[]), "0", "CONTINUOUS").unwrap();
            let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
            let (a, b, _, _) = dimension(&e, &p).unwrap();
            assert!((dim_value(&e, a, b) - want).abs() < 1e-9);
        }
    }

    #[test]
    fn a_dimension_measures_what_it_was_given() {
        use sumi_geom::elements::{dim_value, dimension};
        let pts = [[0.0, 0.0, 0.0], [4.0, 0.0, 3.0], [0.0, 0.0, -2.0]];
        for (shape, want) in [(Shape::DimAligned, 5.0), (Shape::DimHorizontal, 4.0), (Shape::DimVertical, 3.0), (Shape::DimLinear, 4.0)] {
            let e = make(shape, &spec(&pts, &[]), "0", "CONTINUOUS").unwrap();
            let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
            let (a, b, _, _) = dimension(&e, &p).unwrap();
            assert!((dim_value(&e, a, b) - want).abs() < 1e-9, "{shape:?}: {}", dim_value(&e, a, b));
        }
        assert!(make(Shape::DimAligned, &spec(&pts[..2], &[]), "0", "CONTINUOUS").is_none());
    }

    #[test]
    fn as_gambas_makes_them() {
        // Gambas' save after ADD of the same (the oracle's `--cmd`, see the port notes), when it is on this machine
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/gambas-check/sumie-draw");
        let Ok(text) = std::fs::read_to_string(dir.join("out.sumi-proj")) else {
            eprintln!("no oracle output in {}: skipped", dir.display());
            return;
        };
        let j: Value = serde_json::from_str(&text).unwrap();
        let model = j["Models"].as_array().unwrap().iter().find(|m| m["IsAuxiliar"] != json!(true)).unwrap();
        let theirs = model["entities"].as_array().unwrap();
        let ours = drawn();
        let theirs = &theirs[theirs.len() - ours.len() - 1..theirs.len() - 1];
        for (a, b) in ours.iter().zip(theirs) {
            let mut a = serde_json::to_value(a).unwrap();
            let mut b = b.clone();
            a.as_object_mut().unwrap().shift_remove("id");
            b.as_object_mut().unwrap().shift_remove("id");
            assert_eq!(a.as_object().unwrap().keys().collect::<Vec<_>>(), b.as_object().unwrap().keys().collect::<Vec<_>>(), "{}", b["entity"]);
            for (k, x) in a.as_object().unwrap() {
                assert!(close(x, &b[k]), "{} {k}:\n ours   {}\n Gambas {}", b["entity"], cut(x), cut(&b[k]));
            }
        }
    }

    fn close(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| close(p, q)),
            (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9,
            _ => a == b,
        }
    }

    fn cut(v: &Value) -> String {
        let s = v.to_string();
        s.chars().take(300).collect()
    }

    #[test]
    fn adding_is_one_step() {
        let text = r#"{"format":"sumi-e","version":30,"Models":[{"name":"Model","entities":[]}]}"#;
        let mut d = Design::load_bytes(text.as_bytes(), &library::defaults()).unwrap();
        let mut h = History::default();
        let e = make(Shape::Circle, &spec(&[[0.0, 0.0, 0.0]], &[1.0]), "0", "CONTINUOUS").unwrap();
        assert_eq!(add(&mut d, &mut h, e, true), Added::Entity(0), "nothing under it to divide");
        assert!(!d.entities()[0].id.is_empty() && d.dirty);
        assert!(make(Shape::Circle, &spec(&[[0.0, 0.0, 0.0]], &[0.0]), "0", "C").is_none(), "no radius, nothing");
        assert!(make(Shape::Tube, &spec(&[[0.0, 0.0, 0.0]], &[1.0, 1.0, 2.0, 24.0]), "0", "C").is_none(), "no wall left inside");
        assert!(h.undo(&mut d));
        assert!(d.entities().is_empty());
    }

    #[test]
    fn a_curve_on_a_face_divides_it() {
        let text = r#"{"format":"sumi-e","version":30,"Models":[{"name":"Model","entities":[]}]}"#;
        let mut d = Design::load_bytes(text.as_bytes(), &library::defaults()).unwrap();
        let mut h = History::default();
        // a 2 x 2 x 1 box on the ground
        let base = spec(&[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, -2.0], [0.0, 0.0, -2.0]], &[0.0, 1.0, 0.0, 1.0]);
        let b = make(Shape::Parallelepiped, &base, "0", "CONTINUOUS").unwrap();
        assert_eq!(add(&mut d, &mut h, b, true), Added::Entity(0));
        let faces = |d: &Design| d.entities()[0].extra["faces"].as_array().unwrap().len();
        assert_eq!(faces(&d), 6);
        // a circle on its top: the top becomes the disc and the ring around it (two pieces), the circle is used up
        let mut c = spec(&[[1.0, 1.0, -1.0]], &[0.5]);
        c.normal = DVec3::Y;
        let e = make(Shape::Circle, &c, "0", "CONTINUOUS").unwrap();
        assert_eq!(add(&mut d, &mut h, e, true), Added::Divided(0));
        assert_eq!(d.entities().len(), 1);
        assert_eq!(faces(&d), 8);
        // a rectangle on a side wall (its plane facing +X), off: it stays a rectangle
        let mut r = spec(&[[2.0, 0.2, -0.5], [2.0, 0.6, -1.5]], &[]);
        r.normal = DVec3::X;
        let e = make(Shape::Rectangle, &r, "0", "CONTINUOUS").unwrap();
        assert_eq!(add(&mut d, &mut h, e.clone(), false), Added::Entity(1));
        // on: it divides the wall
        assert!(h.undo(&mut d));
        assert_eq!(add(&mut d, &mut h, e, true), Added::Divided(0));
        assert_eq!(faces(&d), 10);
        // each was one step
        assert!(h.undo(&mut d) && h.undo(&mut d));
        assert_eq!(faces(&d), 6);
    }
}
