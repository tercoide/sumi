//! Bolted and welded joints under CIRSOC 301-2005 (the AISC LRFD 1999 family), clauses as printed in that code.
//! Units: N, mm, MPa.

use dims_i18n::{t as tl, tr};
use crate::code::CodeSet;
use crate::rebar::bar_area;

/// φ Rn of a bolt in shear (J3.6), per shear plane count.
pub fn bolt_shear(c: &CodeSet, grade: &str, d: f64, planes: u32, threads_in_plane: bool) -> Option<f64> {
    let g = c.bolt(grade)?;
    let fnv = if threads_in_plane { g.fnv_threads } else { g.fnv_clear };
    Some(c.phi_connection * fnv * bar_area(d) * planes as f64)
}

/// φ Rn of a bolt in tension (J3.6).
pub fn bolt_tension(c: &CodeSet, grade: &str, d: f64) -> Option<f64> {
    Some(c.phi_connection * c.bolt(grade)?.fnt * bar_area(d))
}

/// φ Rn in bearing at a hole (J3.10, deformation considered): the smaller of 2.4 d t Fu and 1.2 Lc t Fu. `lc` is the
/// clear distance from the hole's edge to the next hole or to the edge of the material.
pub fn bearing(c: &CodeSet, d: f64, t: f64, fu: f64, lc: f64) -> f64 {
    c.phi_connection * (2.4 * d * t * fu).min(1.2 * lc * t * fu)
}

/// φ Rn of a fillet weld per mm of length for leg `a` (J2.4), load at any angle taken as longitudinal (conservative).
pub fn fillet_per_mm(c: &CodeSet, a: f64) -> f64 {
    c.phi_weld * 0.6 * c.fexx * 0.707 * a
}

/// Smallest fillet leg (mm) by the thicker joined plate, Table J2.4.
pub fn fillet_min(t: f64) -> f64 {
    if t <= 6.0 {
        3.0
    } else if t <= 13.0 {
        5.0
    } else if t <= 19.0 {
        6.0
    } else {
        8.0
    }
}

/// Largest fillet leg along the edge of a plate `t` thick (J2.2b).
pub fn fillet_max(t: f64) -> f64 {
    if t < 6.0 {
        t
    } else {
        t - 2.0
    }
}

/// Demand on a shear tab (N, mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabInput {
    /// Factored end reaction of the beam.
    pub vu: f64,
    /// Factored axial force in the beam (absolute value), carried by the bolts and the weld.
    pub nu: f64,
    /// Web thickness and depth of the beam.
    pub t_web: f64,
    pub h_beam: f64,
    /// Eccentricity of the bolt line from the weld.
    pub e: f64,
}

/// Block shear, J.4.3: φ[0,6 Fy Agv + Fu Ant] when Fu Ant >= 0,6 Fu Anv, else φ[0,6 Fu Anv + Fy Agt].
pub fn block_shear(c: &CodeSet, agv: f64, anv: f64, agt: f64, ant: f64) -> f64 {
    let (fy, fu) = (c.plate_fy, c.plate_fu);
    c.phi_connection * if fu * ant >= 0.6 * fu * anv { 0.6 * fy * agv + fu * ant } else { 0.6 * fu * anv + fy * agt }
}

/// A single-plate (shear tab) connection: one vertical line of bolts, the plate welded to the support on both sides.
#[derive(Debug, Clone, PartialEq)]
pub struct ShearTab {
    pub grade: String,
    pub d: f64,
    pub n: u32,
    pub pitch: f64,
    pub edge: f64,
    pub plate_t: f64,
    pub plate_h: f64,
    pub plate_w: f64,
    pub e: f64,
    /// Demand on the most loaded bolt and its capacity (N).
    pub bolt_demand: f64,
    pub bolt_capacity: f64,
    pub weld_leg: f64,
    /// Every check as (name, demand / capacity); the connection holds when all are <= 1.
    pub checks: Vec<(String, f64)>,
    pub notes: Vec<String>,
}

impl ShearTab {
    pub fn governing(&self) -> (&str, f64) {
        self.checks.iter().fold(("", 0.0), |a, (n, r)| if *r > a.1 { (n.as_str(), *r) } else { a })
    }
}

