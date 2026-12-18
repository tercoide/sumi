//! Steel connections of a sumi-struct3d model: solves the strength combinations, takes the envelope of the end
//! forces of every steel beam and of the reactions under the columns, and designs the joint at each.

use dims_i18n::{t as tl, tr};
use crate::bridge::unit_factors;
use crate::code::CodeSet;
use crate::joints::{self, BasePlate, EndPlate, ISection, ShearTab, TabInput};
use e3d_core::profiles::{self, Profile};
use e3d_core::{MaterialLibrary, Model};
use e3d_design::ComboKind;
use e3d_solver::Options;
use std::collections::HashMap;

/// The catalogue profile of a section (its name, with STAAD's "-1" suffix removed when needed).
pub fn profile_of(m: &Model, bar: usize) -> Option<&'static Profile> {
    let s = m.section(m.bars.get(bar)?.section)?;
    if s.kind != "Perfil" && !s.name.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    profiles::exact(&s.name).or_else(|| {
        let (head, tail) = s.name.rsplit_once('-')?;
        tail.chars().all(|c| c.is_ascii_digit()).then(|| profiles::exact(head)).flatten()
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Demand {
    pub vu: f64,
    pub nu: f64,
    pub mu: f64,
    pub combo: String,
}

#[derive(Debug, Clone)]
pub struct TabJoint {
    pub beam: String,
    pub end: &'static str,
    pub node: String,
    pub profile: String,
    pub section: ISection,
    pub column_section: Option<ISection>,
    /// The bars it frames into.
    pub supports: Vec<String>,
    pub demand: Demand,
    /// The shear tab, for a simple joint.
    pub result: Option<Result<ShearTab, String>>,
    /// The end plate, for a joint that carries the moment.
    pub moment: Option<Result<EndPlate, String>>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BaseJoint {
    pub node: String,
    pub column: String,
    pub profile: String,
    pub section: ISection,
    pub demand: Demand,
    /// Smallest vertical reaction (negative: uplift), N.
    pub p_min: f64,
    pub result: Result<BasePlate, String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Joints {
    pub tabs: Vec<TabJoint>,
    pub bases: Vec<BaseJoint>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Options2 {
    pub grade: String,
    /// Eccentricity of the bolt line (mm).
    pub e: f64,
    /// f'c of the footings under the base plates (MPa).
    pub pedestal_fc: f64,
    /// Design a moment connection where the analysis has a moment above `moment_ratio` of the beam's plastic moment.
    pub moment: bool,
    pub moment_ratio: f64,
}

impl Default for Options2 {
    fn default() -> Self {
        Options2 { grade: "A325".into(), e: 50.0, pedestal_fc: 21.0, moment: true, moment_ratio: 0.10 }
    }
}

fn is_column(m: &Model, bar: usize) -> bool {
    let b = &m.bars[bar];
    let (Some(i), Some(f)) = (m.node(&b.ni), m.node(&b.nf)) else { return false };
    let (dx, dy, dz) = (f.x - i.x, f.y - i.y, f.z - i.z);
    dy.abs() > 0.7 * (dx * dx + dy * dy + dz * dz).sqrt()
}

fn dir(m: &Model, bar: usize) -> Option<[f64; 3]> {
    let b = &m.bars[bar];
    let (i, f) = (m.node(&b.ni)?, m.node(&b.nf)?);
    let d = [f.x - i.x, f.y - i.y, f.z - i.z];
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (l > 0.0).then(|| [d[0] / l, d[1] / l, d[2] / l])
}

fn collinear(m: &Model, a: usize, b: usize) -> bool {
    match (dir(m, a), dir(m, b)) {
        (Some(p), Some(q)) => (p[0] * q[0] + p[1] * q[1] + p[2] * q[2]).abs() > 0.995,
        _ => false,
    }
}

pub fn design(m: &Model, lib: &MaterialLibrary, c: &CodeSet, o: &Options2) -> Result<Joints, String> {
    let opts = Options::default();
    let (combos, _) = e3d_design::default_combos(m);
    let dm = e3d_design::with_combos(m, &combos);
    let p = e3d_solver::prepare(&dm, lib, &opts).map_err(|e| e.to_string())?;
    let ult: Vec<_> = combos.iter().filter(|c| c.kind == ComboKind::Ultimate).collect();
    let ids: Vec<i32> = ult.iter().map(|c| c.id).collect();
    let mut res = Vec::new();
    for r in e3d_solver::solve_all(&p, &ids, &opts) {
        res.push(r.map_err(|e| e.to_string())?);
    }
    let (mm, n) = unit_factors(m);
    let mut out = Joints::default();

    // bars at each node
    let mut at_node: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, b) in m.bars.iter().enumerate() {
        at_node.entry(b.ni.as_str()).or_default().push(i);
        at_node.entry(b.nf.as_str()).or_default().push(i);
    }

    for (bi, bar) in m.bars.iter().enumerate() {
        let Some(prof) = profile_of(m, bi) else { continue };
        if is_column(m, bi) {
            continue;
        }
        for (end, node) in [("start", &bar.ni), ("end", &bar.nf)] {
            let others: Vec<usize> = at_node[node.as_str()].iter().copied().filter(|&j| j != bi).collect();
            if others.is_empty() {
                continue; // free end (or a support: not a framed connection)
            }
            // the same member split by a node: a splice or nothing, not a framed connection
            if others.iter().all(|&j| !is_column(m, j) && collinear(m, bi, j)) {
                out.notes.push(tr!("{} {} (node {}): continues in {}: no framed connection (splice, if the member is spliced there)", bar.handle, tl(end), node, m.bars[others[0]].handle));
                continue;
            }
            let mut d = Demand { vu: 0.0, nu: 0.0, mu: 0.0, combo: String::new() };
            for (cmb, r) in ult.iter().zip(&res) {
                let f = &r.end_forces[bi];
                let f = if end == "start" { f.ni } else { f.nf };
                let vu = f[1].abs().max(f[2].abs()) * n;
                if vu > d.vu {
                    d.vu = vu;
                    d.combo = cmb.name.clone();
                }
                d.nu = d.nu.max(f[0].abs() * n);
                d.mu = d.mu.max(f[4].abs().max(f[5].abs()) * n * mm);
            }
            let mut notes = vec![];
            let beam_sec = ISection::of_profile(&prof.name, prof.h, prof.b, prof.tw, prof.area);
            let col_sec = others.iter().copied().filter(|&j| is_column(m, j)).find_map(|j| profile_of(m, j)).map(|p| ISection::of_profile(&p.name, p.h, p.b, p.tw, p.area));
            let simple = bar.releases == 4 || (bar.releases == 1 && end == "start") || (bar.releases == 2 && end == "end");
            let (h_mm, tw) = (prof.h * 10.0, prof.tw * 10.0);
            let mp = 0.9 * c.plate_fy * 1.14 * prof.wz * 1000.0; // plastic moment, major axis, from the elastic modulus
            let rigid = !simple && o.moment && d.mu > o.moment_ratio * mp;
            let (mut result, mut moment) = (None, None);
            if rigid {
                moment = Some(joints::end_plate(c, d.mu, d.vu, &beam_sec, col_sec.as_ref(), &o.grade));
            } else {
                if !simple && d.mu > 0.0 {
                    notes.push(tr!(
                        "the analysis has Mu = {:.1} kN·m at this end, {:.0} % of the beam's Mp: designed as a simple joint; release the end in the model if that is the intent",
                        d.mu / 1e6,
                        100.0 * d.mu / mp
                    ));
                }
                result = Some(joints::shear_tab(c, &TabInput { vu: d.vu, nu: d.nu, t_web: tw, h_beam: h_mm, e: o.e }, &o.grade));
            }
            let supports = others.iter().map(|&j| m.bars[j].handle.clone()).collect();
            out.tabs.push(TabJoint { beam: bar.handle.clone(), end, node: node.clone(), profile: prof.name.clone(), section: beam_sec, column_section: col_sec, supports, demand: d, result, moment, notes });
        }
    }

    // columns on supports
    for (bi, bar) in m.bars.iter().enumerate() {
        let Some(prof) = profile_of(m, bi) else { continue };
        if !is_column(m, bi) {
            continue;
        }
        for node in [&bar.ni, &bar.nf] {
            let Some(ni) = m.nodes.iter().position(|x| &x.handle == node) else { continue };
            if m.nodes[ni].support.is_none() {
                continue;
            }
            let mut d = Demand { vu: 0.0, nu: 0.0, mu: 0.0, combo: String::new() };
            let mut p_min = f64::INFINITY;
            for (cmb, r) in ult.iter().zip(&res) {
                let Some((_, f)) = r.reactions.iter().find(|(k, _)| *k == ni) else { continue };
                let pu = f[1] * n; // Y up: a positive reaction is compression on the base
                if pu > d.nu {
                    d.nu = pu;
                    d.combo = cmb.name.clone();
                }
                p_min = p_min.min(pu);
                d.vu = d.vu.max(f[0].hypot(f[2]) * n);
                d.mu = d.mu.max(f[3].abs().max(f[4].abs()).max(f[5].abs()) * n * mm);
            }
            let mut notes = vec![];
            if d.mu > 0.0 {
                notes.push(tr!("the support is fixed (Mu = {:.1} kN·m): the plate is sized for the axial load only; the moment needs a larger plate and anchors", d.mu / 1e6));
            }
            let result = joints::base_plate(c, d.nu, d.vu, prof.h * 10.0, prof.b * 10.0, o.pedestal_fc, 0.0);
            out.bases.push(BaseJoint { node: node.clone(), column: bar.handle.clone(), profile: prof.name.clone(), section: ISection::of_profile(&prof.name, prof.h, prof.b, prof.tw, prof.area), demand: d, p_min, result, notes });
        }
    }
    if out.tabs.is_empty() && out.bases.is_empty() {
        out.notes.push(tl("no steel profile bars found (sections of kind 'Perfil': pick them from the tables or import a STAAD TABLE)").into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_frame() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Examples/portico-acero.std");
        let mut lib = MaterialLibrary::builtin();
        let m = e3d_core::staad::read_file(&path, &mut lib).unwrap().model;
        let j = design(&m, &lib, &CodeSet::argentina(), &Options2::default()).unwrap();
        // two beam-to-column joints (the mid-span node is a continuation), two column bases
        assert_eq!(j.tabs.len(), 2, "{:?}", j.notes);
        // the beam ends are rigid in the model: end plates, not tabs
        assert!(j.tabs.iter().all(|t| t.moment.is_some() && t.result.is_none()));
        let simple = design(&m, &lib, &CodeSet::argentina(), &Options2 { moment: false, ..Options2::default() }).unwrap();
        assert!(simple.tabs.iter().all(|t| t.result.as_ref().is_some_and(|r| r.is_ok())));
        assert_eq!(j.bases.len(), 2);
        for t in &j.tabs {
            // 1.2 D + 1.6 L style combination on 6 m: ~ 31 kN/m * 6 / 2 = 94 kN
            assert!((80.0..110.0).contains(&(t.demand.vu / 1e3)), "{}", t.demand.vu);
            let e = t.moment.as_ref().unwrap().as_ref().unwrap();
            assert!(e.governing().1 <= 1.0);
            // Mu / (h - tf) of a 53.6 kN·m end on an IPE 300 is ~190 kN
            assert!((150e3..250e3).contains(&e.ff), "{}", e.ff);
        }
        for b in &j.bases {
            // each column carries half the vertical load
            assert!((90.0..110.0).contains(&(b.demand.nu / 1e3)), "{}", b.demand.nu);
            assert!(b.result.is_ok());
        }
    }
}
