//! The rules each item is dimensioned by, written as a form: clause, formula, the item's numbers and the verdict. It is the
//! reading aid of a user who wants to check the design by hand (and of a student), so every figure is shown in N, mm and MPa.

use crate::code::CodeSet;
use crate::columns::ColumnDetail;
use crate::rebar::{BeamDetail, SlabDetail};
use dims_i18n::{t as tl, tr};
use e3d_design::{Case, CaseKind};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    /// Demand over capacity (or the other way for a minimum) up to 0,90.
    Ok,
    /// 0,90 to 1,00.
    Near,
    Fail,
    /// A fact, not a check.
    Info,
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub clause: String,
    pub title: String,
    pub formula: String,
    /// The formula with this item's numbers.
    pub values: String,
    pub verdict: Verdict,
}

#[derive(Debug, Clone)]
pub struct Form {
    pub title: String,
    /// The rule set and standards of the figures.
    pub header: Vec<String>,
    pub rules: Vec<Rule>,
}

fn ratio(r: f64) -> Verdict {
    if !r.is_finite() || r > 1.0 {
        Verdict::Fail
    } else if r > 0.9 {
        Verdict::Near
    } else {
        Verdict::Ok
    }
}

pub(crate) fn rule(clause: &str, title: &str, formula: &str, values: String, verdict: Verdict) -> Rule {
    Rule { clause: clause.into(), title: title.into(), formula: formula.into(), values, verdict }
}

fn beta1(fc: f64) -> f64 {
    (0.85 - 0.05 * (fc - 28.0).max(0.0) / 7.0).max(0.65)
}

/// φ and the net tensile strain of a singly reinforced rectangle (9.3.2, 10.2.7): returns (φMn in N·mm, a, φ, εt).
pub fn flexural_capacity(fc: f64, fy: f64, b: f64, d: f64, area: f64) -> (f64, f64, f64, f64) {
    let a = area * fy / (0.85 * fc * b);
    let c = a / beta1(fc);
    let et = 0.003 * (d - c) / c.max(1e-9);
    let phi = if et >= 0.005 { 0.9 } else if et <= 0.002 { 0.65 } else { 0.65 + (et - 0.002) * 250.0 / 3.0 };
    (phi * area * fy * (d - a / 2.0), a, phi, et)
}

/// Largest |value| of a component over the ultimate cases at the given stations: (value, name of the case).
fn worst(cases: &[Case], v: &[[Vec<f64>; 6]], comp: usize, at: &dyn Fn(usize) -> Vec<usize>, sign: f64) -> (f64, String) {
    let mut best = (0.0f64, String::new());
    for (c, d) in cases.iter().zip(v) {
        if c.kind != CaseKind::Ultimate {
            continue;
        }
        for k in at(d[comp].len()) {
            let x = d[comp][k] * sign;
            if x > best.0 {
                best = (x, c.name.clone());
            }
        }
    }
    best
}

