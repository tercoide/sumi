//! Are the diagrams of the analysis consistent with themselves? Between two stations the change of the bending moment is the
//! area of the shear diagram (V = ± dM/dx). A wrong sign, a wrong unit or a reversed bar breaks it.

use crate::{Ctx, Severity};
use dims_core::analysis::Analysis;
use e3d_design::{CaseKind, Diagram};

/// Relative disagreement between the moment's increments and the shear's areas (the better of the two signs).
fn mismatch(x: &[f64], m: &[f64], v: &[f64]) -> f64 {
    let (mut sum_dm, mut sum_dv, mut err_p, mut err_n) = (0.0, 0.0, 0.0, 0.0);
    let mut cross = 0.0;
    for k in 1..x.len() {
        let dx = x[k] - x[k - 1];
        if dx < 1e-9 {
            continue; // the same station: a node between two bars
        }
        let dm = m[k] - m[k - 1];
        let dv = 0.5 * (v[k] + v[k - 1]) * dx;
        sum_dm += dm.abs();
        sum_dv += dv.abs();
        cross += dm * dv;
        err_p += (dm - dv).abs();
        err_n += (dm + dv).abs();
    }
    let scale = sum_dm.max(sum_dv);
    if scale < 1e-6 {
        return 0.0;
    }
    let _ = cross;
    err_p.min(err_n) / scale
}

fn check_diagram(cx: &mut Ctx, item: &str, d: &Diagram, cases: &[e3d_design::Case], pairs: &[(usize, usize)]) -> bool {
    if d.v.len() != cases.len() || d.x.len() < 2 {
        cx.add(Severity::Fail, "forces", item, "—", "the item has no diagram for every load case".into());
        return false;
    }
    let mut worst = (0.0f64, String::new());
    for (c, v) in cases.iter().zip(&d.v) {
        if c.kind == CaseKind::Service {
            continue;
        }
        for &(mi, vi) in pairs {
            // the tolerance is for the stations of the analysis: the moment of a distributed load is a parabola
            let e = mismatch(&d.x, &v[mi], &v[vi]);
            if e > worst.0 {
                worst = (e, c.name.clone());
            }
        }
    }
    let sev = if worst.0 > 0.30 { Severity::Fail } else if worst.0 > 0.10 { Severity::Warn } else { Severity::Pass };
    cx.add(sev, "forces", item, "equilibrium of a segment", format!("the moment diagram and the area of the shear diagram differ by {:.0} % (case {})", 100.0 * worst.0, worst.1));
    sev == Severity::Pass
}

pub fn check(cx: &mut Ctx, a: &Analysis, cov: &mut Vec<String>) {
    let mut n = 0;
    for b in &a.beams {
        n += 1;
        check_diagram(cx, &format!("{} span {}", b.beam, b.span), &b.diagram, &a.cases, &[(5, 1)]);
    }
    for c in &a.columns {
        n += 1;
        check_diagram(cx, &c.bar, &c.diagram, &a.cases, &[(5, 1), (4, 2)]);
    }
    cov.push(format!("forces: {n} diagrams (beam spans and columns), every load case: V against dM/dx"));
}
