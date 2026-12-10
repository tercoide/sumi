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
}
