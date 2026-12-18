//! Sólidos desde un perfil (`MeshSweep`): una LINE, POLYLINE, CIRCLE, ARC o SPLINE girada alrededor de un eje (`revolve`)
//! o movida a lo largo de un camino (`sweep`). Ambos dan las caras (vueltas hacia afuera cuando cierran un sólido) y si
//! cierran uno; el comando hace una MESH con ellas.

use glam::{DMat3, DVec3};
use sumi_file::drawing::Drawing;
use sumi_file::Entity;

/// Vértices más cerca que esto son uno (`TriMesh.Weld`, 0,01 mm)
const WELD: f64 = 0.00001;
/// La mayor distancia de la cuerda a la curva (`Config.CurveTolerance`)
const CURVE_TOLERANCE: f64 = 0.001;

/// Pasos por vuelta para un radio (`cadPolyline.Segments`): 12 a 360, la cuerda dentro de la tolerancia
pub fn segments(r: f64) -> usize {
    if r <= 0.0 || CURVE_TOLERANCE >= r {
        return 12;
    }
    ((std::f64::consts::PI / (1.0 - CURVE_TOLERANCE / r).acos()).ceil() as usize).clamp(12, 360)
}

/// Los puntos de un arco en el plano de `normal` (`cadPolyline.ArcPoints`): ángulos desde la x local del plano hacia su
/// y (`puntos.LocalToGlobal`; con una normal vertical x es +X e y es -Z)
pub fn arc_points(c: DVec3, normal: DVec3, r: f64, start: f64, end: f64, full: bool) -> Vec<DVec3> {
    let (ax, ay) = crate::imprint::axes(normal.try_normalize().unwrap_or(DVec3::Y));
    let mut sweep = if full { 360.0 } else { end - start };
    while sweep <= 0.0 {
        sweep += 360.0;
    }
    let n = ((segments(r) as f64 * sweep / 360.0).ceil() as usize).max(1);
    let last = if full { n - 1 } else { n };
    (0..=last)
        .map(|i| {
            let t = (start + sweep * i as f64 / n as f64).to_radians();
            c + ax * (r * t.cos()) + ay * (r * t.sin())
        })
        .collect()
}

/// Los puntos de un perfil o un camino sin repetidos (`ProfilePoints`, `PathPoints`), y si es cerrado
pub fn profile_points(e: &Entity) -> Result<(Vec<DVec3>, bool), String> {
    let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
    // su plano: los círculos de una planta no tienen, yacen en el suelo
    let n = e.extrusion.map(DVec3::from).unwrap_or(DVec3::Y);
    let (mut a, mut closed) = match (e.entity.as_str(), e.drawing()) {
        ("LINE", _) => (pts, false),
        // un rectángulo siempre es cerrado (`cadPolyline.ClosedOf`)
        ("RECTANGLE", _) => (pts, true),
        (_, Some(Drawing::Polyline { closed })) => (pts, closed),
        (_, Some(Drawing::Circle { radius })) => (arc_points(*pts.first().ok_or("no center")?, n, radius, 0.0, 360.0, true), true),
        (_, Some(Drawing::Arc { radius, start, end })) => (arc_points(*pts.first().ok_or("no center")?, n, radius, start, end, false), false),
        _ => return Err(format!("{} {} is not a profile: use a line, a polyline (circles, arcs and rectangles are polylines) or a spline", e.entity, e.id)),
    };
    a.dedup_by(|x, y| (*x - *y).length() < 1e-9);
    if a.len() > 2 && (a[0] - a[a.len() - 1]).length() < 1e-9 {
        a.pop();
        closed = true;
    }
    if a.len() < 2 {
        return Err("The path has no length".into());
    }
    Ok((a, closed))
}

fn add_face(faces: &mut Vec<Vec<DVec3>>, pts: &[DVec3]) {
    let mut out: Vec<DVec3> = Vec::new();
    for p in pts {
        if out.last().is_some_and(|l| (*p - *l).length() < WELD) {
            continue;
        }
        out.push(*p);
    }
    if out.len() > 1 && (out[0] - out[out.len() - 1]).length() < WELD {
        out.pop();
    }
    if out.len() >= 3 {
        faces.push(out);
    }
}