/// Designs a shear tab: the fewest bolts, then the smallest bolt and plate that pass every check. The bolt line is
/// treated with the elastic method (conservative against the instant-centre method); the axial force goes on the
/// bolts as a shear parallel to the plate's width.
pub fn shear_tab(c: &CodeSet, inp: &TabInput, grade: &str) -> Result<ShearTab, String> {
    c.bolt(grade).ok_or_else(|| tr!("no bolt grade {}", grade))?;
    let phi = c.phi_connection;
    let mut best_ratio = f64::INFINITY;
    let mut worst_name = String::new();
    for n in 2..=8u32 {
        for &d in c.bolt_diameters.iter().filter(|&&d| (16.0..=24.0).contains(&d)) {
            let pitch = 3.0 * d;
            let edge = c.edge_distance(d).max(1.5 * d);
            let plate_h = pitch * (n - 1) as f64 + 2.0 * edge;
            if plate_h > 0.75 * inp.h_beam {
                continue; // the plate would not fit in the web's flat
            }
            let leh = edge.max(32.0);
            let plate_w = inp.e + leh;
            let nf = n as f64;
            let sum_y2: f64 = (0..n).map(|i| (i as f64 - (nf - 1.0) / 2.0) * pitch).map(|y| y * y).sum();
            let y_max = pitch * (nf - 1.0) / 2.0;
            let fy_dir = inp.vu / nf;
            let fx_dir = inp.nu / nf + inp.vu * inp.e * y_max / sum_y2;
            let demand = fx_dir.hypot(fy_dir);
            let shear = bolt_shear(c, grade, d, 1, true).unwrap();
            for &t in &[8.0f64, 10.0, 12.0, 16.0, 20.0] {
                let hole = c.hole(d);
                // bearing: the plate and the web, each with its own thickness
                let lc_end = edge - hole / 2.0;
                let lc_in = pitch - hole;
                let lc = lc_end.min(lc_in);
                let brg = bearing(c, d, t.min(inp.t_web), c.plate_fu, lc);
                let cap = shear.min(brg);
                let ag = plate_h * t;
                let anv = (plate_h - nf * hole) * t;
                let v_yield = 1.0 * 0.6 * c.plate_fy * ag;
                let v_rupt = phi * 0.6 * c.plate_fu * anv;
                let z = t * plate_h * plate_h / 4.0;
                let m_plate = 0.9 * c.plate_fy * z;
                let mu = inp.vu * inp.e;
                let interaction = (mu / m_plate).powi(2) + (inp.vu / v_yield).powi(2);
                let agv = (edge + (nf - 1.0) * pitch) * t;
                let anv_b = agv - (nf - 0.5) * hole * t;
                let ant = (leh - 0.5 * hole) * t;
                let agt = leh * t;
                let block = block_shear(c, agv, anv_b, agt, ant);
                // weld on both sides over the plate's height: shear, axial and the moment V e
                let mut leg = fillet_min(t).max(5.0);
                let weld_res = |_: f64| {
                    let f_v = inp.vu / (2.0 * plate_h);
                    let f_n = inp.nu / (2.0 * plate_h);
                    let f_m = inp.vu * inp.e / (plate_h * plate_h / 3.0); // two lines, Sx = l²/6 each
                    (f_v).hypot(f_n + f_m)
                };
                let res = weld_res(leg);
                while res > fillet_per_mm(c, leg) && leg < fillet_max(t) {
                    leg += 1.0;
                }
                let checks = vec![
                    (tl("bolts (shear, bearing)").to_string(), demand / cap),
                    (tl("plate shear yielding").to_string(), inp.vu / v_yield),
                    (tl("plate shear rupture").to_string(), inp.vu / v_rupt),
                    (tl("plate flexure + shear").to_string(), interaction),
                    (tl("plate block shear").to_string(), inp.vu / block),
                    (tl("fillet welds").to_string(), res / fillet_per_mm(c, leg)),
                ];
                let worst = checks.iter().map(|x| x.1).fold(0.0, f64::max);
                if worst < best_ratio {
                    best_ratio = worst;
                    worst_name = checks.iter().fold(("", 0.0), |a, (n, r)| if *r > a.1 { (n.as_str(), *r) } else { a }).0.to_string();
                }
                if worst <= 1.0 {
                    let mut notes = vec![];
                    if inp.nu > 0.0 {
                        notes.push(tl("the axial force is added to the bolt shear (conservative)").into());
                    }
                    return Ok(ShearTab { grade: grade.into(), d, n, pitch, edge, plate_t: t, plate_h, plate_w, e: inp.e, bolt_demand: demand, bolt_capacity: cap, weld_leg: leg, checks, notes });
                }
            }
        }
    }
    Err(tr!("no shear tab of up to 8 bolts M16..M24 holds this (best ratio {:.2}, {}): use a deeper beam, a double plate or an end plate", best_ratio, worst_name))
}