pub fn beam(c: &CodeSet, cases: &[Case], b: &BeamDetail) -> Form {
    let mut rules = Vec::new();
    let (fc, fy, bw, d) = (b.fc, c.fy, b.b, b.d.max(1.0));
    let dg = &b.diagram;
    let all = |n: usize| (0..n).collect::<Vec<_>>();
    let first = |_: usize| vec![0usize];
    let last = |n: usize| vec![n.saturating_sub(1)];
    let have = dg.v.len() == cases.len() && !dg.v.is_empty();
    let (m_pos, c_pos) = if have { worst(cases, &dg.v, 5, &all, 1.0) } else { (0.0, String::new()) };
    let (m_i, c_mi) = if have { worst(cases, &dg.v, 5, &first, -1.0) } else { (0.0, String::new()) };
    let (m_f, c_mf) = if have { worst(cases, &dg.v, 5, &last, -1.0) } else { (0.0, String::new()) };
    let (v_i, c_vi) = if have { (worst(cases, &dg.v, 1, &first, 1.0), worst(cases, &dg.v, 1, &first, -1.0)) } else { Default::default() }.pick();
    let (v_f, c_vf) = if have { (worst(cases, &dg.v, 1, &last, 1.0), worst(cases, &dg.v, 1, &last, -1.0)) } else { Default::default() }.pick();
    rules.push(rule(
        "9.2",
        tl("Demand: envelope of the ultimate combinations"),
        tl("Mu = largest moment of any combination; Vu = largest shear at the supports (in the diagrams below)"),
        tr!("Mu+ = {:.1} kN·m ({}); Mu− start = {:.1} kN·m ({}), end = {:.1} kN·m ({}); Vu start = {:.1} kN ({}), end = {:.1} kN ({})", m_pos / 1e6, c_pos, m_i / 1e6, c_mi, m_f / 1e6, c_mf, v_i / 1e3, c_vi, v_f / 1e3, c_vf),
        Verdict::Info,
    ));
    // flexure
    for (what, bars, mu) in [(tl("bottom"), &b.bottom, m_pos), (tl("top, start"), &b.top_i, m_i), (tl("top, end"), &b.top_f, m_f)] {
        let area = bars.as_ref().map_or(0.0, |x| x.area);
        if area <= 0.0 {
            if mu > 1.0 {
                rules.push(rule("10.2", &tr!("Flexure, {}", what), tl("φMn ≥ Mu"), tr!("no bars, Mu = {:.1} kN·m", mu / 1e6), Verdict::Fail));
            }
            continue;
        }
        let (phi_mn, a, phi, et) = flexural_capacity(fc, fy, bw, d, area);
        rules.push(rule(
            "10.2, 9.3.2",
            &tr!("Flexure, {}", what),
            tl("a = As fy / (0,85 f'c b);  φMn = φ As fy (d − a/2);  φMn ≥ Mu"),
            tr!("As = {:.0} mm², a = {:.1} mm, εt = {:.4}, φ = {:.2}; φMn = {:.1} kN·m, Mu = {:.1} kN·m, Mu/φMn = {:.2}", area, a, et, phi, phi_mn / 1e6, mu / 1e6, mu / phi_mn),
            ratio(mu / phi_mn),
        ));
        let min = ((fc.sqrt() / (4.0 * fy)).max(1.4 / fy)) * bw * d;
        rules.push(rule(
            "10.5.1",
            &tr!("Minimum steel, {}", what),
            tl("As,min = max(√f'c / (4 fy), 1,4 / fy) bw d"),
            tr!("As,min = {:.0} mm², As = {:.0} mm²", min, area),
            ratio(min / area),
        ));
        rules.push(rule(
            "10.3.5, 9.3.2.2",
            &tr!("Tension control, {}", what),
            tl("εt ≥ 0,004 (c/d ≤ 0,375) for a beam"),
            tr!("εt = {:.4}", et),
            if et >= 0.004 { Verdict::Ok } else { Verdict::Fail },
        ));
    }
    // shear
    let vc = fc.sqrt() / 6.0 * bw * d;
    for (what, st, vu, zone) in [(tl("start"), b.stirrup_i, v_i, true), (tl("middle"), b.stirrup_mid, v_i.min(v_f), false), (tl("end"), b.stirrup_f, v_f, true)] {
        let _ = zone;
        let av = 2.0 * std::f64::consts::PI * st.db * st.db / 4.0;
        let vs = av * c.fy_stirrup * d / st.s;
        let phi = 0.75;
        rules.push(rule(
            "11.1, 11.3.1.1, 11.5.6.2",
            &tr!("Shear, {} zone", what),
            tl("Vc = √f'c bw d / 6;  Vs = Av fy d / s;  φ (Vc + Vs) ≥ Vu, φ = 0,75"),
            tr!("{}: Vc = {:.1} kN, Vs = {:.1} kN, φVn = {:.1} kN, Vu = {:.1} kN, Vu/φVn = {:.2}", st.label(), vc / 1e3, vs / 1e3, phi * (vc + vs) / 1e3, vu / 1e3, vu / (phi * (vc + vs))),
            if what == tl("middle") { Verdict::Info } else { ratio(vu / (phi * (vc + vs))) },
        ));
        let smax = if vs > fc.sqrt() / 3.0 * bw * d { (d / 4.0).min(300.0) } else { (d / 2.0).min(600.0) };
        rules.push(rule("11.5.4.1", &tr!("Stirrup spacing, {} zone", what), tl("s ≤ d/2 and 600 mm (d/4 and 300 mm when Vs > √f'c bw d / 3)"), tr!("s = {:.0} mm, limit {:.0} mm", st.s, smax), ratio(st.s / smax)));
        let avmin = (fc.sqrt() / 16.0 * bw * st.s / c.fy_stirrup).max(0.33 * bw * st.s / c.fy_stirrup);
        rules.push(rule("11.5.5.3", &tr!("Minimum stirrup area, {} zone", what), tl("Av,min = max(√f'c / 16, 0,33) bw s / fyt"), tr!("Av,min = {:.0} mm², Av = {:.0} mm²", avmin, av), ratio(avmin / av)));
    }
    let vs_max = 2.0 / 3.0 * fc.sqrt() * bw * d;
    let vs_used = [b.stirrup_i, b.stirrup_f].iter().map(|s| 2.0 * std::f64::consts::PI * s.db * s.db / 4.0 * c.fy_stirrup * d / s.s).fold(0.0, f64::max);
    rules.push(rule("11.5.6.9", tl("Largest shear steel"), tl("Vs ≤ 2 √f'c bw d / 3"), tr!("Vs = {:.1} kN, limit {:.1} kN", vs_used / 1e3, vs_max / 1e3), ratio(vs_used / vs_max)));
    // detailing
    if let Some(x) = b.bottom.as_ref().filter(|x| x.n > 0) {
        let per = crate::rebar::per_layer(c, bw, b.stirrup_i.db.max(b.stirrup_f.db).max(b.stirrup_mid.db), x.db);
        rules.push(rule("7.6.1", tl("Clear spacing of the bars"), tl("clear distance ≥ max(db, 25 mm)"), tr!("{} bars Ø{:.0} in {} layer(s): room for {} per layer in {:.0} mm", x.n, x.db, x.layers, per, bw), if x.n <= x.layers * per { Verdict::Ok } else { Verdict::Fail }));
        rules.push(rule("12.2, 12.5", tl("Anchorage of the bottom bars"), tl("ld = development length of Tabla 12.2.2 (hook ldh if there is no room)"), tr!("ld ≥ {:.0} mm into the support", b.bottom_anchor), Verdict::Info));
    }
    rules.push(rule("7.7.1", tl("Cover"), tl("clear cover to the stirrups ≥ Tabla 7.7.1"), tr!("{:.0} mm", c.cover_beam), Verdict::Info));
    rules.extend(crate::bending::rules(c, cases, b));
    Form { title: tr!("{} span {}: {:.0} x {:.0} mm, f'c {:.0} MPa, fy {:.0} MPa, d {:.0} mm", b.beam, b.span, b.b, b.h, fc, fy, d), header: crate::report::header(c), rules }
}