/// El volumen que encierran las caras: positivo cuando están vueltas hacia afuera
pub fn volume(faces: &[Vec<DVec3>]) -> f64 {
    faces.iter().map(|f| (1..f.len().saturating_sub(1)).map(|k| f[0].dot(f[k].cross(f[k + 1]))).sum::<f64>()).sum::<f64>() / 6.0
}

fn outward(faces: &mut [Vec<DVec3>]) {
    if volume(faces) < 0.0 {
        for f in faces {
            f.reverse();
        }
    }
}

/// El perfil girado `angle` grados (antihorario visto desde la punta del eje) alrededor del eje por `base`
/// a lo largo de `axis`; `n` pasos (0: desde la tolerancia de curva). Las caras y si cierran un sólido.
pub fn revolve(prof: &[DVec3], closed: bool, base: DVec3, axis: DVec3, angle: f64, n: usize) -> Result<(Vec<Vec<DVec3>>, bool), String> {
    let a = axis.try_normalize().ok_or("The axis has no direction")?;
    if angle == 0.0 {
        return Err("The angle can't be 0".into());
    }
    if angle.abs() > 360.0 {
        return Err("The angle must be at most 360 degrees".into());
    }
    if prof.len() < 2 {
        return Err("The profile needs two points or more".into());
    }
    let full = (angle.abs() - 360.0).abs() < 1e-9;
    let radial = |p: DVec3| {
        let v = p - base;
        v - a * v.dot(a)
    };
    let (mut u, mut rmax) = (None::<DVec3>, 0.0f64);
    for p in prof {
        let w = radial(*p);
        let r = w.length();
        rmax = rmax.max(r);
        if r < WELD {
            continue;
        }
        match u {
            None => u = Some(w / r),
            Some(u) if w.dot(u) < -0.5 * r => return Err("The profile crosses the axis: keep it on one side".into()),
            _ => {}
        }
    }
    if rmax < WELD {
        return Err("The profile lies on the axis".into());
    }
    let mut n = if n > 0 { n } else { (segments(rmax) as f64 * angle.abs() / 360.0).ceil() as usize };
    let rings_n = if full {
        n = n.max(3);
        n
    } else {
        n = n.max(1);
        n + 1
    };
    let turn = |p: DVec3, th: f64| {
        if radial(p).length() < WELD {
            return p;
        }
        base + DMat3::from_axis_angle(a, th) * (p - base)
    };
    let rings: Vec<Vec<DVec3>> = (0..rings_n).map(|j| prof.iter().map(|p| turn(*p, angle.to_radians() * j as f64 / n as f64)).collect()).collect();
    let mut faces = Vec::new();
    let nseg = if closed { prof.len() } else { prof.len() - 1 };
    for i in 0..nseg {
        let i2 = (i + 1) % prof.len();
        for j in 0..n {
            let j2 = if full { (j + 1) % rings_n } else { j + 1 };
            add_face(&mut faces, &[rings[j][i], rings[j][i2], rings[j2][i2], rings[j2][i]]);
        }
    }
    if !full && closed {
        let mut cap = rings[0].clone();
        cap.reverse();
        add_face(&mut faces, &cap);
        add_face(&mut faces, &rings[n]);
    }
    let ends_on_axis = radial(prof[0]).length() < WELD && radial(prof[prof.len() - 1]).length() < WELD;
    let solid = closed || (full && ends_on_axis);
    if faces.is_empty() {
        return Err("The profile makes no faces".into());
    }
    if solid {
        outward(&mut faces);
    }
    Ok((faces, solid))
}

/// La normal de Newell de un polígono
fn newell(p: &[DVec3]) -> DVec3 {
    let mut n = DVec3::ZERO;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        n += DVec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
    }
    n
}

