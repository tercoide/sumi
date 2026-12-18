//! Entidades movidas, giradas, escaladas o reflejadas por una matriz de 4x4 como lo hace cada clase de Gambas
//! (`Transform`, `Xform`):
//! - por omisión (`EntityBase`) sus puntos, y la normal de una plana (`extrusion`) girada con ella;
//! - MESH: también las esquinas de sus caras, y un reflejo invierte cada cara (el exterior sigue siendo exterior);
//! - 3DAsset: la matriz va delante de la propia, y su punto la sigue (`cad3DBlock.Transform`);
//! - CIRCLE: el centro, el radio desde un punto de él; ARC: lo mismo, y sus ángulos medidos de nuevo en su plano (un
//!   reflejo los intercambia);
//! - TEXT: su altura y espesor por la escala, su dirección y normal giradas (un reflejo da vuelta la normal otra vez y
//!   la mueve por su espesor);
//! - SPLINE (las 3D) y NURBSSURFACE: también sus puntos de control (y puntos de ajuste, tangentes);
//! - INSERT: rechazado (un bloque 2D), como hace Gambas.
//!
//! [`transform`] dice falso cuando se rechaza la entidad: quien llama la lista como omitida.

use glam::{DMat3, DMat4, DVec3};
use serde_json::Value;
use sumi_file::Entity;

/// Un giro de `degrees` sobre `axis` por `base` (`Xform.Rotation`); antihorario visto desde la punta del eje.
pub fn rotation(base: DVec3, axis: DVec3, degrees: f64) -> DMat4 {
    let axis = axis.normalize_or(DVec3::Y);
    DMat4::from_translation(base) * DMat4::from_axis_angle(axis, degrees.to_radians()) * DMat4::from_translation(-base)
}

/// Una escala uniforme desde `base` (`Xform.Scaling`).
pub fn scaling(base: DVec3, factor: f64) -> DMat4 {
    DMat4::from_translation(base) * DMat4::from_scale(DVec3::splat(factor)) * DMat4::from_translation(-base)
}

/// El reflejo en el plano por `base` con esa normal (`Xform.Mirror`); None si la normal es cero.
pub fn mirror(base: DVec3, normal: DVec3) -> Option<DMat4> {
    let n = normal.try_normalize()?;
    let r = DMat3::IDENTITY - 2.0 * DMat3::from_cols(n * n.x, n * n.y, n * n.z);
    Some(DMat4::from_translation(base) * DMat4::from_mat3(r) * DMat4::from_translation(-base))
}

/// El determinante de la parte de 3x3 (`Xform.Det3`).
fn det3(m: &DMat4) -> f64 {
    DMat3::from_mat4(*m).determinant()
}

/// Da vuelta la orientación (un reflejo) (`Xform.IsMirror`).
pub fn is_mirror(m: &DMat4) -> bool {
    det3(m) < 0.0
}

/// La escala uniforme que hace: la raíz cúbica del determinante (`Xform.ScaleOf`).
pub fn scale_of(m: &DMat4) -> f64 {
    det3(m).abs().cbrt()
}

/// Una dirección transformada y hecha unitaria (`Xform.Direction`); None si se anula.
fn direction(m: &DMat4, v: DVec3) -> Option<DVec3> {
    let d = m.transform_vector3(v);
    (d.length() >= 1e-12).then(|| d / d.length())
}

/// Los ejes locales de un plano con esa normal (`puntos.EjesLocales`): X = Y global x n (o X global cuando la normal
/// es vertical), Y = n x X.
pub fn local_axes(normal: DVec3) -> Option<[DVec3; 3]> {
    if normal.length() < 1e-9 {
        return None;
    }
    let n = normal.normalize();
    let x = DVec3::new(n.z, 0.0, -n.x);
    let x = if x.length() < 1e-9 { DVec3::X } else { x.normalize() };
    Some([x, n.cross(x), n])
}

/// La normal de una entidad plana (`Xform.NormalOf`): su extrusión, o +Z.
pub fn normal_of(e: &Entity) -> DVec3 {
    e.extrusion.map(DVec3::from).unwrap_or(DVec3::Z)
}

