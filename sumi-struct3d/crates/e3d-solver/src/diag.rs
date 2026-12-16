//! The calculation, told step by step. Gambas had a window that described each thing it did; the Rust
//! solver is instant, but the user still gets to see what was checked and what was found:
//! [`precheck`] looks at the model before it is solved (nodes, bars, parameters, supports, load
//! data, the shape of the matrix) and [`postcheck`] looks at what came out (displacements against
//! the bar lengths, equilibrium).
//!
//! Nothing here changes the model or the solution; an [`Level::Error`] only means that the
//! calculation cannot go on (or its result cannot be trusted), a [`Level::Warn`] that the data is
//! suspicious.

use crate::{applied_resultant, Options, Prepared, StateResult, StructureType};
use e3d_core::profiles::cm_per_unit;
use e3d_core::{MaterialLibrary, Model};
use e3d_i18n::{t as tr, tf};
use std::collections::{HashMap, HashSet};

/// Two nodes closer than this (cm) are the same place.
pub const NODE_TOLERANCE_CM: f64 = 0.5;
/// Items listed per finding before "and N more".
const LIST: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Ok,
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct Step {
    /// Stable name of the check: `model`, `nodes`, `bars`, `parameters`, `supports`, `matrix`, `loads`, `results`.
    pub id: &'static str,
    pub title: String,
    pub level: Level,
    /// The first line says what was found; the rest are details.
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Log {
    pub steps: Vec<Step>,
}

impl Log {
    pub fn worst(&self) -> Level {
        self.steps.iter().map(|s| s.level).max().unwrap_or(Level::Ok)
    }
    pub fn has_errors(&self) -> bool {
        self.worst() == Level::Error
    }
    pub fn count(&self, l: Level) -> usize {
        self.steps.iter().filter(|s| s.level == l).count()
    }
    /// The errors, one line each (first line of every failed step).
    pub fn error_lines(&self) -> Vec<String> {
        self.steps.iter().filter(|s| s.level == Level::Error).flat_map(|s| s.lines.iter().take(1).cloned()).collect()
    }
    fn add(&mut self, id: &'static str, title: &str, level: Level, lines: Vec<String>) {
        self.steps.push(Step { id, title: title.to_string(), level, lines });
    }
}

/// "a, b, c and 4 more"
fn list<S: AsRef<str>>(items: &[S]) -> String {
    let shown: Vec<&str> = items.iter().take(LIST).map(|s| s.as_ref()).collect();
    if items.len() > LIST {
        format!("{} {}", shown.join(", "), tf("and {0} more", &[&(items.len() - LIST)]))
    } else {
        shown.join(", ")
    }
}

fn dist(a: &e3d_core::Node, b: &e3d_core::Node) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

/// What can be seen in the model before solving it.
pub fn precheck(model: &Model, lib: &MaterialLibrary, opts: &Options) -> Log {
    let mut log = Log::default();
    let cm = cm_per_unit(&model.units.length); // cm in one model length unit
    let tol = NODE_TOLERANCE_CM / cm; // 0.5 cm in model units
    let kind = StructureType::from_gambas(model.structure_type);
    let gr = kind.map(|k| k.gr()).unwrap_or(6);
    let node_ix: HashMap<&str, usize> = model.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();

    // 1. the model in numbers
    {
        let mut lines = vec![tf(
            "{0} nodes, {1} bars, {2} plates, {3} sections; structure: {4}",
            &[&model.nodes.len(), &model.bars.len(), &model.plates.len(), &model.sections.len().saturating_sub(1), &kind.map(|k| format!("{k:?}")).unwrap_or_else(|| model.structure_type.to_string())],
        )];
        lines.push(tf("Units: length {0}, force {1}", &[&model.units.length, &model.units.force]));
        let level = if kind.is_none() {
            lines.insert(0, tf("Structure type {0} is not supported", &[&model.structure_type]));
            Level::Error
        } else if model.nodes.len() < 2 || (model.bars.is_empty() && model.plates.is_empty()) {
            lines.insert(0, tr("The model has no nodes and bars to calculate").to_string());
            Level::Error
        } else {
            Level::Info
        };
        log.add("model", tr("Model"), level, lines);
    }

    // 2. nodes: unique handles, and no two in the same place
    {
        let mut lines = Vec::new();
        let mut seen = HashSet::new();
        let dup_handles: Vec<&str> = model.nodes.iter().filter(|n| !seen.insert(n.handle.as_str())).map(|n| n.handle.as_str()).collect();
        let mut level = Level::Ok;
        if !dup_handles.is_empty() {
            level = Level::Error;
            lines.push(tf("Repeated node numbers: {0}", &[&list(&dup_handles)]));
        }
        let bad: Vec<&str> = model.nodes.iter().filter(|n| !(n.x.is_finite() && n.y.is_finite() && n.z.is_finite())).map(|n| n.handle.as_str()).collect();
        if !bad.is_empty() {
            level = Level::Error;
            lines.push(tf("Nodes with a coordinate that is not a number: {0}", &[&list(&bad)]));
        }
        // same place within the tolerance: grid of cells of the tolerance's size
        let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        let cell = |v: f64| (v / tol).floor() as i64;
        let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
        for (i, n) in model.nodes.iter().enumerate() {
            if !(n.x.is_finite() && n.y.is_finite() && n.z.is_finite()) {
                continue;
            }
            let (cx, cy, cz) = (cell(n.x), cell(n.y), cell(n.z));
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        for &j in grid.get(&(cx + dx, cy + dy, cz + dz)).into_iter().flatten() {
                            let d = dist(n, &model.nodes[j]);
                            if d <= tol {
                                pairs.push((j, i, d));
                            }
                        }
                    }
                }
            }
            grid.entry((cx, cy, cz)).or_default().push(i);
        }
        if !pairs.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("{0} pairs of nodes in the same place (within {1} cm)", &[&pairs.len(), &NODE_TOLERANCE_CM]));
            for (a, b, d) in pairs.iter().take(LIST) {
                lines.push(tf("  nodes {0} and {1}: {2} cm apart", &[&model.nodes[*a].handle, &model.nodes[*b].handle, &format!("{:.3}", d * cm)]));
            }
            if pairs.len() > LIST {
                lines.push(tf("  and {0} more", &[&(pairs.len() - LIST)]));
            }
            lines.push(tr("Bars joined to one of them do not reach the other: the structure may split in two.").to_string());
        }
        if lines.is_empty() {
            lines.push(tf("{0} nodes: numbers are unique and none is closer than {1} cm to another", &[&model.nodes.len(), &NODE_TOLERANCE_CM]));
        }
        log.add("nodes", tr("Nodes"), level, lines);
    }

    // 3. bars reach nodes that exist
    let mut bar_len: Vec<f64> = vec![0.0; model.bars.len()];
    {
        let mut lines = Vec::new();
        let mut level = Level::Ok;
        let (mut missing, mut same, mut zero, mut short) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut pairs: HashMap<(usize, usize), &str> = HashMap::new();
        let mut twins = Vec::new();
        for (k, b) in model.bars.iter().enumerate() {
            let (i, f) = (node_ix.get(b.ni.as_str()), node_ix.get(b.nf.as_str()));
            match (i, f) {
                (Some(&i), Some(&f)) => {
                    if i == f {
                        same.push(b.handle.as_str());
                        continue;
                    }
                    let l = dist(&model.nodes[i], &model.nodes[f]);
                    bar_len[k] = l;
                    if l == 0.0 {
                        zero.push(b.handle.as_str());
                    } else if l < tol {
                        short.push(format!("{} ({} cm)", b.handle, format_args!("{:.3}", l * cm)));
                    }
                    let key = (i.min(f), i.max(f));
                    if let Some(first) = pairs.insert(key, b.handle.as_str()) {
                        twins.push(format!("{first} = {}", b.handle));
                    }
                }
                _ => missing.push(format!(
                    "{} ({})",
                    b.handle,
                    [(&b.ni, i), (&b.nf, f)].iter().filter(|(_, x)| x.is_none()).map(|(h, _)| format!("node {h}")).collect::<Vec<_>>().join(", ")
                )),
            }
        }
        if !missing.is_empty() {
            level = Level::Error;
            lines.push(tf("Bars that reach a node that does not exist: {0}", &[&list(&missing)]));
        }
        if !same.is_empty() {
            level = Level::Error;
            lines.push(tf("Bars that start and end at the same node: {0}", &[&list(&same)]));
        }
        if !zero.is_empty() {
            level = Level::Error;
            lines.push(tf("Bars of zero length: {0}", &[&list(&zero)]));
        }
        if !short.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("Bars shorter than {0} cm: {1}", &[&NODE_TOLERANCE_CM, &list(&short)]));
        }
        if !twins.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("Bars repeated between the same two nodes: {0}", &[&list(&twins)]));
        }
        if lines.is_empty() {
            let ls: Vec<f64> = bar_len.iter().copied().collect();
            let (mn, mx) = ls.iter().fold((f64::MAX, 0.0f64), |(a, b), &l| (a.min(l), b.max(l)));
            lines.push(tf("{0} bars: all reach existing nodes; length from {1} to {2} {3}", &[&model.bars.len(), &format!("{mn:.3}"), &format!("{mx:.3}"), &model.units.length]));
        }
        log.add("bars", tr("Bars and nodes"), level, lines);
    }

    // 4. bar parameters
    {
        let mut lines = Vec::new();
        let mut level = Level::Ok;
        let (mut nosec, mut bad_sec, mut slender, mut stubby, mut poisson, mut notfound) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let f = opts.factors(model);
        for (k, b) in model.bars.iter().enumerate() {
            let l = bar_len[k];
            let Some(s) = model.section(b.section) else {
                nosec.push(b.handle.as_str());
                continue;
            };
            let m = lib.resolve(&b.material);
            if m.name != b.material && m.handle != b.material {
                notfound.push(format!("{} ({})", b.handle, b.material));
            }
            let truss = matches!(kind, Some(StructureType::PlaneTruss | StructureType::SpaceTruss));
            let frame3d = kind == Some(StructureType::SpaceFrame);
            let mut bad = !(s.area > 0.0) || !(m.e > 0.0) || !s.area.is_finite();
            if !truss {
                bad |= !(s.iz > 0.0);
            }
            if frame3d {
                bad |= !(s.iy > 0.0) || !(s.ip > 0.0) || !(m.g > 0.0);
            }
            if bad {
                bad_sec.push(b.handle.as_str());
                continue;
            }
            // Poisson's ratio from E and G
            if m.g > 0.0 {
                let nu = m.e / (2.0 * m.g) - 1.0;
                if !(-0.01..=0.5).contains(&nu) {
                    poisson.push(format!("{} (ν = {nu:.2})", m.name));
                }
            }
            // depth of the section: the declared one, or that of a rectangle with the same A and Iz
            if l > 0.0 && s.iz > 0.0 {
                let h = (12.0 * s.iz / s.area).sqrt();
                if l / h > 250.0 {
                    slender.push(format!("{} (L/h = {:.0})", b.handle, l / h));
                } else if l / h < 0.5 {
                    stubby.push(format!("{} (L/h = {:.2})", b.handle, l / h));
                }
            }
        }
        let _ = f;
        poisson.sort();
        poisson.dedup();
        if !nosec.is_empty() {
            level = Level::Error;
            lines.push(tf("Bars without a section: {0}", &[&list(&nosec)]));
        }
        if !bad_sec.is_empty() {
            level = Level::Error;
            lines.push(tf("Bars with zero or missing section or material data (A, I, E, G): {0}", &[&list(&bad_sec)]));
        }
        if !notfound.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("Bars whose material is not in the project (another one is used): {0}", &[&list(&notfound)]));
        }
        if !poisson.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("Materials with an impossible Poisson ratio (E/2G − 1 outside 0..0.5): {0}", &[&list(&poisson)]));
        }
        if !slender.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("Very slender bars (length over 250 times the depth): {0}", &[&list(&slender)]));
        }
        if !stubby.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("Bars much shorter than the depth of their section: {0}. Are the units of the sections the same as those of the coordinates?", &[&list(&stubby)]));
        }
        if lines.is_empty() {
            lines.push(tf("{0} bars have section and material with consistent values", &[&model.bars.len()]));
        }
        log.add("parameters", tr("Parameters of the bars"), level, lines);
    }

    // 5. supports and connectivity
    {
        let mut lines = Vec::new();
        let mut level = Level::Ok;
        let restrained: usize = model
            .nodes
            .iter()
            .filter_map(|n| n.support.as_ref())
            .map(|s| [s.rx, s.ry, s.rz, s.rmx, s.rmy, s.rmz].iter().filter(|&&v| v != 0).count())
            .sum();
        let nsup = model.nodes.iter().filter(|n| n.support.is_some()).count();
        let rigid = match kind {
            Some(StructureType::PlaneTruss) | Some(StructureType::PlaneFrame) => 3,
            Some(StructureType::SpaceTruss) | Some(StructureType::SpaceFrame) => 6,
            None => 0,
        };
        if nsup == 0 {
            level = Level::Error;
            lines.push(tr("No node has a support: the structure would move as a rigid body").to_string());
        } else if restrained < rigid.min(if matches!(kind, Some(StructureType::PlaneTruss)) { 3 } else { rigid }) {
            level = Level::Warn;
            lines.push(tf("{0} restrained displacements: at least {1} are needed to hold the structure", &[&restrained, &rigid]));
        }
        // connected parts (bars and plates): each needs a support
        let n = model.nodes.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn root(p: &mut Vec<usize>, mut x: usize) -> usize {
            while p[x] != x {
                p[x] = p[p[x]];
                x = p[x];
            }
            x
        }
        let mut used = vec![false; n];
        for b in &model.bars {
            if let (Some(&i), Some(&f)) = (node_ix.get(b.ni.as_str()), node_ix.get(b.nf.as_str())) {
                used[i] = true;
                used[f] = true;
                let (ra, rb) = (root(&mut parent, i), root(&mut parent, f));
                parent[ra] = rb;
            }
        }
        for q in &model.plates {
            let ids: Vec<usize> = q.nodes.iter().filter_map(|h| node_ix.get(h.as_str()).copied()).collect();
            for w in ids.windows(2) {
                let (ra, rb) = (root(&mut parent, w[0]), root(&mut parent, w[1]));
                parent[ra] = rb;
            }
            for &i in &ids {
                used[i] = true;
            }
        }
        let mut comps: HashMap<usize, (Vec<usize>, bool)> = HashMap::new();
        for i in 0..n {
            if used[i] {
                let r = root(&mut parent, i);
                let e = comps.entry(r).or_insert((Vec::new(), false));
                e.0.push(i);
                e.1 |= model.nodes[i].support.is_some();
            }
        }
        let mut free: Vec<&(Vec<usize>, bool)> = comps.values().filter(|c| !c.1).collect();
        free.sort_by_key(|c| c.0[0]);
        if nsup > 0 && !free.is_empty() {
            level = Level::Error;
            lines.push(tf("{0} parts of the structure are not connected to any support", &[&free.len()]));
            for c in free.iter().take(4) {
                let nodes: Vec<&str> = c.0.iter().map(|&i| model.nodes[i].handle.as_str()).collect();
                let bars: Vec<&str> = model.bars.iter().filter(|b| node_ix.get(b.ni.as_str()).is_some_and(|i| c.0.contains(i))).map(|b| b.handle.as_str()).collect();
                lines.push(tf("  floating part: nodes {0}; bars {1}", &[&list(&nodes), &list(&bars)]));
            }
            lines.push(tr("A part with no support moves freely, so the matrix has no solution (zero pivot). Join it to the rest or support it.").to_string());
        }
        if comps.len() > 1 && free.is_empty() {
            level = level.max(Level::Info);
            lines.push(tf("The structure has {0} separate parts, each with its support", &[&comps.len()]));
        }
        // nodes with every bar hinged
        if matches!(kind, Some(StructureType::PlaneFrame | StructureType::SpaceFrame)) {
            let mut ends: HashMap<usize, (usize, usize)> = HashMap::new(); // node -> (bar ends, hinged ends)
            for b in &model.bars {
                for (h, hinged) in [(&b.ni, matches!(b.releases, 1 | 3)), (&b.nf, matches!(b.releases, 2 | 3))] {
                    if let Some(&i) = node_ix.get(h.as_str()) {
                        let e = ends.entry(i).or_default();
                        e.0 += 1;
                        e.1 += usize::from(hinged);
                    }
                }
            }
            let plate_nodes: HashSet<usize> = model.plates.iter().flat_map(|q| q.nodes.iter().filter_map(|h| node_ix.get(h.as_str()).copied())).collect();
            let hinged: Vec<&str> = ends
                .iter()
                .filter(|(i, (n, h))| n == h && !plate_nodes.contains(i) && model.nodes[**i].support.as_ref().is_none_or(|s| s.rmx + s.rmy + s.rmz == 0))
                .map(|(i, _)| model.nodes[*i].handle.as_str())
                .collect();
            if !hinged.is_empty() {
                level = level.max(Level::Warn);
                let mut h = hinged;
                h.sort();
                lines.push(tf("Nodes where every bar is hinged (the rotation there has no stiffness): {0}", &[&list(&h)]));
            }
        }
        if lines.is_empty() {
            lines.push(tf("{0} nodes with supports, {1} restrained displacements; the structure is one connected part with a support", &[&nsup, &restrained]));
        }
        log.add("supports", tr("Supports and connectivity"), level, lines);
    }

    // 6. the matrix
    {
        let mut lines = Vec::new();
        let mut level = Level::Info;
        let eq = model.nodes.len() * gr;
        lines.push(tf("{0} displacements per node × {1} nodes = {2} equations", &[&gr, &model.nodes.len(), &eq]));
        if !model.plates.is_empty() && kind != Some(StructureType::SpaceFrame) {
            level = Level::Error;
            lines.insert(0, tr("Plates need a space frame (type 4): the other types have fewer displacements per node").to_string());
        }
        // plane structures: every node in one plane
        if matches!(kind, Some(StructureType::PlaneTruss | StructureType::PlaneFrame)) {
            if let Some(z0) = model.nodes.first().map(|n| n.z) {
                let out: Vec<&str> = model.nodes.iter().filter(|n| (n.z - z0).abs() > tol).map(|n| n.handle.as_str()).collect();
                if !out.is_empty() {
                    level = level.max(Level::Warn);
                    lines.push(tf("Plane structure, but these nodes are out of the plane of the first one (z differs): {0}. The z coordinate is not used.", &[&list(&out)]));
                }
            }
        }
        // load components that this kind of structure has no displacement for
        if matches!(kind, Some(StructureType::PlaneTruss | StructureType::SpaceTruss | StructureType::PlaneFrame)) {
            let moments = model.nodes.iter().any(|n| n.loads.iter().any(|c| c.mx != 0.0 || c.my != 0.0));
            if moments && !matches!(kind, Some(StructureType::PlaneFrame)) {
                level = level.max(Level::Warn);
                lines.push(tr("There are node moments, and a truss has no rotations: they are ignored").to_string());
            }
        }
        let (name, extra) = match opts.solver {
            crate::SolverKind::Gauss => ("Gauss", tf("full matrix of {0} MB", &[&((eq * eq) as f64 * 8e-6).round()])),
            crate::SolverKind::Band => ("band", String::new()),
            crate::SolverKind::SparseLdl => ("sparse LDLᵀ", String::new()),
            crate::SolverKind::Pcg => ("PCG", String::new()),
        };
        lines.push(tf("Solver: {0} {1}", &[&name, &extra]));
        log.add("matrix", tr("Calculation matrix"), level, lines);
    }

    // 7. loads
    {
        let mut lines = Vec::new();
        let mut level = Level::Ok;
        let ncase = model.n_cases() as i32;
        let mut per_state: std::collections::BTreeMap<i32, usize> = Default::default();
        let (mut stray, mut nan, mut beyond) = (Vec::new(), Vec::new(), Vec::new());
        for n in &model.nodes {
            for c in &n.loads {
                *per_state.entry(c.state).or_default() += 1;
                if ![c.fx, c.fy, c.fz, c.mx, c.my, c.mz].iter().all(|v| v.is_finite()) {
                    nan.push(format!("node {}", n.handle));
                }
                if c.state < 1 || c.state > ncase {
                    stray.push(format!("node {} (state {})", n.handle, c.state));
                }
            }
        }
        for (k, b) in model.bars.iter().enumerate() {
            for c in &b.loads {
                *per_state.entry(c.state).or_default() += 1;
                if ![c.px, c.py, c.pz, c.a, c.b, c.c].iter().all(|v| v.is_finite()) {
                    nan.push(format!("bar {}", b.handle));
                }
                if c.state < 1 || c.state > ncase {
                    stray.push(format!("bar {} (state {})", b.handle, c.state));
                }
                let l = bar_len[k];
                let out = match c.kind % 20 {
                    1 => c.a < -1e-9 || c.a > l * (1.0 + 1e-9),
                    3 => c.a < -1e-9 || c.b > l * (1.0 + 1e-9) || c.a > c.b,
                    _ => false,
                };
                if out && l > 0.0 {
                    beyond.push(format!("{} (a = {}, b = {}, L = {:.3})", b.handle, c.a, c.b, l));
                }
            }
        }
        for q in &model.plates {
            for c in &q.loads {
                *per_state.entry(c.state).or_default() += 1;
            }
        }
        if !nan.is_empty() {
            level = Level::Error;
            lines.push(tf("Loads with a value that is not a number: {0}", &[&list(&nan)]));
        }
        if !beyond.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("Loads placed outside the bar: {0}", &[&list(&beyond)]));
        }
        if !stray.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tf("Loads in a state that is not a load case (they are not used): {0}", &[&list(&stray)]));
        }
        let real: Vec<String> = per_state.iter().filter(|(s, _)| (1..=ncase).contains(*s)).map(|(s, n)| format!("{} {} ({n})", s, model.state_names.get((*s - 1) as usize).map(|x| x.as_str()).unwrap_or(""))).collect();
        if real.is_empty() {
            level = level.max(Level::Warn);
            lines.push(tr("There are no loads: every displacement will be zero").to_string());
        } else {
            lines.push(tf("Load cases with loads: {0}", &[&list(&real)]));
        }
        if lines.len() == 1 && level == Level::Ok {
            // only the summary
        }
        log.add("loads", tr("Loads"), level, lines);
    }
    log
}

