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
    Polyline,
    Rectangle,
    Circle,
    Arc,
    Parallelepiped,
    Sphere,
    Torus,
    Capsule,
    Tube,
}

impl Shape {
    pub const ALL: [Shape; 10] = [
        Shape::Line,
        Shape::Polyline,
        Shape::Rectangle,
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
            Shape::Polyline => "Polyline",
            Shape::Rectangle => "Rectangle",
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
            Shape::Polyline => "LWPOLYLINE",
            Shape::Rectangle => "RECTANGLE",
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
        Shape::Line => {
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
        Spec { pts: pts.iter().map(|p| DVec3::from(*p)).collect(), vals: vals.to_vec(), normal: DVec3::Y, closed: false }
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