trait Pick {
    fn pick(self) -> (f64, String);
}

impl Pick for ((f64, String), (f64, String)) {
    /// The larger of the shear in both senses.
    fn pick(self) -> (f64, String) {
        if self.0 .0 >= self.1 .0 {
            self.0
        } else {
            self.1
        }
    }
}

pub fn slab(c: &CodeSet, s: &SlabDetail) -> Form {
    let mut rules = Vec::new();
    for (dir, name) in [(&s.x, "x"), (&s.z, "z")] {
        for (what, bars) in [(tl("bottom"), &dir.bottom), (tl("top, start"), &dir.top_i), (tl("top, end"), &dir.top_f)] {
            let Some(b) = bars else { continue };
            let smax = (2.0 * s.h).min(300.0).min(25.0 * b.db);
            rules.push(rule("7.6.5, 13.3.2", &tr!("Spacing, {} bars {}", what, name), tl("s ≤ min(2 h, 25 db, 300 mm)"), tr!("Ø{:.0} c/{:.0}: limit {:.0} mm (h = {:.0} mm)", b.db, b.s, smax, s.h), ratio(b.s / smax)));
            let amin = 0.0018 * 1000.0 * s.h;
            rules.push(rule("7.12.2.1, 13.3.1", &tr!("Minimum steel, {} bars {}", what, name), tl("As,min = 0,0018 b h per metre (fy 420 MPa)"), tr!("As,min = {:.0} mm²/m, As = {:.0} mm²/m", amin, b.area), ratio(amin / b.area)));
        }
        rules.push(rule("11.12, 11.3.1.1", &tr!("Shear, direction {}", name), tl("Vu ≤ φ Vc = φ √f'c b d / 6 per metre (the slab has no stirrups)"), tr!("Vu/φVc = {:.2}", dir.shear_ratio), ratio(dir.shear_ratio)));
        rules.push(rule("13.3.8", &tr!("Top bars past the support, {}", name), tl("extension ≥ max(0,3 of the longer span, d, 12 db)"), tr!("start {:.0} mm, end {:.0} mm (span {:.0} mm)", dir.ext_i, dir.ext_f, dir.span), Verdict::Info));
    }
    rules.push(rule("12.2", tl("Development of the top bars"), tl("ld of Tabla 12.2.2, top-bar factor 1,3"), tr!("ld = {:.0} mm; hook ldh = {:.0} mm", s.ld_top, s.ldh), Verdict::Info));
    Form { title: tr!("{}: {:.0} x {:.0} mm, h {:.0} mm, f'c {:.0} MPa", s.name, s.x.span, s.z.span, s.h, s.fc), header: crate::report::header(c), rules }
}

