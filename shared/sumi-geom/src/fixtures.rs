//! Artefactos como los forma Gambas (`cadPlumbFix.Shape`): de pocos polígonos, desde cajas y cilindros, estirados cuando el
//! artefacto tiene otras medidas que las de su clase. Cada parte tiene aquí su propio color (cerámica, cromo, las rejillas
//! de las unidades), con algunos detalles que Gambas no dibuja (el asiento de un inodoro, la cubeta de una pileta, las
//! canillas), así las vistas cercanas se leen como lo que son. P es el medio de lo que ocupa, en el piso; x a lo largo del
//! muro, y arriba, z hacia su frente.

use glam::DVec3;
use sumi_file::data::PlumbFixData;

use crate::builder::{darker, Geo};

const SIDES: usize = 16;
const CERAMIC: [f32; 4] = [0.95, 0.95, 0.96, 1.0];
const CHROME: [f32; 4] = [0.72, 0.75, 0.79, 1.0];
const WATER: [f32; 4] = [0.70, 0.80, 0.86, 1.0];
const UNIT: [f32; 4] = [0.92, 0.93, 0.94, 1.0];
const GRILLE: [f32; 4] = [0.30, 0.32, 0.35, 1.0];
const TANK: [f32; 4] = [0.22, 0.26, 0.30, 1.0];
const CONCRETE: [f32; 4] = [0.62, 0.62, 0.60, 1.0];
const STEEL: [f32; 4] = [0.82, 0.83, 0.84, 1.0];

/// `Plumbing.KindValues` / `Hvac.KindValues`: ancho, profundidad, alto, base (el fondo sobre el piso).
pub fn kind_values(kind: &str) -> (f64, f64, f64, f64) {
    match kind {
        "bidet" => (0.38, 0.58, 0.4, 0.0),
        "basin" => (0.55, 0.45, 0.85, 0.0),
        "shower" => (0.9, 0.9, 2.1, 0.0),
        "bathtub" => (1.7, 0.7, 0.55, 0.0),
        "sink" => (1.2, 0.6, 0.9, 0.0),
        "laundry" => (0.6, 0.5, 0.85, 0.0),
        "washer" => (0.6, 0.6, 0.85, 0.0),
        "heater" => (0.45, 0.45, 1.0, 0.9),
        "boiler" => (0.7, 0.7, 1.7, 0.0),
        "tank" => (1.1, 1.1, 1.25, 0.0),
        "cistern" => (1.5, 1.0, 1.2, 0.0),
        "pump" => (0.45, 0.25, 0.3, 0.0),
        "biodigester" => (1.1, 1.1, 1.6, -1.5),
        "bed" => (2.0, 6.0, 0.6, -0.7),
        "network" => (0.4, 0.4, 0.1, -0.05),
        "chamber" => (0.6, 0.6, 0.6, -0.55),
        "condenser" => (0.85, 0.35, 0.65, 0.1),
        "chiller" => (2.2, 1.0, 1.8, 0.0),
        "heatboiler" => (0.45, 0.35, 0.75, 1.2),
        "cassette" => (0.6, 0.6, 0.28, 2.3),
        "ducted" => (1.0, 0.7, 0.27, 2.3),
        "fancoil" => (0.9, 0.22, 0.55, 0.1),
        "radiator" => (1.0, 0.1, 0.6, 0.15),
        "manifold" => (0.6, 0.12, 0.5, 0.4),
        "extractor" => (0.25, 0.25, 0.25, 2.3),
        "ahu" => (1.2, 0.7, 0.6, 0.0),
        "grille" => (0.4, 0.05, 0.2, 2.3),
        "diffuser" => (0.6, 0.6, 0.1, 2.4),
        "split" => (0.85, 0.22, 0.3, 2.2),
        _ => (0.4, 0.65, 0.78, 0.0), // toilet
    }
}

pub fn is_hvac(kind: &str) -> bool {
    matches!(
        kind,
        "condenser" | "chiller" | "heatboiler" | "cassette" | "ducted" | "fancoil" | "radiator" | "manifold" | "extractor"
            | "ahu" | "grille" | "diffuser" | "split"
    )
}

