//! Una persona: una piel (una malla) sobre un esqueleto que una pose dobla, y la caminata que la posa. Una persona es un
//! Asset, un archivo `.person` con la altura y los colores de la piel y la ropa; la malla se hace aquí. La vista y los
//! renders piden a este módulo sus triángulos en un momento. Sólo números: sin ventana, sin GPU.
//!
//! La figura está de pie sobre y = 0, mira a +Z cuando su rumbo es 0 y tiene su lado izquierdo hacia +X. Un hueso gira
//! sobre su articulación, que está en el espacio de su padre; una pose es un giro (x, y, z en grados, primero sobre X)
//! para cada hueso y un desplazamiento de la raíz (las caderas). Cada esquina de la piel sigue a un hueso, o a dos cerca
//! de una articulación.

use std::f64::consts::{PI, TAU};
use std::path::Path;
use std::sync::OnceLock;

use glam::{DMat4, DVec3};

/// Un hueso, en su articulación.
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: &'static str,
    pub parent: Option<usize>,
    /// La articulación, en el espacio de reposo del padre.
    pub joint: [f64; 3],
}

/// La altura de pie de la persona de abajo, metros (lo que escala `height`).
pub const PERSON_HEIGHT: f64 = 1.8;

#[derive(Debug, Clone, PartialEq)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
}

/// Los índices de los huesos de la persona, según qué son.
pub mod bone {
    pub const HIPS: usize = 0;
    pub const TORSO: usize = 1;
    pub const HEAD: usize = 2;
    pub const ARM_L: usize = 3;
    pub const FOREARM_L: usize = 4;
    pub const HAND_L: usize = 5;
    pub const ARM_R: usize = 6;
    pub const FOREARM_R: usize = 7;
    pub const HAND_R: usize = 8;
    pub const THIGH_L: usize = 9;
    pub const SHIN_L: usize = 10;
    pub const FOOT_L: usize = 11;
    pub const THIGH_R: usize = 12;
    pub const SHIN_R: usize = 13;
    pub const FOOT_R: usize = 14;
}

impl Skeleton {
    /// Una persona de 15 huesos: caderas, torso, cabeza, dos brazos de tres y dos piernas de tres.
    pub fn person() -> Skeleton {
        use bone::*;
        let b = |name, parent, joint: [f64; 3]| Bone { name, parent, joint };
        let mut v = vec![b("hips", None, [0.0, 0.95, 0.0]), b("torso", Some(HIPS), [0.0, 0.05, 0.0]), b("head", Some(TORSO), [0.0, 0.54, 0.0])];
        // un brazo: cuelga del hombro, el codo 0,30 más abajo, la muñeca 0,27 bajo él
        for (a, x) in [(ARM_L, 0.215), (ARM_R, -0.215)] {
            debug_assert_eq!(v.len(), a);
            v.push(b("arm", Some(TORSO), [x, 0.47, 0.0]));
            v.push(b("forearm", Some(a), [0.0, -0.28, 0.0]));
            v.push(b("hand", Some(a + 1), [0.0, -0.26, 0.0]));
        }
        // una pierna: el muslo desde la cadera, la rodilla 0,45 más abajo, el tobillo 0,42 bajo ella, el pie hacia adelante
        for (t, x) in [(THIGH_L, 0.095), (THIGH_R, -0.095)] {
            debug_assert_eq!(v.len(), t);
            v.push(b("thigh", Some(HIPS), [x, 0.0, 0.0]));
            v.push(b("shin", Some(t), [0.0, -0.45, 0.0]));
            v.push(b("foot", Some(t + 1), [0.0, -0.42, 0.0]));
        }
        Skeleton { bones: v }
    }
}

/// Una esquina de la piel en la pose de reposo.
#[derive(Debug, Clone, Copy)]
struct Skin {
    pos: DVec3,
    normal: DVec3,
    part: usize,
    bones: [usize; 2],
    /// Cuánto sigue al segundo hueso.
    weight: f64,
}

/// Un anillo alrededor de un miembro: su centro, medio ancho (x) y media profundidad (z), y lo que sigue.
type Ring = (DVec3, f64, f64, usize, usize, f64);

const SIDES: usize = 14;

