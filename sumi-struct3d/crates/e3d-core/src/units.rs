//! Unit conversion factors: port of `e3d.calcular_factores`.
//!
//! The library stores E/G/F in kilo/cm2 and density in kilo/m3; Gambas multiplies
//! them by `factor_eg` / `factor_den` to get the user's units.

use crate::model::Units;

/// `unidadesSTRUCT` factors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitFactors {
    pub factor_eg: f64,
    pub factor_sup: f64,
    pub factor_den: f64,
    pub factor_long: f64,
    pub factor_ang: f64,
}

impl UnitFactors {
    /// Port of `calcular_factores`. Unknown names fall back to kilo / metr / rads
    /// (Gambas rewrites the name in that case; we only compute factors).
    ///
    /// Gambas quirks kept on purpose:
    /// * `factorANG` is never reset to 1 before use; it starts at 0 in a fresh
    ///   struct, so "grad" yields 0 unless something set it before. We start at 1
    ///   and flag it: compare angle-dependent output carefully.
    /// * "grad" uses 180 / 3.141567 (sic).
    /// * "cent" resets `factorEG` to 1 (discarding the force factor), and "inch" / "feet"
    ///   forget the cm -> m step: with those lengths E was wrong for any force unit
    ///   but kilo (cent) or by 10^4 (inch, feet). Fixed here: E, G, F in the library
    ///   are kilo/cm², so factor_eg = force factor x (cm per length unit)².
    pub fn from_units(u: &Units) -> UnitFactors {
        let mut f = UnitFactors { factor_eg: 1.0, factor_sup: 1.0, factor_den: 1.0, factor_long: 1.0, factor_ang: 1.0 };

        match u.force.to_lowercase().as_str() {
            "tons" => {
                f.factor_eg /= 1000.0;
                f.factor_den /= 1000.0;
            }
            "pndf" => {
                f.factor_eg *= 2.2046;
                f.factor_den *= 2.2046;
            }
            "knwt" => {
                f.factor_eg *= 0.00980665;
                f.factor_den *= 0.00980665;
            }
            _ => {} // "kilo" and unknown
        }

        const IN: f64 = 39.37007874015748;
        const FT: f64 = 3.280839895013123;
        match u.length.to_lowercase().as_str() {
            "cent" => {
                f.factor_long *= 100.0;
                f.factor_sup *= 100.0_f64.powi(2);
                f.factor_den /= 100.0_f64.powi(3);
            }
            "inch" => {
                f.factor_long *= IN;
                f.factor_sup *= IN.powi(2);
                f.factor_eg *= 2.54_f64.powi(2);
                f.factor_den /= IN.powi(3);
            }
            "feet" => {
                f.factor_long *= FT;
                f.factor_sup *= FT.powi(2);
                f.factor_eg *= 30.48_f64.powi(2);
                f.factor_den /= FT.powi(3);
            }
            _ => {
                // "metr" and unknown
                f.factor_eg *= 100.0_f64.powi(2);
            }
        }

        if u.angle.to_lowercase() == "grad" {
            f.factor_ang *= 180.0 / 3.141567;
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eg_is_force_times_cm_per_unit_squared() {
        let f = |l: &str, fo: &str| UnitFactors::from_units(&Units { length: l.into(), force: fo.into(), angle: "rads".into() }).factor_eg;
        assert!((f("metr", "kilo") - 1e4).abs() < 1e-9);
        assert!((f("cent", "kilo") - 1.0).abs() < 1e-12);
        assert!((f("cent", "tons") - 1e-3).abs() < 1e-15);
        assert!((f("inch", "kilo") - 6.4516).abs() < 1e-9);
        assert!((f("feet", "tons") - 0.9290304).abs() < 1e-9);
    }

    #[test]
    fn metr_tons() {
        let f = UnitFactors::from_units(&Units { length: "metr".into(), force: "tons".into(), angle: "rads".into() });
        // kilo/cm2 -> ton/m2 : /1000 * 10000
        assert!((f.factor_eg - 10.0).abs() < 1e-12);
        assert!((f.factor_den - 0.001).abs() < 1e-15);
    }
}
