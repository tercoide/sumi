//! Beams: the capacity of the bars provided, with the auditor's formulas, against the envelope of the diagrams.

use crate::{norm, Ctx, Severity};
use dims_core::analysis::Analysis;
use e3d_design::CaseKind;
use std::f64::consts::PI;

fn area(db: f64) -> f64 {
    PI * db * db / 4.0
}

pub fn check(cx: &mut Ctx, a: &Analysis, cov: &mut Vec<String>) {
    let (fy, fyt, cover) = (cx.code.fy, cx.code.fy_stirrup, cx.code.cover_beam);
    for b in &a.beams {
        let item = format!("{} span {}", b.beam, b.span);
        let dst = b.stirrup_i.db.max(b.stirrup_f.db).max(b.stirrup_mid.db);
        // the auditor's own effective depth: to the centroid of the bars, one or two layers
        let d_of = |bars: &Option<dims_core::rebar::Bars>| {
            let (db, layers) = bars.as_ref().map_or((16.0, 1), |x| (x.db, x.layers));
            b.h - cover - dst - db / 2.0 - (layers.saturating_sub(1)) as f64 * (db + 25.0) / 2.0
        };
        let ult: Vec<usize> = a.cases.iter().enumerate().filter(|(_, c)| c.kind == CaseKind::Ultimate).map(|(i, _)| i).collect();
        if b.diagram.v.len() != a.cases.len() {
            continue;
        }
        let mz = |i: usize, k: usize| b.diagram.v[i][5][k];
        let n = b.diagram.x.len();
        let mu_pos = ult.iter().flat_map(|&i| (0..n).map(move |k| (i, k))).map(|(i, k)| mz(i, k)).fold(0.0, f64::max);
        let mu_i = ult.iter().map(|&i| -mz(i, 0)).fold(0.0, f64::max);
        let mu_f = ult.iter().map(|&i| -mz(i, n - 1)).fold(0.0, f64::max);
        let vu_i = ult.iter().map(|&i| b.diagram.v[i][1][0].abs()).fold(0.0, f64::max);
        let vu_f = ult.iter().map(|&i| b.diagram.v[i][1][n - 1].abs()).fold(0.0, f64::max);
        for (what, bars, mu) in [("bottom", &b.bottom, mu_pos), ("top at the start", &b.top_i, mu_i), ("top at the end", &b.top_f, mu_f)] {
            let as_ = bars.as_ref().map_or(0.0, |x| x.n as f64 * area(x.db));
            if let Some(x) = bars.as_ref().filter(|x| x.n > 0) {
                let d = d_of(bars);
                let (phi_mn, et) = norm::beam_moment(b.fc, fy, b.b, d, as_);
                cx.le("beams", &item, "10.2", &format!("flexure, {what}"), mu / 1e6, phi_mn / 1e6, "kN·m");
                // the bars listed are what the area says
                if (x.area - as_).abs() > 0.01 * as_ {
                    cx.add(Severity::Fail, "beams", &item, "—", format!("{what}: the bars {} Ø{:.0} are {:.0} mm² but the detail says {:.0} mm²", x.n, x.db, as_, x.area));
                }
                if et < 0.004 {
                    cx.add(Severity::Fail, "beams", &item, "10.3.5", format!("{what}: net tensile strain {et:.4} < 0,004: the section is over-reinforced"));
                }
                if as_ < norm::as_min(b.fc, fy, b.b, d) - 1e-6 {
                    cx.add(Severity::Fail, "beams", &item, "10.5.1", format!("{what}: {:.0} mm² is below the minimum {:.0} mm²", as_, norm::as_min(b.fc, fy, b.b, d)));
                } else {
                    cx.add(Severity::Pass, "beams", &item, "10.5.1", String::new());
                }
                // 7.6.1: the bars of a layer fit in the width with the clear distance of max(db, 25 mm)
                let per = (x.n as f64 / x.layers.max(1) as f64).ceil();
                let need = per * x.db + (per - 1.0) * x.db.max(25.0);
                let have = b.b - 2.0 * (cover + dst);
                if need > have + 0.5 {
                    cx.add(Severity::Fail, "beams", &item, "7.6.1", format!("{what}: {per} bars Ø{:.0} per layer need {need:.0} mm and only {have:.0} mm are available", x.db));
                } else {
                    cx.add(Severity::Pass, "beams", &item, "7.6.1", String::new());
                }
            } else if mu > 0.05 * 1e6 * 1.0 && mu > 1e6 {
                cx.add(Severity::Fail, "beams", &item, "10.2", format!("{what}: Mu = {:.1} kN·m and no bars", mu / 1e6));
            }
        }
        // shear at both ends with the stirrups of the end zones
        let d = d_of(&b.bottom).max(b.h - cover - dst - 25.0);
        for (what, st, vu) in [("start", b.stirrup_i, vu_i), ("end", b.stirrup_f, vu_f)] {
            let av = 2.0 * area(st.db);
            let phi_vn = norm::beam_shear(b.fc, fyt, b.b, d, av, st.s);
            cx.le("beams", &item, "11.1", &format!("shear at the {what}"), vu / 1e3, phi_vn / 1e3, "kN");
            let vs = av * fyt * d / st.s;
            let smax = if vs > b.fc.sqrt() / 3.0 * b.b * d { (d / 4.0).min(300.0) } else { (d / 2.0).min(600.0) };
            if st.s > smax + 0.5 {
                cx.add(Severity::Fail, "beams", &item, "11.5.4", format!("{what}: stirrups at {:.0} mm, the limit is {smax:.0} mm", st.s));
            } else {
                cx.add(Severity::Pass, "beams", &item, "11.5.4", String::new());
            }
            if av / st.s < norm::av_s_min(b.fc, fyt, b.b) - 1e-9 {
                cx.add(Severity::Fail, "beams", &item, "11.5.5.3", format!("{what}: Av/s = {:.3} mm²/mm is below the minimum {:.3}", av / st.s, norm::av_s_min(b.fc, fyt, b.b)));
            } else {
                cx.add(Severity::Pass, "beams", &item, "11.5.5.3", String::new());
            }
            if vs > 2.0 / 3.0 * b.fc.sqrt() * b.b * d {
                cx.add(Severity::Fail, "beams", &item, "11.5.6.9", format!("{what}: Vs = {:.1} kN exceeds 2/3 √f'c bw d: enlarge the section", vs / 1e3));
            }
        }
    }
    cov.push(format!("beams: {} spans: flexure (top and bottom), net strain, minimum steel, bar spacing, shear at both ends, stirrup spacing and minimum area", a.beams.len()));
}
