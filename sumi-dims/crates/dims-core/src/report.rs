//! Text of the joint results, shared by the command line and the window.

use crate::code::CodeSet;
use crate::joints::Plate;
use crate::columns::ColumnDetail;
use crate::rebar::{BeamDetail, Bars, SlabBars, SlabDetail};
use crate::steel::{BaseJoint, TabJoint};
use dims_i18n::{t, tr};

/// The lines describing a beam-end joint.
pub fn tab_lines(tj: &TabJoint) -> Vec<String> {
    let mut l: Vec<String> = Vec::new();
    l.push(tr!(
        "{} {} (node {}, {}) to {}: Vu {:.1} kN, Nu {:.1} kN [{}]",
        tj.beam, t(tj.end), tj.node, tj.profile, tj.supports.join("+"), tj.demand.vu / 1e3, tj.demand.nu / 1e3, tj.demand.combo
    ));
    match (&tj.result, &tj.moment) {
        (Some(Ok(s)), _) => l.push(tr!(
            "  shear tab: {} x M{} {}, pitch {:.0}, edge {:.0}; plate {:.0} x {:.0} x {:.0} mm; fillet {:.0} mm both sides; governs: {} {:.2}",
            s.n, s.d, s.grade, s.pitch, s.edge, s.plate_t, s.plate_h, s.plate_w, s.weld_leg, s.governing().0, s.governing().1
        )),
        (_, Some(Ok(p))) => {
            let rows = if p.kind == Plate::Stiffened8 { tr!(", rows {:.0} apart", p.pitch) } else { String::new() };
            l.push(tr!(
                "  moment end plate {}: {} x M{} {} ({} in tension, {} in shear); plate {:.0} x {:.0} x {:.0} mm, gauge {:.0}, bolt lines {:.0} mm from the flange{}; Ff {:.0} kN",
                p.kind.label(), p.bolts(), p.d, p.grade, p.kind_tension(), p.shear_bolts, p.plate_t, p.plate_w, p.plate_h, p.gauge, p.pf, rows, p.ff / 1e3
            ));
            if let Some(s) = &p.stiffener {
                l.push(tr!("  stiffener: triangular {:.0} mm thick, {:.0} high x {:.0} long, on the tension flange", s.t, s.h, s.l));
            }
            let flange = match p.flange_weld {
                Some(w) => tr!("fillet {:.0} mm both faces", w),
                None => t("full penetration").to_string(),
            };
            l.push(tr!("  welds: flange {}, web fillet {:.0} mm; governs: {} {:.2}", flange, p.web_weld, p.governing().0, p.governing().1));
            for (n, r) in p.column_checks.iter().filter(|x| x.1 > 1.0) {
                l.push(tr!("  column: {} {:.2}", n, r));
            }
            if let Some(f) = &p.column_fix {
                if let Some((tt, w)) = f.continuity {
                    l.push(tr!("  column fix: continuity plates {:.0} mm x {:.0} mm wide, a pair at each beam flange", tt, w));
                }
                if let Some(d) = f.doubler {
                    l.push(tr!("  column fix: web doubler plate(s) {:.0} mm thick in total", d));
                }
            }
            for n in &p.notes {
                l.push(format!("  ! {n}"));
            }
        }
        (Some(Err(e)), _) | (_, Some(Err(e))) => l.push(format!("  ! {e}")),
        _ => {}
    }
    for n in &tj.notes {
        l.push(format!("  ! {n}"));
    }
    l
}

/// The lines describing a column base.
pub fn base_lines(b: &BaseJoint) -> Vec<String> {
    let mut l: Vec<String> = Vec::new();
    l.push(tr!(
        "base of {} at node {} ({}): Pu {:.1} kN, min {:.1} kN, Vu {:.1} kN [{}]",
        b.column, b.node, b.profile, b.demand.nu / 1e3, b.p_min / 1e3, b.demand.vu / 1e3, b.demand.combo
    ));
    match &b.result {
        Ok(p) => {
            l.push(tr!("  plate {:.0} x {:.0} x {:.0} mm; φPp {:.0} kN; friction {:.1} kN", p.n, p.b, p.t, p.phi_pp / 1e3, p.friction / 1e3));
            for n in &p.notes {
                l.push(format!("  ! {n}"));
            }
        }
        Err(e) => l.push(format!("  ! {e}")),
    }
    for n in &b.notes {
        l.push(format!("  ! {n}"));
    }
    l
}

