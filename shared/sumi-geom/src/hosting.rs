//! Placed mesh Assets (`3DAsset`) attached to what receives them (`Hosting.Sync`): the guest's props keep its `host`
//! (an id), `hostFace` (a face of a mesh, a triangle of an element's geometry, or -1 for the entity's point) and
//! `hostFrame`, that face's frame when the guest was last placed ("host;face;16 numbers", by columns). When the
//! frame changes the guest goes along: new = F1 * F0⁻¹ * own.

use glam::{DMat4, DVec3};
use serde_json::Value;
use sumi_file::entity::Entity;
use sumi_file::model::Project;

use crate::{asset3d, Ctx};

const TOL: f64 = 1e-7;

/// The guest's host ("" or "none": free).
pub fn host_of(e: &Entity) -> &str {
    match e.props.as_ref().and_then(|p| p.get("host")).and_then(Value::as_str) {
        Some("none") | None => "",
        Some(h) => h,
    }
}

fn host_face(e: &Entity) -> i64 {
    e.props.as_ref().and_then(|p| p.get("hostFace")).and_then(Value::as_f64).map_or(-1, |f| f as i64)
}

enum Frame {
    At(DMat4),
    /// The face isn't there any more: the guest stays, free
    Gone,
    /// The host has no geometry here to tell: nothing is done
    Unknown,
}

/// Columns x (towards the second corner), y, z (the normal) and the first corner.
fn from_corners(o: DVec3, p1: DVec3, normal: DVec3) -> Frame {
    let z = normal.normalize_or_zero();
    let x = p1 - o;
    let x = (x - z * x.dot(z)).normalize_or_zero();
    if z == DVec3::ZERO || x == DVec3::ZERO {
        return Frame::Gone;
    }
    Frame::At(DMat4::from_cols(x.extend(0.0), z.cross(x).extend(0.0), z.extend(0.0), o.extend(1.0)))
}

/// `HostFrame`: the frame of face `face` of `h`.
fn frame(ctx: &Ctx, h: &Entity, face: i64) -> Frame {
    if face < 0 {
        return match h.points().next() {
            Some(p) => Frame::At(DMat4::from_translation(DVec3::from(p))),
            None => Frame::Gone,
        };
    }
    let face = face as usize;
    if let Some(faces) = h.extra.get("faces").and_then(Value::as_array).filter(|f| !f.is_empty()) {
        let Some(f) = faces.get(face).and_then(Value::as_array) else { return Frame::Gone };
        let n: Vec<f64> = f.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
        let c: Vec<DVec3> = n.chunks_exact(3).map(|q| DVec3::new(q[0], q[1], q[2])).collect();
        if c.len() < 3 {
            return Frame::Gone;
        }
        // Newell's normal
        let mut normal = DVec3::ZERO;
        for i in 0..c.len() {
            let (p, q) = (c[i], c[(i + 1) % c.len()]);
            normal += DVec3::new((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y));
        }
        let Some(p1) = c.iter().skip(1).find(|p| p.distance(c[0]) > 1e-9) else { return Frame::Gone };
        return from_corners(c[0], *p1, normal);
    }
    let tris = crate::elements::build(ctx, h).tris;
    if tris.is_empty() {
        return Frame::Unknown;
    }
    let Some(t) = tris.get(face * 3..face * 3 + 3) else { return Frame::Gone };
    let p = |i: usize| crate::builder::to_d(t[i].pos);
    from_corners(p(0), p(1), (p(1) - p(0)).cross(p(2) - p(0)))
}

fn text(f: &DMat4, host: &str, face: i64) -> String {
    let n: Vec<String> = f.to_cols_array().iter().map(|x| x.to_string()).collect();
    format!("{host};{face};{}", n.join(","))
}

/// The saved frame, when it is of that host and face.
fn saved(e: &Entity, host: &str, face: i64) -> Option<DMat4> {
    let s = e.props.as_ref()?.get("hostFrame")?.as_str()?;
    let mut parts = s.split(';');
    if parts.next()? != host || parts.next()? != face.to_string() {
        return None;
    }
    let n: Vec<f64> = parts.next()?.split(',').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    Some(DMat4::from_cols_array(&n.try_into().ok()?))
}

