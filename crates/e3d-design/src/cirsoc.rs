//! Reinforced concrete design to CIRSOC 201-2005 (ACI 318-05 based):
//! bending and shear of rectangular sections. Units: N, mm, MPa.

/// Material and detailing data.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Concrete {
    /// f'c (MPa)
    pub fc: f64,
    /// fy of the steel (MPa), ADN 420
    pub fy: f64,
}

impl Concrete {
    /// β1 (10.2.7.3)
    pub fn beta1(&self) -> f64 {
        if self.fc <= 28.0 {
            0.85
        } else {
            (0.85 - 0.05 * (self.fc - 28.0) / 7.0).max(0.65)
        }
    }
}

/// Bending: required tension steel for a factored moment `mu` (N·mm, its
/// absolute value), section `b` x `d` (mm), total height `h` (mm).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Flexure {
    /// Required area (mm²), minimum included when there is a moment.
    pub as_req: f64,
    /// Minimum area (mm²) that governed, if it did.
    pub as_min_governs: bool,
    /// c / d of the required steel; > 0.375: not tension controlled.
    pub c_over_d: f64,
    /// The section cannot take the moment with tension steel only.
    pub insufficient: bool,
}

pub const PHI_FLEXURE: f64 = 0.9;
pub const PHI_SHEAR: f64 = 0.75;

/// `slab`: minimum 0.0018 b h (7.12.2.1, ADN 420) instead of the beam
/// minimum (10.5.1).
pub fn flexure(c: &Concrete, mu: f64, b: f64, d: f64, h: f64, slab: bool) -> Flexure {
    let mu = mu.abs();
    if mu <= 0.0 || b <= 0.0 || d <= 0.0 {
        return Flexure::default();
    }
    let rn = mu / (PHI_FLEXURE * b * d * d);
    let k = 1.0 - 2.0 * rn / (0.85 * c.fc);
    if k < 0.0 {
        return Flexure { insufficient: true, c_over_d: f64::INFINITY, ..Default::default() };
    }
    let rho = 0.85 * c.fc / c.fy * (1.0 - k.sqrt());
    let as_calc = rho * b * d;
    let as_min = if slab {
        (0.0018 * 420.0 / c.fy).max(0.0014) * b * h // 0.0018 for ADN 420
    } else {
        (c.fc.sqrt() / (4.0 * c.fy)).max(1.4 / c.fy) * b * d
    };
    let a = as_calc * c.fy / (0.85 * c.fc * b);
    let c_over_d = a / c.beta1() / d;
    Flexure { as_req: as_calc.max(as_min), as_min_governs: as_min > as_calc, c_over_d, insufficient: false }
}

/// Shear of a beam: stirrups for a factored shear `vu` (N).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shear {
    /// φ Vc (N)
    pub phi_vc: f64,
    /// Required Av / s (mm²/mm), minimum included; 0 if Vu <= φVc/2.
    pub av_s: f64,
    /// Maximum stirrup spacing (mm).
    pub s_max: f64,
    /// Vs > (2/3) √f'c b d: the section is too small (11.5.7.9).
    pub insufficient: bool,
}

pub fn shear_beam(c: &Concrete, vu: f64, b: f64, d: f64) -> Shear {
    let vu = vu.abs();
    let sq = c.fc.sqrt();
    let vc = sq / 6.0 * b * d; // 11.3.1.1
    let phi_vc = PHI_SHEAR * vc;
    let vs = (vu / PHI_SHEAR - vc).max(0.0);
    let av_min = (sq / 16.0 * b / c.fy).max(0.33 * b / c.fy); // 11.5.6.3
    let av_s = if vu <= 0.5 * phi_vc { 0.0 } else { (vs / (c.fy * d)).max(av_min) };
    let s_max = if vs > sq / 3.0 * b * d { (d / 4.0).min(300.0) } else { (d / 2.0).min(600.0) };
    Shear { phi_vc, av_s, s_max, insufficient: vs > 2.0 / 3.0 * sq * b * d }
}

/// φ Vc of a slab strip without stirrups (N).
pub fn shear_slab(c: &Concrete, b: f64, d: f64) -> f64 {
    PHI_SHEAR * c.fc.sqrt() / 6.0 * b * d
}

