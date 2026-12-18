//! Assets de malla colocados (`3DAsset`) unidos a lo que los recibe (`Hosting.Sync`): las propiedades del huésped guardan
//! su `host` (un id), `hostFace` (una cara de una malla, un triángulo de la geometría de un elemento, o -1 para el punto de
//! la entidad) y `hostFrame`, el marco de esa cara cuando el huésped se colocó por última vez ("host;face;16 números", por
//! columnas). Cuando el marco cambia el huésped lo acompaña: nuevo = F1 * F0⁻¹ * propio.

use glam::{DMat4, DVec3};
use serde_json::Value;
use sumi_file::entity::Entity;
use sumi_file::model::Project;

use crate::{asset3d, Ctx};

const TOL: f64 = 1e-7;

/// El anfitrión del huésped ("" o "none": libre).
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
    /// La cara ya no está: el huésped se queda, libre
    Gone,
    /// El anfitrión no tiene geometría aquí para decirlo: no se hace nada
    Unknown,
}

/// Columnas x (hacia la segunda esquina), y, z (la normal) y la primera esquina.
fn from_corners(o: DVec3, p1: DVec3, normal: DVec3) -> Frame {
    let z = normal.normalize_or_zero();
    let x = p1 - o;
    let x = (x - z * x.dot(z)).normalize_or_zero();
    if z == DVec3::ZERO || x == DVec3::ZERO {
        return Frame::Gone;
    }
    Frame::At(DMat4::from_cols(x.extend(0.0), z.cross(x).extend(0.0), z.extend(0.0), o.extend(1.0)))
}

/// `HostFrame`: el marco de la cara `face` de `h`.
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
        // la normal de Newell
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

/// El marco guardado, cuando es de ese anfitrión y cara.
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

/// Tras una transformación de `ids`: un huésped movido junto con su anfitrión ya está donde va. Su marco guardado se
/// olvida, así la próxima sincronización toma el nuevo sin moverlo otra vez (Gambas lo mueve dos veces).
pub fn moved_together(entities: &mut [Entity], ids: &[String]) {
    for e in entities.iter_mut().filter(|e| e.entity == asset3d::GENDER) {
        let host = host_of(e);
        if !host.is_empty() && ids.iter().any(|i| i == host) && ids.contains(&e.id) {
            set(e, "hostFrame", "".into());
        }
    }
}

/// Los huéspedes siguen a sus anfitriones; los índices de los que cambiaron. `opening`: la primera vez tras leer un archivo,
/// donde un marco de un triángulo sólo se toma (el orden de los triángulos aquí puede no ser el del escritor).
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
        // un anfitrión borrado: Deshacer puede traerlo de vuelta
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

// ------------------------------------------------------------------------ colocar (cadAssets)

/// Un lugar de un Asset por el cual se coloca (`AssetAnchor`): un punto, una línea o una superficie, en las coordenadas
/// propias del Asset (metros, Y arriba), con el papel de lo que lo recibe. `normal` es el lado que toca al anfitrión (la
/// base de una mesa: -Y; el dorso de una lámpara: -Z); `up` es una dirección en su plano que sigue la referencia de la cara.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    pub name: String,
    /// punto, línea, superficie
    pub kind: String,
    /// piso, muro, cielorraso, arista, nodo, cualquiera
    pub role: String,
    pub p: DVec3,
    pub p2: Option<DVec3>,
    pub normal: DVec3,
    pub up: DVec3,
    /// El contorno de una superficie, x y z por punto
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

    /// Los anclajes de un Asset que no tiene propios, desde su caja: base, dorso, tope, fondo y origen.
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

    /// El anclaje usado cuando no se elige ninguno, según para qué es el Asset (`AssetInfo.Placement`).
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

/// Los anclajes de un Asset: los propios (`"anchors"`), si no los de la caja de su malla (`Asset.AnchorList`).
pub fn anchors_of(a: &sumi_file::model::Asset, assets: &mut asset3d::Assets) -> Vec<Anchor> {
    let own: Vec<Anchor> = a.extra.get("anchors").and_then(Value::as_array).map(|l| l.iter().filter_map(Anchor::from_json).collect()).unwrap_or_default();
    if !own.is_empty() {
        return own;
    }
    let bx = asset3d::is_mesh(a).then(|| assets.mesh(a).bounds).flatten();
    Anchor::defaults(bx)
}

/// El anclaje de ese nombre, si no el predeterminado del Asset, `base`, o el primero (`Asset.AnchorNamed`).
pub fn anchor_named<'a>(list: &'a [Anchor], name: &str, default: &str) -> Option<&'a Anchor> {
    let find = |n: &str| (!n.is_empty()).then(|| list.iter().find(|a| a.name == n)).flatten();
    find(name).or_else(|| find(default)).or_else(|| find("base")).or_else(|| list.first())
}

