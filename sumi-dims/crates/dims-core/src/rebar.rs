//! Rebar detailing under the ACI 318-05 family (CIRSOC 201-2005 chapters 7 and 12). Units: mm, MPa.

use dims_i18n::t as tl;
use crate::code::CodeSet;

/// Position of a bar for the development length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// More than 300 mm of fresh concrete below the bar (ψt = 1.3).
    Top,
    Other,
}

/// Straight bar in tension, Tabla 12.2.2 of CIRSOC 201-2005 (uncoated bar, ψe = 1). `good_spacing`: clear spacing >= db
/// and cover >= db with the minimum stirrups along ld, or spacing >= 2 db and cover >= db. The coefficients are the table's:
/// db <= 16: 12/25 (good) or 18/25; db > 16: 3/5 (good) or 9/10; ld = c fy ψt λ db / sqrt(f'c) >= 300 mm (12.2.1).
pub fn dev_tension(c: &CodeSet, fc: f64, db: f64, pos: Position, good_spacing: bool) -> f64 {
    let psi_t = if pos == Position::Top { 1.3 } else { 1.0 };
    let k = match (db <= c.small_bar_max, good_spacing) {
        (true, true) => 12.0 / 25.0,
        (true, false) => 18.0 / 25.0,
        (false, true) => 3.0 / 5.0,
        (false, false) => 9.0 / 10.0,
    };
    (k * c.fy * psi_t * c.lambda / fc.sqrt() * db).max(300.0)
}

/// Tension lap splice, 12.15.1: class A (1,0 ld) or class B (1,3 ld), at least 300 mm. Class B unless the steel
/// provided is twice the required and half or less is spliced (12.15.2).
pub fn lap_tension(ld: f64, class_b: bool) -> f64 {
    (if class_b { 1.3 } else { 1.0 } * ld).max(300.0)
}

/// Bar in compression, 12.3.2: the larger of 0,24 fy db / sqrt(f'c) and 0,04 fy db, at least 200 mm.
pub fn dev_compression(c: &CodeSet, fc: f64, db: f64) -> f64 {
    (0.24 * c.fy / fc.sqrt() * db).max(0.04 * c.fy * db).max(200.0)
}

/// Compression lap splice, 12.16.1 (f'c >= 20 MPa): 0,07 fy db for fy <= 420, (0,13 fy - 24) db above; at least 300 mm.
pub fn lap_compression(c: &CodeSet, _fc: f64, db: f64) -> f64 {
    let l = if c.fy <= 420.0 { 0.07 * c.fy * db } else { (0.13 * c.fy - 24.0) * db };
    l.max(300.0)
}

/// Development of a bar ending in a standard hook, 12.5.2: 0,24 ψe λ fy db / sqrt(f'c), at least 8 db and 150 mm.
pub fn dev_hook(c: &CodeSet, fc: f64, db: f64) -> f64 {
    (0.24 * c.lambda * c.fy / fc.sqrt() * db).max(8.0 * db).max(150.0)
}

/// Hook geometry of a main bar: (mandrel diameter D of Tabla 7.2.1.1, extension of the 90° hook, extension of the
/// 180° hook): 6 db up to 25, 8 db up to 32, 10 db above; 12 db; 4 db but at least 60 mm (7.1.1, 7.1.2).
pub fn hook_main(db: f64) -> (f64, f64, f64) {
    let bend = if db <= 25.0 { 6.0 * db } else if db <= 32.0 { 8.0 * db } else { 10.0 * db };
    (bend, 12.0 * db, (4.0 * db).max(60.0))
}

/// Stirrup: (mandrel diameter, extension of the 135° hook), Tabla 7.1.3 and 7.2.3: 6 dbe; D = 4 dbe up to 16 mm,
/// else as the main bars.
pub fn hook_stirrup(db: f64) -> (f64, f64) {
    (if db <= 16.0 { 4.0 * db } else { hook_main(db).0 }, 6.0 * db)
}

pub fn bar_area(db: f64) -> f64 {
    std::f64::consts::PI * db * db / 4.0
}

/// A group of identical bars in one or two layers.
#[derive(Debug, Clone, PartialEq)]
pub struct Bars {
    pub n: u32,
    pub db: f64,
    pub layers: u32,
    pub area: f64,
}