/// Base plate under a column in compression (AISC Design Guide 1 / J8 bearing); N, mm, MPa.
#[derive(Debug, Clone, PartialEq)]
pub struct BasePlate {
    /// Plate length (along the column depth), width and thickness.
    pub n: f64,
    pub b: f64,
    pub t: f64,
    /// φ Pp of the concrete in bearing and the demand.
    pub phi_pp: f64,
    pub pu: f64,
    /// Shear carried by friction φ μ Pu against the demand.
    pub friction: f64,
    pub vu: f64,
    pub notes: Vec<String>,
}

/// `pu` > 0 compression. `d`, `bf`: the column's depth and flange width. `fc`: the pedestal's f'c. `pedestal`: its
/// plan size (mm, square) or 0 to take the plate plus 100 mm each side.
pub fn base_plate(c: &CodeSet, pu: f64, vu: f64, d: f64, bf: f64, fc: f64, pedestal: f64) -> Result<BasePlate, String> {
    if pu <= 0.0 {
        return Err(tl("no compression on the base: uplift or zero axial force, the anchors have to be designed").into());
    }
    let mut n = ((d + 100.0) / 10.0).ceil() * 10.0;
    let mut b = ((bf + 100.0) / 10.0).ceil() * 10.0;
    for _ in 0..80 {
        let a1 = n * b;
        let a2 = if pedestal > 0.0 { pedestal * pedestal } else { (n + 200.0) * (b + 200.0) };
        let phi_pp = c.phi_concrete * 0.85 * fc * a1 * (a2 / a1).sqrt().min(2.0);
        if phi_pp >= pu {
            let m = (n - 0.95 * d) / 2.0;
            let nn = (b - 0.8 * bf) / 2.0;
            let l = m.max(nn);
            let t_req = l * (2.0 * pu / (0.9 * c.plate_fy * b * n)).sqrt();
            let t = [10.0, 12.0, 16.0, 20.0, 25.0, 32.0, 38.0, 50.0].into_iter().find(|&x| x >= t_req).ok_or(tl("the plate would be thicker than 50 mm"))?;
            let friction = 0.75 * 0.55 * pu;
            let mut notes = vec![];
            if vu > friction {
                notes.push(tl("the shear exceeds the friction: anchor bolts in shear or a shear key are needed").into());
            }
            notes.push(tl("anchor bolts: minimum two per side, sized for erection and any uplift or moment (not designed here)").into());
            return Ok(BasePlate { n, b, t, phi_pp, pu, friction, vu, notes });
        }
        n += 25.0;
        b += 25.0;
    }
    Err(tl("the pedestal's bearing cannot take this load with a plate up to 2 m: raise f'c or enlarge the pedestal").into())
}

/// Section data of a rolled I profile (mm), for the moment connections. The flange thickness is not in the tables:
/// it is solved from the area, A = 2 b tf + (h - 2 tf) tw, which ignores the root fillets (a little thick).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ISection {
    pub h: f64,
    pub b: f64,
    pub tw: f64,
    pub tf: f64,
}

