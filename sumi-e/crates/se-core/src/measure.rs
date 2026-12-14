//! What the ruler and the protractor say (`Measure.Segments`, `Length`, `Angle` of sumi-e): plain numbers from
//! points, so the tools in the window and the typed commands give the same answers.

use glam::DVec3;

/// The lengths of the legs of a chain of points.
pub fn segments(pts: &[DVec3]) -> Vec<f64> {
    pts.windows(2).map(|w| w[0].distance(w[1])).collect()
}

/// The whole length of a chain.
pub fn length(pts: &[DVec3]) -> f64 {
    segments(pts).iter().sum()
}

/// The angle at `v` between `a` and `b`, in degrees (0 to 180); `None` when a point is the vertex.
pub fn angle(a: DVec3, v: DVec3, b: DVec3) -> Option<f64> {
    let (x, y) = ((a - v).try_normalize()?, (b - v).try_normalize()?);
    Some(x.dot(y).clamp(-1.0, 1.0).acos().to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_adds_up() {
        let p = [DVec3::ZERO, DVec3::new(3.0, 0.0, 0.0), DVec3::new(3.0, 4.0, 0.0)];
        assert_eq!(segments(&p), vec![3.0, 4.0]);
        assert_eq!(length(&p), 7.0);
        assert_eq!(length(&p[..1]), 0.0);
    }

    #[test]
    fn the_angle_is_at_the_vertex() {
        let v = DVec3::new(1.0, 1.0, 1.0);
        let a = angle(v + DVec3::X, v, v + DVec3::Z).unwrap();
        assert!((a - 90.0).abs() < 1e-9);
        assert!((angle(v + DVec3::X, v, v - DVec3::X).unwrap() - 180.0).abs() < 1e-9);
        assert!(angle(v, v, v + DVec3::X).is_none());
    }
}