fn set(e: &mut Entity, key: &str, v: Value) {
    e.props.get_or_insert_with(Default::default).insert(key.into(), v);
}

/// After a transform of `ids`: a guest moved together with its host already is where it goes. Its saved frame is
/// forgotten, so the next sync takes the new one without moving it again (Gambas moves it twice).
pub fn moved_together(entities: &mut [Entity], ids: &[String]) {
    for e in entities.iter_mut().filter(|e| e.entity == asset3d::GENDER) {
        let host = host_of(e);
        if !host.is_empty() && ids.iter().any(|i| i == host) && ids.contains(&e.id) {
            set(e, "hostFrame", "".into());
        }
    }
}

/// The guests follow their hosts; the indices of those that changed. `opening`: the first time after reading a file,
/// where a frame from a triangle is only taken (the triangles' order here may not be the writer's).
pub fn sync(p: &Project, entities: &mut [Entity], opening: bool) -> Vec<usize> {
    if !entities.iter().any(|e| e.entity == asset3d::GENDER && !host_of(e).is_empty()) {
        return Vec::new();
    }
    let ctx = Ctx::with_entities(p, entities);
    let mut found = Vec::new();
    for (i, e) in entities.iter().enumerate() {
        let host = host_of(e);
        if e.entity != asset3d::GENDER || host.is_empty() {
            continue;
        }
        // a deleted host: Undo may bring it back
        let Some(h) = entities.iter().find(|h| h.id == host) else { continue };
        let face = host_face(e);
        let triangle = face >= 0 && h.extra.get("faces").and_then(Value::as_array).is_none_or(|f| f.is_empty());
        match frame(&ctx, h, face) {
            Frame::Unknown => {}
            Frame::Gone => found.push((i, host.to_string(), face, None)),
            Frame::At(f1) => {
                let f0 = saved(e, host, face);
                if f0.is_some_and(|f0| f0.abs_diff_eq(f1, TOL)) {
                    continue;
                }
                let moved = f0.filter(|_| !(opening && triangle)).map(|f0| f1 * f0.inverse() * asset3d::matrix(e));
                found.push((i, host.to_string(), face, Some((f1, moved))));
            }
        }
    }
    drop(ctx);
    for (i, host, face, what) in &found {
        let e = &mut entities[*i];
        let Some((f1, moved)) = what else {
            set(e, "host", "".into());
            set(e, "hostFace", (-1).into());
            set(e, "hostFrame", "".into());
            continue;
        };
        if let Some(m) = moved {
            e.fparam = Some(m.to_cols_array().to_vec());
            let p = m.w_axis.truncate();
            e.pts = vec![p.x, p.y, p.z];
        }
        set(e, "hostFrame", text(f1, host, *face).into());
    }
    found.into_iter().map(|f| f.0).collect()
}

// ------------------------------------------------------------------------ placing (cadAssets)

/// A place of an Asset by which it is put (`AssetAnchor`): a point, a line or a surface, in the Asset's own
/// coordinates (metres, Y up), with the role of what receives it. `normal` is the side that touches the host
/// (a table's base: -Y; a lamp's back: -Z); `up` is a direction in its plane that follows the face's reference.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    pub name: String,
    /// point, line, surface
    pub kind: String,
    /// floor, wall, ceiling, edge, node, any
    pub role: String,
    pub p: DVec3,
    pub p2: Option<DVec3>,
    pub normal: DVec3,
    pub up: DVec3,
    /// A surface's outline, x y z by point
    pub outline: Vec<f64>,
}

pub const KINDS: [&str; 3] = ["point", "line", "surface"];
pub const ROLES: [&str; 6] = ["floor", "wall", "ceiling", "edge", "node", "any"];

fn vec3(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    (a.len() >= 3).then(|| DVec3::new(a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0)))
}