impl ISection {
    /// The catalogue row (`data/flange-tables.csv`, from "CIRSOC tablas de perfiles" by Troglia: IPN, IPB = HEB, IPBI = HEA,
    /// IPBv = HEM, IPE) with the real flange and web thicknesses; names as the profile tables write them ("IPE 300").
    pub fn catalogue(name: &str) -> Option<ISection> {
        let key: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
        include_str!("../../../data/flange-tables.csv").lines().skip(1).find_map(|l| {
            let c: Vec<&str> = l.split(',').collect();
            if c.len() < 6 || format!("{}{}", c[0], c[1]) != key {
                return None;
            }
            let n = |i: usize| c[i].parse::<f64>().ok();
            Some(ISection { h: n(2)?, b: n(3)?, tf: n(4)?, tw: n(5)? })
        })
    }

    /// The catalogue row when the profile is in it, else solved from the table's values (see [`ISection::from_table`]).
    pub fn of_profile(name: &str, h_cm: f64, b_cm: f64, tw_cm: f64, area_cm2: f64) -> ISection {
        ISection::catalogue(name).unwrap_or_else(|| ISection::from_table(h_cm, b_cm, tw_cm, area_cm2))
    }

    /// From the catalogue's cm values: depth, flange width, web thickness and area (cm²).
    pub fn from_table(h_cm: f64, b_cm: f64, tw_cm: f64, area_cm2: f64) -> ISection {
        let (h, b, tw, a) = (h_cm * 10.0, b_cm * 10.0, tw_cm * 10.0, area_cm2 * 100.0);
        let tf = ((a - h * tw) / (2.0 * b - 2.0 * tw)).max(tw);
        ISection { h, b, tw, tf }
    }
}

/// The three extended end plate arrangements, in the order they are tried (AISC Design Guide 4 names).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plate {
    /// Four bolts, no stiffener (4E).
    Unstiffened4,
    /// Four bolts, a triangular stiffener on the tension flange's outside (4ES).
    Stiffened4,
    /// Eight bolts, stiffened (8ES): two more bolt rows on the tension side.
    Stiffened8,
}

impl Plate {
    pub fn label(&self) -> &'static str {
        match self {
            Plate::Unstiffened4 => "4E",
            Plate::Stiffened4 => "4ES",
            Plate::Stiffened8 => "8ES",
        }
    }
    fn tension_bolts(&self) -> u32 {
        if *self == Plate::Stiffened8 { 8 } else { 4 }
    }
}

/// Triangular stiffener welded between the beam flange and the end plate (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stiffener {
    pub t: f64,
    /// Height along the plate, length along the flange.
    pub h: f64,
    pub l: f64,
}

/// What the support column needs where its checks fail.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ColumnFix {
    /// Continuity plates at the beam's flange levels: thickness and width of each (mm); both flanges.
    pub continuity: Option<(f64, f64)>,
    /// Web doubler: thickness to add (mm), glued as plug-welded plate(s) on the web.
    pub doubler: Option<f64>,
}

/// Extended end plate bolted to a column flange: the beam's tension flange goes to the tension bolt rows, the
/// shear to the bolts at the compression flange.
#[derive(Debug, Clone, PartialEq)]
pub struct EndPlate {
    pub kind: Plate,
    pub grade: String,
    pub d: f64,
    pub plate_t: f64,
    pub plate_w: f64,
    pub plate_h: f64,
    pub gauge: f64,
    /// Outer bolt line from the flange's face, and the extra row pitch of the 8-bolt plate (mm).
    pub pf: f64,
    pub pitch: f64,
    pub stiffener: Option<Stiffener>,
    pub shear_bolts: u32,
    /// Flange force Mu / (h - tf) (N).
    pub ff: f64,
    /// Flange weld: fillet leg both sides, or `None` when a full-penetration weld is needed.
    pub flange_weld: Option<f64>,
    pub web_weld: f64,
    pub checks: Vec<(String, f64)>,
    /// The support column's checks as they stand without stiffening (flange bending, web yielding, crippling, panel
    /// zone); over 1 means the column needs `column_fix`.
    pub column_checks: Vec<(String, f64)>,
    pub column_fix: Option<ColumnFix>,
    pub notes: Vec<String>,
}

impl EndPlate {
    pub fn governing(&self) -> (&str, f64) {
        self.checks.iter().fold(("", 0.0), |a, (n, r)| if *r > a.1 { (n.as_str(), *r) } else { a })
    }

