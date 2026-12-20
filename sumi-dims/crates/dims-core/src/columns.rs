//! Reinforced concrete columns (CIRSOC 201-2005): from the solver's end forces of every rectangular concrete column
//! to longitudinal bars and ties.
//!
//! * Demand: every ultimate combination, axial load (compression positive) and the moments of both axes.
//! * Slenderness, 10.12 (braced frame, k = 1): ignored if k lu / r <= 34 - 12 M1/M2 (10-7), else moments magnified by
//!   δns (10-9, 10-10, 10-12), with the minimum moment of 10-14.
//! * Strength, 10.2 and 9.3.2: [`Surface`] of the section; φ Pn,max of 10-2 caps the axial load.
//! * Bars, 10.9 and 7.6.3: 1 % to 8 % of Ag, at least 4 bars, clear spacing >= max(1,5 db, 40 mm).
//! * Ties, 7.10.5 and 11.3.1.2: diameter by Tabla 7.10.5.1; spacing <= 12 db, 48 dbe, the least side, and the shear.
//!
//! The analysis of sumi-struct3d is first order: a frame that sways needs its second-order effects (10.13) from
//! elsewhere; the notes say so.

use dims_i18n::{t as tl, tr};
use crate::bridge::{levels, storey_of, unit_factors};
use crate::code::CodeSet;
use crate::rebar::{bar_area, dev_tension, lap_compression, lap_tension, up50, Position};
use crate::section::{Bar, Section, Surface};
use e3d_core::{MaterialLibrary, Model};
use e3d_design::ComboKind;
use e3d_solver::Options;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Options3 {
    /// f'c when the material name does not say it (MPa).
    pub fc_default: f64,
    /// βd of (10-12): sustained axial load over the total.
    pub beta_d: f64,
    /// φ for compression-controlled sections: 0,65 with ties.
    pub phi_c: f64,
}

