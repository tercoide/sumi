//! Text of the joint results, shared by the command line and the window.

use crate::joints::Plate;
use crate::steel::{BaseJoint, TabJoint};

macro_rules! p {
    ($v:expr, $($a:tt)*) => { $v.push(format!($($a)*)) };
}

/// The lines describing a beam-end joint.
pub fn tab_lines(t: &TabJoint) -> Vec<String> {
    let mut l: Vec<String> = Vec::new();
    p!(l, 
        "{} {} (node {}, {}) to {}: Vu {:.1} kN, Nu {:.1} kN [{}]",
        t.beam, t.end, t.node, t.profile, t.supports.join("+"), t.demand.vu / 1e3, t.demand.nu / 1e3, t.demand.combo
    );
    match (&t.result, &t.moment) {
        (Some(Ok(s)), _) => p!(l, 
            "  shear tab: {} x M{} {}, pitch {:.0}, edge {:.0}; plate {:.0} x {:.0} x {:.0} mm; fillet {:.0} mm both sides; governs: {} {:.2}",
            s.n, s.d, s.grade, s.pitch, s.edge, s.plate_t, s.plate_h, s.plate_w, s.weld_leg, s.governing().0, s.governing().1
        ),
        (_, Some(Ok(p))) => {
            p!(l, 
                "  moment end plate {}: {} x M{} {} ({} in tension, {} in shear); plate {:.0} x {:.0} x {:.0} mm, gauge {:.0}, bolt lines {:.0} mm from the flange{}; Ff {:.0} kN",
                p.kind.label(), p.bolts(), p.d, p.grade, p.kind_tension(), p.shear_bolts, p.plate_t, p.plate_w, p.plate_h, p.gauge, p.pf,
                if p.kind == Plate::Stiffened8 { format!(", rows {:.0} apart", p.pitch) } else { String::new() },
                p.ff / 1e3
            );
            if let Some(s) = &p.stiffener {
                p!(l, "  stiffener: triangular {:.0} mm thick, {:.0} high x {:.0} long, on the tension flange", s.t, s.h, s.l);
            }
            p!(l, 
                "  welds: flange {}, web fillet {:.0} mm; governs: {} {:.2}",
                p.flange_weld.map(|l| format!("fillet {l:.0} mm both faces")).unwrap_or_else(|| "full penetration".into()),
                p.web_weld,
                p.governing().0,
                p.governing().1
            );
            for (n, r) in p.column_checks.iter().filter(|x| x.1 > 1.0) {
                p!(l, "  column: {n} {r:.2}");
            }
            if let Some(f) = &p.column_fix {
                if let Some((t, w)) = f.continuity {
                    p!(l, "  column fix: continuity plates {t:.0} mm x {w:.0} mm wide, a pair at each beam flange");
                }
                if let Some(d) = f.doubler {
                    p!(l, "  column fix: web doubler plate(s) {d:.0} mm thick in total");
                }
            }
            for n in &p.notes {
                p!(l, "  ! {n}");
            }
        }
        (Some(Err(e)), _) | (_, Some(Err(e))) => p!(l, "  ! {e}"),
        _ => {}
    }
    for n in &t.notes {
        p!(l, "  ! {n}");
    }
    l
}

/// The lines describing a column base.
pub fn base_lines(b: &BaseJoint) -> Vec<String> {
    let mut l: Vec<String> = Vec::new();
    p!(l, 
        "base of {} at node {} ({}): Pu {:.1} kN, min {:.1} kN, Vu {:.1} kN [{}]",
        b.column, b.node, b.profile, b.demand.nu / 1e3, b.p_min / 1e3, b.demand.vu / 1e3, b.demand.combo
    );
    match &b.result {
        Ok(p) => {
            p!(l, "  plate {:.0} x {:.0} x {:.0} mm; φPp {:.0} kN; friction {:.1} kN", p.n, p.b, p.t, p.phi_pp / 1e3, p.friction / 1e3);
            for n in &p.notes {
                p!(l, "  ! {n}");
            }
        }
        Err(e) => p!(l, "  ! {e}"),
    }
    for n in &b.notes {
        p!(l, "  ! {n}");
    }
    l
}