impl Bars {
    pub fn label(&self) -> String {
        if self.n == 0 {
            String::new()
        } else {
            format!("{}Ø{}{}", self.n, self.db as u32, if self.layers > 1 { tl(" (2 layers)") } else { "" })
        }
    }
}

/// Bars that fit in one layer of a beam `b` wide with stirrups `dst`: 7.6.1 (clear distance >= db, 25 mm).
pub fn per_layer(c: &CodeSet, b: f64, dst: f64, db: f64) -> u32 {
    let inner = b - 2.0 * (c.cover_beam + dst);
    let gap = db.max(c.min_clear);
    if inner < db {
        return 0;
    }
    (((inner + gap) / (db + gap)).floor() as u32).max(1)
}

/// Smallest diameter (from `beam_bar_min`) that holds `as_req` in at most two layers; at least 2 bars.
pub fn choose_bars(c: &CodeSet, as_req: f64, b: f64, dst: f64) -> Option<Bars> {
    if as_req <= 0.0 {
        return Some(Bars { n: 0, db: 0.0, layers: 0, area: 0.0 });
    }
    // one layer with the smallest diameter that fits; only then two layers
    for layers in 1..=2u32 {
        for &db in c.bar_diameters.iter().filter(|&&d| d >= c.beam_bar_min) {
            let n = ((as_req / bar_area(db)).ceil() as u32).max(2);
            if n <= layers * per_layer(c, b, dst, db) {
                return Some(Bars { n, db, layers, area: n as f64 * bar_area(db) });
            }
        }
    }
    None
}

/// Two-legged stirrups: diameter and spacing (mm), spacing in steps of 5 mm between 75 mm and `s_max`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stirrup {
    pub db: f64,
    pub s: f64,
}

impl Stirrup {
    pub fn label(&self) -> String {
        format!("eØ{} c/{}", self.db as u32, (self.s / 10.0).round() as u32)
    }
}

pub fn choose_stirrup(c: &CodeSet, av_s: f64, s_max: f64) -> Stirrup {
    let s_max = s_max.min(600.0);
    let mut last = Stirrup { db: 6.0, s: 75.0 };
    for &db in &c.stirrup_diameters {
        let s = if av_s > 0.0 { 2.0 * bar_area(db) * c.fy_stirrup / c.fy / av_s } else { f64::INFINITY };
        let s = ((s.min(s_max)) / 5.0).floor() * 5.0;
        last = Stirrup { db, s: s.max(75.0) };
        if s >= 100.0 {
            return last;
        }
    }
    last
}

/// Detail of one beam span.
#[derive(Debug, Clone, PartialEq)]
pub struct BeamDetail {
    /// Internal forces along the span for every case, in N and mm.
    pub diagram: e3d_design::Diagram,
    /// Storey: index in [`crate::bridge::levels`] of the floor the span belongs to.
    pub storey: Option<usize>,
    pub beam: String,
    pub span: usize,
    /// f'c (MPa) and the effective depth taken to the bottom bars (mm).
    pub fc: f64,
    pub d: f64,
    /// Span between the supports' faces / centres as given by the analysis (mm), b and h (mm).
    pub length: f64,
    pub b: f64,
    pub h: f64,
    pub bottom: Option<Bars>,
    pub top_i: Option<Bars>,
    pub top_f: Option<Bars>,
    /// Length of the top bars beyond the support's face (mm), start and end.
    pub top_len_i: f64,
    pub top_len_f: f64,
    /// Anchorage of the bottom bars into the supports (mm): development, and whether it needs a hook.
    pub bottom_anchor: f64,
    pub stirrup_i: Stirrup,
    pub stirrup_mid: Stirrup,
    pub stirrup_f: Stirrup,
    /// Length of the closely spaced zone at each end (mm).
    pub zone_i: f64,
    pub zone_f: f64,
    pub notes: Vec<String>,
}

