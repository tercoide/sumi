//! Post-processing of beams and slabs (not in Gambas, which only listed the
//! extreme forces of the last calculated state, `formDimVigas` /
//! `formDimLosas`):
//!
//! * design combinations (CIRSOC 201-2005 / ACI 318-05, 9.2) built from
//!   the simple load states and solved as extra load states, so section
//!   forces and elastic curves are exact;
//! * beams: the bars of each `lBeams` beam (or chains of beam bars) cut
//!   into spans at columns and supports; envelopes of M and V, top and
//!   bottom steel, stirrups, deflection relative to the span's supports;
//! * slabs (grillage): moments and shears per metre in each direction
//!   (bar force / strip width), steel as diameter and spacing, shear check,
//!   deflection relative to the corners.
//!
//! Signs: Mz > 0 is sagging (bottom in tension) for horizontal members,
//! whichever way the bar runs.

pub mod cirsoc;
pub mod compare;

use cirsoc::{Concrete, Flexure, Shear};
use e3d_core::{MaterialLibrary, Model};
use e3d_i18n::{t as tr, tf};
use e3d_solver::{Options, Prepared, StateResult};
use std::collections::{HashMap, HashSet};

/// Bar kinds (`e3d.tipo_*`).
const KIND_COLUMN: i32 = 1;
const KIND_BEAM: i32 = 2;
pub(crate) const KIND_SLAB: i32 = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Steel yield stress (MPa).
    pub fy: f64,
    /// f'c when the material name does not say it (MPa).
    pub fc_default: f64,
    /// Distance from the face to the centroid of the bars (mm).
    pub cover_beam: f64,
    pub cover_slab: f64,
    /// Deflection limits L / x.
    pub beam_limit: f64,
    pub slab_limit: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { fy: 420.0, fc_default: 21.0, cover_beam: 40.0, cover_slab: 25.0, beam_limit: 300.0, slab_limit: 300.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComboKind {
    Ultimate,
    Service,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Combo {
    /// Load state number used to solve it (101.. ultimate, 201.. service).
    pub id: i32,
    pub name: String,
    pub kind: ComboKind,
    pub factors: Vec<(i32, f64)>,
}

/// How a load state enters the combinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Dead,
    Live,
    Wind,
    Earthquake,
}

fn classify(state: i32, name: &str) -> Action {
    let n = name.to_lowercase();
    if n.contains("viento") || n.contains("wind") {
        Action::Wind
    } else if n.contains("sismo") || n.contains("earthquake") || n.contains("seism") {
        Action::Earthquake
    } else if state <= 2 || n.contains("peso") || n.contains("perm") || n.contains("dead") {
        Action::Dead
    } else {
        // live, and any other state: the heavier factor (conservative)
        Action::Live
    }
}

/// CIRSOC 201-2005 / ACI 318-05 (9-1)..(9-7) with the states that have
/// loads; plus the service combination D + L for deflections. Notes say
/// how each state was taken.
pub fn default_combos(m: &Model) -> (Vec<Combo>, Vec<String>) {
    let loaded: Vec<i32> = (1..=10)
        .filter(|&s| m.nodes.iter().any(|n| n.loads.iter().any(|c| c.state == s)) || m.bars.iter().any(|b| b.loads.iter().any(|c| c.state == s)))
        .collect();
    let name = |s: i32| m.state_names.get((s - 1) as usize).cloned().unwrap_or_default();
    let mut d = Vec::new();
    let mut l = Vec::new();
    let mut w = Vec::new();
    let mut e = Vec::new();
    let mut notes = Vec::new();
    for &s in &loaded {
        let a = classify(s, &name(s));
        match a {
            Action::Dead => d.push(s),
            Action::Live => l.push(s),
            Action::Wind => w.push(s),
            Action::Earthquake => e.push(s),
        }
        let what = match a {
            Action::Dead => tr("dead load D"),
            Action::Live => tr("live load L"),
            Action::Wind => tr("wind W"),
            Action::Earthquake => tr("earthquake E"),
        };
        notes.push(tf("State {0} ({1}): {2}", &[&s, &name(s), &what]));
    }
    let mut combos = Vec::new();
    let mut add = |kind: ComboKind, label: String, parts: &[(&[i32], f64)]| {
        let mut f: Vec<(i32, f64)> = Vec::new();
        for (states, k) in parts {
            for &s in *states {
                if *k != 0.0 {
                    f.push((s, *k));
                }
            }
        }
        if f.is_empty() {
            return;
        }
        let id = match kind {
            ComboKind::Ultimate => 101 + combos.iter().filter(|c: &&Combo| c.kind == kind).count() as i32,
            ComboKind::Service => 201 + combos.iter().filter(|c: &&Combo| c.kind == kind).count() as i32,
        };
        combos.push(Combo { id, name: label, kind, factors: f });
    };
    add(ComboKind::Ultimate, "1,4 D".into(), &[(&d, 1.4)]);
    if !l.is_empty() {
        add(ComboKind::Ultimate, "1,2 D + 1,6 L".into(), &[(&d, 1.2), (&l, 1.6)]);
    }
    for &ws in &w {
        for sg in [1.0, -1.0] {
            let s = if sg > 0.0 { "+" } else { "−" };
            add(ComboKind::Ultimate, format!("1,2 D + 1,6 L {s} 0,8 W{ws}"), &[(&d, 1.2), (&l, 1.6), (&[ws], 0.8 * sg)]);
            add(ComboKind::Ultimate, format!("1,2 D {s} 1,6 W{ws} + 1,0 L"), &[(&d, 1.2), (&[ws], 1.6 * sg), (&l, 1.0)]);
            add(ComboKind::Ultimate, format!("0,9 D {s} 1,6 W{ws}"), &[(&d, 0.9), (&[ws], 1.6 * sg)]);
        }
    }
    for &es in &e {
        for sg in [1.0, -1.0] {
            let s = if sg > 0.0 { "+" } else { "−" };
            add(ComboKind::Ultimate, format!("1,2 D {s} 1,0 E{es} + 1,0 L"), &[(&d, 1.2), (&[es], sg), (&l, 1.0)]);
            add(ComboKind::Ultimate, format!("0,9 D {s} 1,0 E{es}"), &[(&d, 0.9), (&[es], sg)]);
        }
    }
    add(ComboKind::Service, "D + L".into(), &[(&d, 1.0), (&l, 1.0)]);
    (combos, notes)
}

/// The model with each combination added as one more load state.
pub fn with_combos(m: &Model, combos: &[Combo]) -> Model {
    let mut out = m.clone();
    for c in combos {
        for (n0, n) in m.nodes.iter().zip(out.nodes.iter_mut()) {
            for &(s, k) in &c.factors {
                for l in n0.loads.iter().filter(|l| l.state == s) {
                    n.loads.push(e3d_core::NodeLoad { fx: l.fx * k, fy: l.fy * k, fz: l.fz * k, mx: l.mx * k, my: l.my * k, mz: l.mz * k, state: c.id });
                }
            }
        }
        for (b0, b) in m.bars.iter().zip(out.bars.iter_mut()) {
            for &(s, k) in &c.factors {
                for l in b0.loads.iter().filter(|l| l.state == s) {
                    b.loads.push(e3d_core::BarLoad { px: l.px * k, py: l.py * k, pz: l.pz * k, state: c.id, ..*l });
                }
            }
        }
    }
    out
}

/// Model units to N and mm.
#[derive(Debug, Clone, Copy)]
struct Si {
    n: f64,
    mm: f64,
}

fn si(m: &Model) -> Si {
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
    Si { n, mm }
}

/// Concrete is recognised by its name: "Hormigon", "Concrete" or "H<number>".
pub fn is_concrete(name: &str) -> bool {
    let l = name.to_lowercase();
    l.contains("horm") || l.contains("concr") || fc_of(name).is_some()
}

/// f'c (MPa) from a material name like "Hormigon_H21".
pub fn fc_of(name: &str) -> Option<f64> {
    let up: Vec<char> = name.to_uppercase().chars().collect();
    (0..up.len()).filter(|&i| up[i] == 'H').find_map(|i| {
        let digits: String = up[i + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
        let v: f64 = digits.parse().ok()?;
        (8.0..=80.0).contains(&v).then_some(v)
    })
}

/// What a load case is: a load state of the model as it is, or a design combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseKind {
    State,
    Ultimate,
    Service,
}

/// One load case of the diagrams: the model's own load states first, then the combinations.
#[derive(Debug, Clone)]
pub struct Case {
    pub id: i32,
    pub name: String,
    pub kind: CaseKind,
}

/// Internal forces along one item for every case.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Diagram {
    /// Abscissae along the item from its start (model length units); a node between two bars appears twice.
    pub x: Vec<f64>,
    /// Per case (the order of `Design.cases`): N, Qy, Qz, T, My, Mz at every abscissa (model units). Signs follow the item's
    /// direction (shear, axial and torsion are flipped on a bar that runs against it); moments keep the solver's sign.
    pub v: Vec<[Vec<f64>; 6]>,
}