fn bar_area(diam: f64) -> f64 {
    std::f64::consts::PI * diam * diam / 4.0
}

/// Bars for a beam: the smallest diameter giving 2 to 4 bars, as
/// "3Ø16" and its area (mm²).
pub fn beam_bars(as_req: f64) -> (String, f64) {
    if as_req <= 0.0 {
        return (String::new(), 0.0);
    }
    for d in [10.0, 12.0, 16.0, 20.0, 25.0, 32.0] {
        let n = (as_req / bar_area(d)).ceil().max(2.0);
        if n <= 4.0 {
            return (format!("{}Ø{}", n as u32, d as u32), n * bar_area(d));
        }
    }
    let n = (as_req / bar_area(32.0)).ceil();
    (format!("{}Ø32", n as u32), n * bar_area(32.0))
}

/// Bars for a slab (per metre): the smallest diameter whose spacing is at
/// least 10 cm, spacing rounded down to the cm and not above `s_max`
/// (mm); as "Ø8 c/15" and the area per metre (mm²/m).
pub fn slab_bars(as_req_per_m: f64, s_max: f64) -> (String, f64) {
    if as_req_per_m <= 0.0 {
        return (String::new(), 0.0);
    }
    for d in [6.0, 8.0, 10.0, 12.0, 16.0, 20.0] {
        let s = ((bar_area(d) * 1000.0 / as_req_per_m / 10.0).floor() * 10.0).min((s_max / 10.0).floor() * 10.0);
        if s >= 100.0 || d == 20.0 {
            return (format!("Ø{} c/{}", d as u32, (s / 10.0) as u32), bar_area(d) * 1000.0 / s);
        }
    }
    unreachable!()
}

/// Two-legged stirrups for `av_s` (mm²/mm): the smallest diameter with a
/// spacing of at least 10 cm, not above `s_max`; as "eØ6 c/15".
pub fn stirrups(av_s: f64, s_max: f64) -> String {
    for d in [6.0, 8.0, 10.0, 12.0] {
        let s = if av_s > 0.0 { 2.0 * bar_area(d) / av_s } else { f64::INFINITY };
        let s = ((s.min(s_max)) / 10.0).floor() * 10.0;
        if s >= 100.0 || d == 12.0 {
            return format!("eØ{} c/{}", d as u32, (s / 10.0) as u32);
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textbook_beam() {
        // b = 200, d = 360, h = 400, H21, ADN 420, Mu = 60 kNm:
        // Rn = 60e6 / (0.9 200 360²) = 2.572 MPa; ρ = 0.85·21/420 (1 − √(1 − 2·2.572/17.85)) = 0.006643
        let c = Concrete { fc: 21.0, fy: 420.0 };
        let f = flexure(&c, 60e6, 200.0, 360.0, 400.0, false);
        assert!((f.as_req - 0.006643 * 200.0 * 360.0).abs() < 1.0, "{f:?}");
        assert!(!f.insufficient && f.c_over_d < 0.375);
        // tiny moment: the minimum governs, 1.4/fy b d = 240 mm²
        let f = flexure(&c, 1e6, 200.0, 360.0, 400.0, false);
        assert!(f.as_min_governs && (f.as_req - 240.0).abs() < 1e-9);
        // a huge moment does not fit
        assert!(flexure(&c, 400e6, 200.0, 360.0, 400.0, false).insufficient);
    }

    #[test]
    fn shear_and_bars() {
        let c = Concrete { fc: 21.0, fy: 420.0 };
        // φVc = 0.75 √21/6 200 360 = 41.2 kN
        let s = shear_beam(&c, 10e3, 200.0, 360.0);
        assert!((s.phi_vc - 41_244.0).abs() < 50.0 && s.av_s == 0.0);
        let s = shear_beam(&c, 120e3, 200.0, 360.0);
        assert!(s.av_s > 0.0 && !s.insufficient && s.s_max == 180.0);
        assert_eq!(beam_bars(500.0).0, "3Ø16");
        assert_eq!(slab_bars(300.0, 250.0).0, "Ø8 c/16");
    }
}
