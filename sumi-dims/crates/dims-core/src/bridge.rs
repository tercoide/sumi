//! From `e3d-design`'s beam results to the detail of each span.

use dims_i18n::{t as tl, tr};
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
    if r.fc <= 0.0 {
        return None; // not concrete: forces only, reported as not dimensioned
    }
    let (b, h, length) = (b * mm, h * mm, r.length * mm);
    let d = h - cover_to_centroid;
    let conc = Concrete { fc: r.fc, fy: c.fy };
    let mut notes = r.warnings.clone();

    // minimum stirrup area per mm of spacing (11.5.5.3): in every zone, not only in the middle
    let av_min = (r.fc.sqrt() / 16.0 * b / c.fy).max(0.33 * b / c.fy);
    // stirrups first: their diameter limits the bars' width
    let zone = |v: f64, sh: &e3d_design::cirsoc::Shear| -> (Stirrup, f64) {
        let st = choose_stirrup(c, sh.av_s.max(av_min), sh.s_max);
        let vu = (v * n).abs();
        let half = 0.5 * sh.phi_vc;
        let z = if vu <= half { 0.0 } else { up50((length / 2.0 * (1.0 - half / vu)).max(d).min(length / 2.0)) };
        (st, z)
    };
    let (st_i, zone_i) = zone(r.v_i, &r.shear_i);
    let (st_f, zone_f) = zone(r.v_f, &r.shear_f);
    // the middle: minimum steel, spacing by Av,min and the larger of the end shears' limits
    let s_mid_max = r.shear_i.s_max.max(r.shear_f.s_max);
    let st_mid = choose_stirrup(c, av_min, s_mid_max);
    let dst = st_i.db.max(st_f.db).max(st_mid.db);

    let mut pick = |f: &e3d_design::cirsoc::Flexure, what: &str| -> Option<Bars> {
        if f.insufficient {
            notes.push(tr!("{}: the section cannot take the moment, enlarge it", what));
            return None;
        }
        if f.as_req <= 0.0 {
            return None;
        }
        match choose_bars(c, f.as_req, b, dst) {
            Some(x) => Some(x),
            None => {
                notes.push(tr!("{}: {:.0} mm² do not fit in two layers", what, f.as_req));
                None
            }
        }
    };
    let bottom = pick(&r.bottom, tl("bottom"));
    let top_i = pick(&r.top_i, tl("top, start"));
    let top_f = pick(&r.top_f, tl("top, end"));
    if r.bottom.c_over_d > 0.375 && !r.bottom.insufficient {
        notes.push(tl("bottom steel: the section is not tension controlled (c/d > 0.375)").into());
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
    Some(BeamDetail { fc: r.fc, d, diagram: Default::default(),
        storey: None,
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

/// A diagram in model units to N and mm.
pub fn scale_diagram(d: &e3d_design::Diagram, mm: f64, n: f64) -> e3d_design::Diagram {
    let f = [n, n, n, n * mm, n * mm, n * mm];
    e3d_design::Diagram {
        x: d.x.iter().map(|x| x * mm).collect(),
        v: d.v.iter().map(|c| std::array::from_fn(|k| c[k].iter().map(|v| v * f[k]).collect())).collect(),
    }
}

/// Plate forces (per unit width: moments in force, shears in force per length) in N and mm.
pub fn scale_plates(p: &[e3d_design::PlateForces], mm: f64, n: f64) -> Vec<e3d_design::PlateForces> {
    p.iter().map(|q| e3d_design::PlateForces { corners: q.corners, v: q.v.iter().map(|v| [v[0] * n, v[1] * n, v[2] * n, v[3] * n / mm, v[4] * n / mm]).collect() }).collect()
}

/// Detail of every rectangular span of a design.
pub fn detail_beams(c: &CodeSet, d: &Design, m: &Model) -> Vec<BeamDetail> {
    let (mm, n) = unit_factors(m);
    let levels = levels(m);
    d.beams
        .iter()
        .filter_map(|r| {
            let mut b = detail_span(c, r, mm, n, d.settings.cover_beam)?;
            b.storey = m.node(&r.from).and_then(|nd| storey_of(&levels, nd.y));
            b.diagram = scale_diagram(&r.diagram, mm, n);
            Some(b)
        })
        .collect()
}

/// Detail of every slab of a design (CIRSOC 201: spacing 7.6.5 and 13.3.2, positive bars to the supports 13.3.3,
/// negative bars past the support's face the larger of 0,3 of the span, d and 12 db).
pub fn detail_slabs(c: &CodeSet, d: &Design, m: &Model) -> Vec<SlabDetail> {
    let (mm, n) = unit_factors(m);
    let levels = levels(m);
    d.slabs
        .iter()
        .filter_map(|r| {
            let h = r.d * mm;
            if h <= 0.0 || r.fc <= 0.0 {
                return None;
            }
            let dmm = h - d.settings.cover_slab;
            let dir = |s: &e3d_design::SlabDir, other: f64| -> SlabDirDetail {
                let span = s.l * mm;
                let (bottom, top_i, top_f) = (choose_slab_bars(c, s.bottom.as_req, h), choose_slab_bars(c, s.top1.as_req, h), choose_slab_bars(c, s.top2.as_req, h));
                // adjacent spans may differ: the longer one governs the extension (13.3.8.2)
                let ext = |bars: &Option<SlabBars>| bars.map(|b| up50((0.3 * span.max(other)).max(dmm).max(12.0 * b.db))).unwrap_or(0.0);
                SlabDirDetail { span, bottom, top_i, top_f, ext_i: ext(&top_i), ext_f: ext(&top_f), shear_ratio: s.shear_ratio }
            };
            let (lx, lz) = (r.x.l * mm, r.z.l * mm);
            let top_db = [r.x.top1, r.x.top2, r.z.top1, r.z.top2].iter().filter_map(|f| choose_slab_bars(c, f.as_req, h)).map(|b| b.db).fold(0.0, f64::max);
            let db = top_db.max(c.bar_diameters[0]);
            let mut notes = r.warnings.clone();
            if r.x.bottom.insufficient || r.z.bottom.insufficient {
                notes.push(tl("a slab direction cannot take the moment: thicken the slab").into());
            }
            notes.push(tl("the bars of the shorter span go in the lower layer; d is taken to the centroid of one layer").into());
            Some(SlabDetail { plates: scale_plates(&r.plates, mm, n),
                // e3d-design names an unnamed slab "L<number>"
                storey: m
                    .slabs
                    .iter()
                    .enumerate()
                    .find(|(i, s)| if s.name.trim().is_empty() { format!("L{}", i + 1) == r.name } else { s.name == r.name })
                    .and_then(|(_, s)| m.node(&s.nodes[0]))
                    .and_then(|n| storey_of(&levels, n.y)),
                name: r.name.clone(),
                h,
                fc: r.fc,
                x: dir(&r.x, lz),
                z: dir(&r.z, lx),
                ld_top: up50(dev_tension(c, r.fc, db, Position::Top, true)),
                ldh: up50(dev_hook(c, r.fc, db)),
                notes,
            })
        })
        .collect()
}

/// The floor levels of a model: the elevations (Y, model units) of its horizontal bars, rounded to a thousandth, lowest
/// first. A storey is the index in this list.
pub fn levels(m: &Model) -> Vec<f64> {
    let mut v: Vec<i64> = Vec::new();
    for b in &m.bars {
        let (Some(a), Some(c)) = (m.node(&b.ni), m.node(&b.nf)) else { continue };
        let l = ((c.x - a.x).powi(2) + (c.y - a.y).powi(2) + (c.z - a.z).powi(2)).sqrt();
        if (c.y - a.y).abs() <= 1e-3 * l.max(1e-9) {
            v.push((a.y * 1000.0).round() as i64);
        }
    }
    v.sort_unstable();
    v.dedup();
    v.into_iter().map(|x| x as f64 / 1000.0).collect()
}

/// The index of the level at elevation `y` (within a thousandth of a model unit), if there is one.
pub fn storey_of(levels: &[f64], y: f64) -> Option<usize> {
    levels.iter().position(|l| (l - y).abs() <= 1.5e-3)
}
