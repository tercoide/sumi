//! The rules of the bars of a beam along its span: where each bar group may stop, how far it must run past the point the
//! moment no longer needs it, how it is developed and how it is bent. From the bars chosen (the [`BeamDetail`]) it builds the
//! resisting moment diagram φMn(x), the one drawn over the moment diagram of the forces, and the rules of the form.
//!
//! CIRSOC 201-2005 (ACI 318-05): 12.10 (development of the flexural reinforcement), 12.11 (positive moment), 12.12
//! (negative moment), 7.1 and 7.2 (hooks and bend diameters). Units: N, mm, MPa.

use crate::code::CodeSet;
use crate::rebar::{dev_hook, dev_tension, hook_main, hook_stirrup, BeamDetail, Position};
use crate::rules::{flexural_capacity, rule, Rule, Verdict};
use dims_i18n::{t as tl, tr};
use e3d_design::{Case, CaseKind, Diagram};

/// A point of the span the rules talk about.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// mm from the start of the span.
    pub x: f64,
    pub label: String,
}

/// The resisting moment diagram: φMn of the bars in place at every abscissa.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Capacity {
    /// mm along the span.
    pub x: Vec<f64>,
    /// N·mm, bottom bars (positive moment).
    pub pos: Vec<f64>,
    /// N·mm, top bars (negative moment, values ≤ 0).
    pub neg: Vec<f64>,
    pub marks: Vec<Mark>,
}

/// Linear interpolation of y(x) at `at`; the end values outside the range.
fn interp(x: &[f64], y: &[f64], at: f64) -> f64 {
    if x.is_empty() || x.len() != y.len() {
        return 0.0;
    }
    if at <= x[0] {
        return y[0];
    }
    for k in 1..x.len() {
        if at <= x[k] {
            let t = (at - x[k - 1]) / (x[k] - x[k - 1]).max(1e-12);
            return y[k - 1] + t * (y[k] - y[k - 1]);
        }
    }
    *y.last().unwrap()
}

/// Largest of the ultimate cases of `sign · component` at `at`, 0 when none is positive.
fn env_at(cases: &[Case], dg: &Diagram, comp: usize, sign: f64, at: f64) -> f64 {
    cases
        .iter()
        .zip(&dg.v)
        .filter(|(c, _)| c.kind == CaseKind::Ultimate)
        .map(|(_, v)| sign * interp(&dg.x, &v[comp], at))
        .fold(0.0, f64::max)
}

/// Where the demand `sign · Mz` of the envelope stops, walking from the start (`from_start`) or the end of the span:
/// the abscissa of its last crossing of zero (point of inflection), or None if the demand never exists.
fn inflection(cases: &[Case], dg: &Diagram, sign: f64, from_start: bool) -> Option<f64> {
    let n = 400usize;
    let l = *dg.x.last()?;
    let f = |k: usize| env_at(cases, dg, 5, sign, l * k as f64 / n as f64);
    let top = (0..=n).map(f).fold(0.0, f64::max);
    if top <= 1.0 {
        return None;
    }
    let tol = 1e-3 * top;
    let idx: Vec<usize> = if from_start { (0..=n).collect() } else { (0..=n).rev().collect() };
    let mut last = None;
    for &k in &idx {
        if f(k) > tol {
            last = Some(k);
        } else if last.is_some() {
            break;
        }
    }
    let k = last?;
    Some(l * k as f64 / n as f64)
}

/// Development length of the bars of a group (straight, top bar factor when they are top bars).
fn ld(c: &CodeSet, fc: f64, db: f64, top: bool) -> f64 {
    dev_tension(c, fc, db, if top { Position::Top } else { Position::Other }, true)
}