    pub fn kind_tension(&self) -> u32 {
        self.kind.tension_bolts()
    }

    pub fn bolts(&self) -> u32 {
        self.kind.tension_bolts() + self.shear_bolts
    }
}

/// Continuity plates and web doubler for a column that fails a check under a flange force `ff` from a beam whose
/// flange is `tf_b` thick. `checks`: the four column ratios (flange bending, web yielding, crippling, panel).
fn column_fix(c: &CodeSet, ff: f64, tf_b: f64, col: &ISection, checks: &[(String, f64)]) -> Result<ColumnFix, String> {
    let mut fix = ColumnFix::default();
    if checks[..3].iter().any(|x| x.1 > 1.0) {
        // continuity plates: thickness at least half the beam flange's, width to the flange tips
        let w = (col.b - col.tw) / 2.0;
        let t = ((tf_b / 2.0).max(8.0) / 2.0).ceil() * 2.0;
        // the plates carry what the column's own checks cannot: Ff - the smallest local capacity
        let r_min = checks[..3].iter().map(|x| ff / x.1).fold(f64::INFINITY, f64::min);
        let need = (ff - r_min).max(0.0);
        let area = 2.0 * w * t; // a pair at the level
        if 0.9 * c.plate_fy * area < need {
            return Err(tr!("continuity plates {:.0} x {:.0} do not carry {:.0} kN: a heavier column is needed", t, w, need / 1e3));
        }
        fix.continuity = Some((t, w));
    }
    let panel = checks[3].1;
    if panel > 1.0 {
        // 0.9 * 0.6 Fy dc (tw + td) >= Ff
        let t_total = ff / (0.9 * 0.6 * c.plate_fy * col.h);
        fix.doubler = Some(((t_total - col.tw).max(4.0) / 2.0).ceil() * 2.0);
    }
    Ok(fix)
}

