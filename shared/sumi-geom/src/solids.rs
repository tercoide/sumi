//! Los sólidos de sumi-e como los construye Gambas (`cadParallelepiped`, `cadCilinder`, `cadSphere`, `cadTorus`): una vez
//! construidos cada uno es una MESH simple, sus caras polígonos planos vueltos hacia afuera. Se construyen en el plano de
//! dibujo (`Plane`; el suelo, XZ, por omisión).

use glam::DVec3;

/// El plano de dibujo (`Model.Plane2D`): donde se construyen los sólidos, círculos y el eje por omisión de revolución
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Plane {
    /// El suelo, el predeterminado
    #[default]
    XZ,
    /// Vertical, mirando a +Z
    XY,
    /// Vertical, mirando a +X
    YZ,
}

impl Plane {
    pub fn parse(s: &str) -> Option<Plane> {
        match s.trim().to_uppercase().as_str() {
            "XZ" => Some(Plane::XZ),
            "XY" => Some(Plane::XY),
            "YZ" => Some(Plane::YZ),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Plane::XZ => "XZ",
            Plane::XY => "XY",
            Plane::YZ => "YZ",
        }
    }

    pub fn normal(self) -> DVec3 {
        self.axes()[2]
    }

    /// Sus ejes locales x, y y la normal (`WorkAxes`, `puntos.EjesLocales`)
    pub fn axes(self) -> [DVec3; 3] {
        match self {
            Plane::XZ => [DVec3::X, DVec3::NEG_Z, DVec3::Y],
            Plane::XY => [DVec3::X, DVec3::Y, DVec3::Z],
            Plane::YZ => [DVec3::NEG_Z, DVec3::Y, DVec3::X],
        }
    }

    /// Un punto del plano por sus coordenadas 2D desde c (`glx.XYZ`)
    pub fn xyz(self, c: DVec3, x: f64, y: f64) -> DVec3 {
        c + match self {
            Plane::XZ => DVec3::new(x, 0.0, -y),
            Plane::XY => DVec3::new(x, y, 0.0),
            Plane::YZ => DVec3::new(0.0, y, -x),
        }
    }
}

