//! Steel profile tables (`data/perfiles/*.estru3d-lib`, from estru3D's `Librerias`) and the
//! sections made from them. Shared by the STAAD importer and the Sections tab.
//!
//! The tables are in cm (A cm², I cm⁴, W cm³); a [`Section`] is in the model's length unit.

use crate::model::Section;

/// A row of a profile table. Lengths in cm.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub name: String,
    /// Table (family) it comes from: "IPE", "HEA"...
    pub family: &'static str,
    pub h: f64,
    pub b: f64,
    /// Web thickness (cm), the table's `e`.
    pub tw: f64,
    pub area: f64,
    pub it: f64,
    pub iy: f64,
    pub iz: f64,
    pub wy: f64,
    pub wz: f64,
}

/// Families in the order they are offered.
pub const FAMILIES: [&str; 6] = ["IPE", "HEA", "HEB", "HEM", "IPN", "UPN"];

/// All profiles of all tables.
pub fn all() -> &'static Vec<Profile> {
    static P: std::sync::OnceLock<Vec<Profile>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let files = [
            ("IPE", include_str!("../../../data/perfiles/ipe.estru3d-lib")),
            ("HEA", include_str!("../../../data/perfiles/hea.estru3d-lib")),
            ("HEB", include_str!("../../../data/perfiles/heb.estru3d-lib")),
            ("HEM", include_str!("../../../data/perfiles/hem.estru3d-lib")),
            ("IPN", include_str!("../../../data/perfiles/ipn.estru3d-lib")),
            ("UPN", include_str!("../../../data/perfiles/upn.estru3d-lib")),
        ];
        let mut out = Vec::new();
        for (family, f) in files {
            for line in f.lines().skip(1) {
                let c: Vec<&str> = line.trim_end().split('\t').collect();
                if c.len() < 11 || c[0].trim().is_empty() {
                    continue;
                }
                let n = |i: usize| c[i].trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);
                // Nombre h b e A It Iy Iz Wt Wy Wz
                out.push(Profile { name: c[0].trim().to_string(), family, h: n(1), b: n(2), tw: n(3), area: n(4), it: n(5), iy: n(6), iz: n(7), wy: n(9), wz: n(10) });
            }
        }
        out
    })
}

/// The profiles of one family.
pub fn family(name: &str) -> impl Iterator<Item = &'static Profile> + '_ {
    all().iter().filter(move |p| p.family == name)
}

fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase()
}

/// The profile with this name (spaces and case ignored).
pub fn exact(name: &str) -> Option<&'static Profile> {
    let k = key(name);
    all().iter().find(|p| key(&p.name) == k)
}

/// The profile closest in area and depth to `area` cm² and `h` cm.
pub fn nearest(area: f64, h: f64) -> Option<&'static Profile> {
    all().iter().min_by(|x, y| {
        let s = |p: &Profile| (p.area / area).ln().abs() + (p.h / h).ln().abs();
        s(x).total_cmp(&s(y))
    })
}

/// A profile by name (exact), or the nearest to what the name says when it is an AISC `W14X30`
/// style name (depth in inches, weight in lb/ft). The flag tells if the match is exact.
pub fn find(name: &str) -> Option<(&'static Profile, bool)> {
    if let Some(p) = exact(name) {
        return Some((p, true));
    }
    let k = key(name);
    let k = k.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let (d, wt) = k.split_once('X')?;
    let (d, wt): (f64, f64) = (d.parse().ok()?, wt.split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()?);
    nearest(wt * 1.4882 / 0.785, d * 2.54).map(|p| (p, false))
}

impl Profile {
    /// Section in a model whose length unit is `cm_per_unit` cm (100 for metres, 1 for cm).
    /// `rot` swaps the local axes (a profile turned 90°).
    pub fn section(&self, cm_per_unit: f64, rot: bool) -> Section {
        let c = |x: f64, k: i32| x / cm_per_unit.powi(k);
        let (iy, iz) = if rot { (self.iz, self.iy) } else { (self.iy, self.iz) };
        let (wy, wz) = if rot { (self.wz, self.wy) } else { (self.wy, self.wz) };
        Section {
            name: self.name.clone(),
            kind: "Perfil".into(),
            area: c(self.area, 2),
            ip: c(self.it, 4),
            iy: c(iy, 4),
            iz: c(iz, 4),
            wp: 0.0,
            wy: c(wy, 3),
            wz: c(wz, 3),
            a: c(self.b, 1),
            b: c(self.h, 1),
            ..Default::default()
        }
    }
}

/// cm in one unit of the model's length (`Units::length`: metr, cent, inch, feet).
pub fn cm_per_unit(length: &str) -> f64 {
    match length {
        "cent" => 1.0,
        "inch" => 2.54,
        "feet" => 30.48,
        _ => 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_load_and_find() {
        assert!(FAMILIES.iter().all(|f| family(f).count() > 5), "every family has rows");
        let p = exact("ipe 200").unwrap();
        assert_eq!(p.family, "IPE");
        assert!((p.h - 20.0).abs() < 1e-9);
        let (w, ex) = find("W14X30").unwrap();
        assert!(!ex && w.h > 20.0);
        assert!(find("nothing").is_none());
    }

    #[test]
    fn nearest_recovers_a_profile_from_its_own_section() {
        for name in ["IPE 200", "HEB 300", "UPN 160"] {
            let p = exact(name).unwrap();
            let s = p.section(100.0, false); // metres
            let back = nearest(s.area * 1e4, s.b * 100.0).unwrap();
            assert_eq!(back.name, p.name);
        }
    }

    #[test]
    fn section_follows_the_unit() {
        let p = exact("IPE 200").unwrap();
        let m = p.section(100.0, false);
        let c = p.section(1.0, false);
        assert!((m.area * 1e4 - c.area).abs() < 1e-9 * c.area);
        assert!((m.iy * 1e8 - c.iy).abs() < 1e-9 * c.iy);
        let r = p.section(100.0, true);
        assert_eq!(r.iy, m.iz);
        assert_eq!(m.kind, "Perfil");
    }
}