/// Moments and shears of one plate of a slab in the slab's own axes (u along its first edge, w along the second).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlateForces {
    /// Corners in the slab's coordinates, 0..1 along u and w.
    pub corners: [(f64, f64); 4],
    /// Per case: muu, mww, muw, qu, qw (model units, per unit width).
    pub v: Vec<[f64; 5]>,
}

#[derive(Debug, Clone, Default)]
pub struct SpanResult {
    /// The bars of the span in order, and whether each runs against the span's direction.
    pub chain: Vec<(usize, bool)>,
    pub diagram: Diagram,
    pub beam: String,
    pub span: usize,
    pub from: String,
    pub to: String,
    pub length: f64,
    /// width x height (model length units); None when not rectangular
    pub bh: Option<(f64, f64)>,
    pub fc: f64,
    /// Envelope of the ultimate combinations (model units).
    pub m_neg_i: f64,
    pub m_pos: f64,
    pub m_neg_f: f64,
    pub v_i: f64,
    pub v_f: f64,
    pub n_max: f64,
    pub t_max: f64,
    pub top_i: Flexure,
    pub bottom: Flexure,
    pub top_f: Flexure,
    pub shear_i: Shear,
    pub shear_f: Shear,
    /// Largest deflection from the chord of the supports (service).
    pub deflection: Option<f64>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SlabDir {
    /// Span in this direction (model length).
    pub l: f64,
    /// Per unit width (model units): support 1, span, support 2, shear.
    pub m_neg1: f64,
    pub m_pos: f64,
    pub m_neg2: f64,
    pub v_max: f64,
    pub top1: Flexure,
    pub bottom: Flexure,
    pub top2: Flexure,
    /// Vu / φVc
    pub shear_ratio: f64,
}

#[derive(Debug, Clone, Default)]
pub struct SlabResult {
    pub name: String,
    pub d: f64,
    pub fc: f64,
    pub x: SlabDir,
    pub z: SlabDir,
    pub deflection: Option<f64>,
    pub warnings: Vec<String>,
    pub plates: Vec<PlateForces>,
}

#[derive(Debug, Clone, Default)]
pub struct Design {
    pub cases: Vec<Case>,
    pub combos: Vec<Combo>,
    pub notes: Vec<String>,
    pub beams: Vec<SpanResult>,
    pub slabs: Vec<SlabResult>,
    pub settings: Settings,
}

/// The model solved for its own load states and for the design combinations.
pub struct Solved {
    pub combos: Vec<Combo>,
    pub notes: Vec<String>,
    pub cases: Vec<Case>,
    /// The model with the combinations added as load states.
    pub model: Model,
    pub prepared: Prepared,
    pub results: HashMap<i32, StateResult>,
}

impl Solved {
    /// The results of the ultimate combinations.
    pub fn ultimate(&self) -> Vec<&StateResult> {
        self.combos.iter().filter(|c| c.kind == ComboKind::Ultimate).map(|c| &self.results[&c.id]).collect()
    }
}

/// Solves the model's load states and the design combinations (one factorization).
pub fn solve(m: &Model, lib: &MaterialLibrary, opts: &Options) -> Result<Solved, String> {
    let (combos, notes) = default_combos(m);
    let model = with_combos(m, &combos);
    let prepared = e3d_solver::prepare(&model, lib, opts).map_err(|e| e.to_string())?;
    let mut cases: Vec<Case> = Vec::new();
    for s in 1..=10 {
        let loaded = m.nodes.iter().any(|n| n.loads.iter().any(|c| c.state == s)) || m.bars.iter().any(|b| b.loads.iter().any(|c| c.state == s));
        if loaded {
            let name = m.state_names.get((s - 1) as usize).filter(|n| !n.trim().is_empty()).cloned().unwrap_or_else(|| tf("State {0}", &[&s]));
            cases.push(Case { id: s, name, kind: CaseKind::State });
        }
    }
    for c in &combos {
        cases.push(Case { id: c.id, name: c.name.clone(), kind: if c.kind == ComboKind::Ultimate { CaseKind::Ultimate } else { CaseKind::Service } });
    }
    let ids: Vec<i32> = cases.iter().map(|c| c.id).collect();
    let mut results: HashMap<i32, StateResult> = HashMap::new();
    for (id, r) in ids.iter().zip(e3d_solver::solve_all(&prepared, &ids, opts)) {
        results.insert(*id, r.map_err(|e| e.to_string())?);
    }
    Ok(Solved { combos, notes, cases, model, prepared, results })
}

/// Solves the design combinations and post-processes beams and slabs.
pub fn run(m: &Model, lib: &MaterialLibrary, opts: &Options, st: &Settings) -> Result<Design, String> {
    Ok(design(&solve(m, lib, opts)?, st))
}

/// Beams and slabs from solved cases.
pub fn design(sv: &Solved, st: &Settings) -> Design {
    let ult = sv.ultimate();
    let srv: Vec<&StateResult> = sv.combos.iter().filter(|c| c.kind == ComboKind::Service).map(|c| &sv.results[&c.id]).collect();
    let (dm, p) = (&sv.model, &sv.prepared);
    let mut beams = beams(dm, p, &ult, &srv, st);
    let steps = ult.first().and_then(|r| r.sections.first()).map_or(0, |s| s[5].len().saturating_sub(1));
    for b in &mut beams {
        b.diagram = diagram(p, &sv.cases, &sv.results, &b.chain, steps);
    }
    let slabs = slabs(dm, p, &ult, &srv, st, &sv.cases, &sv.results);
    Design { cases: sv.cases.clone(), combos: sv.combos.clone(), notes: sv.notes.clone(), beams, slabs, settings: st.clone() }
}

/// Forces along a chain of bars for every case.
pub fn diagram(p: &Prepared, cases: &[Case], res: &HashMap<i32, StateResult>, chain: &[(usize, bool)], steps: usize) -> Diagram {
    let mut d = Diagram::default();
    let mut x0 = 0.0;
    for &(b, _) in chain {
        for s in 0..=steps {
            d.x.push(x0 + p.bars[b].l * s as f64 / steps.max(1) as f64);
        }
        x0 += p.bars[b].l;
    }
    for c in cases {
        let r = &res[&c.id];
        let mut v: [Vec<f64>; 6] = Default::default();
        for (comp, out) in v.iter_mut().enumerate() {
            for &(b, rev) in chain {
                for s in 0..=steps {
                    let k = if rev { steps - s } else { s };
                    let val = r.sections[b][comp].get(k).copied().unwrap_or(0.0);
                    out.push(if rev && comp < 4 { -val } else { val });
                }
            }
        }
        d.v.push(v);
    }
    d
}

// ------------------------------------------------------------------ beams

/// Beams as ordered chains of (bar, reversed).
pub(crate) fn beam_chains(m: &Model, ends: &[Option<([f64; 3], [f64; 3])>]) -> Vec<(String, Vec<(usize, bool)>)> {
    let mut out = Vec::new();
    let pos = |h: &str| m.node(h).map(|n| [n.x, n.y, n.z]);
    let candidate = |i: usize| m.bars[i].kind != KIND_SLAB && m.bars[i].kind != KIND_COLUMN && ends[i].is_some();
    if !m.beams.is_empty() {
        for (k, v) in m.beams.iter().enumerate() {
            let (Some(a), Some(b)) = (pos(&v.node1), pos(&v.node2)) else { continue };
            let d = sub(b, a);
            let l2 = dot(d, d);
            if l2 <= 0.0 {
                continue;
            }
            let tol = 1e-3 * l2.sqrt();
            let param = |p: [f64; 3]| -> Option<f64> {
                let t = dot(sub(p, a), d) / l2;
                let off = sub(sub(p, a), scale(d, t));
                (dot(off, off).sqrt() <= tol && (-1e-6..=1.0 + 1e-6).contains(&t)).then_some(t)
            };
            let mut bars: Vec<(f64, usize, bool)> = (0..m.bars.len())
                .filter(|&i| candidate(i))
                .filter_map(|i| {
                    let (p, q) = ends[i].unwrap();
                    let (tp, tq) = (param(p)?, param(q)?);
                    Some((tp.min(tq), i, tp > tq))
                })
                .collect();
            bars.sort_by(|x, y| x.0.total_cmp(&y.0));
            if !bars.is_empty() {
                let mut name = if v.name.trim().is_empty() { format!("V{}", if v.number > 0 { v.number } else { k as i32 + 1 }) } else { v.name.clone() };
                let repeated = m.beams.iter().filter(|o| o.name == v.name && o.number == v.number).count() > 1;
                if repeated {
                    name = format!("{name} ({})", tf("floor {0}", &[&if v.floor != 0 { v.floor } else { v.sector }]));
                }
                out.push((name, bars.into_iter().map(|(_, i, r)| (i, r)).collect()));
            }
        }
        return out;
    }
    // no lBeams: chains of collinear beam bars. The bar kind is not trusted alone: files from other
    // programs may leave it generic (0) or wrong, so a bar that is not a slab and not steeper than
    // 45 degrees counts as a beam
    let is_beam = |i: usize| {
        ends[i].is_some_and(|(a, c)| {
            let d = sub(c, a);
            m.bars[i].kind == KIND_BEAM || (m.bars[i].kind != KIND_SLAB && d[1].abs() <= 0.7 * dot(d, d).sqrt())
        })
    };
    let mut at: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, b) in m.bars.iter().enumerate() {
        if is_beam(i) {
            at.entry(b.ni.as_str()).or_default().push(i);
            at.entry(b.nf.as_str()).or_default().push(i);
        }
    }
    let dir = |i: usize| {
        let (p, q) = ends[i].unwrap();
        let d = sub(q, p);
        scale(d, 1.0 / dot(d, d).sqrt())
    };
    let mut used = HashSet::new();
    for start in 0..m.bars.len() {
        if !is_beam(start) || used.contains(&start) {
            continue;
        }
        used.insert(start);
        let mut chain = std::collections::VecDeque::from([(start, false)]);
        // extend forward from nf, then backward from ni
        for forward in [true, false] {
            let mut cur = start;
            let mut node = if forward { m.bars[start].nf.clone() } else { m.bars[start].ni.clone() };
            let mut d = if forward { dir(start) } else { scale(dir(start), -1.0) };
            loop {
                let next = at.get(node.as_str()).and_then(|v| {
                    v.iter().copied().find(|&j| j != cur && !used.contains(&j) && {
                        let dj = if m.bars[j].ni == node { dir(j) } else { scale(dir(j), -1.0) };
                        dot(dj, d) > 0.999
                    })
                });
                let Some(j) = next else { break };
                used.insert(j);
                let rev = m.bars[j].ni != node;
                node = if rev { m.bars[j].ni.clone() } else { m.bars[j].nf.clone() };
                d = if rev { scale(dir(j), -1.0) } else { dir(j) };
                if forward {
                    chain.push_back((j, rev));
                } else {
                    chain.push_front((j, !rev));
                }
                cur = j;
            }
        }
        out.push((format!("V{}", out.len() + 1), chain.into_iter().collect()));
    }
    out
}