impl Anchor {
    fn make(name: &str, kind: &str, role: &str, p: DVec3, normal: DVec3, up: DVec3, outline: Vec<f64>) -> Anchor {
        Anchor { name: name.into(), kind: kind.into(), role: role.into(), p, p2: None, normal, up, outline }
    }

    /// The anchors of an Asset that has none of its own, from its box: base, back, top, bottom and origin.
    pub fn defaults(bx: Option<(DVec3, DVec3)>) -> Vec<Anchor> {
        let (lo, hi) = bx.unwrap_or((DVec3::ZERO, DVec3::ZERO));
        let (cx, cz) = ((lo.x + hi.x) / 2.0, (lo.z + hi.z) / 2.0);
        let v = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
        vec![
            Anchor::make("base", "surface", "floor", v(cx, lo.y, cz), v(0.0, -1.0, 0.0), v(0.0, 0.0, 1.0),
                vec![lo.x, lo.y, lo.z, hi.x, lo.y, lo.z, hi.x, lo.y, hi.z, lo.x, lo.y, hi.z]),
            Anchor::make("back", "surface", "wall", v(cx, (lo.y + hi.y) / 2.0, lo.z), v(0.0, 0.0, -1.0), v(0.0, 1.0, 0.0),
                vec![lo.x, lo.y, lo.z, hi.x, lo.y, lo.z, hi.x, hi.y, lo.z, lo.x, hi.y, lo.z]),
            Anchor::make("top", "surface", "ceiling", v(cx, hi.y, cz), v(0.0, 1.0, 0.0), v(0.0, 0.0, 1.0),
                vec![lo.x, hi.y, lo.z, hi.x, hi.y, lo.z, hi.x, hi.y, hi.z, lo.x, hi.y, hi.z]),
            Anchor::make("bottom", "point", "floor", v(cx, lo.y, cz), v(0.0, -1.0, 0.0), v(0.0, 0.0, 1.0), vec![]),
            Anchor::make("origin", "point", "any", DVec3::ZERO, v(0.0, -1.0, 0.0), v(0.0, 0.0, 1.0), vec![]),
        ]
    }

    /// The anchor used when none is chosen, by what the Asset is for (`AssetInfo.Placement`).
    pub fn default_for(placement: &str) -> &'static str {
        match placement {
            "wall" => "back",
            "ceiling" => "top",
            "free" => "bottom",
            _ => "base",
        }
    }

    pub fn from_json(c: &Value) -> Option<Anchor> {
        let name = c.get("name")?.as_str().filter(|n| !n.is_empty())?;
        let pick = |k: &str, list: &[&str], d: &str| {
            c.get(k).and_then(Value::as_str).filter(|x| list.contains(x)).unwrap_or(d).to_string()
        };
        Some(Anchor {
            name: name.into(),
            kind: pick("kind", &KINDS, "point"),
            role: pick("role", &ROLES, "any"),
            p: c.get("p").and_then(vec3).unwrap_or(DVec3::ZERO),
            p2: c.get("p2").and_then(vec3),
            normal: c.get("normal").and_then(vec3).unwrap_or(DVec3::new(0.0, -1.0, 0.0)),
            up: c.get("up").and_then(vec3).unwrap_or(DVec3::new(0.0, 0.0, 1.0)),
            outline: c.get("outline").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default(),
        })
    }

    pub fn to_json(&self) -> Value {
        let a = |v: DVec3| serde_json::json!([v.x, v.y, v.z]);
        let mut c = serde_json::json!({"name": self.name, "kind": self.kind, "role": self.role, "p": a(self.p),
            "normal": a(self.normal), "up": a(self.up)});
        if let Some(p2) = self.p2 {
            c["p2"] = a(p2);
        }
        if !self.outline.is_empty() {
            c["outline"] = serde_json::json!(self.outline);
        }
        c
    }

    /// "base (surface, floor)"
    pub fn label(&self) -> String {
        format!("{} ({}, {})", self.name, self.kind, self.role)
    }
}