/// La piel entre anillos consecutivos, sus normales suavizadas, cerrada en ambos extremos. Los anillos van hacia arriba.
fn tube(out: &mut Vec<Skin>, rings: &[Ring], part: impl Fn(f64) -> usize) {
    let point = |i: usize, k: usize| {
        let (c, rx, rz, ..) = rings[i];
        let (s, co) = (k as f64 / SIDES as f64 * TAU).sin_cos();
        c + DVec3::new(rx * s, 0.0, rz * co)
    };
    let n = rings.len();
    let normal = |i: usize, k: usize| {
        let around = point(i, (k + 1) % SIDES) - point(i, (k + SIDES - 1) % SIDES);
        let up = point((i + 1).min(n - 1), k) - point(i.saturating_sub(1), k);
        let outwards = point(i, k) - rings[i].0;
        let m = around.cross(up).normalize_or_zero();
        if m == DVec3::ZERO { outwards.normalize_or(DVec3::Y) } else { m }
    };
    let corner = |i: usize, k: usize, part: usize| {
        let (.., a, b, w) = rings[i];
        Skin { pos: point(i, k % SIDES), normal: normal(i, k % SIDES), part, bones: [a, b], weight: w }
    };
    for i in 0..n - 1 {
        let p = part((rings[i].0.y + rings[i + 1].0.y) / 2.0);
        for k in 0..SIDES {
            let (a, b, c, d) = (corner(i, k, p), corner(i, k + 1, p), corner(i + 1, k + 1, p), corner(i + 1, k, p));
            out.extend([a, b, c, a, c, d]);
        }
    }
    for (i, up) in [(0, -DVec3::Y), (n - 1, DVec3::Y)] {
        let (c, .., a, b, w) = rings[i];
        let p = part(c.y);
        let flat = |pos: DVec3| Skin { pos, normal: up, part: p, bones: [a, b], weight: w };
        for k in 0..SIDES {
            let (u, v) = (point(i, k), point(i, (k + 1) % SIDES));
            let (u, v) = if up.y > 0.0 { (u, v) } else { (v, u) };
            out.extend([flat(c), flat(u), flat(v)]);
        }
    }
}

/// Un huevo que sigue a un hueso: centro y medios tamaños.
fn ball(out: &mut Vec<Skin>, c: [f64; 3], r: [f64; 3], bone: usize, part: usize) {
    const STACKS: usize = 9;
    let (c, r) = (DVec3::from_array(c), DVec3::from_array(r));
    let corner = |i: usize, k: usize| {
        let (sv, cv) = (i as f64 / STACKS as f64 * PI - PI / 2.0).sin_cos();
        let (su, cu) = (k as f64 / SIDES as f64 * TAU).sin_cos();
        let unit = DVec3::new(cv * su, sv, cv * cu);
        Skin { pos: c + unit * r, normal: (unit / r).normalize_or(DVec3::Y), part, bones: [bone, bone], weight: 0.0 }
    };
    for i in 0..STACKS {
        for k in 0..SIDES {
            let (a, b, d, e) = (corner(i, k), corner(i, k + 1), corner(i + 1, k + 1), corner(i + 1, k));
            out.extend([a, b, d, a, d, e]);
        }
    }
}