fn beams(m: &Model, p: &Prepared, ult: &[&StateResult], srv: &[&StateResult], st: &Settings) -> Vec<SpanResult> {
    let ends = m.bar_ends_xyz();
    let u = si(m);
    // nodes where a beam rests: supports and columns
    let mut rests: HashSet<&str> = m.nodes.iter().filter(|n| n.support.is_some()).map(|n| n.handle.as_str()).collect();
    for (i, b) in m.bars.iter().enumerate() {
        let vertical = ends[i].is_some_and(|(a, c)| {
            let d = sub(c, a);
            d[1].abs() > 0.7 * dot(d, d).sqrt()
        });
        if b.kind == KIND_COLUMN || (vertical && b.kind != KIND_SLAB) {
            rests.insert(b.ni.as_str());
            rests.insert(b.nf.as_str());
        }
    }
    let steps = p.bars.first().and_then(|_| ult.first()).map_or(0, |r| r.sections.first().map_or(0, |s| s[5].len().saturating_sub(1)));
    let mut out = Vec::new();
    for (name, chain) in beam_chains(m, &ends) {
        // stations: (bar, k), in beam order; split into spans
        let mut spans: Vec<Vec<(usize, usize)>> = vec![Vec::new()];
        let mut span_nodes: Vec<(String, String)> = Vec::new();
        let mut span_chain: Vec<Vec<(usize, bool)>> = vec![Vec::new()];
        let mut first_node = None;
        for (ci, &(b, rev)) in chain.iter().enumerate() {
            let bar = &m.bars[b];
            let (start, end) = if rev { (&bar.nf, &bar.ni) } else { (&bar.ni, &bar.nf) };
            if first_node.is_none() {
                first_node = Some(start.clone());
            }
            span_chain.last_mut().unwrap().push((b, rev));
            for s in 0..=steps {
                let k = if rev { steps - s } else { s };
                spans.last_mut().unwrap().push((b, k));
            }
            let last = ci + 1 == chain.len();
            if last || rests.contains(end.as_str()) {
                span_nodes.push((first_node.take().unwrap(), end.clone()));
                if !last {
                    spans.push(Vec::new());
                    span_chain.push(Vec::new());
                }
            }
        }
        for (si_, ((stations, (from, to)), chain_of)) in spans.into_iter().zip(span_nodes).zip(span_chain).enumerate() {
            if stations.is_empty() {
                continue;
            }
            let bars_in: Vec<usize> = {
                let mut v: Vec<usize> = stations.iter().map(|s| s.0).collect();
                v.dedup();
                v
            };
            let length: f64 = bars_in.iter().map(|&b| p.bars[b].l).sum();
            let val = |r: &StateResult, (b, k): (usize, usize), sol: usize| r.sections[b][sol][k];
            let (mut m_pos, mut m_neg_i, mut m_neg_f, mut v_i, mut v_f, mut n_max, mut t_max) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
            let (s0, s1) = (stations[0], *stations.last().unwrap());
            for r in ult {
                for &s in &stations {
                    m_pos = m_pos.max(val(r, s, 5));
                    n_max = n_max.max(val(r, s, 0).abs());
                    t_max = t_max.max(val(r, s, 3).abs());
                }
                m_neg_i = m_neg_i.min(val(r, s0, 5));
                m_neg_f = m_neg_f.min(val(r, s1, 5));
                v_i = v_i.max(val(r, s0, 1).abs());
                v_f = v_f.max(val(r, s1, 1).abs());
            }
            let tol = 1e-6 * (m_pos.abs() + m_neg_i.abs() + m_neg_f.abs());
            for v in [&mut m_neg_i, &mut m_pos, &mut m_neg_f] {
                if v.abs() <= tol {
                    *v = 0.0;
                }
            }
            // a cantilever or a span with hogging inside: the worst negative anywhere
            let m_neg_in = ult.iter().flat_map(|r| stations.iter().map(move |&s| val(r, s, 5))).fold(0.0f64, f64::min);
            let mut warnings = Vec::new();
            if m_neg_in < m_neg_i.min(m_neg_f) - tol.max(1e-9) {
                warnings.push(tf("hogging moment inside the span ({0}): top steel along it", &[&fmt(m_neg_in)]));
                if m_neg_i.abs() >= m_neg_f.abs() {
                    m_neg_i = m_neg_in;
                } else {
                    m_neg_f = m_neg_in;
                }
            }
            // deflection: displaced stations relative to the chord of the span ends
            let mut deflection = None;
            for r in srv {
                let mut ys = Vec::with_capacity(stations.len());
                let mut curves: HashMap<usize, Vec<[f64; 3]>> = HashMap::new();
                for &(b, k) in &stations {
                    let c = curves.entry(b).or_insert_with(|| e3d_solver::elastic::elastic_curve(p, r, b, steps));
                    let (di, df) = (r.displacements[p.bars[b].ni][1], r.displacements[p.bars[b].nf][1]);
                    let t = k as f64 / steps as f64;
                    let ey = c.get(k).map_or(0.0, |v| v[1]);
                    ys.push(di + (df - di) * t + ey);
                }
                let n = ys.len();
                let (y0, y1) = (ys[0], ys[n - 1]);
                let worst = ys.iter().enumerate().map(|(j, y)| (y - (y0 + (y1 - y0) * j as f64 / (n - 1).max(1) as f64)).abs()).fold(0.0, f64::max);
                deflection = Some(deflection.map_or(worst, |d: f64| d.max(worst)));
            }
            // section and concrete of the span (its first bar)
            let b0 = &m.bars[bars_in[0]];
            let concrete = is_concrete(&b0.material);
            if !concrete {
                warnings.push(tf("material '{0}' is not concrete: forces only", &[&b0.material]));
            }
            let fc = fc_of(&b0.material).unwrap_or_else(|| {
                if !concrete {
                    return 0.0;
                }
                warnings.push(tf("material '{0}': f'c not in its name, {1} MPa assumed", &[&b0.material, &st.fc_default]));
                st.fc_default
            });
            let conc = Concrete { fc, fy: st.fy };
            let bh = m.section(b0.section).filter(|s| s.a > 0.0 && s.b > 0.0).map(|s| (s.a, s.b));
            let mut r = SpanResult { chain: chain_of, beam: name.clone(), span: si_ + 1, from, to, length, bh, fc, m_neg_i, m_pos, m_neg_f, v_i, v_f, n_max, t_max, deflection, ..Default::default() };
            match bh.filter(|_| concrete) {
                Some((bw, h)) => {
                    let (bmm, hmm) = (bw * u.mm, h * u.mm);
                    let d = hmm - st.cover_beam;
                    let mu = |x: f64| x * u.n * u.mm;
                    r.top_i = cirsoc::flexure(&conc, mu(m_neg_i.min(0.0)), bmm, d, hmm, false);
                    r.bottom = cirsoc::flexure(&conc, mu(m_pos.max(0.0)), bmm, d, hmm, false);
                    r.top_f = cirsoc::flexure(&conc, mu(m_neg_f.min(0.0)), bmm, d, hmm, false);
                    r.shear_i = cirsoc::shear_beam(&conc, v_i * u.n, bmm, d);
                    r.shear_f = cirsoc::shear_beam(&conc, v_f * u.n, bmm, d);
                    for f in [&r.top_i, &r.bottom, &r.top_f] {
                        if f.insufficient {
                            warnings.push(tr("section too small for the moment").into());
                        } else if f.c_over_d > 0.375 {
                            warnings.push(tr("c/d > 0.375: not tension controlled, add compression steel or a larger section").into());
                        }
                    }
                    if r.shear_i.insufficient || r.shear_f.insufficient {
                        warnings.push(tr("section too small for the shear (Vs > 2/3 √f'c b d)").into());
                    }
                    // torsion threshold, 11.6.1(a): φ √f'c/12 Acp²/pcp
                    let (acp, pcp) = (bmm * hmm, 2.0 * (bmm + hmm));
                    let t_th = cirsoc::PHI_SHEAR * fc.sqrt() / 12.0 * acp * acp / pcp;
                    if t_max * u.n * u.mm > t_th {
                        warnings.push(tr("torsion above the threshold of 11.6.1: torsion not designed (if it is compatibility torsion from the slabs, 11.6.2.2 allows redistributing it)").into());
                    }
                    // axial force above 0.1 f'c Ag: it is a column, not a beam (10.3.5)
                    if n_max * u.n > 0.1 * fc * acp {
                        warnings.push(tr("axial force above 0.1 f'c Ag: design as a column").into());
                    }
                }
                None if concrete => warnings.push(tr("section is not rectangular: forces only").into()),
                None => {}
            }
            if let Some(d) = deflection {
                if d > length / st.beam_limit {
                    warnings.push(tf("deflection above L/{0}", &[&st.beam_limit]));
                }
            }
            warnings.dedup();
            r.warnings = warnings;
            out.push(r);
        }
    }
    out
}

