//! Slabs: spacing, minimum steel and shear of the detail, and that the bars are what their area says.

use crate::{Ctx, Severity};
use dims_core::analysis::Analysis;
use std::f64::consts::PI;

pub fn check(cx: &mut Ctx, a: &Analysis, cov: &mut Vec<String>) {
    for s in &a.slabs {
        for (name, dir) in [("x", &s.x), ("z", &s.z)] {
            let item = format!("{} direction {name}", s.name);
            for (what, bars) in [("bottom", &dir.bottom), ("top at the start", &dir.top_i), ("top at the end", &dir.top_f)] {
                let Some(b) = bars else { continue };
                // 13.3.2: at most twice the thickness; 7.12.2.2 for shrinkage: five times and 450 mm
                if b.s > 2.0 * s.h + 0.5 || b.s > 450.0 {
                    cx.add(Severity::Fail, "slabs", &item, "13.3.2", format!("{what}: bars at {:.0} mm, the limit is {:.0} mm (2 h)", b.s, 2.0 * s.h));
                } else {
                    cx.add(Severity::Pass, "slabs", &item, "13.3.2", String::new());
                }
                let per_m = PI * b.db * b.db / 4.0 * 1000.0 / b.s;
                if (per_m - b.area).abs() > 0.02 * per_m {
                    cx.add(Severity::Fail, "slabs", &item, "—", format!("{what}: Ø{:.0} c/{:.0} gives {per_m:.0} mm²/m, the detail says {:.0}", b.db, b.s, b.area));
                }
                // 7.12.2.1: 0,0018 of the gross section for fy = 420 MPa (0,0020 below 420 for ADN 220 / 0,0018 x 420 / fy above)
                let rho = if (cx.code.fy - 420.0).abs() < 1.0 { 0.0018 } else if cx.code.fy < 420.0 { 0.0020 } else { (0.0018 * 420.0 / cx.code.fy).max(0.0014) };
                let min = rho * 1000.0 * s.h;
                if b.area < min - 1e-6 {
                    cx.add(Severity::Fail, "slabs", &item, "7.12.2.1", format!("{what}: {:.0} mm²/m is below the minimum {min:.0}", b.area));
                } else {
                    cx.add(Severity::Pass, "slabs", &item, "7.12.2.1", String::new());
                }
            }
            if dir.shear_ratio > 1.0 + 1e-9 {
                cx.add(Severity::Fail, "slabs", &item, "11.12", format!("shear Vu/φVc = {:.2}: the slab has no stirrups, make it thicker", dir.shear_ratio));
            } else {
                cx.add(Severity::Pass, "slabs", &item, "11.12", String::new());
            }
        }
    }
    cov.push(format!("slabs: {} slabs, both directions: bar spacing, minimum steel, bars against their area, shear ratio (the bending moments of the plates are not re-derived)", a.slabs.len()));
}
