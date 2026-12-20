//! What is odd in the model as it was received: bar kinds that disagree with the geometry, sections that
//! are not what their name says, materials that are not concrete. Written into every report, so the user
//! knows what the program assumed or skipped, and can fix it at the source (the designer or struct3d).

use e3d_core::Model;
use dims_i18n::t as tl;

const COLUMN: i32 = 1;
const BEAM: i32 = 2;
const SLAB: i32 = 3;

fn list(v: &[String]) -> String {
    let shown: Vec<&str> = v.iter().take(6).map(String::as_str).collect();
    format!("{}{}", shown.join(", "), if v.len() > 6 { format!(" … (+{})", v.len() - 6) } else { String::new() })
}

/// "V20x50" -> (200, 500) mm: the two numbers around an "x" in a name, which designers write in centimetres.
fn size_in_name(name: &str) -> Option<(f64, f64)> {
    let l = name.to_lowercase();
    let at = l.find('x')?;
    let a: String = l[..at].chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    let b: String = l[at + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0.0 && b > 0.0).then_some((a * 10.0, b * 10.0))
}

/// The lines of the model check; empty when nothing is odd.
pub fn model(m: &Model) -> Vec<String> {
    let mut out = Vec::new();
    let ends = m.bar_ends_xyz();
    let (mut col_h, mut gen_v, mut gen_h, mut beam_v) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, b) in m.bars.iter().enumerate() {
        let Some((p, q)) = ends[i] else { continue };
        let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
        let vertical = d[1].abs() > 0.7 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        match (b.kind, vertical) {
            (COLUMN, false) => col_h.push(b.handle.clone()),
            (BEAM, true) => beam_v.push(b.handle.clone()),
            (SLAB, _) => {}
            (0, true) => gen_v.push(b.handle.clone()),
            (0, false) => gen_h.push(b.handle.clone()),
            _ => {}
        }
    }
    if !col_h.is_empty() {
        out.push(format!("{} {}", tl("Horizontal bars marked as columns in the file, treated as beams:"), list(&col_h)));
    }
    if !beam_v.is_empty() {
        out.push(format!("{} {}", tl("Vertical bars marked as beams in the file, treated as columns:"), list(&beam_v)));
    }
    if !gen_v.is_empty() {
        out.push(format!("{} {}", tl("Vertical bars of generic kind in the file, treated as columns:"), list(&gen_v)));
    }
    if !gen_h.is_empty() {
        out.push(format!("{} {}", tl("Horizontal bars of generic kind in the file, treated as beams:"), list(&gen_h)));
    }
    let mut seen = std::collections::HashSet::new();
    for b in &m.bars {
        let Some(si) = b.section else { continue };
        if !seen.insert(si) {
            continue;
        }
        let s = &m.sections[si];
        let rect_by_area = s.a > 0.0 && s.b > 0.0 && (s.area - s.a * s.b).abs() <= 1e-6 * s.area.max(1e-12);
        if s.kind != "G-Rectangular" {
            if rect_by_area {
                out.push(format!("{} {}", tl("Section marked as general but it is a rectangle, accepted as rectangular:"), s.name));
            } else {
                out.push(format!("{} {}", tl("Section is not rectangular, its members are not dimensioned:"), s.name));
            }
        }
    }
    // a name that states a size the data do not have: reported as a fact, nothing is changed
    let mut seen = std::collections::HashSet::new();
    let (mm, _) = crate::bridge::unit_factors(m);
    for b in &m.bars {
        let Some(si) = b.section.filter(|si| seen.insert(*si)) else { continue };
        let s = &m.sections[si];
        if let Some((w, h)) = size_in_name(&s.name) {
            let (a, c) = (s.a * mm, s.b * mm);
            let same = |x: f64, y: f64| (x - y).abs() <= 0.02 * y;
            if !(same(a, w) && same(c, h)) && !(same(a, h) && same(c, w)) {
                out.push(format!("{} {} ({:.0} x {:.0} mm)", tl("The name of the section states a size that its data do not have:"), s.name, a, c));
            }
        }
    }
    let mut mats: Vec<String> = m.bars.iter().filter(|b| b.kind != SLAB).map(|b| b.material.clone()).collect();
    mats.sort();
    mats.dedup();
    let other: Vec<String> = mats.into_iter().filter(|n| !e3d_design::is_concrete(n)).collect();
    if !other.is_empty() {
        out.push(format!("{} {}", tl("Material not recognised as concrete (forces only, no reinforcement):"), list(&other)));
    }
    out
}

/// The same lines under a title, for a report or the window; empty when the model is clean.
pub fn lines(m: &Model) -> Vec<String> {
    let v = model(m);
    if v.is_empty() {
        return v;
    }
    let mut out = vec![tl("Model check:").to_string()];
    out.extend(v.into_iter().map(|l| format!("  ! {l}")));
    out
}

/// Why spans and slabs of the design have no reinforcement: the design's own reason for each.
pub fn skipped(d: &e3d_design::Design, beams: &[crate::rebar::BeamDetail], slabs: &[crate::rebar::SlabDetail]) -> Vec<String> {
    let mut out = Vec::new();
    for r in &d.beams {
        if !beams.iter().any(|b| b.beam == r.beam && b.span == r.span) {
            let why = if r.warnings.is_empty() { tl("no reason recorded by the design").to_string() } else { r.warnings.join("; ") };
            out.push(format!("{} {} {} {}: {}", tl("Not dimensioned: beam"), r.beam, tl("span"), r.span, why));
        }
    }
    for r in &d.slabs {
        if !slabs.iter().any(|s| s.name == r.name) {
            let why = if r.warnings.is_empty() { tl("no reason recorded by the design").to_string() } else { r.warnings.join("; ") };
            out.push(format!("{} {}: {}", tl("Not dimensioned: slab"), r.name, why));
        }
    }
    out
}

/// The same lines under a title; empty when everything was dimensioned.
pub fn skipped_lines(d: &e3d_design::Design, beams: &[crate::rebar::BeamDetail], slabs: &[crate::rebar::SlabDetail]) -> Vec<String> {
    let v = skipped(d, beams, slabs);
    if v.is_empty() {
        return v;
    }
    let mut out = vec![tl("Not dimensioned:").to_string()];
    out.extend(v.into_iter().map(|l| format!("  ! {l}")));
    out
}

/// Members without a section, or with a section or material the model does not define. Nothing is calculated
/// until they are fixed: a default would give results for a structure that is not the one designed.
pub fn missing(m: &Model, lib: &e3d_core::MaterialLibrary) -> Vec<String> {
    let mut out = Vec::new();
    let no_section: Vec<String> = m.bars.iter().filter(|b| b.section.and_then(|s| m.sections.get(s)).is_none()).map(|b| b.handle.clone()).collect();
    if !no_section.is_empty() {
        out.push(format!("{} {}", tl("Bars without a section, nothing is calculated:"), list(&no_section)));
    }
    let mut mats: Vec<String> = m.bars.iter().map(|b| b.material.clone()).filter(|n| !lib.materials.iter().any(|x| x.name == *n || x.handle == *n)).collect();
    mats.sort();
    mats.dedup();
    if !mats.is_empty() {
        out.push(format!("{} {}", tl("Materials that are not defined, nothing is calculated:"), list(&mats)));
    }
    out
}