impl Default for Options3 {
    fn default() -> Self {
        Options3 { fc_default: 21.0, beta_d: 0.6, phi_c: 0.65 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ties {
    pub db: f64,
    pub s: f64,
    /// Cross-ties (single legs with a 135° hook) parallel to y and to z.
    pub cross_y: usize,
    pub cross_z: usize,
}

#[derive(Debug, Clone)]
pub struct ColumnDetail {
    /// Internal forces along the column for every case, in N and mm.
    pub diagram: e3d_design::Diagram,
    /// Storey: the floor the column reaches from below (index in [`crate::bridge::levels`]).
    pub storey: Option<usize>,
    pub bar: String,
    pub nodes: (String, String),
    /// Section: depth along local y, width along local z (mm).
    pub dy: f64,
    pub dz: f64,
    pub fc: f64,
    /// Unsupported length (mm).
    pub lu: f64,
    /// Bars: diameter, count along y (rows) and along z (columns) of the grid on the perimeter, total area.
    pub db: f64,
    pub ny: usize,
    pub nz: usize,
    pub bars: Vec<(f64, f64)>,
    pub ast: f64,
    pub rho: f64,
    pub ties: Ties,
    /// Largest Pu (N) and the largest magnified moments (N·mm) of the combinations.
    pub pu: f64,
    pub mz: f64,
    pub my: f64,
    /// Demand over capacity of the governing combination (<= 1 when the column works).
    pub ratio: f64,
    pub combo: String,
    /// δns per axis of the governing combination (1 when slenderness is ignored).
    pub delta_z: f64,
    pub delta_y: f64,
    pub slender: bool,
    pub lap_compression: f64,
    pub lap_tension: f64,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Columns {
    pub columns: Vec<ColumnDetail>,
    pub notes: Vec<String>,
}

/// Magnified design moment about one axis (10.12): `h` is the section's dimension in the bending direction.
/// Returns (Mc, δns, slender).
pub fn magnify(c: &CodeSet, fc: f64, ig: f64, h: f64, lu: f64, pu: f64, m: (f64, f64), beta_d: f64) -> (f64, f64, bool) {
    let _ = c;
    // M2: the larger end moment (absolute value); M1/M2 positive in single curvature
    let (m2, ratio) = if m.0.abs() > m.1.abs() { (m.0.abs(), m.1 / m.0) } else if m.1 != 0.0 { (m.1.abs(), m.0 / m.1) } else { (0.0, 0.0) };
    let m2min = pu.max(0.0) * (15.0 + 0.03 * h);
    let r = 0.3 * h;
    let limit = (34.0 - 12.0 * ratio).min(40.0);
    if lu / r <= limit {
        return (m2.max(m2min), 1.0, false);
    }
    let cm = if m2min > m2 { 1.0 } else { (0.6 + 0.4 * ratio).max(0.4) };
    let ec = 4700.0 * fc.sqrt();
    let ei = 0.4 * ec * ig / (1.0 + beta_d);
    let pc = std::f64::consts::PI.powi(2) * ei / (lu * lu);
    let den = 1.0 - pu.max(0.0) / (0.75 * pc);
    let delta = if den <= 0.0 { f64::INFINITY } else { (cm / den).max(1.0) };
    (m2.max(m2min) * delta, delta, true)
}

/// Layout of the perimeter bars: a grid of `ny` x `nz` positions, bars on its border.
pub fn layout(dy: f64, dz: f64, off: f64, ny: usize, nz: usize) -> Vec<(f64, f64)> {
    let (ay, az) = (dy / 2.0 - off, dz / 2.0 - off);
    let pos = |n: usize, a: f64, i: usize| if n == 1 { 0.0 } else { -a + 2.0 * a * i as f64 / (n - 1) as f64 };
    let mut v = Vec::new();
    for i in 0..ny {
        for j in 0..nz {
            if i == 0 || j == 0 || i == ny - 1 || j == nz - 1 {
                v.push((pos(ny, ay, i), pos(nz, az, j)));
            }
        }
    }
    v
}

fn tie_diameter(c: &CodeSet, db: f64) -> f64 {
    let want = if db <= 16.0 { 6.0 } else if db <= 25.0 { 8.0 } else if db <= 32.0 { 10.0 } else { 12.0 }; // Tabla 7.10.5.1
    c.stirrup_diameters.iter().copied().find(|&d| d >= want).unwrap_or(want)
}

/// Cross-ties needed so that every bar is supported, or within 15 dbe of one that is (7.10.5.3): corners are
/// supported by the tie's corner; on every face the alternate bars are supported by cross-ties.
fn cross_ties(ny: usize, nz: usize) -> (usize, usize) {
    // a face of n bars has interior bars 1..n-2; the bars 2, 4, ... are supported (the first one after a corner is
    // not: it is next to the corner bar); one cross-tie supports two opposite bars
    let interior = |n: usize| (2..n.saturating_sub(1)).step_by(2).count();
    // (parallel to y, parallel to z): a tie parallel to y joins the bars of the two faces perpendicular to y, which are
    // the `nz` positions along z
    (interior(nz), interior(ny))
}

/// Chooses bars and ties for one column's demand.
pub fn choose(c: &CodeSet, dy: f64, dz: f64, fc: f64, lu: f64, demand: &[(String, f64, (f64, f64), (f64, f64), f64, f64)], o: &Options3) -> Result<ColumnDetail, String> {
    let ag = dy * dz;
    let (iz, iy) = (dz * dy.powi(3) / 12.0, dy * dz.powi(3) / 12.0);
    // magnified demand per combination
    struct M {
        name: String,
        pu: f64,
        mz: f64,
        my: f64,
        dz_: f64,
        dy_: f64,
        slender: bool,
        vy: f64,
        vz: f64,
    }
    let ms: Vec<M> = demand
        .iter()
        .map(|(name, pu, mz, my, vy, vz)| {
            let (mzc, dzn, s1) = magnify(c, fc, iz, dy, lu, *pu, *mz, o.beta_d);
            let (myc, dyn_, s2) = magnify(c, fc, iy, dz, lu, *pu, *my, o.beta_d);
            M { name: name.clone(), pu: *pu, mz: mzc, my: myc, dz_: dzn, dy_: dyn_, slender: s1 || s2, vy: *vy, vz: *vz }
        })
        .collect();
    let mut notes = Vec::new();
    if lu / (0.3 * dy.min(dz)) > 100.0 {
        notes.push(tl("k lu / r > 100: 10.11.5 asks for a second-order analysis; the amplified-moment method is not valid").into());
    }
    if ms.iter().any(|m| m.dz_.is_infinite() || m.dy_.is_infinite()) {
        notes.push(tl("Pu reaches 0,75 Pc: the column is unstable at that load, enlarge the section").into());
    }
    let dbe_for = |db: f64| tie_diameter(c, db);
    // candidate layouts, smallest steel first
    let mut cands: Vec<(f64, f64, usize, usize)> = Vec::new();
    for &db in c.bar_diameters.iter().filter(|&&d| d >= c.beam_bar_min && d <= 32.0) {
        let off = (c.cover_beam + dbe_for(db) + db / 2.0).max(db + db / 2.0);
        let clear_min = (1.5 * db).max(40.0);
        let fit = |d: f64| -> usize {
            // most bars on a face: (d - 2 off - db) / clear_min ... centres spaced >= db + clear_min
            (((d - 2.0 * off) / (db + clear_min)).floor() as usize + 1).max(2)
        };
        for ny in 2..=fit(dy) {
            for nz in 2..=fit(dz) {
                let n = 2 * (ny + nz) - 4;
                let ast = n as f64 * bar_area(db);
                if ast >= 0.01 * ag && ast <= 0.08 * ag {
                    cands.push((ast, db, ny, nz));
                }
            }
        }
    }
    cands.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then((a.2 + a.3).cmp(&(b.2 + b.3))).then(b.1.partial_cmp(&a.1).unwrap()));
    if cands.is_empty() {
        return Err(tl("the section is too small for 1 % of steel in bars of 12 to 32 mm within the clear spacing").into());
    }
    let mut pick = None;
    let mut worst_last = f64::INFINITY;
    let mut tried = 0usize;
    for &(ast, db, ny, nz) in &cands {
        // skip layouts that cannot even carry the largest axial load: no need to build the surface
        let pu_max = ms.iter().map(|m| m.pu).fold(0.0, f64::max);
        let off = (c.cover_beam + dbe_for(db) + db / 2.0).max(db + db / 2.0);
        let bars: Vec<Bar> = layout(dy, dz, off, ny, nz).into_iter().map(|(y, z)| Bar { y, z, area: bar_area(db) }).collect();
        let s = Section { dy, dz, fc, fy: c.fy, bars, phi_c: o.phi_c };
        if pu_max > s.phi_pn_max() {
            continue;
        }
        tried += 1;
        let sf = Surface::new(&s);
        let (mut worst, mut gov) = (0.0f64, 0usize);
        for (i, m) in ms.iter().enumerate() {
            let r = sf.ratio(m.pu, m.mz, m.my);
            if r > worst {
                worst = r;
                gov = i;
            }
        }
        worst_last = worst;
        if worst <= 1.0 {
            pick = Some((ast, db, ny, nz, s, worst, gov));
            break;
        }
    }
    let _ = tried;
    let Some((ast, db, ny, nz, s, worst, gov)) = pick else {
        return Err(tr!("no layout up to 8 % of steel carries the demand (best ratio {:.2}): enlarge the section", worst_last));
    };
    let g = &ms[gov];
    // ties
    let dbe = dbe_for(db);
    let (cy, cz) = cross_ties(ny, nz);
    let d_eff_y = dy - (c.cover_beam + dbe + db / 2.0);
    let d_eff_z = dz - (c.cover_beam + dbe + db / 2.0);
    let ab = bar_area(dbe);
    let fyt = c.fy;
    let mut s_shear = f64::INFINITY;
    let mut shear_note = None;
    for m in &ms {
        let nu_ag = m.pu / ag; // MPa, compression positive
        // force along y: the web is the width dz, effective depth along y; legs parallel to y: 2 + cross_y
        for (v, bw, d, legs) in [(m.vy, dz, d_eff_y, 2 + cy), (m.vz, dy, d_eff_z, 2 + cz)] {
            let vc = ((1.0 + nu_ag / 14.0) * fc.sqrt() / 6.0 * bw * d).max(0.0);
            let vs = v / 0.75 - vc;
            if vs > 0.0 {
                s_shear = s_shear.min(legs as f64 * ab * fyt * d / vs);
            }
            if v > 0.75 * vc + 1.0 && vs > 0.66 * fc.sqrt() * bw * d {
                shear_note = Some(tl("shear exceeds Vs,max (11.5.7.9): enlarge the section"));
            }
        }
    }
    if let Some(n) = shear_note {
        notes.push(n.into());
    }
    let s_max = (12.0 * db).min(48.0 * dbe).min(dy.min(dz));
    let s_tie = ((s_max.min(s_shear) / 25.0).floor() * 25.0).max(50.0);
    let lap_t = lap_tension(dev_tension(c, fc, db, Position::Other, true), true);
    Ok(ColumnDetail { diagram: Default::default(),
        storey: None,
        bar: String::new(),
        nodes: (String::new(), String::new()),
        dy,
        dz,
        fc,
        lu,
        db,
        ny,
        nz,
        bars: s.bars.iter().map(|b| (b.y, b.z)).collect(),
        ast,
        rho: ast / ag,
        ties: Ties { db: dbe, s: s_tie, cross_y: cy, cross_z: cz },
        pu: ms.iter().map(|m| m.pu).fold(f64::MIN, f64::max),
        mz: ms.iter().map(|m| m.mz).fold(0.0, f64::max),
        my: ms.iter().map(|m| m.my).fold(0.0, f64::max),
        ratio: worst,
        combo: g.name.clone(),
        delta_z: g.dz_,
        delta_y: g.dy_,
        slender: ms.iter().any(|m| m.slender),
        lap_compression: up50(lap_compression(c, fc, db)),
        lap_tension: up50(lap_t),
        notes,
    })
}

fn is_column(m: &Model, bar: usize) -> bool {
    let b = &m.bars[bar];
    let (Some(i), Some(f)) = (m.node(&b.ni), m.node(&b.nf)) else { return false };
    let (dx, dy, dz) = (f.x - i.x, f.y - i.y, f.z - i.z);
    dy.abs() > 0.7 * (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Every rectangular concrete column of the model.
pub fn design(m: &Model, lib: &MaterialLibrary, c: &CodeSet, o: &Options3) -> Result<Columns, String> {
    design_with(m, &e3d_design::solve(m, lib, &Options::default())?, c, o)
}

/// Like [`design`], on cases that are already solved.
pub fn design_with(m: &Model, sv: &e3d_design::Solved, c: &CodeSet, o: &Options3) -> Result<Columns, String> {
    let ult: Vec<_> = sv.combos.iter().filter(|c| c.kind == ComboKind::Ultimate).collect();
    let res: Vec<&e3d_solver::StateResult> = ult.iter().map(|c| &sv.results[&c.id]).collect();
    let steps = res.first().and_then(|r| r.sections.first()).map_or(0, |s| s[5].len().saturating_sub(1));
    let (mm, n) = unit_factors(m);
    let levels = levels(m);
    let mut out = Columns::default();
    out.notes.push(tl("first-order analysis, braced frame (10.12, k = 1): in a frame that sways, add the second-order sway moments (10.13) to M2").into());
    for (bi, bar) in m.bars.iter().enumerate() {
        if !is_column(m, bi) {
            continue;
        }
        if !e3d_design::is_concrete(&bar.material) {
            out.notes.push(tr!("{}: not dimensioned, material '{}' is not recognised as concrete", bar.handle, bar.material));
            continue;
        }
        let Some(sec) = bar.section.and_then(|s| m.sections.get(s)) else {
            out.notes.push(tr!("{}: not dimensioned, the bar has no section", bar.handle));
            continue;
        };
        if (sec.kind != "G-Rectangular" && (sec.area - sec.a * sec.b).abs() > 1e-6 * sec.area.max(1e-12)) || sec.a <= 0.0 || sec.b <= 0.0 {
            out.notes.push(tr!("{}: not dimensioned, only rectangular concrete columns are designed (section {})", bar.handle, sec.name));
            continue;
        }
        let (Some(ni), Some(nf)) = (m.node(&bar.ni), m.node(&bar.nf)) else {
            out.notes.push(tr!("{}: not dimensioned, an end node of the bar is missing", bar.handle));
            continue;
        };
        let l = ((nf.x - ni.x).powi(2) + (nf.y - ni.y).powi(2) + (nf.z - ni.z).powi(2)).sqrt() * mm;
        let fc = e3d_design::fc_of(&bar.material).unwrap_or(o.fc_default);
        let (dy, dz) = (sec.b * mm, sec.a * mm);
        // internal moments at the ends of the diagram of each state (sign continuous along the bar)
        let mut demand = Vec::new();
        for (cmb, r) in ult.iter().zip(res.iter().copied()) {
            let ef = &r.end_forces[bi];
            // axial: compression positive. The solver's N is tension positive on the internal-force convention of the
            // diagram: read it from the diagram and flip.
            let s = &r.sections[bi];
            let at = |k: usize| (s[k].first().copied().unwrap_or(0.0), s[k].last().copied().unwrap_or(0.0));
            let (n0, n1) = at(0);
            let pu = -(n0 + n1) / 2.0 * n;
            let (my0, my1) = at(4);
            let (mz0, mz1) = at(5);
            let k = n * mm;
            let vy = ef.ni[1].abs().max(ef.nf[1].abs()) * n;
            let vz = ef.ni[2].abs().max(ef.nf[2].abs()) * n;
            demand.push((cmb.name.clone(), pu, (mz0 * k, mz1 * k), (my0 * k, my1 * k), vy, vz));
        }
        match choose(c, dy, dz, fc, l, &demand, o) {
            Ok(mut d) => {
                d.bar = bar.handle.clone();
                d.storey = storey_of(&levels, ni.y.max(nf.y));
                d.nodes = (bar.ni.clone(), bar.nf.clone());
                d.diagram = crate::bridge::scale_diagram(&e3d_design::diagram(&sv.prepared, &sv.cases, &sv.results, &[(bi, false)], steps), mm, n);
                out.columns.push(d);
            }
            Err(e) => out.notes.push(tr!("{}: {}", bar.handle, e)),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ar() -> CodeSet {
        CodeSet::argentina()
    }

    #[test]
    fn slenderness_ignored_when_short() {
        // 300 mm column, 2,4 m: k lu / r = 26,7 <= 34 - 12 (single curvature, ratio 0,5 -> 28)
        let (mc, d, s) = magnify(&ar(), 25.0, 300.0 * 300f64.powi(3) / 12.0, 300.0, 2400.0, 500e3, (20e6, 40e6), 0.6);
        assert!(!s && d == 1.0 && (mc - 40e6).abs() < 1.0);
        // the minimum moment governs a column with no moment: Pu (15 + 0,03 h)
        let (mc, _, _) = magnify(&ar(), 25.0, 300.0 * 300f64.powi(3) / 12.0, 300.0, 2400.0, 500e3, (0.0, 0.0), 0.6);
        assert!((mc - 500e3 * 24.0).abs() < 1.0);
    }

    #[test]
    fn slender_column_is_amplified() {
        // 300 mm column, 5 m: lu/r = 55 > 34: magnified. Hand: Ec = 23500, Ig = 6,75e8, EI = 0,4 Ec Ig / 1,6 = 3,966e12,
        // Pc = pi^2 EI / lu^2 = 1,566e6 N, delta = 0,4... with M1/M2 = -1 (double): Cm = 0,4 -> 1 (min)
        let ig = 300.0 * 300f64.powi(3) / 12.0;
        let (_, d, s) = magnify(&ar(), 25.0, ig, 300.0, 5000.0, 600e3, (-50e6, 50e6), 0.6);
        assert!(s);
        let ei = 0.4 * 4700.0 * 5.0 * ig / 1.6;
        let pc = std::f64::consts::PI.powi(2) * ei / 25e6;
        assert!((d - (0.4 / (1.0 - 600e3 / (0.75 * pc))).max(1.0)).abs() < 1e-9);
        // single curvature at the same load: Cm = 1: delta = 1 / (1 - Pu / 0,75 Pc)
        let (_, d1, _) = magnify(&ar(), 25.0, ig, 300.0, 5000.0, 600e3, (50e6, 50e6), 0.6);
        assert!((d1 - 1.0 / (1.0 - 600e3 / (0.75 * pc))).abs() < 1e-9 && d1 > 1.0);
    }

    #[test]
    fn small_column_gets_minimum_steel() {
        // 300 x 300, f'c 25, Pu 500 kN, small moments: 1 % of Ag = 900 mm²: 4 Ø16 = 804 is short -> 4 Ø20 or 6 Ø16
        let d = choose(&ar(), 300.0, 300.0, 25.0, 2800.0, &[("1.2D+1.6L".into(), 500e3, (10e6, 20e6), (0.0, 0.0), 10e3, 0.0)], &Options3::default()).unwrap();
        assert!(d.ast >= 900.0 && d.ratio <= 1.0 && d.rho <= 0.08, "{d:?}");
        // ties: 12 db = 192 for Ø16, 48 dbe = 288 (Ø6), side 300: 175 after rounding down to 25
        assert_eq!(d.ties.db, if d.db <= 16.0 { 6.0 } else { 8.0 });
        assert!(d.ties.s <= 12.0 * d.db);
        // laps
        assert!(d.lap_compression >= 300.0 && d.lap_tension > d.lap_compression);
    }

    #[test]
    fn heavy_load_takes_more_steel_and_overload_fails() {
        let light = choose(&ar(), 400.0, 400.0, 25.0, 3000.0, &[("a".into(), 800e3, (20e6, 40e6), (0.0, 0.0), 0.0, 0.0)], &Options3::default()).unwrap();
        let heavy = choose(&ar(), 400.0, 400.0, 25.0, 3000.0, &[("a".into(), 2500e3, (60e6, 120e6), (30e6, 60e6), 0.0, 0.0)], &Options3::default()).unwrap();
        assert!(heavy.ast > light.ast);
        // far more than the section can take
        assert!(choose(&ar(), 250.0, 250.0, 25.0, 3000.0, &[("a".into(), 4000e3, (100e6, 200e6), (0.0, 0.0), 0.0, 0.0)], &Options3::default()).is_err());
    }

    #[test]
    fn cross_ties_follow_the_alternate_bars() {
        assert_eq!(cross_ties(2, 2), (0, 0));
        assert_eq!(cross_ties(3, 3), (0, 0));
        assert_eq!(cross_ties(4, 3), (0, 1)); // 4 bars along y: one cross-tie parallel to z
        assert_eq!(cross_ties(5, 5), (1, 1));
    }
}
