//! Columns: the strain-compatibility interaction of the auditor (its own scan of the neutral axis, load contour for the two
//! axes) against the demand, and the geometric rules.

use crate::{norm, Ctx, Severity};
use dims_core::analysis::Analysis;
use std::f64::consts::PI;

pub fn check(cx: &mut Ctx, a: &Analysis, cov: &mut Vec<String>) {
    let fy = cx.code.fy;
    for k in &a.columns {
        let item = k.bar.clone();
        let ab = PI * k.db * k.db / 4.0;
        let ast = k.bars.len() as f64 * ab;
        let ag = k.dy * k.dz;
        if (ast - k.ast).abs() > 0.01 * ast {
            cx.add(Severity::Fail, "columns", &item, "—", format!("{} bars Ø{:.0} are {ast:.0} mm² and the detail says {:.0} mm²", k.bars.len(), k.db, k.ast));
        }
        let rho = ast / ag;
        if !(0.01..=0.08).contains(&rho) {
            cx.add(Severity::Fail, "columns", &item, "10.9.1", format!("steel ratio {:.2} % is outside 1 % to 8 %", 100.0 * rho));
        } else {
            cx.add(Severity::Pass, "columns", &item, "10.9.1", String::new());
        }
        cx.le("columns", &item, "10.3.6.2", "axial load against φPn,max", k.pu / 1e3, norm::column_pmax(k.fc, fy, ag, ast) / 1e3, "kN");
        // 7.6.3: clear distance between bars of at least max(1,5 db, 40 mm)
        let gap = k.bars.iter().enumerate().flat_map(|(i, p)| k.bars[i + 1..].iter().map(move |q| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt())).fold(f64::INFINITY, f64::min) - k.db;
        if gap < (1.5 * k.db).max(40.0) - 0.5 {
            cx.add(Severity::Fail, "columns", &item, "7.6.3", format!("clear distance {gap:.0} mm, needed {:.0} mm", (1.5 * k.db).max(40.0)));
        } else {
            cx.add(Severity::Pass, "columns", &item, "7.6.3", String::new());
        }
        // 7.10.5.2: tie spacing
        let smax = (16.0 * k.db).min(48.0 * k.ties.db).min(k.dy.min(k.dz));
        if k.ties.s > smax + 0.5 {
            cx.add(Severity::Fail, "columns", &item, "7.10.5.2", format!("ties at {:.0} mm, the limit is {smax:.0} mm", k.ties.s));
        } else {
            cx.add(Severity::Pass, "columns", &item, "7.10.5.2", String::new());
        }
        // 7.10.5.1: tie diameter of Tabla 7.10.5.1
        let want = if k.db <= 16.0 { 6.0 } else if k.db <= 25.0 { 8.0 } else if k.db <= 32.0 { 10.0 } else { 12.0 };
        if k.ties.db < want - 0.01 {
            cx.add(Severity::Fail, "columns", &item, "7.10.5.1", format!("ties Ø{:.0} for bars Ø{:.0}: at least Ø{want:.0}", k.ties.db, k.db));
        }
        // interaction: both axes with the auditor's own strain compatibility, load contour with exponent 1,5
        let about_z = norm::scan(k.fc, fy, k.dy, k.dz, &k.bars.iter().map(|b| b.0).collect::<Vec<_>>(), ab);
        let about_y = norm::scan(k.fc, fy, k.dz, k.dy, &k.bars.iter().map(|b| b.1).collect::<Vec<_>>(), ab);
        let cap = |s: &[(f64, f64, f64)]| norm::moment_at(s, k.pu).unwrap_or_else(|| if k.pu <= 0.0 { s.first().map_or(0.0, |p| p.1) } else { 0.0 });
        let (mnz, mny) = (cap(&about_z), cap(&about_y));
        let (uz, uy) = (if mnz > 0.0 { k.mz.abs() / mnz } else { f64::INFINITY }, if mny > 0.0 { k.my.abs() / mny } else { f64::INFINITY });
        let u = if k.mz.abs() < 1.0 { uy } else if k.my.abs() < 1.0 { uz } else { (uz.powf(1.5) + uy.powf(1.5)).powf(1.0 / 1.5) };
        let verdict = if u > 1.10 { Severity::Fail } else if u > 1.0 { Severity::Warn } else { Severity::Pass };
        cx.add(verdict, "columns", &item, "10.2", format!("interaction at Pu = {:.0} kN: Mz {:.1} / φMnz {:.1} kN·m, My {:.1} / φMny {:.1} kN·m, combined {u:.2} (the design says {:.2})", k.pu / 1e3, k.mz.abs() / 1e6, mnz / 1e6, k.my.abs() / 1e6, mny / 1e6, k.ratio));
        if k.ratio <= 1.0 && u > 1.25 * k.ratio + 0.15 {
            cx.add(Severity::Warn, "columns", &item, "10.2", format!("the design finds {:.2} and the audit {u:.2}: the two methods disagree", k.ratio));
        }
    }
    cov.push(format!("columns: {} columns: steel ratio, φPn,max, bar and tie spacing, tie diameter, interaction by strain compatibility on both axes (the magnified moments are taken from the design)", a.columns.len()));
}