// ------------------------------------------------------------------ slabs

fn slabs(m: &Model, p: &Prepared, ult: &[&StateResult], srv: &[&StateResult], st: &Settings, cases: &[Case], res: &HashMap<i32, StateResult>) -> Vec<SlabResult> {
    let u = si(m);
    let ends = m.bar_ends_xyz();
    let members = m.slab_members(false);
    let idx: HashMap<&str, usize> = m.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
    let steps = ult.first().and_then(|r| r.sections.first()).map_or(0, |s| s[5].len().saturating_sub(1));
    let mut out = Vec::new();
    for (si_, slab) in m.slabs.iter().enumerate() {
        let name = if slab.name.trim().is_empty() { format!("L{}", si_ + 1) } else { slab.name.clone() };
        let corner = |k: usize| idx.get(slab.nodes[k].as_str()).map(|&i| [m.nodes[i].x, m.nodes[i].y, m.nodes[i].z]);
        let (Some(c1), Some(c2), Some(c3)) = (corner(0), corner(1), corner(2)) else {
            if std::env::var("ESTRU3D_DEBUG").is_ok() {
                eprintln!("slab {name}: corners {:?} not found", slab.nodes);
            }
            continue;
        };
        let (uu, ww) = (sub(c2, c1), sub(c3, c1));
        let (a11, a12, a22) = (dot(uu, uu), dot(uu, ww), dot(ww, ww));
        let det = a11 * a22 - a12 * a12;
        let plates_here: Vec<usize> = m.plates.iter().enumerate().filter(|(_, q)| q.slab == slab.handle).map(|(i, _)| i).collect();
        if det.abs() < 1e-12 || (members[si_].is_empty() && plates_here.is_empty()) {
            if std::env::var("ESTRU3D_DEBUG").is_ok() {
                eprintln!("slab {name}: det {det} members {} plates {}", members[si_].len(), plates_here.len());
            }
            continue;
        }
        let param = |q: [f64; 3]| {
            let v = sub(q, c1);
            let (bu, bw) = (dot(v, uu), dot(v, ww));
            ((a22 * bu - a12 * bw) / det, (a11 * bw - a12 * bu) / det)
        };
        let frame = m.bars_in_slab(si_, &members[si_], &ends);
        let widths = m.tributary_widths(&frame, m.slab_normal(si_));
        let width: HashMap<usize, f64> = frame.iter().copied().zip(widths).collect();
        let mut warnings = Vec::new();
        let concrete = is_concrete(&slab.material);
        if !concrete {
            warnings.push(tf("material '{0}' is not concrete: forces only", &[&slab.material]));
        }
        let fc = fc_of(&slab.material).unwrap_or_else(|| {
            if !concrete {
                return 0.0;
            }
            warnings.push(tf("material '{0}': f'c not in its name, {1} MPa assumed", &[&slab.material, &st.fc_default]));
            st.fc_default
        });
        let conc = Concrete { fc, fy: st.fy };
        let mut dirs = [SlabDir { l: a11.sqrt(), ..Default::default() }, SlabDir { l: a22.sqrt(), ..Default::default() }];
        let mut plate_forces: Vec<PlateForces> = Vec::new();
        for &b in &members[si_] {
            let Some((pa, pb)) = ends[b] else { continue };
            // strip width: the bar carries the slab between the middles of its neighbours
            let w = 2.0 * width.get(&b).copied().unwrap_or(0.0);
            if w <= 0.0 {
                continue;
            }
            let d = sub(pb, pa);
            let along_x = dot(d, uu).abs() / a11.sqrt() >= dot(d, ww).abs() / a22.sqrt();
            let dir = &mut dirs[if along_x { 0 } else { 1 }];
            for k in 0..=steps {
                let q = add(pa, scale(d, k as f64 / steps as f64));
                let (ta, tb) = param(q);
                let t = if along_x { ta } else { tb };
                for r in ult {
                    let mz = r.sections[b][5][k] / w;
                    let v = r.sections[b][1][k].abs() / w;
                    dir.v_max = dir.v_max.max(v);
                    if t < 0.2 {
                        dir.m_neg1 = dir.m_neg1.min(mz);
                    } else if t > 0.8 {
                        dir.m_neg2 = dir.m_neg2.min(mz);
                    } else {
                        dir.m_pos = dir.m_pos.max(mz);
                    }
                }
            }
        }
        // plates: Wood–Armer design moments in the slab's directions, so the
        // twisting moment gets its steel too (bottom anywhere, top on each half)
        let (ux, wz) = (scale(uu, 1.0 / a11.sqrt()), scale(ww, 1.0 / a22.sqrt()));
        for &pi in &plates_here {
            let Some(xyz) = m.plates[pi].nodes.iter().map(|h| idx.get(h.as_str()).map(|&i| [m.nodes[i].x, m.nodes[i].y, m.nodes[i].z])).collect::<Option<Vec<_>>>() else { continue };
            let xyz = [xyz[0], xyz[1], xyz[2], xyz[3]];
            let (rot, _, cen) = e3d_solver::plates::local_frame(&xyz);
            let (cu, su, cw, sw) = (dot(rot[0], ux), dot(rot[1], ux), dot(rot[0], wz), dot(rot[1], wz));
            let (ta, tb) = param(cen);
            let mut pf = PlateForces { corners: [(0.0, 0.0); 4], v: Vec::new() };
            for (k, q) in xyz.iter().enumerate() {
                pf.corners[k] = param(*q);
            }
            for c in cases {
                let [mx, my, mxy, qx, qy] = res[&c.id].plates.get(pi).copied().unwrap_or_default();
                pf.v.push([
                    mx * cu * cu + my * su * su + 2.0 * mxy * cu * su,
                    mx * cw * cw + my * sw * sw + 2.0 * mxy * cw * sw,
                    mx * cu * cw + my * su * sw + mxy * (cu * sw + su * cw),
                    qx * cu + qy * su,
                    qx * cw + qy * sw,
                ]);
            }
            plate_forces.push(pf);
            for r in ult {
                let Some(&[mx, my, mxy, qx, qy]) = r.plates.get(pi) else { continue };
                let muu = mx * cu * cu + my * su * su + 2.0 * mxy * cu * su;
                let mww = mx * cw * cw + my * sw * sw + 2.0 * mxy * cw * sw;
                let muw = mx * cu * cw + my * su * sw + mxy * (cu * sw + su * cw);
                let (bx, bz) = wood_armer(muu, mww, muw, 1.0);
                let (tx, tz) = wood_armer(muu, mww, muw, -1.0);
                for (k, (b, t, q, tt)) in [(bx, tx, qx * cu + qy * su, ta), (bz, tz, qx * cw + qy * sw, tb)].into_iter().enumerate() {
                    let dir = &mut dirs[k];
                    dir.m_pos = dir.m_pos.max(b);
                    if tt < 0.5 {
                        dir.m_neg1 = dir.m_neg1.min(t);
                    } else {
                        dir.m_neg2 = dir.m_neg2.min(t);
                    }
                    dir.v_max = dir.v_max.max(q.abs());
                }
            }
        }
        // round-off zeros are zeros (no minimum steel where there is no moment)
        for dir in &mut dirs {
            let tol = 1e-6 * (dir.m_pos.abs() + dir.m_neg1.abs() + dir.m_neg2.abs());
            for v in [&mut dir.m_neg1, &mut dir.m_pos, &mut dir.m_neg2] {
                if v.abs() <= tol {
                    *v = 0.0;
                }
            }
        }
        let hmm = slab.d * u.mm;
        let dmm = hmm - st.cover_slab;
        if hmm <= 0.0 {
            warnings.push(tr("slab without thickness: forces only").into());
        }
        for dir in &mut dirs {
            if hmm > 0.0 && concrete {
                // per metre: (force·length / length) -> N·mm per mm of width x 1000
                let mu = |x: f64| x * u.n * 1000.0;
                dir.top1 = cirsoc::flexure(&conc, mu(dir.m_neg1.min(0.0)), 1000.0, dmm, hmm, true);
                dir.bottom = cirsoc::flexure(&conc, mu(dir.m_pos.max(0.0)), 1000.0, dmm, hmm, true);
                dir.top2 = cirsoc::flexure(&conc, mu(dir.m_neg2.min(0.0)), 1000.0, dmm, hmm, true);
                let vu = dir.v_max * u.n / u.mm * 1000.0;
                dir.shear_ratio = vu / cirsoc::shear_slab(&conc, 1000.0, dmm);
                for f in [&dir.top1, &dir.bottom, &dir.top2] {
                    if f.insufficient {
                        warnings.push(tr("slab too thin for the moment").into());
                    } else if f.c_over_d > 0.375 {
                        warnings.push(tr("c/d > 0.375: not tension controlled, add compression steel or a larger section").into());
                    }
                }
                if dir.shear_ratio > 1.0 {
                    warnings.push(tr("shear above φVc: the slab needs to be thicker").into());
                }
            }
        }
        // deflection: grid nodes relative to the bilinear surface of the corners
        let mut deflection = None;
        let corners_i: Vec<Option<usize>> = (0..4).map(|k| idx.get(slab.nodes[k].as_str()).copied()).collect();
        if corners_i.iter().all(Option::is_some) {
            let mut nodes: HashSet<usize> = members[si_].iter().flat_map(|&b| [idx.get(m.bars[b].ni.as_str()).copied(), idx.get(m.bars[b].nf.as_str()).copied()]).flatten().collect();
            nodes.extend(plates_here.iter().flat_map(|&pi| m.plates[pi].nodes.iter().filter_map(|h| idx.get(h.as_str()).copied())));
            for r in srv {
                let cy = |k: usize| r.displacements[corners_i[k].unwrap()][1];
                let (y1, y2, y3, y4) = (cy(0), cy(1), cy(2), cy(3));
                let worst = nodes
                    .iter()
                    .map(|&n| {
                        let (a, b) = param([m.nodes[n].x, m.nodes[n].y, m.nodes[n].z]);
                        let base = y1 * (1.0 - a) * (1.0 - b) + y2 * a * (1.0 - b) + y3 * (1.0 - a) * b + y4 * a * b;
                        (r.displacements[n][1] - base).abs()
                    })
                    .fold(0.0, f64::max);
                deflection = Some(deflection.map_or(worst, |d: f64| d.max(worst)));
            }
        }
        let short = dirs[0].l.min(dirs[1].l);
        if deflection.is_some_and(|d| d > short / st.slab_limit) {
            warnings.push(tf("deflection above L/{0}", &[&st.slab_limit]));
        }
        warnings.dedup();
        let [x, z] = dirs;
        let _ = p;
        out.push(SlabResult { name, d: slab.d, fc, x, z, deflection, warnings, plates: plate_forces });
    }
    out
}