/// La piel de la persona en la pose de reposo, hecha una vez.
fn skin() -> &'static [Skin] {
    static SKIN: OnceLock<Vec<Skin>> = OnceLock::new();
    SKIN.get_or_init(|| {
        use bone::*;
        let mut out = Vec::new();
        let at = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
        // el tronco, de la entrepierna al cuello: pantalones bajo la cintura, la camisa encima
        let trunk: [Ring; 11] = [
            (at(0.0, 0.87, 0.0), 0.105, 0.075, HIPS, HIPS, 0.0),
            (at(0.0, 0.93, 0.0), 0.172, 0.108, HIPS, HIPS, 0.0),
            (at(0.0, 1.00, 0.0), 0.160, 0.100, HIPS, TORSO, 0.3),
            (at(0.0, 1.06, 0.0), 0.142, 0.090, HIPS, TORSO, 0.7),
            (at(0.0, 1.16, 0.0), 0.150, 0.098, TORSO, TORSO, 0.0),
            (at(0.0, 1.28, 0.005), 0.170, 0.115, TORSO, TORSO, 0.0),
            (at(0.0, 1.38, 0.0), 0.188, 0.112, TORSO, TORSO, 0.0),
            (at(0.0, 1.46, 0.0), 0.196, 0.092, TORSO, TORSO, 0.0),
            (at(0.0, 1.50, 0.0), 0.165, 0.078, TORSO, TORSO, 0.0),
            (at(0.0, 1.53, 0.0), 0.090, 0.062, TORSO, TORSO, 0.0),
            (at(0.0, 1.545, 0.0), 0.052, 0.052, TORSO, TORSO, 0.0),
        ];
        tube(&mut out, &trunk, |y| if y < 1.02 { 2 } else { 1 });
        let neck: [Ring; 3] = [
            (at(0.0, 1.52, 0.0), 0.052, 0.054, TORSO, TORSO, 0.0),
            (at(0.0, 1.56, 0.005), 0.046, 0.048, TORSO, HEAD, 0.5),
            (at(0.0, 1.61, 0.008), 0.046, 0.048, HEAD, HEAD, 0.0),
        ];
        tube(&mut out, &neck, |_| 0);
        ball(&mut out, [0.0, 1.668, 0.012], [0.088, 0.117, 0.102], HEAD, 0);
        // pelo, ojos y nariz: tiene cara, así que se ve hacia dónde mira
        ball(&mut out, [0.0, 1.705, -0.006], [0.096, 0.090, 0.108], HEAD, 3);
        for x in [-0.032, 0.032] {
            ball(&mut out, [x, 1.672, 0.107], [0.012, 0.008, 0.008], HEAD, 3);
        }
        ball(&mut out, [0.0, 1.642, 0.112], [0.014, 0.024, 0.018], HEAD, 0);
        for (arm, x) in [(ARM_L, 0.215), (ARM_R, -0.215)] {
            let (fore, hand) = (arm + 1, arm + 2);
            let rings: [Ring; 11] = [
                (at(x, 0.93, 0.0), 0.024, 0.030, fore, hand, 0.6),
                (at(x, 0.98, 0.0), 0.026, 0.028, fore, hand, 0.0),
                (at(x, 1.08, 0.0), 0.035, 0.037, fore, fore, 0.0),
                (at(x, 1.17, 0.0), 0.040, 0.042, fore, fore, 0.0),
                (at(x, 1.21, 0.0), 0.037, 0.039, arm, fore, 0.7),
                (at(x, 1.24, 0.0), 0.037, 0.039, arm, fore, 0.5),
                (at(x, 1.27, 0.0), 0.040, 0.042, arm, fore, 0.2),
                (at(x, 1.36, 0.0), 0.047, 0.050, arm, arm, 0.0),
                (at(x, 1.44, 0.0), 0.053, 0.056, arm, arm, 0.0),
                (at(x * 0.98, 1.49, 0.0), 0.050, 0.052, arm, TORSO, 0.35),
                (at(x * 0.90, 1.515, 0.0), 0.028, 0.032, arm, TORSO, 0.6),
            ];
            // una manga corta
            tube(&mut out, &rings, |y| if y > 1.30 { 1 } else { 0 });
            ball(&mut out, [x, 0.89, 0.004], [0.024, 0.058, 0.038], hand, 0);
        }
        for (thigh, x) in [(THIGH_L, 0.095), (THIGH_R, -0.095)] {
            let (shin, foot) = (thigh + 1, thigh + 2);
            let rings: [Ring; 11] = [
                (at(x, 0.07, 0.0), 0.044, 0.048, shin, shin, 0.0),
                (at(x, 0.16, 0.0), 0.045, 0.048, shin, shin, 0.0),
                (at(x, 0.34, -0.006), 0.058, 0.064, shin, shin, 0.0),
                (at(x, 0.44, 0.0), 0.052, 0.056, thigh, shin, 0.8),
                (at(x, 0.50, 0.0), 0.054, 0.058, thigh, shin, 0.5),
                (at(x, 0.56, 0.0), 0.058, 0.062, thigh, shin, 0.2),
                (at(x, 0.68, 0.0), 0.070, 0.076, thigh, thigh, 0.0),
                (at(x, 0.82, 0.0), 0.082, 0.090, thigh, thigh, 0.0),
                (at(x, 0.90, 0.0), 0.083, 0.095, HIPS, thigh, 0.6),
                (at(x, 0.96, 0.0), 0.070, 0.088, HIPS, thigh, 0.2),
                (at(x, 0.99, 0.0), 0.050, 0.070, HIPS, HIPS, 0.0),
            ];
            tube(&mut out, &rings, |_| 2);
            ball(&mut out, [x, 0.052, 0.050], [0.060, 0.050, 0.135], foot, 3);
        }
        out
    })
}