fn on_ceiling(kind: &str) -> bool {
    matches!(kind, "cassette" | "ducted" | "diffuser")
}

/// `Plumbing.BaseOf`: su propia elevación, la base guardada de una unidad de cielorraso, si no la de su clase.
fn base_of(d: &PlumbFixData) -> f64 {
    if d.lift != 0.0 {
        return d.lift;
    }
    if on_ceiling(&d.kind) && d.base != 0.0 {
        return d.base;
    }
    kind_values(&d.kind).3
}

/// El marco del artefacto (`cadPlumbFix.Pt`): x, y, z locales (en las medidas de su clase) al mundo.
struct Frame {
    o: DVec3,
    u: DVec3,
    n: DVec3,
    s: DVec3,
}

impl Frame {
    fn at(&self, x: f64, y: f64, z: f64) -> DVec3 {
        let (x, y, z) = (x * self.s.x, y * self.s.y, z * self.s.z);
        self.o + self.u * x + self.n * z + DVec3::Y * y
    }

    /// `AddBox`
    fn cube(&self, g: &mut Geo, x0: f64, x1: f64, y0: f64, y1: f64, z0: f64, z1: f64, c: [f32; 4]) {
        let o = self.at(x0, y0, z0);
        g.boxed(o, self.at(x1, y0, z0) - o, self.at(x0, y0, z1) - o, self.at(x0, y1, z0) - o, c, Some(darker(c)));
    }

    /// `AddCyl`: de pie, de y0 a y1 (lados suaves, con tapas)
    fn cyl(&self, g: &mut Geo, cx: f64, cz: f64, y0: f64, y1: f64, r: f64, c: [f32; 4]) {
        self.ellipse_cyl(g, cx, cz, y0, y1, r, r, c);
    }

    /// Un cilindro de pie de sección elíptica (rx a lo largo de x, rz a lo largo de z)
    #[allow(clippy::too_many_arguments)]
    fn ellipse_cyl(&self, g: &mut Geo, cx: f64, cz: f64, y0: f64, y1: f64, rx: f64, rz: f64, c: [f32; 4]) {
        let ring = |y: f64| -> Vec<(DVec3, DVec3)> {
            (0..SIDES)
                .map(|k| {
                    let a = std::f64::consts::TAU * k as f64 / SIDES as f64;
                    let (s, co) = a.sin_cos();
                    let p = self.at(cx + rx * co, y, cz + rz * s);
                    let n = (self.u * (co / (rx * self.s.x).max(1e-6)) + self.n * (s / (rz * self.s.z).max(1e-6))).normalize_or(DVec3::X);
                    (p, n)
                })
                .collect()
        };
        let (bot, top) = (ring(y0), ring(y1));
        let edge = darker(c);
        for k in 0..SIDES {
            let j = (k + 1) % SIDES;
            g.tri_smooth([bot[k].0, bot[j].0, top[j].0], [bot[k].1, bot[j].1, top[j].1], c);
            g.tri_smooth([bot[k].0, top[j].0, top[k].0], [bot[k].1, top[j].1, top[k].1], c);
            g.line(bot[k].0, bot[j].0, edge);
            g.line(top[k].0, top[j].0, edge);
        }
        let (cb, ct) = (self.at(cx, y0, cz), self.at(cx, y1, cz));
        for k in 0..SIDES {
            let j = (k + 1) % SIDES;
            g.tri(ct, top[k].0, top[j].0, c);
            g.tri(cb, bot[j].0, bot[k].0, c);
        }
    }

    /// Una elipse plana a la altura y, un poco sobre lo que hay debajo (el agua de una cubeta, la rejilla de un ventilador)
    fn disc(&self, g: &mut Geo, cx: f64, cz: f64, y: f64, rx: f64, rz: f64, c: [f32; 4]) {
        let ctr = self.at(cx, y, cz);
        let pts: Vec<DVec3> = (0..SIDES)
            .map(|k| {
                let (s, co) = (std::f64::consts::TAU * k as f64 / SIDES as f64).sin_cos();
                self.at(cx + rx * co, y, cz + rz * s)
            })
            .collect();
        for k in 0..SIDES {
            g.tri(ctr, pts[k], pts[(k + 1) % SIDES], c);
        }
        g.polyline(&pts, true, darker(c));
    }