/// What came out: errors of the solver explained, displacements against the bar lengths, equilibrium.
pub fn postcheck(log: &mut Log, model: &Model, prep: &Prepared, results: &[(i32, Result<&StateResult, &str>)], seconds: f64) {
    let cm = cm_per_unit(&model.units.length);
    let node_ix: HashMap<&str, usize> = model.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
    // longest bar at each node, and overall
    let mut reach = vec![0.0f64; model.nodes.len()];
    let mut lmax = 0.0f64;
    for b in &model.bars {
        if let (Some(&i), Some(&f)) = (node_ix.get(b.ni.as_str()), node_ix.get(b.nf.as_str())) {
            let l = dist(&model.nodes[i], &model.nodes[f]);
            reach[i] = reach[i].max(l);
            reach[f] = reach[f].max(l);
            lmax = lmax.max(l);
        }
    }
    for q in &model.plates {
        let ids: Vec<usize> = q.nodes.iter().filter_map(|h| node_ix.get(h.as_str()).copied()).collect();
        for &i in &ids {
            for &j in &ids {
                reach[i] = reach[i].max(dist(&model.nodes[i], &model.nodes[j]));
                lmax = lmax.max(reach[i]);
            }
        }
    }
    let mut lines = Vec::new();
    let mut level = Level::Ok;
    let mut solved = 0;
    for (s, r) in results {
        let name = model.state_names.get((*s - 1) as usize).filter(|_| *s >= 1).cloned().unwrap_or_else(|| tf("combination {0}", &[&(*s - model.n_cases() as i32)]));
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                level = Level::Error;
                lines.push(tf("State {0} ({1}): could not be solved: {2}", &[s, &name, e]));
                if e.contains("zero pivot") {
                    lines.push(tr("  A zero pivot means a displacement with no stiffness: a part of the structure that is not held (see Supports and connectivity) or a node where every bar is hinged.").to_string());
                }
                continue;
            }
        };
        solved += 1;
        let mut notes = Vec::new();
        let mut here = Level::Ok;
        // numbers
        let finite = r.displacements.iter().all(|d| d.iter().all(|v| v.is_finite()));
        if !finite {
            here = Level::Error;
            notes.push(tr("the displacements contain values that are not numbers").to_string());
        } else {
            // translations against the reach of the node's bars
            let mut worst: Option<(usize, f64, f64)> = None; // node, displacement, ratio to the longest bar
            for (i, d) in r.displacements.iter().enumerate() {
                let t = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let ref_len = if reach[i] > 0.0 { reach[i] } else { lmax };
                if ref_len > 0.0 {
                    let ratio = t / ref_len;
                    if worst.is_none_or(|w| ratio > w.2) {
                        worst = Some((i, t, ratio));
                    }
                }
            }
            if let Some((i, t, ratio)) = worst {
                let h = &model.nodes[i].handle;
                if ratio > 1.0 {
                    here = Level::Error;
                    notes.push(tf("node {0} moves {1} {2}, more than the longest bar that reaches it: the result makes no sense (units? a mechanism?)", &[h, &format!("{t:.4}"), &model.units.length]));
                } else if ratio > 0.05 {
                    here = here.max(Level::Warn);
                    notes.push(tf("node {0} moves {1} {2}, {3} % of its longest bar: large for a linear calculation", &[h, &format!("{t:.4}"), &model.units.length, &format!("{:.1}", ratio * 100.0)]));
                } else {
                    notes.push(tf("largest displacement: node {0}, {1} {2} ({3} cm), {4} % of its longest bar", &[h, &format!("{t:.4e}"), &model.units.length, &format!("{:.3}", t * cm), &format!("{:.2}", ratio * 100.0)]));
                }
            }
            let rot = r.displacements.iter().enumerate().map(|(i, d)| ((d[3] * d[3] + d[4] * d[4] + d[5] * d[5]).sqrt(), i)).fold((0.0f64, 0usize), |a, b| if b.0 > a.0 { b } else { a });
            if rot.0 > 0.1 {
                here = here.max(Level::Warn);
                notes.push(tf("node {0} rotates {1} rad: large for a linear calculation", &[&model.nodes[rot.1].handle, &format!("{:.3}", rot.0)]));
            }
        }
        // equilibrium of the forces
        let applied = applied_resultant(prep, *s);
        let reac: [f64; 3] = [0, 1, 2].map(|k| r.reactions.iter().map(|(_, f)| f[k]).sum());
        let scale = (0..3).map(|k| applied[k].abs().max(reac[k].abs())).fold(0.0, f64::max);
        if scale > 0.0 {
            let res = (0..3).map(|k| (applied[k] + reac[k]).abs()).fold(0.0, f64::max);
            if res > 1e-6 * scale {
                here = here.max(Level::Warn);
                notes.push(tf("equilibrium: loads + reactions leave {0} ({1} % of the load; temperature loads have no resultant)", &[&format!("{res:.4e}"), &format!("{:.4}", 100.0 * res / scale)]));
            } else {
                notes.push(tf("equilibrium: loads + reactions = 0 (residual {0})", &[&format!("{res:.1e}")]));
            }
        }
        if r.dropped_terms > 0 {
            here = here.max(Level::Warn);
            notes.push(tf("{0} stiffness terms fell outside the band and were dropped", &[&r.dropped_terms]));
        }
        level = level.max(here);
        let mark = match here {
            Level::Ok | Level::Info => "✔",
            Level::Warn => "⚠",
            Level::Error => "✖",
        };
        lines.push(format!("{mark} {}", tf("State {0} ({1})", &[s, &name])));
        lines.extend(notes.into_iter().map(|n| format!("    {n}")));
    }
    if lines.is_empty() {
        lines.push(tr("Nothing to solve: no state has loads").to_string());
        level = Level::Warn;
    }
    lines.insert(0, tf("{0} states solved in {1} s", &[&solved, &format!("{seconds:.3}")]));
    log.add("results", tr("Results"), level, lines);
}