/// An Asset's anchors: its own (`"anchors"`), else those of its mesh's box (`Asset.AnchorList`).
pub fn anchors_of(a: &sumi_file::model::Asset, assets: &mut asset3d::Assets) -> Vec<Anchor> {
    let own: Vec<Anchor> = a.extra.get("anchors").and_then(Value::as_array).map(|l| l.iter().filter_map(Anchor::from_json).collect()).unwrap_or_default();
    if !own.is_empty() {
        return own;
    }
    let bx = asset3d::is_mesh(a).then(|| assets.mesh(a).bounds).flatten();
    Anchor::defaults(bx)
}

/// The anchor of that name, else the Asset's default one, `base`, or the first (`Asset.AnchorNamed`).
pub fn anchor_named<'a>(list: &'a [Anchor], name: &str, default: &str) -> Option<&'a Anchor> {
    let find = |n: &str| (!n.is_empty()).then(|| list.iter().find(|a| a.name == n)).flatten();
    find(name).or_else(|| find(default)).or_else(|| find("base")).or_else(|| list.first())
}

fn any_perpendicular(v: DVec3) -> DVec3 {
    let h = if v.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
    (h - v * h.dot(v)).normalize_or_zero()
}

/// The reference direction in the plane of normal `n`: the vertical on a wall or a slope, +Z on a floor or a
/// ceiling; turned `rot` degrees about `n`.
pub fn reference(n: DVec3, rot: f64) -> DVec3 {
    let b = if n.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
    let b = (b - n * b.dot(n)).normalize_or_zero();
    if rot == 0.0 {
        return b;
    }
    let nb = n.cross(b);
    let (c, s) = (rot.to_radians().cos(), rot.to_radians().sin());
    b * c + nb * s
}

/// Whether a face of normal `n` (out of what receives) serves a role.
pub fn role_fits(role: &str, n: DVec3) -> bool {
    let u = n.normalize_or_zero();
    match role {
        "floor" => u.y > 0.7,
        "ceiling" => u.y < -0.7,
        "wall" => u.y.abs() < 0.3,
        "node" => false,
        _ => true,
    }
}

/// The matrix that puts anchor `a` at `p` against a face of normal `n` (the one looking out of what receives),
/// turned `rot` degrees about `n`, scaled, and mirrored (X negative) if asked.
pub fn place_matrix(a: &Anchor, p: DVec3, n: DVec3, rot: f64, scale: f64, mirror: bool) -> DMat4 {
    let az = (-a.normal).normalize_or_zero();
    let mut ax = (a.up - az * a.up.dot(az)).normalize_or_zero();
    if ax.length() < 0.5 {
        ax = any_perpendicular(az);
    }
    let ay = az.cross(ax);
    let tz = n.normalize_or_zero();
    let tx = reference(tz, rot);
    let ty = tz.cross(tx);
    // R takes ax, ay, az to tx, ty, tz
    let r = glam::DMat3::from_cols(tx, ty, tz) * glam::DMat3::from_cols(ax, ay, az).transpose();
    DMat4::from_translation(p)
        * DMat4::from_mat3(r)
        * DMat4::from_scale(DVec3::new(scale * if mirror { -1.0 } else { 1.0 }, scale, scale))
        * DMat4::from_translation(-a.p)
}

/// Where an anchor would go with the mouse: the point, the normal, the host ("" free) and its face.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub p: DVec3,
    pub n: DVec3,
    pub host: String,
    pub face: i64,
}

fn ray_polygon(o: DVec3, d: DVec3, poly: &[DVec3]) -> Option<(f64, DVec3, DVec3)> {
    let mut normal = DVec3::ZERO;
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        normal += DVec3::new((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y));
    }
    let n = normal.normalize_or_zero();
    if n == DVec3::ZERO {
        return None;
    }
    let den = n.dot(d);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = n.dot(poly[0] - o) / den;
    if t <= 0.0 {
        return None;
    }
    let q = o + d * t;
    // inside: the same side of every edge, as seen along the normal
    let inside = (0..poly.len()).all(|i| n.dot((poly[(i + 1) % poly.len()] - poly[i]).cross(q - poly[i])) >= -1e-9)
        || (0..poly.len()).all(|i| n.dot((poly[(i + 1) % poly.len()] - poly[i]).cross(q - poly[i])) <= 1e-9);
    inside.then_some((t, q, n))
}