    /// Un rectángulo plano mirando a +z (local) en z, de x0..x1, y0..y1 (una rejilla en el frente de una unidad)
    #[allow(clippy::too_many_arguments)]
    fn front(&self, g: &mut Geo, x0: f64, x1: f64, y0: f64, y1: f64, z: f64, c: [f32; 4]) {
        g.quad(self.at(x0, y0, z), self.at(x1, y0, z), self.at(x1, y1, z), self.at(x0, y1, z), c);
    }
}

/// La malla del artefacto (`cadPlumbFix.BuildGeometry` / `Shape`).
/// Un modelo de producto real en el lugar del artefacto: su huella centrada en P, su fondo en la base del artefacto, su
/// frente (el +Z de glTF) mirando al frente del artefacto, a su tamaño real (por `scale`, para archivos en otras unidades)
pub fn model(g: &mut Geo, p: DVec3, d: &PlumbFixData, m: &crate::model3d::Model3d, scale: f64) {
    let kind = d.kind.as_str();
    let b = if is_hvac(kind) { base_of(d) } else { kind_values(kind).3 };
    let (s, c) = d.rotation.to_radians().sin_cos();
    let (u, n) = (DVec3::new(c, 0.0, -s), DVec3::new(s, 0.0, c));
    let mid = (m.lo + m.hi) / 2.0;
    let at = |q: DVec3| p + u * ((q.x - mid.x) * scale) + DVec3::Y * ((q.y - m.lo.y) * scale + b) + n * ((q.z - mid.z) * scale);
    for (t, col) in &m.tris {
        g.tri(at(t[0]), at(t[1]), at(t[2]), *col);
    }
}