/// El perfil movido a lo largo del camino; `base` (None: el centro de un perfil cerrado, el primer punto de uno abierto) va a
/// el inicio del camino y con `align` el perfil gira perpendicular al camino, cortado por los planos de inglete en sus esquinas
pub fn sweep(prof: &[DVec3], prof_closed: bool, path: &[DVec3], path_closed: bool, base: Option<DVec3>, align: bool) -> Result<(Vec<Vec<DVec3>>, bool), String> {
    let np = path.len();
    if np < 2 {
        return Err("The path has no length".into());
    }
    if prof.len() < 2 {
        return Err("The profile needs two points or more".into());
    }
    let path_closed = path_closed && np >= 3;
    let nseg = if path_closed { np } else { np - 1 };
    let mut dirs = Vec::new();
    for k in 0..nseg {
        dirs.push((path[(k + 1) % np] - path[k]).try_normalize().ok_or("The path has two points in the same place")?);
    }
    let mut miters = Vec::new();
    for k in 0..np {
        if !path_closed && k == 0 {
            miters.push(dirs[0]);
        } else if !path_closed && k == np - 1 {
            miters.push(dirs[nseg - 1]);
        } else {
            let m = (dirs[(k + nseg - 1) % nseg] + dirs[k % nseg]).try_normalize().ok_or(format!("The path goes back on itself at its point {}", k + 1))?;
            miters.push(m);
        }
    }
    let base = base.unwrap_or_else(|| if prof_closed { prof.iter().fold(DVec3::ZERO, |a, p| a + *p) / prof.len() as f64 } else { prof[0] });
    let mut m = DMat3::IDENTITY;
    if align {
        let mut n = match newell(prof).try_normalize() {
            Some(n) => n,
            None => {
                let l = (prof[prof.len() - 1] - prof[0]).try_normalize().ok_or("The profile has no plane: its points are all in one place")?;
                (dirs[0] - l * dirs[0].dot(l)).try_normalize().ok_or("The profile has no plane: its points are all in one place")?
            }
        };
        if n.dot(dirs[0]) < 0.0 {
            n = -n;
        }
        let ax = n.cross(dirs[0]);
        if ax.length() >= 1e-12 {
            m = DMat3::from_axis_angle(ax.normalize(), n.dot(dirs[0]).clamp(-1.0, 1.0).acos());
        }
    }
    let project = |cut: &[DVec3], d: DVec3, pp: DVec3, mi: DVec3, k: usize| -> Result<Vec<DVec3>, String> {
        let dd = d.dot(mi);
        if dd < 0.1 {
            return Err(format!("The path turns too sharply at its point {k} (more than 168 degrees)"));
        }
        Ok(cut.iter().map(|p| *p + d * ((pp - *p).dot(mi) / dd)).collect())
    };
    let mut cut: Vec<DVec3> = prof.iter().map(|p| path[0] + m * (*p - base)).collect();
    if align && path_closed {
        cut = project(&cut, dirs[0], path[0], miters[0], 1)?;
    }
    let mut secs = vec![cut];
    for k in 1..np {
        let c = if align {
            project(&secs[k - 1], dirs[k - 1], path[k], miters[k], k + 1)?
        } else {
            secs[0].iter().map(|p| *p + (path[k] - path[0])).collect()
        };
        secs.push(c);
    }
    let nsec = secs.len();
    let mut faces = Vec::new();
    let n = prof.len();
    for k in 0..nseg {
        let k2 = (k + 1) % nsec;
        for i in 0..(if prof_closed { n } else { n - 1 }) {
            let i2 = (i + 1) % n;
            add_face(&mut faces, &[secs[k][i], secs[k][i2], secs[k2][i2], secs[k2][i]]);
        }
    }
    if prof_closed && !path_closed {
        let mut cap = secs[0].clone();
        cap.reverse();
        add_face(&mut faces, &cap);
        add_face(&mut faces, &secs[nsec - 1]);
    }
    if faces.is_empty() {
        return Err("The profile makes no faces".into());
    }
    if prof_closed {
        outward(&mut faces);
    }
    Ok((faces, prof_closed))
}