/// Positions (mm from the start of the span) of the stirrups of a span: the end zones' own spacing from 50 mm in, the
/// middle's between them, chained from the last stirrup of the first zone.
pub fn stirrup_positions(bd: &BeamDetail) -> Vec<f64> {
    let l = bd.length;
    let ends = |from_right: bool, zone: f64, s: f64| -> Vec<f64> {
        let mut v = vec![];
        let mut p = 50.0;
        while p <= zone.max(50.0) + 1e-6 {
            v.push(if from_right { l - p } else { p });
            p += s;
        }
        v
    };
    let left = ends(false, bd.zone_i, bd.stirrup_i.s);
    let right = ends(true, bd.zone_f, bd.stirrup_f.s);
    let mut all = left.clone();
    let sm = bd.stirrup_mid.s;
    let first_right = right.last().copied().unwrap_or(l);
    let mut p = left.last().copied().unwrap_or(0.0) + sm;
    while p <= first_right - 0.5 * sm {
        all.push(p);
        p += sm;
    }
    all.extend(right);
    all
}

/// Rounds up to a multiple of 50 mm.
pub fn up50(x: f64) -> f64 {
    (x / 50.0).ceil() * 50.0
}

/// Bars of a slab strip (per metre of width): diameter and spacing (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlabBars {
    pub db: f64,
    pub s: f64,
    /// Steel provided (mm²/m).
    pub area: f64,
}

impl SlabBars {
    pub fn label(&self) -> String {
        format!("Ø{} c/{}", self.db as u32, fmt_cm(self.s))
    }
}

/// Spacing in centimetres as slab drawings write it: "15", "12.5".
pub fn fmt_cm(s_mm: f64) -> String {
    let cm = s_mm / 10.0;
    if (cm - cm.round()).abs() < 1e-9 { format!("{}", cm.round() as i64) } else { format!("{cm:.1}") }
}

/// Largest spacing of the main flexural bars of a slab of thickness `h` (CIRSOC 201, 7.6.5 and 13.3.2): the least of 2 h
/// (two-way slabs), 25 db and 300 mm.
pub fn slab_s_max(h: f64, db: f64) -> f64 {
    (2.0 * h).min(25.0 * db).min(300.0)
}

/// Slab bars for `as_req` mm²/m: the smallest diameter (6 mm up) whose spacing, in steps of 25 mm, is between 100 mm and
/// the maximum of [`slab_s_max`]; 20 mm bars are the last resort.
pub fn choose_slab_bars(c: &CodeSet, as_req: f64, h: f64) -> Option<SlabBars> {
    if as_req <= 0.0 {
        return None;
    }
    let mut last = None;
    for &db in c.bar_diameters.iter().filter(|&&d| (6.0..=20.0).contains(&d)) {
        let s_max = slab_s_max(h, db);
        let s = ((bar_area(db) * 1000.0 / as_req).min(s_max) / 25.0).floor() * 25.0;
        last = Some(SlabBars { db, s: s.max(75.0), area: bar_area(db) * 1000.0 / s.max(75.0) });
        if s >= 100.0 {
            return last;
        }
    }
    last
}