fn any_perpendicular(v: DVec3) -> DVec3 {
    let h = if v.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
    (h - v * h.dot(v)).normalize_or_zero()
}

/// La dirección de referencia en el plano de normal `n`: la vertical en un muro o una pendiente, +Z en un piso o un
/// cielorraso; girada `rot` grados sobre `n`.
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

/// Si una cara de normal `n` (hacia afuera de lo que recibe) sirve a un papel.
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

/// La matriz que pone el anclaje `a` en `p` contra una cara de normal `n` (la que mira hacia afuera de lo que recibe),
/// girada `rot` grados sobre `n`, escalada, y reflejada (X negativa) si se pide.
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
    // R lleva ax, ay, az a tx, ty, tz
    let r = glam::DMat3::from_cols(tx, ty, tz) * glam::DMat3::from_cols(ax, ay, az).transpose();
    DMat4::from_translation(p)
        * DMat4::from_mat3(r)
        * DMat4::from_scale(DVec3::new(scale * if mirror { -1.0 } else { 1.0 }, scale, scale))
        * DMat4::from_translation(-a.p)
}

/// Dónde iría un anclaje con el mouse: el punto, la normal, el anfitrión ("" libre) y su cara.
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
    // adentro: el mismo lado de cada arista, visto a lo largo de la normal
    let inside = (0..poly.len()).all(|i| n.dot((poly[(i + 1) % poly.len()] - poly[i]).cross(q - poly[i])) >= -1e-9)
        || (0..poly.len()).all(|i| n.dot((poly[(i + 1) % poly.len()] - poly[i]).cross(q - poly[i])) <= 1e-9);
    inside.then_some((t, q, n))
}

/// Donde el rayo toca primero a `e`: (punto, normal hacia el rayo, cara): la cara de una entidad con caras, o el triángulo de
/// lo que construye (`tris`: la geometría ya construida; para que el marco coincida, en el orden de `elements::build`)
/// (`Hosting.Hit`).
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

/// El nodo en `p` (a menos de `tol`).
pub fn node_at<'a>(entities: &'a [Entity], p: DVec3, tol: f64) -> Option<&'a Entity> {
    entities.iter().find(|e| e.entity == "NODE" && e.points().next().is_some_and(|q| DVec3::from(q).distance(p) <= tol.max(1e-6)))
}

/// Dónde va el anclaje `a` con el mouse en `mouse` (el punto con snap, o el del plano de trabajo); `ray` es el rayo del
/// mouse y `hovered` la entidad bajo él (`Hosting.Target`).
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
                    // el punto con snap si está en el plano de la cara, si no donde el rayo la toca
                    let p = if (mouse - q).dot(n.normalize_or_zero()).abs() < 1e-6 { mouse } else { q };
                    return Target { p, n, host: h.id.clone(), face };
                }
            }
        }
    }
    free(mouse)
}

/// Las propiedades de un 3DAsset colocado y enlazado (para ADD): `anchor`, y si su anfitrión está, `host`, `hostFace`, `hostFrame`.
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
        // una cara de muro en el plano x = 0, y un asset sobre ella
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
        // recién unido: se toma el marco, nada se mueve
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
        // el dorso en un muro que mira a +X: al ras, el frente afuera, arriba sigue arriba
        let m = place_matrix(back, DVec3::new(0.2, 1.5, 2.0), DVec3::X, 0.0, 1.0, false);
        assert!(near(m.transform_point3(DVec3::new(0.5, 0.25, 0.0)), [0.2, 1.5, 2.0]));
        assert!(near(m.transform_point3(DVec3::new(0.5, 0.25, 0.4)), [0.6, 1.5, 2.0]));
        assert!(near(m.transform_point3(DVec3::new(0.5, 0.75, 0.0)), [0.2, 2.0, 2.0]));
        // la base en el piso, girada 90 y escalada 2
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
        // un muro de 0,2 x 3 x 4: el rayo golpea su cara en x = 0,2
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
        // un anclaje de piso no lo toma un muro
        let base = l.iter().find(|a| a.name == "base").unwrap();
        assert_eq!(target(base, &ents, mouse, ray, Some(&ents[0]), 0.01, &none).host, "");
        // enlazado: las propiedades llevan el marco, y el huésped sigue al muro
        let props = link_props(&ctx, "back", &t.host, t.face, &ents);
        assert_eq!(props["host"], "10");
        assert!(props["hostFrame"].as_str().unwrap().starts_with("10;1;"));
    }
}
