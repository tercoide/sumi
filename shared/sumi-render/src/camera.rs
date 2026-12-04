//! The 3D orbit camera and the plans' top-down camera (+X right, -Z up, as in Gambas' plans).

use glam::{DMat4, DVec3, Mat4};

#[derive(Debug, Clone, Copy)]
pub struct Orbit {
    pub target: DVec3,
    /// Around +Y, radians; 0 looks along -Z.
    pub yaw: f64,
    /// Above the horizon, radians.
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

    /// Fits the box lo..hi in view, keeping the direction.
    pub fn fit(&mut self, lo: DVec3, hi: DVec3) {
        self.target = (lo + hi) / 2.0;
        let r = ((hi - lo).length() / 2.0).max(1.0);
        self.distance = r / (self.fov / 2.0).sin() * 1.05;
    }

    pub fn rotate(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.55, 1.55);
    }

    /// Moves the target with the mouse: `dx`, `dy` in pixels of a view `h` pixels tall.
    pub fn pan(&mut self, dx: f64, dy: f64, h: f64) {
        let v = self.view().inverse();
        let right = v.transform_vector3(DVec3::X);
        let up = v.transform_vector3(DVec3::Y);
        let k = 2.0 * self.distance * (self.fov / 2.0).tan() / h.max(1.0);
        self.target += (-right * dx + up * dy) * k;
    }

    /// Moves the camera (eye and target together) `meters` along `dir` (back if negative), the way it looks
    /// staying: along the line through the cursor, what is under the cursor stays under it, as a zoom at the
    /// cursor in 2D CAD, and the camera can go through what is in front of it.
    pub fn dolly(&mut self, dir: DVec3, meters: f64) {
        self.target += dir.normalize_or_zero() * meters;
    }

    /// Moves the camera (eye and target together), in meters: `forward` level with the ground where it looks,
    /// `right` sideways (strafe), `up` vertically. The direction it looks at stays.
    pub fn fly(&mut self, forward: f64, right: f64, up: f64) {
        let (sy, cy) = self.yaw.sin_cos();
        let f = DVec3::new(-sy, 0.0, -cy);
        let r = DVec3::new(cy, 0.0, -sy);
        self.target += f * forward + r * right + DVec3::Y * up;
    }

    /// Turns the view where it stands (the eye stays, the target goes round it): pixels of drag, as the room
    /// view's `Walk::look` (drag right looks right, drag down looks down).
    pub fn look(&mut self, dx: f64, dy: f64) {
        let eye = self.eye();
        self.yaw += dx * 0.004;
        self.pitch = (self.pitch + dy * 0.004).clamp(-1.55, 1.55);
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target = eye - DVec3::new(sy * cp, sp, cy * cp) * self.distance;
    }

    /// Meters per second for `fly`: quicker the further the camera is from what it looks at.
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

/// A plan: looking down, `half` meters from the middle to the top edge.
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
        // up on screen is -Z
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

    /// Meters per pixel in a view `h` pixels tall.
    pub fn scale(&self, h: f64) -> f64 {
        2.0 * self.half / h.max(1.0)
    }
}

pub fn to_f32(m: DMat4) -> Mat4 {
    m.as_mat4()
}

/// The ray under a point of the view (`nx`, `ny` in -1..1, y up) for a view-projection.
pub fn ray(vp: DMat4, nx: f64, ny: f64) -> (DVec3, DVec3) {
    let inv = vp.inverse();
    let a = inv.project_point3(DVec3::new(nx, ny, 0.0));
    let b = inv.project_point3(DVec3::new(nx, ny, 1.0));
    (a, (b - a).normalize())
}

/// Seen from inside (`glCamera.Look`, `Walk`): an eye that turns and walks, at eye height in a room.
#[derive(Debug, Clone, Copy)]
pub struct Walk {
    pub eye: DVec3,
    /// Around +Y, radians; 0 looks along -Z
    pub yaw: f64,
    /// Above the horizon, radians
    pub pitch: f64,
    pub fov: f64,
}

impl Walk {
    /// At `eye` looking at `target`.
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

    /// Turns the view: pixels of drag.
    pub fn look(&mut self, dx: f64, dy: f64) {
        self.yaw += dx * 0.004;
        self.pitch = (self.pitch - dy * 0.004).clamp(-1.45, 1.45);
    }

    /// Walks level with the floor: forward and to the right, meters.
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