/// El ángulo (grados) de una dirección en el plano de esa normal, desde su X local (`Xform.AngleInPlane`).
fn angle_in_plane(dir: DVec3, normal: DVec3) -> f64 {
    match local_axes(normal) {
        Some(ax) => dir.dot(ax[1]).atan2(dir.dot(ax[0])).to_degrees(),
        None => 0.0,
    }
}

/// La dirección de un ángulo (grados) en el plano de esa normal (`Xform.DirInPlane`).
fn dir_in_plane(degrees: f64, normal: DVec3) -> DVec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    match local_axes(normal) {
        Some(ax) => ax[0] * c + ax[1] * s,
        None => DVec3::new(c, s, 0.0),
    }
}

// Un punto local (x, y) del plano de la normal, llevado al mundo desde el origen `o`.
fn local_to_global(o: DVec3, normal: DVec3, x: f64, y: f64) -> DVec3 {
    match local_axes(normal) {
        Some(ax) => o + ax[0] * x + ax[1] * y,
        None => o,
    }
}

/// Los puntos de una lista plana x,y,z transformados en el lugar (`Xform.Points`, `FlatPoints`; los vectores sin el movimiento).
fn flat(m: &DMat4, a: &mut [f64], vectors: bool) {
    for q in a.chunks_exact_mut(3) {
        let v = DVec3::new(q[0], q[1], q[2]);
        let t = if vectors { m.transform_vector3(v) } else { m.transform_point3(v) };
        (q[0], q[1], q[2]) = (t.x, t.y, t.z);
    }
}

// Lo mismo para una lista plana guardada en JSON.
fn flat_json(m: &DMat4, v: Option<&mut Value>, vectors: bool) {
    let Some(Value::Array(a)) = v else { return };
    let mut f: Vec<f64> = a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
    flat(m, &mut f, vectors);
    *a = f.into_iter().map(Value::from).collect();
}

/// La extrusión girada con ella (`Xform.Normal`).
fn turn_normal(m: &DMat4, e: &mut Entity) {
    if let Some(n) = e.extrusion.and_then(|n| direction(m, DVec3::from(n))) {
        e.extrusion = Some(n.to_array());
    }
}

// La lista de parámetros decimales de la entidad, ampliada al largo pedido.
fn fparam_mut(e: &mut Entity, len: usize) -> &mut Vec<f64> {
    let f = e.fparam.get_or_insert_with(Vec::new);
    if f.len() < len {
        f.resize(len, 0.0);
    }
    f
}

// El primer punto de la entidad (su posición).
fn first_point(e: &Entity) -> DVec3 {
    e.points().next().map(DVec3::from).unwrap_or(DVec3::ZERO)
}

// Cambia el primer punto de la entidad.
fn set_first_point(e: &mut Entity, p: DVec3) {
    if e.pts.len() < 3 {
        e.pts.resize(3, 0.0);
    }
    e.pts[..3].copy_from_slice(&p.to_array());
}