/// Cómo giran los huesos, y la raíz desplazada.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    /// Grados sobre x, y, z para cada hueso.
    pub turn: Vec<[f64; 3]>,
    pub shift: [f64; 3],
}

impl Pose {
    pub fn rest(sk: &Skeleton) -> Pose {
        Pose { turn: vec![[0.0; 3]; sk.bones.len()], shift: [0.0; 3] }
    }

    /// La persona caminando, `phase` en ciclos (un ciclo son dos pasos): piernas y brazos se balancean en oposición, la
    /// rodilla se dobla cuando la pierna va adelante, el cuerpo sube y baja dos veces y se balancea una.
    pub fn walk(sk: &Skeleton, phase: f64) -> Pose {
        use bone::*;
        let mut p = Pose::rest(sk);
        let th = phase * std::f64::consts::TAU;
        let (s, c) = th.sin_cos();
        // x gira hacia atrás el miembro que cuelga cuando es positivo: una pierna que va adelante es negativa
        let knee = |c: f64| 45.0 * c.max(0.0);
        p.turn[THIGH_L] = [-30.0 * s, 0.0, 0.0];
        p.turn[THIGH_R] = [30.0 * s, 0.0, 0.0];
        p.turn[SHIN_L] = [knee(c), 0.0, 0.0];
        p.turn[SHIN_R] = [knee(-c), 0.0, 0.0];
        p.turn[FOOT_L] = [0.6 * (30.0 * s - knee(c)), 0.0, 0.0];
        p.turn[FOOT_R] = [0.6 * (-30.0 * s - knee(-c)), 0.0, 0.0];
        p.turn[ARM_L] = [24.0 * s, 0.0, 3.0];
        p.turn[ARM_R] = [-24.0 * s, 0.0, -3.0];
        p.turn[FOREARM_L] = [-(14.0 + 12.0 * (-s).max(0.0)), 0.0, 0.0];
        p.turn[FOREARM_R] = [-(14.0 + 12.0 * s.max(0.0)), 0.0, 0.0];
        p.turn[TORSO] = [3.0, -5.0 * s, 0.0];
        p.turn[HIPS] = [0.0, 5.0 * s, 0.0];
        p.turn[HEAD] = [-3.0, 0.0, 0.0];
        p.shift = [0.015 * s, 0.025 * (2.0 * th).cos(), 0.0];
        p
    }
}

/// La matriz de cada hueso, desde el espacio propio de la figura.
pub fn bone_matrices(sk: &Skeleton, pose: &Pose) -> Vec<DMat4> {
    let mut m: Vec<DMat4> = Vec::with_capacity(sk.bones.len());
    for (i, b) in sk.bones.iter().enumerate() {
        let t = pose.turn[i];
        let turn = DMat4::from_rotation_y(t[1].to_radians()) * DMat4::from_rotation_z(t[2].to_radians()) * DMat4::from_rotation_x(t[0].to_radians());
        let mut local = DMat4::from_translation(DVec3::from_array(b.joint)) * turn;
        if b.parent.is_none() {
            local = DMat4::from_translation(DVec3::from_array(pose.shift)) * local;
        }
        m.push(match b.parent {
            Some(p) => m[p] * local,
            None => local,
        });
    }
    m
}

/// Triángulos de una figura, tres vértices cada uno: posición, normal y la parte de la ropa.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub part: usize,
}

/// Cuántos vértices tiene siempre una figura (la vista los parchea en su lugar).
pub fn vertex_count(_sk: &Skeleton) -> usize {
    skin().len()
}

