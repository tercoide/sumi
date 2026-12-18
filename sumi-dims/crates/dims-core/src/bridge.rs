//! From `e3d-design`'s beam results to the detail of each span.

use crate::code::CodeSet;
use crate::rebar::*;
use e3d_core::Model;
use e3d_design::{cirsoc::Concrete, Design, SpanResult};

/// Millimetres per model length unit and newtons per model force unit.
pub fn unit_factors(m: &Model) -> (f64, f64) {
    let n = match m.units.force.to_lowercase().as_str() {
        "tons" => 9806.65,
        "knwt" => 1000.0,
        "pndf" => 4.448_221_6,
        _ => 9.806_65,
    };
    let mm = match m.units.length.to_lowercase().as_str() {
        "cent" => 10.0,
        "inch" => 25.4,
        "feet" => 304.8,
        _ => 1000.0,
    };
    (mm, n)
}

/// Detail of one span; `None` when the section is not rectangular.
pub fn detail_span(c: &CodeSet, r: &SpanResult, mm: f64, n: f64, cover_to_centroid: f64) -> Option<BeamDetail> {
    let (b, h) = r.bh?;
    let (b, h, length) = (b * mm, h * mm, r.length * mm);
    let d = h - cover_to_centroid;
    let conc = Concrete { fc: r.fc, fy: c.fy };
    let mut notes = r.warnings.clone();

    // stirrups first: their diameter limits the bars' width
    let zone = |v: f64, sh: &e3d_design::cirsoc::Shear| -> (Stirrup, f64) {
        let st = choose_stirrup(c, sh.av_s, sh.s_max);
        let vu = (v * n).abs();
        let half = 0.5 * sh.phi_vc;
        let z = if vu <= half { 0.0 } else { up50((length / 2.0 * (1.0 - half / vu)).max(d).min(length / 2.0)) };
        (st, z)
    };
    let (st_i, zone_i) = zone(r.v_i, &r.shear_i);
    let (st_f, zone_f) = zone(r.v_f, &r.shear_f);
    // the middle: minimum steel, spacing by Av,min and the larger of the end shears' limits
    let av_min = (r.fc.sqrt() / 16.0 * b / c.fy).max(0.33 * b / c.fy);
    let s_mid_max = r.shear_i.s_max.max(r.shear_f.s_max);
    let st_mid = choose_stirrup(c, av_min, s_mid_max);
    let dst = st_i.db.max(st_f.db).max(st_mid.db);

    let mut pick = |f: &e3d_design::cirsoc::Flexure, what: &str| -> Option<Bars> {
        if f.insufficient {
            notes.push(format!("{what}: the section cannot take the moment, enlarge it"));
            return None;
        }
        if f.as_req <= 0.0 {
            return None;
        }
        match choose_bars(c, f.as_req, b, dst) {
            Some(x) => Some(x),
            None => {
                notes.push(format!("{what}: {:.0} mm² do not fit in two layers", f.as_req));
                None
            }
        }
    };
    let bottom = pick(&r.bottom, "bottom");
    let top_i = pick(&r.top_i, "top, start");
    let top_f = pick(&r.top_f, "top, end");
    if r.bottom.c_over_d > 0.375 && !r.bottom.insufficient {
        notes.push("bottom steel: the section is not tension controlled (c/d > 0.375)".into());
    }
    let _ = conc;

    // top bars past the support's face: the larger of a third of the span, d and 12 db (12.12.3)
    let ext = |bars: &Option<Bars>| -> f64 {
        bars.as_ref().map(|x| up50((length / 3.0).max(d).max(12.0 * x.db))).unwrap_or(0.0)
    };
    let anchor = bottom
        .as_ref()
        .map(|x| dev_tension(c, r.fc, x.db, Position::Other, true))
        .unwrap_or(0.0);
    Some(BeamDetail {
        beam: r.beam.clone(),
        span: r.span,
        length,
        b,
        h,
        top_len_i: ext(&top_i),
        top_len_f: ext(&top_f),
        bottom,
        top_i,
        top_f,
        bottom_anchor: up50(anchor),
        stirrup_i: st_i,
        stirrup_mid: st_mid,
        stirrup_f: st_f,
        zone_i,
        zone_f,
        notes,
    })
}

/// Detail of every rectangular span of a design.
pub fn detail_beams(c: &CodeSet, d: &Design, m: &Model) -> Vec<BeamDetail> {
    let (mm, n) = unit_factors(m);
    d.beams.iter().filter_map(|r| detail_span(c, r, mm, n, d.settings.cover_beam)).collect()
}