/// Transforma la entidad en el lugar como lo hace su clase de Gambas; falso si la clase la rechaza (nada cambia).
pub fn transform(e: &mut Entity, m: &DMat4) -> bool {
    match e.entity.as_str() {
        "INSERT" => false,
        "3DAsset" => {
            // la matriz delante de la propia (por columnas), y P[0] su traslación (SyncPoint)
            let f = fparam_mut(e, 16);
            let mut own = DMat4::IDENTITY.to_cols_array();
            if f.iter().take(16).any(|x| *x != 0.0) {
                own.copy_from_slice(&f[..16]);
            }
            let new = (*m * DMat4::from_cols_array(&own)).to_cols_array();
            f[..16].copy_from_slice(&new);
            set_first_point(e, DVec3::new(new[12], new[13], new[14]));
            true
        }
        "MESH" => {
            let mirrored = is_mirror(m);
            if let Some(Value::Array(faces)) = e.extra.get_mut("faces") {
                for face in faces.iter_mut() {
                    let Value::Array(a) = face else { continue };
                    let mut f: Vec<f64> = a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
                    flat(m, &mut f, false);
                    let mut corners: Vec<[f64; 3]> = f.chunks_exact(3).map(|q| [q[0], q[1], q[2]]).collect();
                    if mirrored {
                        corners.reverse();
                    }
                    *a = corners.into_iter().flatten().map(Value::from).collect();
                }
            }
            flat(m, &mut e.pts, false);
            true
        }
        "CIRCLE" => {
            let c = first_point(e);
            let r = e.fparam(0);
            let on = local_to_global(c, normal_of(e), r, 0.0);
            let (c2, on2) = (m.transform_point3(c), m.transform_point3(on));
            set_first_point(e, c2);
            fparam_mut(e, 1)[0] = c2.distance(on2);
            turn_normal(m, e);
            true
        }
        "ARC" => {
            let c = first_point(e);
            let n0 = normal_of(e);
            let r = e.fparam(0);
            let cw = e.iparam(0) != 0;
            let point = |deg: f64| {
                let (s, co) = deg.to_radians().sin_cos();
                local_to_global(c, n0, r * co, if cw { -r * s } else { r * s })
            };
            let (a1, a2) = (point(e.fparam(1)), point(e.fparam(2)));
            let (c2, a1, a2) = (m.transform_point3(c), m.transform_point3(a1), m.transform_point3(a2));
            set_first_point(e, c2);
            turn_normal(m, e);
            let n = normal_of(e);
            let (f1, f2) = (angle_in_plane(a1 - c2, n), angle_in_plane(a2 - c2, n));
            let mirrored = is_mirror(m);
            let f = fparam_mut(e, 3);
            f[0] = c2.distance(a1);
            (f[1], f[2]) = if mirrored { (f2, f1) } else { (f1, f2) };
            true
        }
        "TEXT" | "MTEXT" => {
            // fparam: 0 altura, 1 ángulo (radianes, en su plano), 2 espesor
            let s = scale_of(m);
            let n = normal_of(e);
            let u = dir_in_plane(e.fparam(1).to_degrees(), n);
            let (Some(u), Some(mut n2)) = (direction(m, u), direction(m, n)) else { return false };
            flat(m, &mut e.pts, false);
            let f = fparam_mut(e, 3);
            f[0] *= s;
            f[2] *= s;
            let thickness = f[2];
            if is_mirror(m) {
                if e.pts.len() >= 3 {
                    let p = first_point(e) + n2 * thickness;
                    set_first_point(e, p);
                }
                n2 = -n2;
            }
            e.extrusion = Some(n2.to_array());
            fparam_mut(e, 2)[1] = angle_in_plane(u, n2).to_radians();
            true
        }
        "SPLINE" => {
            let Some(Value::Object(sp)) = e.extra.get_mut("spline") else {
                flat(m, &mut e.pts, false);
                return true;
            };
            // una spline 2D (el borde de un sombreado, dibujos viejos) no se puede girar fuera de su plano
            if sp.get("Dims").and_then(Value::as_i64).unwrap_or(2) != 3 {
                return false;
            }
            flat_json(m, sp.get_mut("ControlPoints"), false);
            flat_json(m, sp.get_mut("FitPoints"), false);
            flat_json(m, sp.get_mut("TangentInitial"), true);
            flat_json(m, sp.get_mut("TangentFinal"), true);
            flat(m, &mut e.pts, false);
            true
        }
        "NURBSSURFACE" => {
            if let Some(Value::Object(ns)) = e.extra.get_mut("nurbs") {
                flat_json(m, ns.get_mut("ControlPoints"), false);
            }
            flat(m, &mut e.pts, false);
            true
        }
        _ => {
            flat(m, &mut e.pts, false);
            turn_normal(m, e);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ent(v: Value) -> Entity {
        serde_json::from_value(v).unwrap()
    }

    fn close(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn mesh_faces_move_and_a_mirror_turns_them() {
        let mut e = ent(json!({"entity": "MESH", "pts": [0, 0, 0], "faces": [[0, 0, 0, 1, 0, 0, 0, 1, 0]]}));
        assert!(transform(&mut e, &DMat4::from_translation(DVec3::new(1.0, 2.0, 3.0))));
        assert_eq!(e.pts, [1.0, 2.0, 3.0]);
        assert_eq!(e.extra["faces"], json!([[1.0, 2.0, 3.0, 2.0, 2.0, 3.0, 1.0, 3.0, 3.0]]));
        // reflejado en x = 0: las esquinas en orden inverso
        let m = mirror(DVec3::ZERO, DVec3::X).unwrap();
        assert!(is_mirror(&m));
        transform(&mut e, &m);
        assert_eq!(e.extra["faces"], json!([[-1.0, 3.0, 3.0, -2.0, 2.0, 3.0, -1.0, 2.0, 3.0]]));
    }

    #[test]
    fn an_asset_takes_the_matrix_in_front() {
        let own = [2., 0., 0., 0., 0., 2., 0., 0., 0., 0., 2., 0., 1., 0., 0., 1.];
        let mut e = ent(json!({"entity": "3DAsset", "pts": [1, 0, 0], "fparam": own, "sparam": ["Tree"]}));
        transform(&mut e, &rotation(DVec3::ZERO, DVec3::Y, 90.0));
        let f = e.fparam.clone().unwrap();
        // su eje x (escalado 2) ahora a lo largo de -Z, y su origen de (1, 0, 0) a (0, 0, -1)
        assert!(close(&f[0..3], &[0.0, 0.0, -2.0]), "{f:?}");
        assert!(close(&f[12..15], &[0.0, 0.0, -1.0]));
        assert!(close(&e.pts, &[0.0, 0.0, -1.0]));
        // un 3DAsset sin números parte de la identidad
        let mut e = ent(json!({"entity": "3DAsset", "sparam": ["Tree"]}));
        transform(&mut e, &DMat4::from_translation(DVec3::new(0.0, 5.0, 0.0)));
        assert!(close(&e.fparam.unwrap(), &[1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 5., 0., 1.]));
    }

    #[test]
    fn circles_arcs_and_texts() {
        let mut c = ent(json!({"entity": "CIRCLE", "pts": [1, 0, 0], "fparam": [2]}));
        transform(&mut c, &scaling(DVec3::ZERO, 3.0));
        assert!(close(&c.pts, &[3.0, 0.0, 0.0]) && close(c.fparam.as_ref().unwrap(), &[6.0]));
        // un arco en el plano XY (normal +Z: X local = X global... Y x Z = X: la X local es +X), de 0 a 90 grados
        let mut a = ent(json!({"entity": "ARC", "pts": [0, 0, 0], "fparam": [1, 0, 90], "extrusion": [0, 0, 1]}));
        let ax = local_axes(DVec3::Z).unwrap();
        assert_eq!(ax[0], DVec3::X);
        transform(&mut a, &rotation(DVec3::ZERO, DVec3::Z, 90.0));
        assert!(close(a.fparam.as_ref().unwrap(), &[1.0, 90.0, 180.0]), "{:?}", a.fparam);
        // reflejado en x = 0: el inicio y el fin se intercambian
        transform(&mut a, &mirror(DVec3::ZERO, DVec3::X).unwrap());
        let f = a.fparam.clone().unwrap();
        assert!((f[0] - 1.0).abs() < 1e-9 && (f[1] - 0.0).abs() < 1e-9 && (f[2] - 90.0).abs() < 1e-9, "{f:?}");
        let mut t = ent(json!({"entity": "TEXT", "pts": [1, 0, 0], "fparam": [0.5, 0, 0]}));
        transform(&mut t, &scaling(DVec3::ZERO, 2.0));
        assert!(close(&t.pts, &[2.0, 0.0, 0.0]) && (t.fparam.unwrap()[0] - 1.0).abs() < 1e-9);
        assert!(!transform(&mut ent(json!({"entity": "INSERT"})), &DMat4::IDENTITY));
    }
}