/// Los triángulos de la figura: su piel siguiendo los huesos en la pose, luego colocada (`at` sus pies, `heading` grados
/// sobre la vertical, `height` metros para el 1,8 de una persona).
pub fn mesh(sk: &Skeleton, pose: &Pose, at: [f64; 3], heading: f64, height: f64) -> Vec<Corner> {
    let world = DMat4::from_translation(DVec3::from_array(at))
        * DMat4::from_rotation_y(heading.to_radians())
        * DMat4::from_scale(DVec3::splat(height / PERSON_HEIGHT));
    // de la pose de reposo a ésta, hueso por hueso
    let rest = bone_matrices(sk, &Pose::rest(sk));
    let moved: Vec<DMat4> = bone_matrices(sk, pose).iter().zip(&rest).map(|(m, r)| world * *m * r.inverse()).collect();
    skin()
        .iter()
        .map(|v| {
            let [a, b] = v.bones;
            let w = v.weight;
            let p = moved[a].transform_point3(v.pos) * (1.0 - w) + moved[b].transform_point3(v.pos) * w;
            let n = (moved[a].transform_vector3(v.normal) * (1.0 - w) + moved[b].transform_vector3(v.normal) * w).normalize_or_zero();
            Corner { pos: [p.x as f32, p.y as f32, p.z as f32], normal: [n.x as f32, n.y as f32, n.z as f32], part: v.part }
        })
        .collect()
}

/// Una persona de la biblioteca: un archivo `.person`.
#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub name: String,
    /// Metros.
    pub height: f64,
    /// Colores (`&HRRGGBB`) de la piel, camisa, pantalones, y zapatos y pelo.
    pub skin: i64,
    pub shirt: i64,
    pub trousers: i64,
    pub shoes: i64,
}

impl Default for Person {
    fn default() -> Self {
        Person { name: String::new(), height: 1.75, skin: 0xE0B090, shirt: 0x3A6EA5, trousers: 0x3B3B48, shoes: 0x2A2220 }
    }
}

/// La extensión de los archivos.
pub const PERSON_EXTENSION: &str = "person";

impl Person {
    /// Los colores de las partes de [`Corner::part`], de 0 a 1.
    pub fn part_colours(&self) -> [[f32; 3]; 4] {
        [self.skin, self.shirt, self.trousers, self.shoes].map(|c| crate::asset_mesh::rgb(c as u32))
    }

    pub fn load(path: &Path) -> Result<Person, String> {
        let bad = |e: String| format!("{}: {e}", path.display());
        let text = std::fs::read_to_string(path).map_err(|e| bad(e.to_string()))?;
        let c: serde_json::Value = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
        if c["type"].as_str() != Some("person") {
            return Err(bad("not a person".into()));
        }
        let d = Person::default();
        let colour = |k: &str, or: i64| c[k].as_i64().unwrap_or(or);
        Ok(Person {
            name: c["name"].as_str().filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
            height: c["height"].as_f64().filter(|h| *h > 0.1).unwrap_or(d.height),
            skin: colour("skin", d.skin),
            shirt: colour("shirt", d.shirt),
            trousers: colour("trousers", d.trousers),
            shoes: colour("shoes", d.shoes),
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let c = serde_json::json!({"type": "person", "name": self.name, "height": self.height, "skin": self.skin, "shirt": self.shirt, "trousers": self.trousers, "shoes": self.shoes});
        let bad = |e: std::io::Error| format!("{}: {e}", path.display());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(bad)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(&c).unwrap_or_default()).map_err(bad)
    }

    /// Escribe un archivo nuevo en `dir` para esta persona, con su nombre (" 2", " 3"... si está tomado); su ruta.
    pub fn save_new(&mut self, dir: &Path) -> Result<std::path::PathBuf, String> {
        let base: String = self.name.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
        let (mut name, mut file, mut k) = (self.name.clone(), dir.join(format!("{base}.{PERSON_EXTENSION}")), 1);
        while file.exists() {
            k += 1;
            name = format!("{} {k}", self.name);
            file = dir.join(format!("{base} {k}.{PERSON_EXTENSION}"));
        }
        self.name = name;
        self.save(&file)?;
        Ok(file)
    }
}

/// Una caminata por puntos: dónde está la figura, hacia dónde mira y qué tanto avanzó, `t` segundos después de salir.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stand {
    pub at: [f64; 3],
    pub heading: f64,
    pub walked: f64,
    pub walking: bool,
}

