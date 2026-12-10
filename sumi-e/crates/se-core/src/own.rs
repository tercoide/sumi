//! Transforms on a placed asset's own axes (`Cmd.ApplyOwn`, command OWN): the axes of its file, however it is turned in
//! the Model. The asset's matrix M becomes M · L, so its origin stays where it is. Other entities are skipped.

use glam::{DMat4, DVec3};
use sumi_cad::{history, Change, History};
use sumi_file::Entity;

use crate::edit::Outcome;
use crate::Design;

/// What to do along the asset's own axes (0 = x, 1 = y, 2 = z).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Own {
    /// Degrees about an own axis.
    Rotate(usize, f64),
    /// A factor for each own axis (each > 0).
    Scale([f64; 3]),
    /// Across the plane through the origin perpendicular to the axis.
    Mirror(usize),
    /// Metres along each own axis.
    Move([f64; 3]),
}

/// The axis from text: x, y or z.
pub fn axis(s: &str) -> Option<usize> {
    ["x", "y", "z"].iter().position(|a| a.eq_ignore_ascii_case(s.trim()))
}

fn is_asset(e: &Entity) -> bool {
    e.entity == "3DAsset"
}

fn set_matrix(e: &mut Entity, m: &DMat4) {
    let f = e.fparam.get_or_insert_with(Vec::new);
    if f.len() < 16 {
        f.resize(16, 0.0);
    }
    let c = m.to_cols_array();
    f[..16].copy_from_slice(&c);
    if e.pts.len() < 3 {
        e.pts.resize(3, 0.0);
    }
    e.pts[..3].copy_from_slice(&[c[12], c[13], c[14]]);
}

/// The entity `e` after `what` along its own axes; None if it isn't a placed asset.
pub fn apply_own(e: &Entity, what: Own) -> Option<Entity> {
    if !is_asset(e) {
        return None;
    }
    let m = sumi_geom::asset3d::matrix(e);
    let mut n = e.clone();
    match what {
        Own::Move(v) => {
            let mut d = DVec3::ZERO;
            for i in 0..3 {
                let mut a = DVec3::ZERO;
                a[i] = 1.0;
                let ax = m.transform_vector3(a).normalize_or_zero();
                d += ax * v[i];
            }
            set_matrix(&mut n, &(DMat4::from_translation(d) * m));
        }
        _ => {
            let l = match what {
                Own::Rotate(0, deg) => DMat4::from_rotation_x(deg.to_radians()),
                Own::Rotate(1, deg) => DMat4::from_rotation_y(deg.to_radians()),
                Own::Rotate(_, deg) => DMat4::from_rotation_z(deg.to_radians()),
                Own::Scale(s) => DMat4::from_scale(DVec3::from_array(s)),
                Own::Mirror(a) => DMat4::from_scale(DVec3::new(if a == 0 { -1.0 } else { 1.0 }, if a == 1 { -1.0 } else { 1.0 }, if a == 2 { -1.0 } else { 1.0 })),
                Own::Move(_) => unreachable!(),
            };
            set_matrix(&mut n, &(m * l));
        }
    }
    Some(n)
}

impl Design {
    /// OWN on the entities: one Undo step; `keep` (mirror) transforms copies and leaves the originals.
    pub fn own(&mut self, hist: &mut History, which: &[usize], what: Own, keep: bool) -> Result<Outcome, String> {
        if let Own::Scale(s) = what {
            if s.iter().any(|f| *f <= 0.0) {
                return Err("SCALE own needs three factors > 0: [fx, fy, fz]".into());
            }
        }
        let mut out = Outcome::default();
        let (mut step, mut copies) = (Vec::new(), Vec::new());
        for &i in which {
            let Some(old) = self.entities().get(i).cloned() else { continue };
            let Some(mut n) = apply_own(&old, what) else {
                out.skipped.push(old.id);
                continue;
            };
            if keep {
                n.id = self.new_id();
                copies.push(n);
            } else {
                out.modified.push(i);
                step.push(Change::Set { at: i, old: Box::new(old), new: Box::new(n) });
            }
        }
        let start = self.entities().len();
        for (k, e) in copies.into_iter().enumerate() {
            out.created.push(start + k);
            step.push(Change::Insert { at: start + k, e: Box::new(e) });
        }
        if out.modified.is_empty() && out.created.is_empty() {
            return Err("Only a placed asset has its own axes".into());
        }
        history::apply(self, &step);
        hist.push(step);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn design() -> Design {
        // an asset turned 90 degrees about Y at (5, 0, 0), and a line
        let m = DMat4::from_translation(DVec3::new(5.0, 0.0, 0.0)) * DMat4::from_rotation_y(90f64.to_radians());
        let text = json!({"format": "sumi-e", "version": 30, "Models": [{"name": "Model", "entities": [
            {"entity": "3DAsset", "id": "A", "layer": "0", "pts": [5,0,0], "fparam": m.to_cols_array(), "props": {"asset": "x"}},
            {"entity": "LINE", "id": "L", "layer": "0", "pts": [0,0,0, 1,1,1]}]}]});
        Design::load_bytes(text.to_string().as_bytes(), &sumi_file::library::defaults()).unwrap()
    }

    #[test]
    fn own_axes_follow_the_asset_and_the_origin_stays() {
        let mut d = design();
        let mut h = History::default();
        // its own x axis points to -Z in the Model: moving 2 along it goes to z = -2
        let o = d.own(&mut h, &[0, 1], Own::Move([2.0, 0.0, 0.0]), false).unwrap();
        assert_eq!((o.modified.clone(), o.skipped.clone()), (vec![0], vec!["L".to_string()]));
        let p = &d.entities()[0].pts;
        assert!((p[0] - 5.0).abs() < 1e-9 && (p[2] + 2.0).abs() < 1e-9, "{p:?}");
        // scaling along own x stretches the Model's z, and the origin doesn't move
        d.own(&mut h, &[0], Own::Scale([3.0, 1.0, 1.0]), false).unwrap();
        let m = sumi_geom::asset3d::matrix(&d.entities()[0]);
        assert!((m.transform_vector3(DVec3::Z).length() - 1.0).abs() < 1e-9);
        assert!((m.transform_vector3(DVec3::X).length() - 3.0).abs() < 1e-9);
        assert!(d.own(&mut h, &[0], Own::Scale([0.0, 1.0, 1.0]), false).is_err());
        assert!(d.own(&mut h, &[1], Own::Mirror(0), false).is_err());
        let c = d.own(&mut h, &[0], Own::Mirror(2), true).unwrap();
        assert_eq!(c.created, vec![2]);
        assert_eq!(d.entities().len(), 3);
        assert!(h.undo(&mut d) && h.undo(&mut d) && h.undo(&mut d));
        assert_eq!(d.entities()[0].pts, vec![5.0, 0.0, 0.0]);
    }
}
