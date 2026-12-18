//! La cámara orbital 3D y la cámara cenital de las plantas (+X a la derecha, -Z arriba, como en las plantas de Gambas).

use glam::{DMat4, DVec3, Mat4};

// La cámara orbital: gira alrededor de un punto objetivo a cierta distancia, con ángulos de guiñada y cabeceo.
#[derive(Debug, Clone, Copy)]
pub struct Orbit {
    pub target: DVec3,
    /// Alrededor de +Y, radianes; 0 mira a lo largo de -Z.
    pub yaw: f64,
    /// Sobre el horizonte, radianes.
    pub pitch: f64,
    pub distance: f64,
    pub fov: f64,
}

impl Default for Orbit {
    fn default() -> Self {
        Orbit {
            target: DVec3::ZERO,
            yaw: 0.6,
            pitch: 0.55,
            distance: 30.0,
            fov: 45f64.to_radians(),
        }
    }
}

impl Orbit {
    pub fn eye(&self) -> DVec3 {
        // La posición del ojo: sobre una esfera de radio `distance` alrededor del objetivo.
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + DVec3::new(sy * cp, sp, cy * cp) * self.distance
    }

    pub fn view(&self) -> DMat4 {
        DMat4::look_at_rh(self.eye(), self.target, DVec3::Y)
    }

    pub fn proj(&self, aspect: f64, extent: f64) -> DMat4 {
        let near = (self.distance * 0.002).max(0.01);
        let far = self.distance * 4.0 + extent * 4.0 + 100.0;
        DMat4::perspective_rh(self.fov, aspect, near, far)
    }

    /// Encuadra la caja lo..hi en la vista, conservando la dirección.
    pub fn fit(&mut self, lo: DVec3, hi: DVec3) {
        self.target = (lo + hi) / 2.0;
        let r = ((hi - lo).length() / 2.0).max(1.0);
        self.distance = r / (self.fov / 2.0).sin() * 1.05;
    }

    pub fn rotate(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.55, 1.55);
    }

    /// Mueve el objetivo con el mouse: `dx`, `dy` en píxeles de una vista de `h` píxeles de alto.
    pub fn pan(&mut self, dx: f64, dy: f64, h: f64) {
        let v = self.view().inverse();
        let right = v.transform_vector3(DVec3::X);
        let up = v.transform_vector3(DVec3::Y);
        let k = 2.0 * self.distance * (self.fov / 2.0).tan() / h.max(1.0);
        self.target += (-right * dx + up * dy) * k;
    }

    /// Mueve la cámara (ojo y objetivo juntos) `meters` a lo largo de `dir` (hacia atrás si es negativo), de modo que lo
    /// que está bajo el cursor siga bajo él (a lo largo de la recta por el cursor), como un zoom en el cursor en un CAD
    /// 2D, y la cámara puede atravesar lo que tiene delante.
    pub fn dolly(&mut self, dir: DVec3, meters: f64) {
        self.target += dir.normalize_or_zero() * meters;
    }

    /// Mueve la cámara (ojo y objetivo juntos), en metros: `forward` a nivel del suelo hacia donde mira, `right` de lado
    /// (desplazamiento lateral), `up` en vertical. La dirección a la que mira se conserva.
    pub fn fly(&mut self, forward: f64, right: f64, up: f64) {
        let (sy, cy) = self.yaw.sin_cos();
        let f = DVec3::new(-sy, 0.0, -cy);
        let r = DVec3::new(cy, 0.0, -sy);
        self.target += f * forward + r * right + DVec3::Y * up;
    }

    /// Gira la vista donde está (el ojo se queda, el objetivo gira a su alrededor): píxeles de arrastre, como el `Walk::look`
    /// de la vista de sala (arrastrar a la derecha mira a la derecha, hacia abajo mira hacia abajo).
    pub fn look(&mut self, dx: f64, dy: f64) {
        let eye = self.eye();
        self.yaw += dx * 0.004;
        self.pitch = (self.pitch + dy * 0.004).clamp(-1.55, 1.55);
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target = eye - DVec3::new(sy * cp, sp, cy * cp) * self.distance;
    }

    /// Metros por segundo para `fly`: más rápido cuanto más lejos está la cámara de lo que mira.
    pub fn fly_speed(&self) -> f64 {
        (self.distance * 0.12).clamp(0.5, 50.0)
    }

    pub fn standard(&mut self, which: &str) {
        let (yaw, pitch) = match which {
            "top" => (0.0, 1.5607),
            "front" => (0.0, 0.0),
            "back" => (std::f64::consts::PI, 0.0),
            "left" => (-std::f64::consts::FRAC_PI_2, 0.0),
            "right" => (std::f64::consts::FRAC_PI_2, 0.0),
            _ => (0.6, 0.55),
        };
        self.yaw = yaw;
        self.pitch = pitch;
    }
}