/// El lugar tras `t` segundos a `speed` m/s a lo largo de `path`; con `looping` vuelve al primer punto y sigue, si no se
/// detiene en el último (ya no camina). Un camino de menos de dos puntos es quedarse quieto.
pub fn along(path: &[[f64; 3]], speed: f64, looping: bool, t: f64, heading_now: f64) -> Stand {
    let still = |at: [f64; 3]| Stand { at, heading: heading_now, walked: 0.0, walking: false };
    if path.len() < 2 {
        return still(path.first().copied().unwrap_or([0.0; 3]));
    }
    let mut pts: Vec<DVec3> = path.iter().map(|p| DVec3::from_array(*p)).collect();
    if looping {
        pts.push(pts[0]);
    }
    let lens: Vec<f64> = pts.windows(2).map(|w| w[0].distance(w[1])).collect();
    let total: f64 = lens.iter().sum();
    if total < 1e-9 {
        return still(path[0]);
    }
    let want = (speed.max(0.0) * t.max(0.0)).max(0.0);
    let walked = if looping { want % total } else { want.min(total) };
    let mut left = walked;
    for (i, l) in lens.iter().enumerate() {
        if left <= *l || i == lens.len() - 1 {
            let d = pts[i + 1] - pts[i];
            let k = if *l > 1e-12 { (left / l).min(1.0) } else { 0.0 };
            let p = pts[i] + d * k;
            let heading = if d.x.abs() + d.z.abs() > 1e-9 { d.x.atan2(d.z).to_degrees() } else { heading_now };
            return Stand { at: p.to_array(), heading, walked: want, walking: looping || want < total };
        }
        left -= l;
    }
    still(path[0])
}