/// Detail of a slab in one direction.
#[derive(Debug, Clone, PartialEq)]
pub struct SlabDirDetail {
    /// Span (mm).
    pub span: f64,
    pub bottom: Option<SlabBars>,
    pub top_i: Option<SlabBars>,
    pub top_f: Option<SlabBars>,
    /// Top bars past the support's face (mm), at each end.
    pub ext_i: f64,
    pub ext_f: f64,
    /// Vu / φVc
    pub shear_ratio: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlabDetail {
    /// Moments and shears of the plates in the slab's axes for every case (N, mm, per mm of width).
    pub plates: Vec<e3d_design::PlateForces>,
    pub storey: Option<usize>,
    pub name: String,
    /// Thickness (mm).
    pub h: f64,
    pub fc: f64,
    pub x: SlabDirDetail,
    pub z: SlabDirDetail,
    /// Development length of the top bars (ld) and of a bar ending in a hook (ldh), per direction's bar (mm).
    pub ld_top: f64,
    pub ldh: f64,
    pub notes: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ar() -> CodeSet {
        CodeSet::argentina()
    }

    #[test]
    fn development_lengths() {
        // Ø16 bottom, f'c 25, ADN 420, good spacing: 12/25 * 420 / 5 * 16 = 645.12 mm
        assert!((dev_tension(&ar(), 25.0, 16.0, Position::Other, true) - 645.12).abs() < 1e-9);
        // other cases: 18/25
        assert!((dev_tension(&ar(), 25.0, 16.0, Position::Other, false) - 967.68).abs() < 1e-9);
        // top bar: x1,3
        assert!((dev_tension(&ar(), 25.0, 16.0, Position::Top, true) - 838.656).abs() < 1e-9);
        // Ø20 is already "db > 16": 3/5 * 420 / 5 * 20 = 1008 mm
        assert!((dev_tension(&ar(), 25.0, 20.0, Position::Other, true) - 1008.0).abs() < 1e-9);
        assert!((dev_tension(&ar(), 25.0, 25.0, Position::Other, false) - 1890.0).abs() < 1e-9);
        assert!((lap_tension(645.12, true) - 838.656).abs() < 1e-9);
        // minimum 300 mm
        assert_eq!(dev_tension(&ar(), 60.0, 6.0, Position::Other, true), 300.0);
    }

    #[test]
    fn compression_and_hooks() {
        // Ø20, f'c 25: max(0,24*420/5*20, 0,04*420*20) = max(403.2, 336)
        assert!((dev_compression(&ar(), 25.0, 20.0) - 403.2).abs() < 1e-9);
        assert!((lap_compression(&ar(), 25.0, 20.0) - 588.0).abs() < 1e-9); // 0,07 * 420 * 20
        assert!((dev_hook(&ar(), 25.0, 16.0) - 322.56).abs() < 1e-9);
        assert_eq!(hook_main(20.0), (120.0, 240.0, 80.0));
        assert_eq!(hook_main(10.0).2, 60.0); // 4 db = 40 < 60
        assert_eq!(hook_main(28.0).0, 224.0); // 8 db
        assert_eq!(hook_main(40.0).0, 400.0); // 10 db
        assert_eq!(hook_stirrup(8.0), (32.0, 48.0)); // 6 dbe, no 75 mm minimum
    }

    #[test]
    fn bars_fit_in_the_width() {
        // 200 wide, stirrup Ø8, cover 20: inner 144; Ø16 gap 25: (144+25)/(16+25) = 4.1 -> 4
        assert_eq!(per_layer(&ar(), 200.0, 8.0, 16.0), 4);
        let b = choose_bars(&ar(), 600.0, 200.0, 8.0).unwrap();
        assert_eq!((b.n, b.db, b.layers), (3, 16.0, 1)); // Ø10 would need 8 bars
        // a lot of steel in a narrow beam: two layers
        let b = choose_bars(&ar(), 2400.0, 200.0, 8.0).unwrap();
        assert!(b.layers == 2 || b.db >= 25.0);
        assert!(b.area >= 2400.0);
        assert_eq!(choose_bars(&ar(), 0.0, 200.0, 8.0).unwrap().n, 0);
    }

    #[test]
    fn stirrups() {
        // Av/s 0.5 mm2/mm: Ø6 -> 2*28.3/0.5 = 113 -> 110
        let s = choose_stirrup(&ar(), 0.5, 300.0);
        assert_eq!((s.db, s.s), (6.0, 110.0));
        assert_eq!(s.label(), "eØ6 c/11");
        // nothing needed: the maximum spacing, smallest bar
        let s = choose_stirrup(&ar(), 0.0, 250.0);
        assert_eq!((s.db, s.s), (6.0, 250.0));
    }

    #[test]
    fn slab_bars() {
        // 600 mm²/m in a 120 mm slab: Ø8 c/75 is too close, Ø10 c/125 = 628
        let b = choose_slab_bars(&ar(), 600.0, 120.0).unwrap();
        assert_eq!((b.db, b.s), (10.0, 125.0));
        assert_eq!(b.label(), "Ø10 c/12.5");
        // light steel: Ø6 at the maximum spacing 2h = 240 -> 225 (25 mm steps), 25 db = 150 for Ø6 limits it
        let l = choose_slab_bars(&ar(), 100.0, 120.0).unwrap();
        assert_eq!((l.db, l.s), (6.0, 150.0));
        assert!(choose_slab_bars(&ar(), 0.0, 120.0).is_none());
        assert_eq!(slab_s_max(100.0, 8.0), 200.0);
        assert_eq!(slab_s_max(200.0, 16.0), 300.0);
        assert_eq!(fmt_cm(150.0), "15");
    }
}
