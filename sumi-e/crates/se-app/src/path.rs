//! Camera paths (`CameraPath`): the views of an animation, one per frame, for the Renders tab to render one after
//! another into numbered images. Two kinds: through the scene's saved cameras in order (a smooth Catmull-Rom curve through
//! their eyes and through their targets, the lens going from one to the next, slow at both ends), and a turntable, one
//! turn around the target of a view.

use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov: f32,
}

/// The point of the Catmull-Rom curve from `p1` to `p2` (`p0` and `p3` before and after), t from 0 to 1.
fn catmull(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let (t2, t3) = (t * t, t * t * t);
    0.5 * ((2.0 * p1) + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3)
}

/// `n` views through `views` in order: the first is the first camera, the last the last. Each stretch takes the time its
/// length asks for (and a little at least, so a camera that only turns gets its time). One view: that view every frame.
pub fn through(views: &[View], n: usize) -> Vec<View> {
    if views.is_empty() || n == 0 {
        return Vec::new();
    }
    if views.len() == 1 || n == 1 {
        return vec![views[0]; n];
    }
    let m = views.len();
    let w: Vec<f32> = (0..m - 1).map(|i| (views[i + 1].eye - views[i].eye).length().max(0.5)).collect();
    let total: f32 = w.iter().sum();
    (0..n)
        .map(|f| {
            let u = f as f32 / (n - 1) as f32;
            // slow at both ends
            let u = u * u * (3.0 - 2.0 * u);
            let mut x = u * total;
            let mut i = 0;
            while i < m - 2 && x > w[i] {
                x -= w[i];
                i += 1;
            }
            let t = (x / w[i]).clamp(0.0, 1.0);
            let at = |k: isize| views[k.clamp(0, m as isize - 1) as usize];
            let (a, b, c, d) = (at(i as isize - 1), at(i as isize), at(i as isize + 1), at(i as isize + 2));
            View {
                eye: catmull(a.eye, b.eye, c.eye, d.eye, t),
                target: catmull(a.target, b.target, c.target, d.target, t),
                fov: b.fov + (c.fov - b.fov) * t,
            }
        })
        .collect()
}

/// `n` views of one turn around the target of `v`, at its height and distance: the first is `v`, and the one after the
/// last would be it again, so the images loop.
pub fn turntable(v: View, n: usize) -> Vec<View> {
    let r = v.eye - v.target;
    (0..n)
        .map(|f| {
            let a = std::f32::consts::TAU * f as f32 / n as f32;
            let (s, c) = a.sin_cos();
            View { eye: v.target + Vec3::new(r.x * c + r.z * s, r.y, -r.x * s + r.z * c), ..v }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32) -> View {
        View { eye: Vec3::new(x, 1.0, 5.0), target: Vec3::new(x, 1.0, 0.0), fov: 1.0 }
    }

    #[test]
    fn the_path_starts_and_ends_on_the_cameras_and_moves_between() {
        let p = through(&[v(0.0), v(4.0), v(8.0)], 11);
        assert_eq!(p.len(), 11);
        assert!((p[0].eye - v(0.0).eye).length() < 1e-5 && (p[10].eye - v(8.0).eye).length() < 1e-4);
        assert!(p.windows(2).all(|w| w[1].eye.x >= w[0].eye.x - 1e-4));
        assert_eq!(through(&[v(1.0)], 3), vec![v(1.0); 3]);
    }

    #[test]
    fn the_turntable_keeps_distance_and_height_and_loops() {
        let p = turntable(View { eye: Vec3::new(3.0, 2.0, 4.0), target: Vec3::new(1.0, 0.0, 1.0), fov: 1.0 }, 8);
        assert!((p[0].eye - Vec3::new(3.0, 2.0, 4.0)).length() < 1e-5);
        for q in &p {
            assert!((q.eye.y - 2.0).abs() < 1e-5);
            assert!(((q.eye - q.target).length() - (Vec3::new(2.0, 2.0, 3.0)).length()).abs() < 1e-4);
        }
        assert!((p[4].eye - Vec3::new(-1.0, 2.0, -2.0)).length() < 1e-4);
    }
}