/// El largo de un ciclo de caminata en metros para una figura de `height` (dos pasos), para que los pies no deslicen.
pub fn cycle_length(height: f64) -> f64 {
    1.55 * height / PERSON_HEIGHT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ys(m: &[Corner]) -> (f32, f32) {
        m.iter().fold((f32::MAX, f32::MIN), |(lo, hi), c| (lo.min(c.pos[1]), hi.max(c.pos[1])))
    }

    #[test]
    fn the_person_stands_on_the_ground_and_is_as_tall_as_asked() {
        let sk = Skeleton::person();
        let m = mesh(&sk, &Pose::rest(&sk), [2.0, 0.0, 3.0], 0.0, PERSON_HEIGHT);
        assert_eq!(m.len(), vertex_count(&sk));
        let (lo, hi) = ys(&m);
        assert!(lo.abs() < 0.02, "feet at {lo}");
        assert!((hi as f64 - PERSON_HEIGHT).abs() < 0.03, "head at {hi}");
        let (lo, hi) = ys(&mesh(&sk, &Pose::rest(&sk), [0.0; 3], 0.0, 1.0));
        assert!(lo.abs() < 0.02 && (hi - 1.0).abs() < 0.03);
    }

    #[test]
    fn a_figure_has_the_same_vertex_count_in_every_pose() {
        let sk = Skeleton::person();
        for k in 0..8 {
            let m = mesh(&sk, &Pose::walk(&sk, k as f64 / 8.0), [0.0; 3], 40.0 * k as f64, 1.7);
            assert_eq!(m.len(), vertex_count(&sk));
        }
    }

    #[test]
    fn the_legs_swing_against_each_other_and_stay_off_the_floor() {
        let sk = Skeleton::person();
        // un cuarto de ciclo: la pierna izquierda va adelante
        let ms = bone_matrices(&sk, &Pose::walk(&sk, 0.25));
        let foot = |i: usize| ms[i].transform_point3(DVec3::ZERO);
        assert!(foot(bone::FOOT_L).z > 0.2 && foot(bone::FOOT_R).z < -0.2);
        // y al revés medio ciclo después
        let ms = bone_matrices(&sk, &Pose::walk(&sk, 0.75));
        assert!(ms[bone::FOOT_L].transform_point3(DVec3::ZERO).z < -0.2);
        // nunca atraviesa el suelo, sea cual sea la fase
        for k in 0..32 {
            let m = mesh(&sk, &Pose::walk(&sk, k as f64 / 32.0), [0.0; 3], 0.0, PERSON_HEIGHT);
            assert!(ys(&m).0 > -0.05, "phase {k}: {}", ys(&m).0);
        }
    }

    #[test]
    fn the_heading_turns_the_figure_about_the_vertical() {
        let sk = Skeleton::person();
        // la nariz y los ojos son lo que sobresale al frente de la cabeza
        let front = |h: f64| {
            let m = mesh(&sk, &Pose::rest(&sk), [0.0; 3], h, PERSON_HEIGHT);
            m.iter().filter(|c| c.pos[1] > 1.6).fold((0.0f32, 0.0f32), |a, c| (a.0.max(c.pos[0]), a.1.max(c.pos[2])))
        };
        let (a, b) = (front(0.0), front(90.0));
        assert!(a.1 > a.0 + 0.02 && b.0 > b.1 + 0.02, "{a:?} {b:?}");
    }

    #[test]
    fn the_skin_stays_together_while_it_walks() {
        let sk = Skeleton::person();
        let rest = mesh(&sk, &Pose::rest(&sk), [0.0; 3], 0.0, PERSON_HEIGHT);
        for k in 0..8 {
            let m = mesh(&sk, &Pose::walk(&sk, k as f64 / 8.0), [0.0; 3], 0.0, PERSON_HEIGHT);
            // ningún triángulo se desgarra: una esquina que sigue a dos huesos queda entre ellos
            for (t, r) in m.chunks_exact(3).zip(rest.chunks_exact(3)) {
                let edge = |t: &[Corner]| (0..3).map(|i| glam::Vec3::from(t[i].pos).distance(t[(i + 1) % 3].pos.into())).fold(0.0f32, f32::max);
                assert!(edge(t) < edge(r) * 2.5 + 0.03, "phase {k}: {} from {}", edge(t), edge(r));
            }
        }
    }

    #[test]
    fn a_person_is_kept_in_its_own_file() {
        let dir = std::env::temp_dir().join(format!("person-{}", std::process::id()));
        let mut p = Person { name: "Ana".into(), height: 1.62, shirt: 0xFF0000, ..Person::default() };
        let a = p.save_new(&dir).unwrap();
        assert_eq!(Person::load(&a).unwrap(), p);
        let b = p.save_new(&dir).unwrap();
        assert!(a != b && p.name == "Ana 2");
        let m = crate::asset_mesh::AssetMesh::load(&a, "m", "Y", "").unwrap();
        let (lo, hi) = m.bounds.unwrap();
        assert!((hi.y - lo.y - 1.62).abs() < 0.04, "{lo} {hi}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_walk_follows_the_path_and_faces_where_it_goes() {
        let path = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0]];
        let s = along(&path, 2.0, false, 2.0, 0.0);
        assert_eq!(s.at, [4.0, 0.0, 0.0]);
        assert!((s.heading - 90.0).abs() < 1e-9 && s.walking);
        let s = along(&path, 2.0, false, 7.0, 0.0);
        assert!((s.at[0] - 10.0).abs() < 1e-9 && (s.at[2] - 4.0).abs() < 1e-9);
        assert!(s.heading.abs() < 1e-9);
        // al final se detiene
        let s = along(&path, 2.0, false, 100.0, 0.0);
        assert_eq!(s.at, [10.0, 0.0, 10.0]);
        assert!(!s.walking);
        // el bucle vuelve al comienzo: una vuelta de 34,14 m y 1 m más
        let round = 20.0 + 200f64.sqrt();
        let s = along(&path, 1.0, true, round + 1.0, 0.0);
        assert!(s.walking && (s.at[0] - 1.0).abs() < 1e-9 && s.at[2].abs() < 1e-9, "{:?}", s.at);
        // sin camino: se queda quieto
        assert!(!along(&path[..1], 1.0, true, 5.0, 33.0).walking);
        assert_eq!(along(&[], 1.0, true, 5.0, 33.0).heading, 33.0);
    }
}