/// Where the ray first touches `e`: (point, normal towards the ray, face): the face of an entity with faces, or the
/// triangle of what it builds (`tris`: the geometry already built; for the frame to match, in `elements::build`'s
/// order) (`Hosting.Hit`).
pub fn hit(e: &Entity, o: DVec3, d: DVec3, tris: &dyn Fn(&Entity) -> Vec<crate::builder::Vertex>) -> Option<(DVec3, DVec3, i64)> {
    let d = d.normalize_or_zero();
    let mut best: Option<(f64, DVec3, DVec3, i64)> = None;
    let mut take = |h: Option<(f64, DVec3, DVec3)>, i: usize| {
        if let Some((t, q, n)) = h {
            if best.as_ref().is_none_or(|b| t < b.0) {
                best = Some((t, q, n, i as i64));
            }
        }
    };
    if let Some(faces) = e.extra.get("faces").and_then(Value::as_array).filter(|f| !f.is_empty()) {
        for (i, f) in faces.iter().enumerate() {
            let n: Vec<f64> = f.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default();
            let poly: Vec<DVec3> = n.chunks_exact(3).map(|q| DVec3::new(q[0], q[1], q[2])).collect();
            if poly.len() >= 3 {
                take(ray_polygon(o, d, &poly), i);
            }
        }
    } else {
        let tris = tris(e);
        for (i, t) in tris.chunks_exact(3).enumerate() {
            let p = |k: usize| crate::builder::to_d(t[k].pos);
            take(ray_polygon(o, d, &[p(0), p(1), p(2)]), i);
        }
    }
    let (_, q, mut n, face) = best?;
    if n.dot(d) > 0.0 {
        n = -n;
    }
    Some((q, n, face))
}

/// The node at `p` (within `tol`).
pub fn node_at<'a>(entities: &'a [Entity], p: DVec3, tol: f64) -> Option<&'a Entity> {
    entities.iter().find(|e| e.entity == "NODE" && e.points().next().is_some_and(|q| DVec3::from(q).distance(p) <= tol.max(1e-6)))
}

/// Where anchor `a` goes with the mouse at `mouse` (the snapped point, or the one on the working plane); `ray` is the
/// mouse's ray and `hovered` the entity under it (`Hosting.Target`).
#[allow(clippy::too_many_arguments)]
pub fn target(
    a: &Anchor,
    entities: &[Entity],
    mouse: DVec3,
    ray: Option<(DVec3, DVec3)>,
    hovered: Option<&Entity>,
    node_tol: f64,
    tris: &dyn Fn(&Entity) -> Vec<crate::builder::Vertex>,
) -> Target {
    let free = |p: DVec3| Target { p, n: DVec3::Y, host: String::new(), face: -1 };
    if a.role == "node" {
        let e = node_at(entities, mouse, node_tol).or(hovered.filter(|h| h.entity == "NODE"));
        return match e.and_then(|e| e.points().next().map(|p| (e, DVec3::from(p)))) {
            Some((e, p)) => Target { p, n: DVec3::Y, host: e.id.clone(), face: -1 },
            None => free(mouse),
        };
    }
    if let (Some(h), Some((o, d))) = (hovered, ray) {
        if h.entity != asset3d::GENDER && h.entity != "NODE" {
            if let Some((q, n, face)) = hit(h, o, d, tris) {
                if role_fits(&a.role, n) {
                    // the snapped point if it is on the face's plane, else where the ray touches it
                    let p = if (mouse - q).dot(n.normalize_or_zero()).abs() < 1e-6 { mouse } else { q };
                    return Target { p, n, host: h.id.clone(), face };
                }
            }
        }
    }
    free(mouse)
}

