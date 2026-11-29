//! sumi-e's solids as Gambas builds them (`cadParallelepiped`, `cadCilinder`, `cadSphere`, `cadTorus`): once built
//! each is a plain MESH, its faces flat polygons turned outward. Built on the ground plane (XZ, Y up), whose local
//! axes are x = +X, y = -Z, axis = +Y.

use glam::DVec3;

const AX: [DVec3; 3] = [DVec3::X, DVec3::NEG_Z, DVec3::Y];

fn at(c: DVec3, x: f64, y: f64, z: f64) -> DVec3 {
    c + AX[0] * x + AX[1] * y + AX[2] * z
}

fn signed_volume(faces: &[Vec<DVec3>]) -> f64 {
    let mut v = 0.0;
    for f in faces {
        for k in 1..f.len().saturating_sub(1) {
            v += f[0].dot(f[k].cross(f[k + 1]));
        }
    }
    v / 6.0
}

/// A prism (or frustum, or pyramid) on a flat base: its top's center is the base's plus (dx, dy, dz), scaled by
/// `top` from its center
pub fn prism(base: &[DVec3], d: DVec3, top: f64) -> Vec<Vec<DVec3>> {
    if base.len() < 3 {
        return vec![];
    }
    let cg = base.iter().fold(DVec3::ZERO, |a, p| a + *p) / base.len() as f64;
    let cg2 = cg + d;
    let lid: Vec<DVec3> = base.iter().map(|p| if top == 0.0 { cg2 } else { cg2 + (*p - cg) * top }).collect();
    let mut faces = vec![base.to_vec()];
    if top != 0.0 {
        faces.push(lid.clone());
    }
    let n = base.len();
    for i in 0..n {
        let i2 = (i + 1) % n;
        let mut f = vec![base[i], base[i2], lid[i2]];
        if top != 0.0 {
            f.push(lid[i]);
        }
        faces.push(f);
    }
    faces[0].reverse();
    if signed_volume(&faces) < 0.0 {
        for f in &mut faces {
            f.reverse();
        }
    }
    faces
}

/// A cylinder's base circle: as many sides as the radius takes at 0.1 m each, 18 if under 6, at most 64
pub fn cylinder(c: DVec3, r: f64, d: DVec3, top: f64) -> Vec<Vec<DVec3>> {
    let mut n = (r * 2.0 * std::f64::consts::PI / 0.1) as usize;
    if n < 6 {
        n = 18;
    }
    n = n.min(64);
    let base: Vec<DVec3> = (0..n).map(|i| {
        let t = i as f64 * 2.0 * std::f64::consts::PI / n as f64;
        c + DVec3::new(r * t.cos(), 0.0, -r * t.sin())
    }).collect();
    prism(&base, d, top)
}

pub fn sphere(c: DVec3, r: f64, segments: usize) -> Vec<Vec<DVec3>> {
    if r <= 0.0 {
        return vec![];
    }
    let pi = std::f64::consts::PI;
    let n = segments.max(6);
    let lat = (n / 2).max(2);
    let (north, south) = (at(c, 0.0, 0.0, r), at(c, 0.0, 0.0, -r));
    let rings: Vec<Vec<DVec3>> = (1..lat).map(|k| {
        let phi = pi * k as f64 / lat as f64;
        (0..n).map(|i| {
            let t = 2.0 * pi * i as f64 / n as f64;
            at(c, r * phi.sin() * t.cos(), r * phi.sin() * t.sin(), r * phi.cos())
        }).collect()
    }).collect();
    let mut f = Vec::new();
    for i in 0..n {
        let i2 = (i + 1) % n;
        f.push(vec![north, rings[0][i], rings[0][i2]]);
        for k in 0..rings.len() - 1 {
            f.push(vec![rings[k][i], rings[k + 1][i], rings[k + 1][i2], rings[k][i2]]);
        }
        let l = rings.len() - 1;
        f.push(vec![rings[l][i], south, rings[l][i2]]);
    }
    f
}

pub fn torus(c: DVec3, major: f64, tube: f64, segments: usize) -> Vec<Vec<DVec3>> {
    if major <= 0.0 || tube <= 0.0 {
        return vec![];
    }
    let pi = std::f64::consts::PI;
    let nu = segments.max(6);
    let nv = (nu / 2).max(3);
    let v = |i: usize, j: usize| {
        let (t, p) = (2.0 * pi * i as f64 / nu as f64, 2.0 * pi * j as f64 / nv as f64);
        let rho = major + tube * p.cos();
        at(c, rho * t.cos(), rho * t.sin(), tube * p.sin())
    };
    let mut f = Vec::new();
    for i in 0..nu {
        for j in 0..nv {
            let (i2, j2) = ((i + 1) % nu, (j + 1) % nv);
            f.push(vec![v(i, j), v(i2, j), v(i2, j2), v(i, j2)]);
        }
    }
    f
}

/// A solid as it is asked for: its values only matter while it is built, then it is a MESH
#[derive(Debug, Clone, PartialEq)]
pub enum Solid {
    /// A prism on a flat base (its corners), its top's center moved by `offset` and scaled by `top`
    Prism { base: Vec<DVec3>, offset: DVec3, top: f64 },
    Cylinder { center: DVec3, radius: f64, offset: DVec3, top: f64 },
    Sphere { center: DVec3, radius: f64, segments: usize },
    Torus { center: DVec3, radius: f64, tube: f64, segments: usize },
}

impl Solid {
    /// From ADD's entity: its type, points and named values (`dx`, `dy`, `dz`, `topScale`, `radius`, `tube`,
    /// `segments`; Gambas' names and defaults)
    pub fn from_json(gender: &str, pts: &[DVec3], props: &serde_json::Map<String, serde_json::Value>) -> Option<Solid> {
        let f = |k: &str, d: f64| props.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
        let offset = DVec3::new(f("dx", 0.0), f("dy", 1.0), f("dz", 0.0));
        let center = *pts.first()?;
        Some(match gender {
            "PARALLELEPIPED" => Solid::Prism { base: pts.to_vec(), offset, top: f("topScale", 1.0) },
            "CILINDER" => Solid::Cylinder { center, radius: f("radius", 1.0), offset, top: f("topScale", 1.0) },
            "SPHERE" => Solid::Sphere { center, radius: f("radius", 1.0), segments: f("segments", 24.0) as usize },
            "TORUS" => Solid::Torus { center, radius: f("radius", 2.0), tube: f("tube", 0.5), segments: f("segments", 24.0) as usize },
            _ => return None,
        })
    }

    pub fn faces(&self) -> Vec<Vec<DVec3>> {
        match self {
            Solid::Prism { base, offset, top } => prism(base, *offset, *top),
            Solid::Cylinder { center, radius, offset, top } => cylinder(*center, *radius, *offset, *top),
            Solid::Sphere { center, radius, segments } => sphere(*center, *radius, *segments),
            Solid::Torus { center, radius, tube, segments } => torus(*center, *radius, *tube, *segments),
        }
    }
}