/// Una planta: mirando hacia abajo, `half` metros desde el medio hasta el borde superior.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    pub center: DVec3,
    pub half: f64,
}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            center: DVec3::ZERO,
            half: 15.0,
        }
    }
}

impl Plan {
    pub fn view_proj(&self, aspect: f64, ylo: f64, yhi: f64) -> DMat4 {
        let eye = DVec3::new(self.center.x, yhi + 50.0, self.center.z);
        // arriba en la pantalla es -Z
        let view = DMat4::look_at_rh(eye, DVec3::new(eye.x, ylo, eye.z), DVec3::NEG_Z);
        let h = self.half;
        let w = h * aspect;
        let proj = DMat4::orthographic_rh(-w, w, -h, h, 0.01, (yhi - ylo) + 100.0 + 50.0);
        proj * view
    }

    pub fn fit(&mut self, lo: DVec3, hi: DVec3, aspect: f64) {
        self.center = (lo + hi) / 2.0;
        let dx = (hi.x - lo.x) / 2.0 / aspect.max(0.1);
        let dz = (hi.z - lo.z) / 2.0;
        self.half = dx.max(dz).max(1.0) * 1.08;
    }

    /// Metros por píxel en una vista de `h` píxeles de alto.
    pub fn scale(&self, h: f64) -> f64 {
        2.0 * self.half / h.max(1.0)
    }
}

pub fn to_f32(m: DMat4) -> Mat4 {
    m.as_mat4()
}

/// El rayo bajo un punto de la vista (`nx`, `ny` en -1..1, y arriba) para una vista-proyección.
pub fn ray(vp: DMat4, nx: f64, ny: f64) -> (DVec3, DVec3) {
    let inv = vp.inverse();
    let a = inv.project_point3(DVec3::new(nx, ny, 0.0));
    let b = inv.project_point3(DVec3::new(nx, ny, 1.0));
    (a, (b - a).normalize())
}

/// Visto desde adentro (`glCamera.Look`, `Walk`): un ojo que gira y camina, a la altura de los ojos en una sala.
#[derive(Debug, Clone, Copy)]
pub struct Walk {
    pub eye: DVec3,
    /// Alrededor de +Y, radianes; 0 mira a lo largo de -Z
    pub yaw: f64,
    /// Sobre el horizonte, radianes
    pub pitch: f64,
    pub fov: f64,
}

impl Walk {
    /// En `eye` mirando a `target`.
    pub fn looking(eye: DVec3, target: DVec3) -> Walk {
        let d = (target - eye).normalize_or(DVec3::NEG_Z);
        Walk {
            eye,
            yaw: (-d.x).atan2(-d.z),
            pitch: d.y.clamp(-1.0, 1.0).asin(),
            fov: 70f64.to_radians(),
        }
    }

    pub fn dir(&self) -> DVec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        DVec3::new(-sy * cp, sp, -cy * cp)
    }

    pub fn view(&self) -> DMat4 {
        DMat4::look_to_rh(self.eye, self.dir(), DVec3::Y)
    }

    pub fn proj(&self, aspect: f64, extent: f64) -> DMat4 {
        DMat4::perspective_rh(self.fov, aspect, 0.03, extent * 2.0 + 200.0)
    }

    /// Gira la vista: píxeles de arrastre.
    pub fn look(&mut self, dx: f64, dy: f64) {
        self.yaw += dx * 0.004;
        self.pitch = (self.pitch - dy * 0.004).clamp(-1.45, 1.45);
    }

    /// Camina a nivel del suelo: hacia adelante y a la derecha, metros.
    pub fn walk(&mut self, forward: f64, right: f64) {
        let (sy, cy) = self.yaw.sin_cos();
        let f = DVec3::new(-sy, 0.0, -cy);
        let r = DVec3::new(cy, 0.0, -sy);
        self.eye += f * forward + r * right;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fly_moves_eye_and_target_keeping_the_direction() {
        let mut o = Orbit { yaw: 0.0, ..Orbit::default() };
        let (eye, dir) = (o.eye(), o.target - o.eye());
        o.fly(2.0, 0.0, 0.0); // yaw 0 looks along -Z
        assert!((o.eye() - (eye + DVec3::new(0.0, 0.0, -2.0))).length() < 1e-9);
        o.fly(0.0, 3.0, 1.0); // right is +X, up +Y
        assert!((o.eye() - (eye + DVec3::new(3.0, 1.0, -2.0))).length() < 1e-9);
        assert!((o.target - o.eye() - dir).length() < 1e-9);
    }

    #[test]
    fn look_keeps_the_eye() {
        let mut o = Orbit::default();
        let eye = o.eye();
        o.look(120.0, -40.0);
        assert!((o.eye() - eye).length() < 1e-9);
        assert!((o.yaw - Orbit::default().yaw).abs() > 0.1);
    }
}