fn bars(b: &Option<Bars>) -> String {
    b.as_ref().map(|x| x.label()).filter(|s| !s.is_empty()).unwrap_or_else(|| "-".into())
}

/// The lines describing a beam span.
pub fn beam_lines(d: &BeamDetail) -> Vec<String> {
    let mut v = vec![
        tr!("{} span {}: {:.0} x {:.0} mm, L {:.0} mm", d.beam, d.span, d.b, d.h, d.length),
        tr!("  bottom {} (anchorage {:.0} mm into each support)", bars(&d.bottom), d.bottom_anchor),
        tr!("  top at the start {} for {:.0} mm past the face; at the end {} for {:.0} mm", bars(&d.top_i), d.top_len_i, bars(&d.top_f), d.top_len_f),
        tr!(
            "  stirrups {} for {:.0} mm at the start, {} in the middle, {} for {:.0} mm at the end",
            d.stirrup_i.label(), d.zone_i, d.stirrup_mid.label(), d.stirrup_f.label(), d.zone_f
        ),
    ];
    v.extend(d.notes.iter().map(|n| format!("  ! {n}")));
    v
}

/// The lines describing a slab.
pub fn slab_lines(s: &SlabDetail) -> Vec<String> {
    let lab = |b: &Option<SlabBars>| b.map(|b| b.label()).unwrap_or_else(|| "-".into());
    let mut v = vec![tr!("{}: slab {:.0} x {:.0} mm, h {:.0} mm, f'c {:.0} MPa", s.name, s.x.span, s.z.span, s.h, s.fc)];
    for (n, d) in [("x", &s.x), ("z", &s.z)] {
        v.push(tr!(
            "  {}: bottom {}; top {} past the face {:.0} mm / {} {:.0} mm; Vu/φVc {:.2}",
            n, lab(&d.bottom), lab(&d.top_i), d.ext_i, lab(&d.top_f), d.ext_f, d.shear_ratio
        ));
    }
    v.push(tr!("  top bars: ld {:.0} mm, with a hook {:.0} mm", s.ld_top, s.ldh));
    v.extend(s.notes.iter().map(|n| format!("  ! {n}")));
    v
}

/// The lines describing a column.
pub fn column_lines(d: &ColumnDetail) -> Vec<String> {
    let slender = if d.slender { t(", slender") } else { "" };
    let mut v = vec![
        tr!("{} ({}-{}): {:.0} x {:.0} mm, f'c {:.0} MPa, lu {:.0} mm", d.bar, d.nodes.0, d.nodes.1, d.dy, d.dz, d.fc, d.lu),
        tr!(
            "  {} Ø{:.0} ({:.0} mm², {:.2} %), ties Ø{:.0} c/{:.0} + {} cross-tie(s) in y, {} in z",
            d.bars.len(), d.db, d.ast, 100.0 * d.rho, d.ties.db, d.ties.s, d.ties.cross_y, d.ties.cross_z
        ),
        tr!(
            "  Pu {:.0} kN, Mz {:.1} / My {:.1} kN·m magnified (δ {:.2} / {:.2}{}), demand/capacity {:.2} ({})",
            d.pu / 1e3, d.mz / 1e6, d.my / 1e6, d.delta_z, d.delta_y, slender, d.ratio, d.combo
        ),
        tr!("  laps: compression {:.0} mm, tension (class B) {:.0} mm", d.lap_compression, d.lap_tension),
    ];
    v.extend(d.notes.iter().map(|n| format!("  ! {n}")));
    v
}

/// The lines that open every report: which rule set and which standards the results follow.
pub fn header(c: &CodeSet) -> Vec<String> {
    let mut v = vec![tr!("Rule set: {} ({}), {}", c.country, c.id, c.name)];
    for n in &c.normative {
        v.push(tr!("Normative: {}", n));
    }
    v.push(tr!("Materials: reinforcement fy {:.0} MPa, stirrups fy {:.0} MPa", c.fy, c.fy_stirrup));
    v
}