#[cfg(test)]
mod tests {
    use super::*;
    use e3d_core::{Bar, Model, Node, NodeLoad, Support};

    fn node(h: &str, x: f64, y: f64) -> Node {
        Node { handle: h.into(), x, y, ..Default::default() }
    }

    fn frame() -> Model {
        let mut m = Model::default();
        m.structure_type = 4;
        let mut n1 = node("1", 0.0, 0.0);
        n1.support = Some(Support { rx: 1, ry: 1, rz: 1, rmx: 1, rmy: 1, rmz: 1 });
        let mut n2 = node("2", 4.0, 0.0);
        n2.loads.push(NodeLoad { fy: -1.0, state: 1, ..Default::default() });
        m.nodes = vec![n1, n2];
        let s = m.rect_section(0.2, 0.4);
        m.bars.push(Bar { handle: "1".into(), ni: "1".into(), nf: "2".into(), material: "Acero_ADN420".into(), section: Some(s), ..Default::default() });
        m
    }

    /// The messages are looked up in English here, whatever the language of the program.
    fn english() {
        e3d_i18n::set(e3d_i18n::Lang::En);
    }

    fn step<'a>(l: &'a Log, id: &str) -> &'a Step {
        l.steps.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("{id}: {:?}", l.steps.iter().map(|s| s.id).collect::<Vec<_>>()))
    }

    #[test]
    fn a_good_model_has_no_warnings() {
        english();
        let m = frame();
        let l = precheck(&m, &MaterialLibrary::builtin(), &Options::default());
        assert!(l.worst() <= Level::Info, "{:#?}", l.steps);
    }

    #[test]
    fn coincident_nodes_within_half_a_centimetre() {
        english();
        let mut m = frame();
        m.nodes.push(node("3", 4.004, 0.0)); // 0.4 cm from node 2 (units metr)
        m.nodes.push(node("4", 4.0, 0.006)); // 0.6 cm away: not the same place
        let l = precheck(&m, &MaterialLibrary::builtin(), &Options::default());
        let s = step(&l, "nodes");
        assert_eq!(s.level, Level::Warn);
        assert!(s.lines.iter().any(|x| x.contains("nodes 2 and 3")), "{:?}", s.lines);
        assert!(!s.lines.iter().any(|x| x.contains("nodes 2 and 4") || x.contains("nodes 3 and 4") && false));
    }

    #[test]
    fn bars_to_missing_nodes_and_zero_length() {
        english();
        let mut m = frame();
        m.bars.push(Bar { handle: "7".into(), ni: "1".into(), nf: "99".into(), material: "Acero_ADN420".into(), section: Some(1), ..Default::default() });
        m.nodes.push(node("3", 0.0, 0.0)); // on top of node 1
        m.bars.push(Bar { handle: "8".into(), ni: "1".into(), nf: "3".into(), material: "Acero_ADN420".into(), section: Some(1), ..Default::default() });
        let l = precheck(&m, &MaterialLibrary::builtin(), &Options::default());
        let s = step(&l, "bars");
        assert_eq!(s.level, Level::Error);
        assert!(s.lines.iter().any(|x| x.contains("7 (node 99)")), "{:?}", s.lines);
        assert!(s.lines.iter().any(|x| x.contains("zero length") && x.contains('8')));
    }

    #[test]
    fn a_floating_bar_is_found() {
        english();
        // the real case: bar 44 between nodes that nothing else touches
        let mut m = frame();
        m.nodes.push(node("37", 10.0, 0.0));
        m.nodes.push(node("38", 13.0, 0.0));
        m.bars.push(Bar { handle: "44".into(), ni: "37".into(), nf: "38".into(), material: "Acero_ADN420".into(), section: Some(1), ..Default::default() });
        let l = precheck(&m, &MaterialLibrary::builtin(), &Options::default());
        let s = step(&l, "supports");
        assert_eq!(s.level, Level::Error);
        assert!(s.lines.iter().any(|x| x.contains("nodes 37, 38") && x.contains("bars 44")), "{:?}", s.lines);
        assert!(l.has_errors());
    }

    #[test]
    fn unreasonable_parameters_are_flagged() {
        english();
        let mut m = frame();
        // a section of 30 m depth on a 4 m bar: centimetres typed where metres are expected
        let s = m.rect_section(20.0, 30.0);
        m.bars[0].section = Some(s);
        let l = precheck(&m, &MaterialLibrary::builtin(), &Options::default());
        assert_eq!(step(&l, "parameters").level, Level::Warn);
        // no support at all
        let mut m = frame();
        m.nodes[0].support = None;
        assert_eq!(step(&precheck(&m, &MaterialLibrary::builtin(), &Options::default()), "supports").level, Level::Error);
    }

    #[test]
    fn a_hinged_node_and_loads_outside_the_bar() {
        english();
        let mut m = frame();
        m.bars[0].releases = 2; // end at node 2 hinged: the only bar there
        m.bars[0].loads.push(e3d_core::BarLoad { kind: 3, py: -1.0, a: 1.0, b: 9.0, state: 1, ..Default::default() });
        let l = precheck(&m, &MaterialLibrary::builtin(), &Options::default());
        assert!(step(&l, "supports").lines.iter().any(|x| x.contains("every bar is hinged") && x.contains('2')));
        assert_eq!(step(&l, "loads").level, Level::Warn);
    }

    #[test]
    fn results_are_checked_against_the_bar_lengths() {
        english();
        let m = frame();
        let lib = MaterialLibrary::builtin();
        let opts = Options::default();
        let p = crate::prepare(&m, &lib, &opts).unwrap();
        let r = crate::solve(&p, 1, &opts).unwrap();
        let mut log = Log::default();
        postcheck(&mut log, &m, &p, &[(1, Ok(&r))], 0.001);
        let s = step(&log, "results");
        assert!(s.level <= Level::Info, "{:?}", s.lines);
        assert!(s.lines.iter().any(|x| x.contains("equilibrium")));
        // a result that is absurd: the free end moves 10 times the bar
        let mut bad = r.clone();
        bad.displacements[1][1] = -40.0;
        let mut log = Log::default();
        postcheck(&mut log, &m, &p, &[(1, Ok(&bad))], 0.001);
        assert_eq!(step(&log, "results").level, Level::Error);
        let mut log = Log::default();
        postcheck(&mut log, &m, &p, &[(1, Err("zero pivot at node 2, dof 0"))], 0.0);
        assert!(step(&log, "results").lines.iter().any(|x| x.contains("not held")));
    }
}
