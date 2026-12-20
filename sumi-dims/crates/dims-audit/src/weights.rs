//! The bar schedule: does it add up, and is the amount of steel plausible for the concrete?

use crate::{Ctx, Severity};
use dims_core::analysis::Analysis;
use std::f64::consts::PI;

pub fn check(cx: &mut Ctx, a: &Analysis, cov: &mut Vec<String>) {
    let s = &a.schedule;
    // every mark's quantity is the sum of its lines
    for m in &s.marks {
        let sum: u32 = s.lines.iter().filter(|l| l.mark == m.mark).map(|l| l.n).sum();
        if sum != m.n {
            cx.add(Severity::Fail, "schedule", &format!("mark {}", m.mark), "—", format!("the lines add up to {sum} bars and the mark says {}", m.n));
        } else {
            cx.add(Severity::Pass, "schedule", &format!("mark {}", m.mark), "—", String::new());
        }
    }
    // weight recomputed: area x length x 7850 kg/m³
    let total: f64 = s.marks.iter().map(|m| m.n as f64 * m.length / 1000.0 * PI * m.db * m.db / 4.0 * 1e-6 * 7850.0).sum();
    let mut sev = Severity::Pass;
    if (total - s.total_weight()).abs() > 1e-3 * total.max(1.0) {
        sev = Severity::Fail;
    }
    cx.add(sev, "schedule", "total", "—", format!("recomputed weight {total:.1} kg, schedule {:.1} kg", s.total_weight()));
    // the storeys add up to the project
    if !s.levels.is_empty() {
        let by: f64 = s.storeys().into_iter().map(|st| s.storey_weight(st)).sum();
        cx.add(if (by - total).abs() > 1e-3 * total.max(1.0) { Severity::Fail } else { Severity::Pass }, "schedule", "storeys", "—", format!("the storeys add up to {by:.1} kg of {total:.1} kg"));
        let lost = s.lines.iter().filter(|l| l.storey.is_none()).count();
        if lost > 0 {
            cx.add(Severity::Warn, "schedule", "storeys", "—", format!("{lost} lines belong to no storey"));
        }
    }
    // plausibility: kg of steel per m³ of concrete of the elements (beams, slabs, columns)
    let vol: f64 = a.beams.iter().map(|b| b.b * b.h * b.length).sum::<f64>() / 1e9 + a.slabs.iter().map(|s| s.h * s.x.span * s.z.span).sum::<f64>() / 1e9 + a.columns.iter().map(|k| k.dy * k.dz * k.lu).sum::<f64>() / 1e9;
    if vol > 0.0 {
        let q = total / vol;
        let sev = if !(40.0..=250.0).contains(&q) { Severity::Warn } else { Severity::Pass };
        cx.add(sev, "schedule", "steel per volume", "—", format!("{q:.0} kg of steel per m³ of concrete ({vol:.0} m³): usual reinforced concrete frames lie between 40 and 250"));
    }
    cov.push(format!("schedule: {} marks, {} lines: quantities, weight, storeys, steel per m³", s.marks.len(), s.lines.len()));
}
