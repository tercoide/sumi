//! VR, first step: what a headset needs from a view, with no headset in it. OpenXR gives, for each eye, a pose (where it is,
//! how it is turned: a quaternion) and a field of view (four half-angles, not symmetric); the picture of each eye is drawn
//! from there, with the head's own movement. This is the maths of that: the eyes of a head, and each eye's projection and
//! view matrices in this program's Y-up world (metres), ready for `sumi_render`'s `Frame`.
//!
//! The session itself (OpenXR through WiVRn to the Quest 3S, swapchains shared with wgpu's Vulkan) is not here: it needs
//! the runtime and the headset to try, see docs/port-notes/sumi-e.md "VR".

#![allow(dead_code)] // until the headset session uses it

use glam::{Mat4, Quat, Vec3};

/// The field of view of an eye, as OpenXR gives it: the angles (radians) from the view axis to each edge. `left` and `down`
/// are negative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fov {
    pub left: f32,
    pub right: f32,
    pub up: f32,
    pub down: f32,
}

impl Fov {
    /// A symmetric one: `vertical` radians high, with this aspect.
    pub fn symmetric(vertical: f32, aspect: f32) -> Fov {
        let v = vertical / 2.0;
        let h = (v.tan() * aspect).atan();
        Fov { left: -h, right: h, up: v, down: -v }
    }

    /// The projection (right-handed, view looking down -Z, depth 0 to 1 as wgpu has it), off-centre if the fov is.
    pub fn projection(&self, near: f32, far: f32) -> Mat4 {
        let (l, r, u, d) = (self.left.tan() * near, self.right.tan() * near, self.up.tan() * near, self.down.tan() * near);
        let w = r - l;
        let h = u - d;
        Mat4::from_cols_array(&[
            2.0 * near / w, 0.0, 0.0, 0.0,
            0.0, 2.0 * near / h, 0.0, 0.0,
            (r + l) / w, (u + d) / h, far / (near - far), -1.0,
            0.0, 0.0, near * far / (near - far), 0.0,
        ])
    }
}

/// Where the head is: its place in the scene (metres) and how it is turned.
#[derive(Clone, Copy, Debug)]
pub struct Head {
    pub position: Vec3,
    pub orientation: Quat,
}

impl Head {
    /// Standing at `eye` looking at `target`, up is Y.
    pub fn looking(eye: Vec3, target: Vec3) -> Head {
        let f = (target - eye).normalize_or_zero();
        let f = if f == Vec3::ZERO { Vec3::NEG_Z } else { f };
        let right = f.cross(Vec3::Y).normalize_or_zero();
        let right = if right == Vec3::ZERO { Vec3::X } else { right };
        let up = right.cross(f);
        Head { position: eye, orientation: Quat::from_mat3(&glam::Mat3::from_cols(right, up, -f)) }
    }

    /// The pose of an eye `ipd / 2` to the left (-1) or right (+1) of the head's middle.
    pub fn eye(&self, side: f32, ipd: f32) -> Head {
        Head { position: self.position + self.orientation * Vec3::new(side * ipd / 2.0, 0.0, 0.0), orientation: self.orientation }
    }

    /// The view matrix: the world as this pose sees it.
    pub fn view(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.orientation, self.position).inverse()
    }
}

/// The two views of a head: view-projection of the left and the right eye.
pub fn stereo(head: &Head, ipd: f32, fov: [Fov; 2], near: f32, far: f32) -> [Mat4; 2] {
    [fov[0].projection(near, far) * head.eye(-1.0, ipd).view(), fov[1].projection(near, far) * head.eye(1.0, ipd).view()]
}

/// The usual distance between the eyes (metres).
pub const IPD: f32 = 0.063;

#[cfg(test)]
mod tests {
    use super::*;

    fn ndc(m: Mat4, p: Vec3) -> Vec3 {
        let c = m * p.extend(1.0);
        c.truncate() / c.w
    }

    #[test]
    fn a_point_ahead_is_in_the_middle_for_a_symmetric_fov_and_each_eye_sees_it_shifted() {
        let head = Head::looking(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, 1.6, -5.0));
        let fov = Fov::symmetric(1.6, 1.0);
        let [l, r] = stereo(&head, IPD, [fov, fov], 0.05, 100.0);
        let p = Vec3::new(0.0, 1.6, -2.0);
        let (a, b) = (ndc(l, p), ndc(r, p));
        // the left eye sees it to the right of its middle, the right eye to the left
        assert!(a.x > 0.0 && b.x < 0.0 && (a.x + b.x).abs() < 1e-5, "{a:?} {b:?}");
        assert!(a.y.abs() < 1e-5 && (0.0..1.0).contains(&a.z));
        // nearer is a bigger disparity
        let near = ndc(l, Vec3::new(0.0, 1.6, -0.5)).x;
        assert!(near > a.x);
    }

    #[test]
    fn an_asymmetric_fov_is_off_centre_and_turning_the_head_turns_the_view() {
        // an eye that sees more to the left than to the right
        let f = Fov { left: -0.9, right: 0.7, up: 0.8, down: -0.8 };
        let p = f.projection(0.1, 50.0);
        // the view axis is not the middle of the picture
        assert!(ndc(p, Vec3::new(0.0, 0.0, -2.0)).x > 0.0);
        // the edges are at +-1
        assert!((ndc(p, Vec3::new(f.right.tan() * 2.0, 0.0, -2.0)).x - 1.0).abs() < 1e-5);
        assert!((ndc(p, Vec3::new(f.left.tan() * 2.0, 0.0, -2.0)).x + 1.0).abs() < 1e-5);
        // a head turned to look along +X sees what is along +X in the middle
        let head = Head::looking(Vec3::ZERO, Vec3::X);
        let m = Fov::symmetric(1.5, 1.0).projection(0.1, 50.0) * head.view();
        assert!(ndc(m, Vec3::new(3.0, 0.0, 0.0)).truncate().length() < 1e-5);
    }
}