fn at(ax: &[DVec3; 3], c: DVec3, x: f64, y: f64, z: f64) -> DVec3 {
    c + ax[0] * x + ax[1] * y + ax[2] * z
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

/// Un prisma (o tronco, o pirámide) sobre una base plana: el centro de su tope es el de la base más (dx, dy, dz), escalado por
/// `top` desde su centro
pub fn prism(base: &[DVec3], d: DVec3, top: f64) -> Vec<Vec<DVec3>> {
    if base.len() < 3 {
        return vec![];
    }
    // el centro de la base es el de su caja (`puntos.CenterGravity3dP`)
    let (lo, hi) = base.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let cg = (lo + hi) / 2.0;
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

/// El círculo base de un cilindro: tantos lados como pida el radio a 0,1 m cada uno, 18 si es menos de 6, como máximo 64
pub fn cylinder(plane: Plane, c: DVec3, r: f64, d: DVec3, top: f64) -> Vec<Vec<DVec3>> {
    let mut n = (r * 2.0 * std::f64::consts::PI / 0.1) as usize;
    if n < 6 {
        n = 18;
    }
    n = n.min(64);
    let base: Vec<DVec3> = (0..n).map(|i| {
        let t = i as f64 * 2.0 * std::f64::consts::PI / n as f64;
        plane.xyz(c, r * t.cos(), r * t.sin())
    }).collect();
    prism(&base, d, top)
}

pub fn sphere(plane: Plane, c: DVec3, r: f64, segments: usize) -> Vec<Vec<DVec3>> {
    if r <= 0.0 {
        return vec![];
    }
    let pi = std::f64::consts::PI;
    let n = segments.max(6);
    let lat = (n / 2).max(2);
    let ax = plane.axes();
    let (north, south) = (at(&ax, c, 0.0, 0.0, r), at(&ax, c, 0.0, 0.0, -r));
    let rings: Vec<Vec<DVec3>> = (1..lat).map(|k| {
        let phi = pi * k as f64 / lat as f64;
        (0..n).map(|i| {
            let t = 2.0 * pi * i as f64 / n as f64;
            at(&ax, c, r * phi.sin() * t.cos(), r * phi.sin() * t.sin(), r * phi.cos())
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

pub fn torus(plane: Plane, c: DVec3, major: f64, tube: f64, segments: usize) -> Vec<Vec<DVec3>> {
    if major <= 0.0 || tube <= 0.0 {
        return vec![];
    }
    let pi = std::f64::consts::PI;
    let nu = segments.max(6);
    let nv = (nu / 2).max(3);
    let ax = plane.axes();
    let v = |i: usize, j: usize| {
        let (t, p) = (2.0 * pi * i as f64 / nu as f64, 2.0 * pi * j as f64 / nv as f64);
        let rho = major + tube * p.cos();
        at(&ax, c, rho * t.cos(), rho * t.sin(), tube * p.sin())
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

/// Una cápsula parada sobre `c` a lo largo de la normal del plano (`cadCapsule.MakePolyLine`): un cilindro de radio `r` con
/// semiesferas en sus extremos, `h` de punta a punta (una esfera cuando `h` es a lo sumo `2 r`)
pub fn capsule(plane: Plane, c: DVec3, r: f64, h: f64, segments: usize) -> Vec<Vec<DVec3>> {
    if r <= 0.0 {
        return vec![];
    }
    let pi = std::f64::consts::PI;
    let straight = (h - 2.0 * r).max(0.0);
    let n = segments.max(6);
    let lat = (n / 4).max(1);
    let ax = plane.axes();
    let (north, south) = (at(&ax, c, 0.0, 0.0, 2.0 * r + straight), at(&ax, c, 0.0, 0.0, 0.0));
    let mut rings: Vec<Vec<DVec3>> = Vec::new();
    for k in 1..=2 * lat {
        let (phi, z) = if k <= lat {
            let phi = (pi / 2.0) * k as f64 / lat as f64;
            (phi, r + straight + r * phi.cos())
        } else {
            // una esfera: un ecuador
            if straight <= 0.0 && k == lat + 1 {
                continue;
            }
            let phi = (pi / 2.0) * (k - 1) as f64 / lat as f64;
            (phi, r + r * phi.cos())
        };
        rings.push((0..n).map(|i| {
            let t = 2.0 * pi * i as f64 / n as f64;
            at(&ax, c, r * phi.sin() * t.cos(), r * phi.sin() * t.sin(), z)
        }).collect());
    }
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

/// Un tubo parado sobre `c` a lo largo de la normal del plano (`cadTube.MakePolyLine`): radio exterior `r`, pared `thickness`,
/// altura `h`; ninguno si la pared no es más delgada que el radio
pub fn tube(plane: Plane, c: DVec3, r: f64, thickness: f64, h: f64, segments: usize) -> Vec<Vec<DVec3>> {
    let r_in = r - thickness;
    if r <= 0.0 || r_in <= 0.0 || r_in >= r || h <= 0.0 {
        return vec![];
    }
    let n = segments.max(6);
    let ax = plane.axes();
    let ring = |rad: f64, z: f64| -> Vec<DVec3> {
        (0..n).map(|i| {
            let t = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
            at(&ax, c, rad * t.cos(), rad * t.sin(), z)
        }).collect()
    };
    let (ob, ot, ib, it) = (ring(r, 0.0), ring(r, h), ring(r_in, 0.0), ring(r_in, h));
    let mut f = Vec::new();
    for i in 0..n {
        let i2 = (i + 1) % n;
        f.push(vec![ob[i], ob[i2], ot[i2], ot[i]]);
        f.push(vec![ib[i2], ib[i], it[i], it[i2]]);
        f.push(vec![ot[i], ot[i2], it[i2], it[i]]);
        f.push(vec![ob[i2], ob[i], ib[i], ib[i2]]);
    }
    f
}

/// Un sólido como se pide: sus valores sólo importan mientras se construye, luego es una MESH
#[derive(Debug, Clone, PartialEq)]
pub enum Solid {
    /// Un prisma sobre una base plana (sus esquinas), el centro de su tope movido por `offset` y escalado por `top`
    Prism { base: Vec<DVec3>, offset: DVec3, top: f64 },
    Cylinder { plane: Plane, center: DVec3, radius: f64, offset: DVec3, top: f64 },
    Sphere { plane: Plane, center: DVec3, radius: f64, segments: usize },
    Torus { plane: Plane, center: DVec3, radius: f64, tube: f64, segments: usize },
    Capsule { plane: Plane, center: DVec3, radius: f64, height: f64, segments: usize },
    Tube { plane: Plane, center: DVec3, radius: f64, thickness: f64, height: f64, segments: usize },
}

impl Solid {
    /// Desde la entidad de ADD: su tipo, puntos y valores con nombre (`dx`, `dy`, `dz`, `topScale`, `radius`, `tube`,
    /// `segments`; los nombres y valores por omisión de Gambas)
    pub fn from_json(gender: &str, pts: &[DVec3], props: &serde_json::Map<String, serde_json::Value>, plane: Plane) -> Option<Solid> {
        let f = |k: &str, d: f64| props.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
        let offset = DVec3::new(f("dx", 0.0), f("dy", 1.0), f("dz", 0.0));
        let center = *pts.first()?;
        Some(match gender {
            "PARALLELEPIPED" => Solid::Prism { base: pts.to_vec(), offset, top: f("topScale", 1.0) },
            "CILINDER" => Solid::Cylinder { plane, center, radius: f("radius", 1.0), offset, top: f("topScale", 1.0) },
            "SPHERE" => Solid::Sphere { plane, center, radius: f("radius", 1.0), segments: f("segments", 24.0) as usize },
            "TORUS" => Solid::Torus { plane, center, radius: f("radius", 2.0), tube: f("tube", 0.5), segments: f("segments", 24.0) as usize },
            "CAPSULE" => Solid::Capsule { plane, center, radius: f("radius", 0.5), height: f("height", 2.0), segments: f("segments", 24.0) as usize },
            "TUBE" => Solid::Tube { plane, center, radius: f("radius", 1.0), thickness: f("thickness", 0.1), height: f("height", 2.0), segments: f("segments", 24.0) as usize },
            _ => return None,
        })
    }

    pub fn faces(&self) -> Vec<Vec<DVec3>> {
        match self {
            Solid::Prism { base, offset, top } => prism(base, *offset, *top),
            Solid::Cylinder { plane, center, radius, offset, top } => cylinder(*plane, *center, *radius, *offset, *top),
            Solid::Sphere { plane, center, radius, segments } => sphere(*plane, *center, *radius, *segments),
            Solid::Torus { plane, center, radius, tube, segments } => torus(*plane, *center, *radius, *tube, *segments),
            Solid::Capsule { plane, center, radius, height, segments } => capsule(*plane, *center, *radius, *height, *segments),
            Solid::Tube { plane, center, radius, thickness, height, segments } => tube(*plane, *center, *radius, *thickness, *height, *segments),
        }
    }
}