/// The resisting moment diagram of a beam span and the points where its bars stop.
pub fn capacity(c: &CodeSet, cases: &[Case], b: &BeamDetail) -> Capacity {
    let l = b.length;
    let (fc, d, bw) = (b.fc, b.d.max(1.0), b.b);
    let phi_mn = |area: f64| if area > 0.0 { flexural_capacity(fc, c.fy, bw, d, area).0 } else { 0.0 };
    let bot = b.bottom.as_ref().map_or(0.0, |x| phi_mn(x.area));
    // top bars: from their support to the end, developing over ld from the end of the bar
    let top = |bars: &Option<crate::rebar::Bars>, len: f64| -> (f64, f64, f64) {
        match bars.as_ref().filter(|x| x.n > 0) {
            Some(x) => (phi_mn(x.area), ld(c, fc, x.db, true), len),
            None => (0.0, 1.0, 0.0),
        }
    };
    let (mi, ldi, li) = top(&b.top_i, b.top_len_i);
    let (mf, ldf, lf) = top(&b.top_f, b.top_len_f);
    // the abscissae: a regular grid and the corners of the ramps
    let mut x: Vec<f64> = (0..=200).map(|k| l * k as f64 / 200.0).collect();
    for p in [li, (li - ldi).max(0.0), l - lf, (l - lf + ldf).min(l)] {
        if p > 0.0 && p < l {
            x.push(p);
        }
    }
    x.sort_by(|a, b| a.partial_cmp(b).unwrap());
    x.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let frac = |end_from_here: f64, ldv: f64| (end_from_here / ldv).clamp(0.0, 1.0);
    let neg: Vec<f64> = x
        .iter()
        .map(|&p| -(mi * if li > 0.0 { frac(li - p, ldi) } else { 0.0 }).max(mf * if lf > 0.0 { frac(p - (l - lf), ldf) } else { 0.0 }))
        .collect();
    let pos = vec![bot; x.len()];
    let mut marks = Vec::new();
    for (bars, len, from_start, name) in [(&b.top_i, b.top_len_i, true, tl("start")), (&b.top_f, b.top_len_f, false, tl("end"))] {
        if bars.as_ref().map_or(true, |x| x.n == 0) {
            continue;
        }
        if let Some(xi) = inflection(cases, &b.diagram, -1.0, from_start) {
            marks.push(Mark { x: xi, label: tr!("no longer needed ({})", name) });
        }
        marks.push(Mark { x: if from_start { len } else { l - len }, label: tr!("top bars end ({})", name) });
    }
    Capacity { x, pos, neg, marks }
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

/// The rules of the bars along the span, for the form of a beam.
pub fn rules(c: &CodeSet, cases: &[Case], b: &BeamDetail) -> Vec<Rule> {
    let mut out = Vec::new();
    let (fc, d, bw, l) = (b.fc, b.d.max(1.0), b.b, b.length);
    let dg = &b.diagram;
    let have = dg.v.len() == cases.len() && !dg.v.is_empty() && dg.x.len() >= 2;

    // 12.10.3 and 12.12.3: top bars past the point of inflection
    for (bars, len, from_start, what) in [(&b.top_i, b.top_len_i, true, tl("start")), (&b.top_f, b.top_len_f, false, tl("end"))] {
        let Some(x) = bars.as_ref().filter(|x| x.n > 0) else { continue };
        if !have {
            continue;
        }
        let Some(xi) = inflection(cases, dg, -1.0, from_start) else { continue };
        let reach = if from_start { len } else { l - len };
        let past = if from_start { reach - xi } else { xi - reach };
        let need = d.max(12.0 * x.db);
        out.push(rule(
            "12.10.3",
            &tr!("Top bars {}: past the point they are no longer needed", what),
            tl("the bars run past the point where the moment no longer needs them by at least max(d, 12 db)"),
            tr!("the moment of the envelope vanishes {:.0} mm from the start of the span; the bars end at {:.0} mm: {:.0} mm past it, needed {:.0} mm", xi, reach, past, need),
            ratio(need / past.max(1e-9)),
        ));
        let need = need.max(l / 16.0);
        out.push(rule(
            "12.12.3",
            &tr!("Top bars {}: beyond the point of inflection", what),
            tl("a third of the negative moment steel runs past the point of inflection by at least max(d, 12 db, ln/16)"),
            tr!("all the top bars run {:.0} mm past it; needed {:.0} mm (ln = {:.0} mm)", past, need, l),
            ratio(need / past.max(1e-9)),
        ));
        // 12.10.5: a bar group stopped in a tension zone
        let tension = if from_start { reach < xi } else { reach > xi };
        let (st, zone) = if from_start { (b.stirrup_i, b.zone_i) } else { (b.stirrup_f, b.zone_f) };
        let at_zone = if from_start { reach <= zone } else { l - reach <= zone };
        let st = if at_zone { st } else { b.stirrup_mid };
        if !tension {
            out.push(rule(
                "12.10.5",
                &tr!("Top bars {}: stopped in the compression zone", what),
                tl("steel is not stopped in a tension zone unless Vu ≤ 2/3 φVn there, or the steel in place is twice the required with Vu ≤ 3/4 φVn"),
                tr!("the bars end {:.0} mm past the point of inflection, where the top face is in compression: 12.10.5 does not apply", past),
                Verdict::Info,
            ));
        } else {
            let vu = env_at(cases, dg, 1, 1.0, reach).max(env_at(cases, dg, 1, -1.0, reach));
            let mu = env_at(cases, dg, 5, -1.0, reach);
            let av = 2.0 * std::f64::consts::PI * st.db * st.db / 4.0;
            let vn = 0.75 * (fc.sqrt() / 6.0 * bw * d + av * c.fy_stirrup * d / st.s);
            let mn = flexural_capacity(fc, c.fy, bw, d, x.area).0;
            let a = vu <= 2.0 / 3.0 * vn;
            let cc = mn >= 2.0 * mu && vu <= 0.75 * vn;
            out.push(rule(
                "12.10.5",
                &tr!("Top bars {}: stopped in a tension zone", what),
                tl("(a) Vu ≤ 2/3 φVn, or (c) φMn ≥ 2 Mu and Vu ≤ 3/4 φVn at the end of the bars (condition (b), extra stirrups, is not evaluated)"),
                tr!("at {:.0} mm: Vu = {:.1} kN, φVn = {:.1} kN, Mu = {:.1} kN·m, φMn = {:.1} kN·m; (a) {}, (c) {}", reach, vu / 1e3, vn / 1e3, mu / 1e6, mn / 1e6, if a { tl("met") } else { tl("not met") }, if cc { tl("met") } else { tl("not met") }),
                if a || cc { Verdict::Ok } else { Verdict::Fail },
            ));
        }
        // 12.10.4 at the point of maximum hogging moment
        if let Some(xm) = (0..=200).map(|k| l * k as f64 / 200.0).max_by(|p, q| env_at(cases, dg, 5, -1.0, *p).partial_cmp(&env_at(cases, dg, 5, -1.0, *q)).unwrap()) {
            let on_this_side = if from_start { xm <= l / 2.0 } else { xm >= l / 2.0 };
            if on_this_side {
                let avail = if from_start { len - xm } else { xm - (l - len) };
                let need = ld(c, fc, x.db, true);
                out.push(rule(
                    "12.10.4",
                    &tr!("Top bars {}: development from the point of maximum moment", what),
                    tl("the bar runs from the section of greatest moment at least a development length ld (Tabla 12.2.2, top bar)"),
                    tr!("greatest negative moment at {:.0} mm; the bar goes on {:.0} mm; ld = {:.0} mm", xm, avail, need),
                    ratio(need / avail.max(1e-9)),
                ));
            }
        }
    }

    // bottom bars: they run the whole span into both supports
    if let Some(x) = b.bottom.as_ref().filter(|x| x.n > 0) {
        let ldb = ld(c, fc, x.db, false);
        if have {
            let xm = (0..=200).map(|k| l * k as f64 / 200.0).max_by(|p, q| env_at(cases, dg, 5, 1.0, *p).partial_cmp(&env_at(cases, dg, 5, 1.0, *q)).unwrap()).unwrap_or(l / 2.0);
            let avail = (xm + b.bottom_anchor).min(l - xm + b.bottom_anchor);
            out.push(rule(
                "12.10.4",
                tl("Bottom bars: development from the point of maximum moment"),
                tl("the bar runs from the section of greatest moment at least ld on each side"),
                tr!("greatest positive moment at {:.0} mm; the bar goes on {:.0} mm to the nearer end; ld = {:.0} mm", xm, avail, ldb),
                ratio(ldb / avail.max(1e-9)),
            ));
        }
        out.push(rule(
            "12.11.1",
            tl("Bottom bars: into the supports"),
            tl("at least 1/3 of the positive steel (1/4 in a continuous beam) runs into the support, 150 mm at least"),
            tr!("{} of {} bars run the whole span and {:.0} mm into each support", x.n, x.n, b.bottom_anchor),
            if b.bottom_anchor >= 150.0 { Verdict::Ok } else { Verdict::Fail },
        ));
        if have {
            let mn = flexural_capacity(fc, c.fy, bw, d, x.area).0 / 0.9;
            for (what, vu) in [(tl("start"), env_at(cases, dg, 1, 1.0, 0.0).max(env_at(cases, dg, 1, -1.0, 0.0))), (tl("end"), env_at(cases, dg, 1, 1.0, l).max(env_at(cases, dg, 1, -1.0, l)))] {
                if vu < 1.0 {
                    continue;
                }
                let lim = mn / vu + b.bottom_anchor;
                out.push(rule(
                    "12.11.3",
                    &tr!("Bottom bars: development at the support, {}", what),
                    tl("ld ≤ Mn / Vu + la at a simple support (the 1,3 factor of a compressed reaction is not taken)"),
                    tr!("Mn = {:.1} kN·m, Vu = {:.1} kN, la = {:.0} mm: limit {:.0} mm, ld = {:.0} mm", mn / 1e6, vu / 1e3, b.bottom_anchor, lim, ldb),
                    ratio(ldb / lim),
                ));
            }
        }
        // the straight bar and the hook, both lengths
        out.push(rule(
            "12.5.2, 12.2",
            tl("Bottom bars: straight or hooked end"),
            tl("ld straight (Tabla 12.2.2); ldh = 0,24 ψe λ fy db / √f'c ≥ 8 db, 150 mm with a standard hook"),
            tr!("Ø{:.0}: ld = {:.0} mm, ldh = {:.0} mm; anchorage in place {:.0} mm", x.db, ldb, dev_hook(c, fc, x.db), b.bottom_anchor),
            if b.bottom_anchor >= ldb - 0.5 { Verdict::Ok } else { Verdict::Fail },
        ));
    }

    // bends: the diameters of the mandrels and the tails
    let mut dbs: Vec<f64> = [&b.bottom, &b.top_i, &b.top_f].iter().filter_map(|x| x.as_ref().filter(|x| x.n > 0).map(|x| x.db)).collect();
    dbs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    dbs.dedup();
    for db in dbs {
        let (dm, t90, t180) = hook_main(db);
        out.push(rule(
            "7.1.1, 7.2.1",
            &tr!("Bends of the bars Ø{:.0}", db),
            tl("mandrel D = 6 db (db ≤ 25), 8 db (≤ 32), 10 db above; tail of the 90° hook 12 db; of the 180° hook 4 db, 60 mm at least"),
            tr!("Ø{:.0}: D = {:.0} mm, tail 90° = {:.0} mm, tail 180° = {:.0} mm", db, dm, t90, t180),
            Verdict::Info,
        ));
    }
    let mut st: Vec<f64> = [b.stirrup_i.db, b.stirrup_mid.db, b.stirrup_f.db].to_vec();
    st.sort_by(|a, b| a.partial_cmp(b).unwrap());
    st.dedup();
    for db in st {
        let (dm, tail) = hook_stirrup(db);
        let inner = bw - 2.0 * (c.cover_beam);
        out.push(rule(
            "7.1.3, 7.2.3",
            &tr!("Bends of the stirrups Ø{:.0}", db),
            tl("mandrel D = 4 db (db ≤ 16) or as the main bars; 135° hook with a 6 db tail"),
            tr!("eØ{:.0}: D = {:.0} mm, tail = {:.0} mm; the stirrup is {:.0} mm wide inside the cover", db, dm, tail, inner),
            if dm < inner { Verdict::Info } else { Verdict::Fail },
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 200 x 400 beam over 4 m with fixed ends and w = 20 N/mm: Mz = w x (L − x) / 2 − w L² / 12, inflection at 0,2113 L.
    fn fixed_beam() -> (Vec<Case>, BeamDetail) {
        use crate::rebar::{Bars, Stirrup};
        let (l, w) = (4000.0f64, 20.0f64);
        let x: Vec<f64> = (0..=40).map(|k| l * k as f64 / 40.0).collect();
        let mz: Vec<f64> = x.iter().map(|x| w * x * (l - x) / 2.0 - w * l * l / 12.0).collect();
        let qy: Vec<f64> = x.iter().map(|x| w * (l / 2.0 - x)).collect();
        let z = vec![0.0; x.len()];
        let diagram = Diagram { x: x.clone(), v: vec![[z.clone(), qy, z.clone(), z.clone(), z, mz]] };
        let cases = vec![Case { id: 1, name: "1.4D".into(), kind: CaseKind::Ultimate }];
        let b = BeamDetail {
            diagram, storey: None, beam: "V1".into(), span: 1, fc: 25.0, d: 350.0, length: l, b: 200.0, h: 400.0,
            bottom: Some(Bars { n: 3, db: 16.0, layers: 1, area: 603.0 }),
            top_i: Some(Bars { n: 2, db: 12.0, layers: 1, area: 226.0 }),
            top_f: Some(Bars { n: 2, db: 12.0, layers: 1, area: 226.0 }),
            top_len_i: 1350.0, top_len_f: 1350.0, bottom_anchor: 650.0,
            stirrup_i: Stirrup { db: 8.0, s: 100.0 }, stirrup_mid: Stirrup { db: 6.0, s: 200.0 }, stirrup_f: Stirrup { db: 8.0, s: 100.0 },
            zone_i: 600.0, zone_f: 600.0, notes: vec![],
        };
        (cases, b)
    }

    #[test]
    fn inflection_and_capacity_by_hand() {
        let (cases, b) = fixed_beam();
        let c = CodeSet::argentina();
        let xi = inflection(&cases, &b.diagram, -1.0, true).unwrap();
        assert!((xi - 845.0).abs() < 25.0, "{xi}");
        let xe = inflection(&cases, &b.diagram, -1.0, false).unwrap();
        assert!((xe - (4000.0 - 845.0)).abs() < 25.0, "{xe}");
        let cap = capacity(&c, &cases, &b);
        // top bars: full φMn at the support, nothing past the end of the bars
        let phi = flexural_capacity(25.0, c.fy, 200.0, 350.0, 226.0).0;
        assert!((cap.neg[0] + phi).abs() < 1.0);
        let k = cap.x.iter().position(|v| *v >= 2000.0).unwrap();
        assert_eq!(cap.neg[k], 0.0);
        assert!(cap.pos.iter().all(|v| *v > 0.0));
        // the bars end 505 mm past the inflection, needed max(d = 350, 12 db = 144)
        let r = rules(&c, &cases, &b);
        let p = r.iter().find(|x| x.clause == "12.10.3").unwrap();
        assert!(p.verdict == Verdict::Ok, "{}", p.values);
        assert!(p.values.contains("505") || p.values.contains("50"), "{}", p.values);
        // the cut-off is in the compression zone
        assert!(r.iter().any(|x| x.clause == "12.10.5" && x.verdict == Verdict::Info));
        // shorter bars fail the rule
        let mut s = b.clone();
        s.top_len_i = 1000.0;
        let r = rules(&c, &cases, &s);
        assert!(r.iter().find(|x| x.clause == "12.10.3").unwrap().verdict == Verdict::Fail);
    }

    #[test]
    fn interpolates() {
        assert_eq!(interp(&[0.0, 10.0], &[0.0, 5.0], 4.0), 2.0);
        assert_eq!(interp(&[0.0, 10.0], &[0.0, 5.0], 20.0), 5.0);
    }
}