pub fn build(g: &mut Geo, p: DVec3, d: &PlumbFixData) {
    let kind = d.kind.as_str();
    let (vw, vd, vh, vb) = kind_values(kind);
    let (aw, ad, ah) = (pos_or(d.width, vw), pos_or(d.depth, vd), pos_or(d.height, vh));
    let (w, t, h) = (vw / 2.0, vd / 2.0, vh);
    let b = if is_hvac(kind) { base_of(d) } else { vb };
    let (s, c) = d.rotation.to_radians().sin_cos();
    let f = Frame {
        o: p,
        u: DVec3::new(c, 0.0, -s),
        n: DVec3::new(s, 0.0, c),
        s: DVec3::new(aw / vw, ah / vh, ad / vd),
    };
    match kind {
        "toilet" => {
            f.cube(g, -0.19, 0.19, 0.38, h, -t, -t + 0.18, CERAMIC); // the cistern
            f.cube(g, -0.11, 0.11, 0.0, 0.4, -t + 0.18, -0.02, CERAMIC); // the foot
            f.cyl(g, 0.0, 0.12, 0.0, 0.4, 0.19, CERAMIC); // the bowl
            f.ellipse_cyl(g, 0.0, 0.12, 0.4, 0.42, 0.19, 0.2, [0.98, 0.98, 0.98, 1.0]); // the seat
            f.cube(g, -0.03, 0.03, h + 0.002, h + 0.012, -t + 0.07, -t + 0.11, CHROME); // the button
        }
        "bidet" => {
            f.cube(g, -0.1, 0.1, 0.0, h, -t, -0.02, CERAMIC);
            f.cyl(g, 0.0, 0.08, 0.0, h, 0.19, CERAMIC);
            f.disc(g, 0.0, 0.1, h + 0.002, 0.13, 0.15, WATER);
            f.cyl(g, 0.0, -0.08, h, h + 0.08, 0.015, CHROME);
        }
        "basin" => {
            f.cyl(g, 0.0, -0.05, 0.0, 0.7, 0.08, CERAMIC); // the pedestal
            f.cube(g, -w, w, 0.7, h, -t, t, CERAMIC);
            f.disc(g, 0.0, 0.03, h + 0.002, w * 0.7, t * 0.65, WATER); // the bowl
            f.cyl(g, 0.0, -t + 0.06, h, h + 0.14, 0.015, CHROME); // the tap
            f.cube(g, -0.012, 0.012, h + 0.12, h + 0.14, -t + 0.06, -t + 0.16, CHROME);
        }
        "shower" => {
            f.cube(g, -w, w, 0.0, 0.08, -t, t, CERAMIC); // the tray
            f.disc(g, 0.0, 0.0, 0.082, 0.04, 0.04, CHROME); // the drain
            f.cube(g, -0.02, 0.02, 0.08, h, -t, -t + 0.04, CHROME); // the pipe up
            f.cube(g, -0.08, 0.08, h - 0.08, h - 0.04, -t, -t + 0.3, CHROME); // the arm
            f.cyl(g, 0.0, -t + 0.3, h - 0.1, h - 0.06, 0.1, CHROME); // the rose
            f.cube(g, -0.05, 0.05, 1.0, 1.12, -t, -t + 0.05, CHROME); // the mixer
            // una pantalla de vidrio del lado abierto
            let glass = [0.75, 0.85, 0.9, 0.25];
            g.quad(f.at(-w, 0.08, t), f.at(w * 0.2, 0.08, t), f.at(w * 0.2, 2.0, t), f.at(-w, 2.0, t), glass);
        }
        "bathtub" => {
            f.cube(g, -w, w, 0.0, h, -t, t, CERAMIC);
            f.disc(g, 0.0, 0.0, h + 0.002, w - 0.12, t - 0.1, WATER);
            f.cyl(g, -w + 0.12, -t + 0.06, h, h + 0.12, 0.015, CHROME);
        }
        "sink" => {
            f.cube(g, -w, w, 0.0, h - 0.04, -t, t, [0.80, 0.74, 0.64, 1.0]); // the cabinet
            f.cube(g, -w, w, h - 0.04, h, -t, t, [0.35, 0.36, 0.38, 1.0]); // the counter
            for cx in [-0.25, 0.25] {
                let (x0, x1) = (cx - 0.2, cx + 0.2);
                g.quad(f.at(x0, h + 0.002, 0.2), f.at(x1, h + 0.002, 0.2), f.at(x1, h + 0.002, -0.2), f.at(x0, h + 0.002, -0.2), STEEL);
            }
            f.cyl(g, 0.0, -t + 0.06, h, h + 0.3, 0.015, CHROME);
            f.cube(g, -0.012, 0.012, h + 0.27, h + 0.3, -t + 0.06, -t + 0.25, CHROME);
            for x in [-w + 0.3, 0.0, w - 0.3] {
                f.front(g, x - 0.002, x + 0.002, 0.08, h - 0.1, t + 0.001, darker(darker([0.80, 0.74, 0.64, 1.0])));
            }
        }
        "laundry" => {
            f.cube(g, -w, w, 0.0, h, -t, t, CERAMIC);
            f.disc(g, 0.0, 0.03, h + 0.002, w - 0.08, t - 0.1, WATER);
            f.cyl(g, 0.0, -t + 0.05, h, h + 0.25, 0.015, CHROME);
        }
        "washer" => {
            f.cube(g, -w, w, 0.0, h, -t, t, UNIT);
            // la puerta en su frente
            let door = |y: f64| f.at(0.0, y, t + 0.005);
            let ctr = door(0.42);
            let pts: Vec<DVec3> = (0..SIDES)
                .map(|k| {
                    let (s, c) = (std::f64::consts::TAU * k as f64 / SIDES as f64).sin_cos();
                    ctr + f.u * (0.19 * c * f.s.x) + DVec3::Y * (0.19 * s * f.s.y)
                })
                .collect();
            for k in 0..SIDES {
                g.tri(ctr, pts[k], pts[(k + 1) % SIDES], [0.35, 0.42, 0.5, 1.0]);
            }
            g.polyline(&pts, true, CHROME);
            f.front(g, -w + 0.05, w - 0.05, h - 0.12, h - 0.04, t + 0.004, [0.8, 0.81, 0.83, 1.0]);
        }
        "heater" => f.cyl(g, 0.0, 0.0, b, b + h, w, UNIT),
        "boiler" => f.cyl(g, 0.0, 0.0, 0.0, h, w, UNIT),
        "tank" => {
            f.cyl(g, 0.0, 0.0, 0.0, h, w, TANK);
            f.cyl(g, 0.0, 0.0, h, h + 0.08, w * 0.3, TANK); // the lid
        }
        "cistern" => {
            f.cube(g, -w, w, 0.0, h, -t, t, CONCRETE);
            f.cube(g, -0.25, 0.25, h, h + 0.05, -0.25, 0.25, [0.4, 0.42, 0.45, 1.0]);
        }
        "pump" => {
            f.cube(g, -w, w, 0.0, 0.08, -t, t, [0.3, 0.32, 0.35, 1.0]);
            f.cube(g, -w + 0.03, 0.05, 0.08, h, -t + 0.03, t - 0.03, [0.2, 0.4, 0.7, 1.0]);
            f.cyl(g, 0.13, 0.0, 0.08, h * 0.8, 0.08, [0.2, 0.4, 0.7, 1.0]);
        }
        "biodigester" => {
            f.cyl(g, 0.0, 0.0, b, b + h, w, TANK);
            f.cyl(g, 0.0, 0.0, b + h, b + h + 0.05, 0.25, TANK);
        }
        "bed" => f.cube(g, -w, w, b, b + h, -t, t, [0.55, 0.5, 0.4, 1.0]),
        "network" | "chamber" => f.cube(g, -w, w, b, b + h, -t, t, CONCRETE),
        "condenser" | "chiller" => {
            f.cube(g, -w, w, b, b + h, -t, t, UNIT);
            // la rejilla del ventilador en su frente
            let r = (w.min(h / 2.0)) * 0.75;
            let ctr = f.at(-w * 0.25, b + h / 2.0, t + 0.004);
            let pts: Vec<DVec3> = (0..SIDES)
                .map(|k| {
                    let (s, c) = (std::f64::consts::TAU * k as f64 / SIDES as f64).sin_cos();
                    ctr + f.u * (r * c * f.s.x) + DVec3::Y * (r * s * f.s.y)
                })
                .collect();
            for k in 0..SIDES {
                g.tri(ctr, pts[k], pts[(k + 1) % SIDES], GRILLE);
            }
            g.polyline(&pts, true, darker(GRILLE));
        }
        "split" | "fancoil" | "heatboiler" | "manifold" | "ahu" => {
            f.cube(g, -w, w, b, b + h, -t, t, UNIT);
            if kind == "split" || kind == "fancoil" {
                // la salida de aire bajo su frente
                f.front(g, -w + 0.04, w - 0.04, b + 0.03, b + 0.08, t + 0.003, GRILLE);
            }
        }
        "radiator" => {
            // sus columnas
            let n = ((2.0 * w) / 0.08).floor().max(1.0) as usize;
            for k in 0..n {
                let x0 = -w + k as f64 * (2.0 * w / n as f64);
                f.cube(g, x0 + 0.005, x0 + 2.0 * w / n as f64 - 0.005, b, b + h, -t, t, UNIT);
            }
        }
        "cassette" | "diffuser" => {
            f.cube(g, -w, w, b, b + h, -t, t, UNIT);
            // su cara abajo: la rejilla y cuatro salidas
            f.cube(g, -w * 0.45, w * 0.45, b - 0.004, b, -t * 0.45, t * 0.45, GRILLE);
        }
        "ducted" => f.cube(g, -w, w, b, b + h, -t, t, STEEL),
        "extractor" => {
            f.cyl(g, 0.0, 0.0, b, b + h, w, STEEL);
            f.disc(g, 0.0, 0.0, b - 0.002, w * 0.8, w * 0.8, GRILLE);
        }
        "grille" => {
            f.cube(g, -w, w, b, b + h, -t, t, UNIT);
            for k in 1..6 {
                let y = b + h * k as f64 / 6.0;
                f.front(g, -w + 0.02, w - 0.02, y - 0.006, y + 0.006, t + 0.002, GRILLE);
            }
        }
        _ => f.cube(g, -w, w, 0.0, h, -t, t, CERAMIC),
    }
}

fn pos_or(v: f64, d: f64) -> f64 {
    if v > 0.0 {
        v
    } else {
        d
    }
}