/// Designs an extended end plate for `mu` (N·mm) and `vu` (N) on `beam`, against `column` (None: the support is not
/// an I profile and the column checks are left out). Tries 4E, 4ES and 8ES in turn, with the smallest bolt and plate
/// that pass.
///
/// Model: the flange force goes to the tension rows with a 20 % reduction of the bolts for prying; each row's plate
/// is a T-stub (mode 1, φ b t² Fy / m), and where a stiffener is present the outer row is taken as twice as strong
/// (the plate is held at both the flange and the stiffener). Simplified: compare with the code's yield-line method.
pub fn end_plate(c: &CodeSet, mu: f64, vu: f64, beam: &ISection, column: Option<&ISection>, grade: &str) -> Result<EndPlate, String> {
    c.bolt(grade).ok_or_else(|| tr!("no bolt grade {}", grade))?;
    let ff = mu / (beam.h - beam.tf);
    let mut best = (f64::INFINITY, String::new());
    for kind in [Plate::Unstiffened4, Plate::Stiffened4, Plate::Stiffened8] {
        let stiff = kind != Plate::Unstiffened4;
        for &d in c.bolt_diameters.iter().filter(|&&d| (20.0..=30.0).contains(&d)) {
            let edge = c.edge_distance(d).max(1.5 * d);
            let gauge = if beam.b >= 160.0 { 100.0 } else { 90.0 };
            let plate_w = ((beam.b + 20.0).max(gauge + 2.0 * edge) / 10.0).ceil() * 10.0;
            let pf = (1.5 * d).max(35.0);
            let pitch = 3.0 * d;
            // the 8-bolt plate has a second row outside the first and a second inside
            let extra = if kind == Plate::Stiffened8 { pitch } else { 0.0 };
            let plate_h = beam.h + 2.0 * (pf + edge) + 2.0 * extra;
            let nb = kind.tension_bolts() as f64;
            let rows = nb / 2.0;
            let tb = bolt_tension(c, grade, d).unwrap() * 0.8;
            let rv = bolt_shear(c, grade, d, 1, true).unwrap();
            let rb = bearing(c, d, 20.0, c.plate_fu, edge - c.hole(d) / 2.0);
            let cap_v = rv.min(rb);
            let shear_bolts = if vu <= 2.0 * cap_v { 2 } else if vu <= 4.0 * cap_v { 4 } else { 0 };
            if shear_bolts == 0 {
                continue;
            }
            for &t in &[16.0f64, 20.0, 25.0, 32.0, 38.0] {
                let m = pf - 0.8 * 8.0;
                let row_cap = |outer: bool| 0.9 * plate_w * t * t * c.plate_fy / m * if stiff && outer { 2.0 } else { 1.0 };
                // each row takes Ff / rows; the outer row is the weakest where the plate is unstiffened
                let row_force = ff / rows;
                let plate_ratio = (row_force / 2.0 / row_cap(true)).max(row_force / 2.0 / row_cap(false));
                let weld_leg_needed = {
                    let l = 2.0 * beam.b + 2.0 * (beam.b - beam.tw);
                    ff / l / (c.phi_weld * 0.6 * c.fexx * 0.707)
                };
                let flange_weld = if weld_leg_needed <= (beam.tf - 2.0).max(5.0) { Some(weld_leg_needed.ceil().max(fillet_min(beam.tf.max(t)))) } else { None };
                let web_len = beam.h - 2.0 * beam.tf;
                let web_leg = (vu / (2.0 * web_len) / (c.phi_weld * 0.6 * c.fexx * 0.707)).ceil().max(fillet_min(beam.tw.max(t)));
                let checks = vec![
                    (tr!("bolts in tension ({}, with prying)", kind.tension_bolts()), ff / (nb * tb)),
                    (tl("end plate bending (T-stub)").to_string(), plate_ratio),
                    (tl("bolts in shear / bearing").to_string(), vu / (shear_bolts as f64 * cap_v)),
                ];
                let worst = checks.iter().map(|x| x.1).fold(0.0, f64::max);
                if worst < best.0 {
                    best = (worst, checks.iter().fold(("", 0.0), |a, (n, r)| if *r > a.1 { (n.as_str(), *r) } else { a }).0.to_string());
                }
                if worst > 1.0 {
                    continue;
                }
                let mut notes = vec![];
                if flange_weld.is_none() {
                    notes.push(tl("the tension flange needs a full-penetration weld").into());
                }
                let stiffener = stiff.then(|| {
                    let h = pf + edge;
                    Stiffener { t: beam.tw.max(8.0).ceil(), h, l: h / (30f64).to_radians().tan() }
                });
                let (mut column_checks, mut fix) = (vec![], None);
                if let Some(col) = column {
                    let k = col.tf + 20.0;
                    let n_len = beam.tf + 2.0 * flange_weld.unwrap_or(beam.tf);
                    let flange_bend = 0.9 * 6.25 * col.tf * col.tf * c.plate_fy;
                    let web_yield = 1.0 * (5.0 * k + n_len) * c.plate_fy * col.tw;
                    let panel = 0.9 * 0.6 * c.plate_fy * col.h * col.tw;
                    let crippling = 0.75 * 0.80 * col.tw * col.tw * (1.0 + 3.0 * (n_len / col.h) * (col.tw / col.tf).powf(1.5)) * (200_000.0 * c.plate_fy * col.tf / col.tw).sqrt();
                    column_checks = vec![
                        (tl("column flange local bending").to_string(), ff / flange_bend),
                        (tl("column web local yielding").to_string(), ff / web_yield),
                        (tl("column web crippling (compression flange)").to_string(), ff / crippling),
                        (tl("column panel zone shear").to_string(), ff / panel),
                    ];
                    if column_checks.iter().any(|x| x.1 > 1.0) {
                        match column_fix(c, ff, beam.tf, col, &column_checks) {
                            Ok(f) => fix = Some(f),
                            Err(e) => notes.push(e),
                        }
                    }
                } else {
                    notes.push(tl("the support is not a rolled I profile: the column's flange and web were not checked").into());
                }
                notes.push(tl("prying is a 20 % reduction of the bolts and the plate a T-stub (stiffened outer row twice as strong): check against the code's end-plate method").into());
                return Ok(EndPlate { kind, grade: grade.into(), d, plate_t: t, plate_w, plate_h, gauge, pf, pitch, stiffener, shear_bolts, ff, flange_weld, web_weld: web_leg, checks, column_checks, column_fix: fix, notes });
            }
        }
    }
    Err(tr!("no extended end plate up to 8 bolts holds this (best ratio {:.2}, {}): use a deeper beam or flange-plate connection", best.0, best.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ar() -> CodeSet {
        CodeSet::argentina()
    }

    #[test]
    fn bolt_values() {
        // M20 A325-N (Tabla J.3.2, Fv 330): 0.75 * 330 * 314.16 = 77.76 kN
        assert!((bolt_shear(&ar(), "A325", 20.0, 1, true).unwrap() - 77_754.0).abs() < 100.0);
        // M20 A325 tension: 0.75 * 620 * 314.16 = 146.1 kN
        assert!((bolt_tension(&ar(), "A325", 20.0).unwrap() - 146_086.0).abs() < 100.0);
        assert!(bolt_shear(&ar(), "A999", 20.0, 1, true).is_none());
    }

    #[test]
    fn block_shear_branches() {
        let c = ar();
        // tension-dominated (Fu Ant >= 0,6 Fu Anv): 0,6 Fy Agv + Fu Ant
        let a = block_shear(&c, 3000.0, 2000.0, 500.0, 1500.0);
        assert!((a - 0.75 * (0.6 * 235.0 * 3000.0 + 370.0 * 1500.0)).abs() < 1e-6);
        // shear-dominated: 0,6 Fu Anv + Fy Agt
        let b = block_shear(&c, 3000.0, 2800.0, 500.0, 200.0);
        assert!((b - 0.75 * (0.6 * 370.0 * 2800.0 + 235.0 * 500.0)).abs() < 1e-6);
    }

    #[test]
    fn bearing_and_weld() {
        // d 20, t 10, Fu 370, Lc large: 0.75 * 2.4 * 20 * 10 * 370 = 133.2 kN
        assert!((bearing(&ar(), 20.0, 10.0, 370.0, 100.0) - 133_200.0).abs() < 1.0);
        // tear-out governs for a short Lc
        assert!(bearing(&ar(), 20.0, 10.0, 370.0, 20.0) < 133_200.0);
        // leg 6: 0.60 * 0.6 * 480 * 0.707 * 6 = 733.0 N/mm (Tabla J.2.5 prints φ = 0,60)
        assert!((fillet_per_mm(&ar(), 6.0) - 733.0).abs() < 0.1);
        assert_eq!((fillet_min(10.0), fillet_max(10.0), fillet_max(5.0)), (5.0, 8.0, 5.0));
    }

    fn inp(vu: f64, t_web: f64) -> TabInput {
        TabInput { vu, nu: 0.0, t_web, h_beam: 400.0, e: 50.0 }
    }

    #[test]
    fn shear_tab_grows_with_the_load() {
        let a = shear_tab(&ar(), &inp(60_000.0, 7.0), "A325").unwrap();
        let b = shear_tab(&ar(), &inp(200_000.0, 7.0), "A325").unwrap();
        assert!(a.governing().1 <= 1.0 && b.governing().1 <= 1.0);
        assert!(b.n > a.n || b.d > a.d || b.plate_t > a.plate_t);
        assert!(shear_tab(&ar(), &inp(5_000_000.0, 8.0), "A325").is_err());
        assert!(shear_tab(&ar(), &inp(60_000.0, 7.0), "zz").is_err());
        // a shallow beam cannot take a long plate
        let shallow = TabInput { h_beam: 100.0, ..inp(200_000.0, 7.0) };
        assert!(shear_tab(&ar(), &shallow, "A325").is_err());
        // axial force makes it bigger or equal
        let ax = shear_tab(&ar(), &TabInput { nu: 100_000.0, ..inp(60_000.0, 7.0) }, "A325").unwrap();
        assert!(ax.n >= a.n);
    }

    #[test]
    fn base_plate_bearing() {
        // HEA200 (d 190, bf 200), Pu 500 kN, f'c 21: needs a plate, thickness in the list
        let p = base_plate(&ar(), 500_000.0, 20_000.0, 190.0, 200.0, 21.0, 0.0).unwrap();
        assert!(p.phi_pp >= 500_000.0 && p.t >= 10.0 && p.n >= 290.0);
        assert!(p.notes.iter().all(|n| !n.contains("friction")));
        let q = base_plate(&ar(), 500_000.0, 300_000.0, 190.0, 200.0, 21.0, 0.0).unwrap();
        assert!(q.notes.iter().any(|n| n.contains("friction")));
        assert!(base_plate(&ar(), -1.0, 0.0, 190.0, 200.0, 21.0, 0.0).is_err());
        // more load, bigger plate
        let big = base_plate(&ar(), 2_000_000.0, 0.0, 190.0, 200.0, 21.0, 0.0).unwrap();
        assert!(big.n * big.b > p.n * p.b);
    }

    fn ipe300() -> ISection {
        ISection::from_table(30.0, 15.0, 0.71, 53.8)
    }

    #[test]
    fn flange_thickness_from_area() {
        // IPE 300: tf is 10.7 mm in the catalogue; the area formula gives a little more (root fillets)
        let s = ipe300();
        assert!((10.0..13.5).contains(&s.tf), "{}", s.tf);
        let cat = ISection::catalogue("IPE 300").unwrap();
        assert_eq!((cat.h, cat.b, cat.tf, cat.tw), (300.0, 150.0, 10.7, 7.1));
        assert_eq!(ISection::catalogue("hea200").unwrap().tf, 10.0);
        assert!(ISection::catalogue("W14X30").is_none());
    }

    #[test]
    fn end_plate_grows_with_the_moment() {
        let col = ISection::from_table(19.0, 20.0, 0.65, 53.8);
        let a = end_plate(&ar(), 40.0e6, 60_000.0, &ipe300(), Some(&col), "A325").unwrap();
        let b = end_plate(&ar(), 170.0e6, 60_000.0, &ipe300(), Some(&col), "A325").unwrap();
        assert_eq!(a.kind, Plate::Unstiffened4);
        assert!(a.governing().1 <= 1.0 && b.governing().1 <= 1.0);
        assert!(b.kind != Plate::Unstiffened4 || b.d > a.d || b.plate_t > a.plate_t);
        assert!((a.ff - 40.0e6 / (300.0 - ipe300().tf)).abs() < 1.0);
        assert_eq!(a.column_checks.len(), 4);
        assert!(end_plate(&ar(), 40.0e6, 60_000.0, &ipe300(), None, "A325").unwrap().column_checks.is_empty());
        assert!(end_plate(&ar(), 2000.0e6, 60_000.0, &ipe300(), None, "A325").is_err());
    }

    #[test]
    fn stiffened_plates_take_more() {
        // Ff ~ 1.2 MN: four M30 A325 (with prying) give 1.05 MN, so eight bolts with a stiffener
        let big = end_plate(&ar(), 340.0e6, 60_000.0, &ipe300(), None, "A325").unwrap();
        assert_eq!(big.kind, Plate::Stiffened8);
        let st = big.stiffener.unwrap();
        assert!(st.t >= ipe300().tw && st.l > st.h);
        assert!(big.governing().1 <= 1.0);
        assert_eq!(big.bolts(), 8 + big.shear_bolts);
        assert!(big.plate_h > ipe300().h + 2.0 * (big.pf + 30.0));
    }

    #[test]
    fn light_column_gets_plates_and_doubler() {
        let col = ISection::from_table(19.0, 20.0, 0.65, 53.8); // HEA 200
        let e = end_plate(&ar(), 53.6e6, 94_000.0, &ipe300(), Some(&col), "A325").unwrap();
        let fix = e.column_fix.expect("the column fails two checks");
        let (t, w) = fix.continuity.expect("flange bending fails");
        assert!(t >= ipe300().tf / 2.0 && w > 80.0);
        assert!(fix.doubler.is_some_and(|d| d >= 4.0));
        // a heavy column needs nothing
        let heavy = ISection { h: 400.0, b: 300.0, tw: 20.0, tf: 35.0 };
        assert!(end_plate(&ar(), 53.6e6, 94_000.0, &ipe300(), Some(&heavy), "A325").unwrap().column_fix.is_none());
    }
}