/// The props of a placed, linked 3DAsset (for ADD): `anchor`, and if its host is there, `host`, `hostFace`, `hostFrame`.
pub fn link_props(ctx: &Ctx, anchor: &str, host: &str, face: i64, entities: &[Entity]) -> serde_json::Map<String, Value> {
    let mut c = serde_json::Map::new();
    c.insert("anchor".into(), anchor.into());
    if let Some(h) = entities.iter().find(|e| !host.is_empty() && e.id == host) {
        if let Frame::At(f) = frame(ctx, h, face) {
            c.insert("host".into(), host.into());
            c.insert("hostFace".into(), face.into());
            c.insert("hostFrame".into(), text(&f, host, face).into());
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scene() -> (Project, Vec<Entity>) {
        let p: Project = serde_json::from_value(json!({})).unwrap();
        // a wall face in the plane x = 0, and an asset on it
        let host = json!({"entity": "MESH", "id": "10", "faces": [[0, 0, 0, 0, 0, 4, 0, 3, 4, 0, 3, 0]]});
        let own = DMat4::from_translation(DVec3::new(0.0, 1.0, 2.0)).to_cols_array();
        let guest = json!({"entity": "3DAsset", "id": "11", "sparam": ["Lamp"], "pts": [0, 1, 2], "fparam": own,
            "props": {"anchor": "back", "host": "10", "hostFace": 0}});
        let e = vec![serde_json::from_value(host).unwrap(), serde_json::from_value(guest).unwrap()];
        (p, e)
    }

    fn shift(e: &mut Entity, dx: f64) {
        let faces = e.extra.get_mut("faces").unwrap().as_array_mut().unwrap();
        for f in faces {
            for (k, v) in f.as_array_mut().unwrap().iter_mut().enumerate() {
                if k % 3 == 0 {
                    *v = (v.as_f64().unwrap() + dx).into();
                }
            }
        }
    }

    #[test]
    fn the_guest_follows_its_face_and_is_freed_without_it() {
        let (p, mut e) = scene();
        // newly attached: the frame is taken, nothing moves
        assert_eq!(sync(&p, &mut e, false), [1]);
        assert_eq!(e[1].pts, [0.0, 1.0, 2.0]);
        assert!(sync(&p, &mut e, false).is_empty());
        shift(&mut e[0], 2.5);
        assert_eq!(sync(&p, &mut e, false), [1]);
        assert!(DVec3::from_slice(&e[1].pts).abs_diff_eq(DVec3::new(2.5, 1.0, 2.0), 1e-9), "{:?}", e[1].pts);
        e[1].props.as_mut().unwrap().insert("hostFace".into(), 3.into());
        sync(&p, &mut e, false);
        assert_eq!(host_of(&e[1]), "");
    }

    #[test]
    fn moved_with_its_host_it_moves_once() {
        let (p, mut e) = scene();
        sync(&p, &mut e, false);
        shift(&mut e[0], 2.0);
        e[1].pts = vec![2.0, 1.0, 2.0];
        e[1].fparam = Some(DMat4::from_translation(DVec3::new(2.0, 1.0, 2.0)).to_cols_array().to_vec());
        moved_together(&mut e, &["10".into(), "11".into()]);
        sync(&p, &mut e, false);
        assert_eq!(e[1].pts, [2.0, 1.0, 2.0]);
    }

    fn near(a: DVec3, b: [f64; 3]) -> bool {
        a.distance(DVec3::from(b)) < 1e-6
    }

    #[test]
    fn anchors_from_the_box() {
        let l = Anchor::defaults(Some((DVec3::ZERO, DVec3::new(1.0, 0.5, 0.4))));
        assert_eq!(l.len(), 5);
        assert_eq!(l.iter().find(|a| a.name == "back").unwrap().role, "wall");
        assert_eq!(l.iter().find(|a| a.name == "top").unwrap().normal.y, 1.0);
        let b = l.iter().find(|a| a.name == "back").unwrap();
        assert!(near(b.p, [0.5, 0.25, 0.0]) && b.kind == "surface");
        assert_eq!(Anchor::default_for("wall"), "back");
        assert_eq!(Anchor::default_for("ceiling"), "top");
        assert_eq!(Anchor::default_for("floor"), "base");
        let j = Anchor::from_json(&b.to_json()).unwrap();
        assert_eq!(&j, b);
        assert_eq!(j.outline.len(), 12);
    }

    #[test]
    fn the_matrix_puts_the_anchor_on_the_face() {
        let l = Anchor::defaults(Some((DVec3::ZERO, DVec3::new(1.0, 0.5, 0.4))));
        let back = l.iter().find(|a| a.name == "back").unwrap();
        // the back on a wall that looks to +X: flush, the front out, up stays up
        let m = place_matrix(back, DVec3::new(0.2, 1.5, 2.0), DVec3::X, 0.0, 1.0, false);
        assert!(near(m.transform_point3(DVec3::new(0.5, 0.25, 0.0)), [0.2, 1.5, 2.0]));
        assert!(near(m.transform_point3(DVec3::new(0.5, 0.25, 0.4)), [0.6, 1.5, 2.0]));
        assert!(near(m.transform_point3(DVec3::new(0.5, 0.75, 0.0)), [0.2, 2.0, 2.0]));
        // the base on the floor, turned 90 and scaled 2
        let base = l.iter().find(|a| a.name == "base").unwrap();
        let m = place_matrix(base, DVec3::new(3.0, 0.0, 3.0), DVec3::Y, 90.0, 2.0, false);
        assert!(near(m.transform_point3(DVec3::new(0.5, 0.0, 0.2)), [3.0, 0.0, 3.0]));
        let q = m.transform_point3(DVec3::new(0.5, 0.0, 0.4));
        assert!((q.x - 3.4).abs() < 1e-6 && (q.z - 3.0).abs() < 1e-6, "{q:?}");
        assert!(role_fits("floor", DVec3::Y) && !role_fits("floor", DVec3::X) && role_fits("wall", -DVec3::Z) && role_fits("ceiling", -DVec3::Y));
    }

    #[test]
    fn the_wall_under_the_mouse_takes_a_wall_anchor() {
        let p: Project = serde_json::from_value(json!({})).unwrap();
        // a wall of 0.2 x 3 x 4: the ray hits its face at x = 0.2
        let b = |x: f64, y: f64, z: f64| [x, y, z];
        let quad = |a: [f64; 3], b2: [f64; 3], c: [f64; 3], d: [f64; 3]| [a, b2, c, d].concat();
        let faces = json!([
            quad(b(0.0, 0.0, 0.0), b(0.0, 3.0, 0.0), b(0.0, 3.0, 4.0), b(0.0, 0.0, 4.0)),
            quad(b(0.2, 0.0, 0.0), b(0.2, 0.0, 4.0), b(0.2, 3.0, 4.0), b(0.2, 3.0, 0.0)),
        ]);
        let wall: Entity = serde_json::from_value(json!({"entity": "MESH", "id": "10", "faces": faces})).unwrap();
        let ents = vec![wall];
        let ctx = Ctx::with_entities(&p, &ents);
        let l = Anchor::defaults(Some((DVec3::ZERO, DVec3::new(1.0, 0.5, 0.4))));
        let ray = Some((DVec3::new(5.0, 1.5, 2.0), DVec3::new(-1.0, 0.0, 0.0)));
        let mouse = DVec3::new(0.2, 1.5, 2.0);
        let back = l.iter().find(|a| a.name == "back").unwrap();
        let none = |_: &Entity| Vec::new();
        let t = target(back, &ents, mouse, ray, Some(&ents[0]), 0.01, &none);
        assert_eq!(t.host, "10");
        assert!(near(t.n, [1.0, 0.0, 0.0]) && near(t.p, [0.2, 1.5, 2.0]), "{t:?}");
        // a floor anchor is not taken by a wall
        let base = l.iter().find(|a| a.name == "base").unwrap();
        assert_eq!(target(base, &ents, mouse, ray, Some(&ents[0]), 0.01, &none).host, "");
        // linked: the props carry the frame, and the guest follows the wall
        let props = link_props(&ctx, "back", &t.host, t.face, &ents);
        assert_eq!(props["host"], "10");
        assert!(props["hostFrame"].as_str().unwrap().starts_with("10;1;"));
    }
}