/// Wood–Armer design moments (Wood 1968, Armer 1968) from mx, my, mxy:
/// `side` +1 for the bottom (positive moments), −1 for the top (negative).
pub fn wood_armer(mx: f64, my: f64, mxy: f64, side: f64) -> (f64, f64) {
    let a = mxy.abs();
    let (x, y) = (side * mx, side * my); // the side's moments as positive
    let (mut dx, mut dy) = (x + a, y + a);
    if dx < 0.0 {
        dx = 0.0;
        dy = if x.abs() > 1e-300 { y + (mxy * mxy / x).abs() } else { 0.0 };
    } else if dy < 0.0 {
        dy = 0.0;
        dx = if y.abs() > 1e-300 { x + (mxy * mxy / y).abs() } else { 0.0 };
    }
    (side * dx.max(0.0), side * dy.max(0.0))
}

// ------------------------------------------------------------------ tables

pub(crate) fn fmt(v: f64) -> String {
    if v == 0.0 {
        "0".into()
    } else if v.abs() >= 1000.0 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

fn cm2(f: &Flexure) -> String {
    if f.insufficient {
        return "⚠".into();
    }
    if f.as_req <= 0.0 {
        return "—".into();
    }
    format!("{:.2}", f.as_req / 100.0)
}

fn beam_steel(f: &Flexure) -> String {
    if f.insufficient {
        return "⚠".into();
    }
    if f.as_req <= 0.0 {
        return "—".into();
    }
    let (bars, area) = cirsoc::beam_bars(f.as_req);
    format!("{:.2} cm² → {bars} ({:.2})", f.as_req / 100.0, area / 100.0)
}

fn slab_steel(f: &Flexure, h_mm: f64) -> String {
    if f.insufficient {
        return "⚠".into();
    }
    if f.as_req <= 0.0 {
        return "—".into();
    }
    let (bars, _) = cirsoc::slab_bars(f.as_req, (2.5 * h_mm).min(250.0));
    format!("{} cm²/m → {bars}", cm2(f))
}

fn stirrup_text(s: &Shear) -> String {
    if s.insufficient {
        return "⚠".into();
    }
    if s.av_s <= 0.0 {
        return tr("minimum (Vu ≤ φVc/2)").into();
    }
    cirsoc::stirrups(s.av_s, s.s_max)
}

/// Report tables of a design.
pub fn tables(d: &Design, m: &Model) -> Vec<e3d_report::Table> {
    use e3d_report::Table;
    let u = si(m);
    let h = |v: &[&'static str]| v.iter().map(|s| tr(s).to_string()).collect::<Vec<_>>();
    let mut out = Vec::new();
    out.push(Table {
        id: "design_combinations".into(),
        title: tr("Design combinations (CIRSOC 201-2005, 9.2)").into(),
        headers: h(&["State", "Combination", "Use"]),
        rows: d
            .combos
            .iter()
            .map(|c| vec![c.id.to_string(), c.name.clone(), if c.kind == ComboKind::Ultimate { tr("strength") } else { tr("deflection") }.into()])
            .collect(),
        note: Some(d.notes.join(" · ")),
    });
    if !d.beams.is_empty() {
        out.push(Table {
            id: "beam_forces".into(),
            title: tr("Beams: design forces (envelope of the strength combinations)").into(),
            headers: h(&["Beam", "Span", "Nodes", "L", "b × h", "Mu− i", "Mu+", "Mu− f", "Vu i", "Vu f", "|Nu|", "|Tu|"]),
            rows: d
                .beams
                .iter()
                .map(|r| {
                    vec![
                        r.beam.clone(),
                        r.span.to_string(),
                        format!("{} – {}", r.from, r.to),
                        format!("{:.2}", r.length),
                        r.bh.map_or("?".into(), |(b, h)| format!("{:.2} × {:.2}", b, h)),
                        fmt(r.m_neg_i),
                        fmt(r.m_pos),
                        fmt(r.m_neg_f),
                        fmt(r.v_i),
                        fmt(r.v_f),
                        fmt(r.n_max),
                        fmt(r.t_max),
                    ]
                })
                .collect(),
            note: Some(tr("Moments positive when the bottom is in tension. Supports are columns and supported nodes; a beam resting on another beam is one span.").into()),
        });
        out.push(Table {
            id: "beam_steel".into(),
            title: tr("Beams: reinforcement (CIRSOC 201)").into(),
            headers: h(&["Beam", "Span", "f'c", "Top i", "Bottom", "Top f", "Stirrups i", "Stirrups f", "Notes"]),
            rows: d
                .beams
                .iter()
                .map(|r| {
                    vec![
                        r.beam.clone(),
                        r.span.to_string(),
                        if r.fc > 0.0 { format!("H{}", r.fc) } else { "—".into() },
                        beam_steel(&r.top_i),
                        beam_steel(&r.bottom),
                        beam_steel(&r.top_f),
                        stirrup_text(&r.shear_i),
                        stirrup_text(&r.shear_f),
                        r.warnings.iter().map(|w| format!("⚠ {w}")).collect::<Vec<_>>().join("; "),
                    ]
                })
                .collect(),
            note: Some(tf(
                "Steel fy = {0} MPa; bars centroid {1} mm from the face; minimum steel included; stirrups of two legs.",
                &[&d.settings.fy, &d.settings.cover_beam],
            )),
        });
        out.push(Table {
            id: "beam_deflection".into(),
            title: tr("Beams: deflection (service D + L)").into(),
            headers: h(&["Beam", "Span", "L", "δ", "L / δ", "Limit", "OK"]),
            rows: d
                .beams
                .iter()
                .map(|r| {
                    let (ds, ratio, ok) = match r.deflection {
                        Some(x) if x > 0.0 => (fmt(x), format!("{:.0}", r.length / x), r.length / x >= d.settings.beam_limit),
                        _ => ("—".into(), "—".into(), true),
                    };
                    vec![r.beam.clone(), r.span.to_string(), format!("{:.2}", r.length), ds, ratio, format!("L/{}", d.settings.beam_limit), if ok { "✓".into() } else { "⚠".into() }]
                })
                .collect(),
            note: Some(tr("Immediate elastic deflection with gross sections, relative to the line between the span's supports; cracking and creep not included.").into()),
        });
    }
    if !d.slabs.is_empty() {
        let lu = |v: f64| fmt(v);
        out.push(Table {
            id: "slab_forces".into(),
            title: tr("Slabs: moments and shear per unit width (envelope of the strength combinations)").into(),
            headers: h(&["Slab", "Dir.", "L", "d", "Mu− 1", "Mu+", "Mu− 2", "Vu"]),
            rows: d
                .slabs
                .iter()
                .flat_map(|s| {
                    [("x", &s.x), ("z", &s.z)].map(|(n, dir)| {
                        vec![s.name.clone(), n.into(), format!("{:.2}", dir.l), format!("{:.2}", s.d), lu(dir.m_neg1), lu(dir.m_pos), lu(dir.m_neg2), lu(dir.v_max)]
                    })
                })
                .collect(),
            note: Some(tr("Per unit width of slab. Grillage: bar force / strip width; supports 1 and 2: first and last fifth of the span. Plates: Wood–Armer design moments (twisting moment included); bottom over the whole slab, top over each half.").into()),
        });
        out.push(Table {
            id: "slab_steel".into(),
            title: tr("Slabs: reinforcement per metre (CIRSOC 201)").into(),
            headers: h(&["Slab", "Dir.", "f'c", "Top 1", "Bottom", "Top 2", "Vu / φVc", "Notes"]),
            rows: d
                .slabs
                .iter()
                .flat_map(|s| {
                    let hmm = s.d * u.mm;
                    [("x", &s.x), ("z", &s.z)].map(|(n, dir)| {
                        vec![
                            s.name.clone(),
                            n.into(),
                            if s.fc > 0.0 { format!("H{}", s.fc) } else { "—".into() },
                            slab_steel(&dir.top1, hmm),
                            slab_steel(&dir.bottom, hmm),
                            slab_steel(&dir.top2, hmm),
                            format!("{:.2}{}", dir.shear_ratio, if dir.shear_ratio > 1.0 { " ⚠" } else { "" }),
                            if n == "x" { s.warnings.iter().map(|w| format!("⚠ {w}")).collect::<Vec<_>>().join("; ") } else { String::new() },
                        ]
                    })
                })
                .collect(),
            note: Some(tf(
                "Steel fy = {0} MPa; bars centroid {1} mm from the face; minimum 0.0018 b h; spacing at most 2.5 h and 25 cm.",
                &[&d.settings.fy, &d.settings.cover_slab],
            )),
        });
        out.push(Table {
            id: "slab_deflection".into(),
            title: tr("Slabs: deflection (service D + L)").into(),
            headers: h(&["Slab", "L short", "δ", "L / δ", "Limit", "OK"]),
            rows: d
                .slabs
                .iter()
                .map(|s| {
                    let l = s.x.l.min(s.z.l);
                    let (ds, ratio, ok) = match s.deflection {
                        Some(x) if x > 0.0 => (fmt(x), format!("{:.0}", l / x), l / x >= d.settings.slab_limit),
                        _ => ("—".into(), "—".into(), true),
                    };
                    vec![s.name.clone(), format!("{:.2}", l), ds, ratio, format!("L/{}", d.settings.slab_limit), if ok { "✓".into() } else { "⚠".into() }]
                })
                .collect(),
            note: Some(tr("Grid nodes relative to the surface through the four corners; immediate elastic deflection, gross sections.").into()),
        });
    }
    out
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests;