pub fn column(c: &CodeSet, k: &ColumnDetail) -> Form {
    let mut rules = Vec::new();
    let ag = k.dy * k.dz;
    let phi_pmax = 0.8 * 0.65 * (0.85 * k.fc * (ag - k.ast) + c.fy * k.ast);
    rules.push(rule("10.9.1", tl("Longitudinal steel ratio"), tl("0,01 Ag ≤ Ast ≤ 0,08 Ag"), tr!("Ast = {:.0} mm² = {:.2} % of Ag {:.0} mm²", k.ast, 100.0 * k.rho, ag), if (0.01..=0.08).contains(&k.rho) { Verdict::Ok } else { Verdict::Fail }));
    rules.push(rule("10.3.6.2", tl("Largest axial load"), tl("φPn,max = 0,80 φ [0,85 f'c (Ag − Ast) + fy Ast], φ = 0,65 (ties)"), tr!("φPn,max = {:.0} kN, Pu = {:.0} kN, Pu/φPn,max = {:.2}", phi_pmax / 1e3, k.pu / 1e3, k.pu / phi_pmax), ratio(k.pu / phi_pmax)));
    rules.push(rule(
        "10.12",
        tl("Slenderness"),
        tl("k lu / r ≤ 34 − 12 M1/M2 (≤ 40): short; else Mc = δns M2, δns = Cm / (1 − Pu / 0,75 Pc) ≥ 1, EI = 0,4 Ec Ig / (1 + βd)"),
        tr!("lu = {:.0} mm, r = 0,3 h; {}; δns z = {:.2}, y = {:.2}", k.lu, if k.slender { tl("slender: moments magnified") } else { tl("short: not magnified") }, k.delta_z, k.delta_y),
        Verdict::Info,
    ));
    rules.push(rule("10.2, 9.3", tl("Axial load and biaxial moment"), tl("(Pu, Mu) inside the φ(Pn, Mn) surface by strain compatibility, along the ray of the moment"), tr!("governing combination {}: Pu = {:.0} kN, Mz = {:.1} kN·m, My = {:.1} kN·m, demand/capacity = {:.2}", k.combo, k.pu / 1e3, k.mz / 1e6, k.my / 1e6, k.ratio), ratio(k.ratio)));
    let gap = k.bars.iter().enumerate().flat_map(|(i, p)| k.bars[i + 1..].iter().map(move |q| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt())).fold(f64::INFINITY, f64::min) - k.db;
    let need = (1.5 * k.db).max(40.0);
    rules.push(rule("7.6.3", tl("Clear spacing of the bars"), tl("clear distance ≥ max(1,5 db, 40 mm)"), tr!("{} bars Ø{:.0}: grid {} x {}; smallest clear distance {:.0} mm, needed {:.0} mm", k.bars.len(), k.db, k.ny, k.nz, gap, need), if gap >= need - 0.5 { Verdict::Ok } else { Verdict::Fail }));
    let smax = (16.0 * k.db).min(48.0 * k.ties.db).min(k.dy.min(k.dz));
    rules.push(rule("7.10.5.2", tl("Tie spacing"), tl("s ≤ min(16 db, 48 dbe, least side)"), tr!("eØ{:.0} c/{:.0} mm, limit {:.0} mm", k.ties.db, k.ties.s, smax), ratio(k.ties.s / smax)));
    rules.push(rule("7.10.5.1, 7.10.5.3", tl("Ties and cross-ties"), tl("dbe ≥ Tabla 7.10.5.1; every corner and alternate bar supported"), tr!("cross-ties: {} parallel to y, {} parallel to z", k.ties.cross_y, k.ties.cross_z), Verdict::Info));
    rules.push(rule("12.16", tl("Laps of the bars"), tl("compression lap per 12.16.1; tension lap Class B (1,3 ld)"), tr!("compression {:.0} mm, tension {:.0} mm", k.lap_compression, k.lap_tension), Verdict::Info));
    Form { title: tr!("{}: {:.0} x {:.0} mm, f'c {:.0} MPa, {} Ø{:.0}", k.bar, k.dy, k.dz, k.fc, k.bars.len(), k.db), header: crate::report::header(c), rules }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flexure_by_hand() {
        // 200 x 400, d = 350, fc 21, fy 420, 3 Ø12 = 339 mm²: a = 339·420 / (0,85·21·200) = 39,9 mm; Mn = 339·420·(350 − 19,9) = 47,0 kN·m, φ = 0,9
        let (m, a, phi, et) = flexural_capacity(21.0, 420.0, 200.0, 350.0, 339.3);
        assert!((a - 39.9).abs() < 0.2);
        assert!(phi == 0.9 && et > 0.005);
        assert!((m / 1e6 - 0.9 * 47.0).abs() < 0.5, "{}", m / 1e6);
    }
}
