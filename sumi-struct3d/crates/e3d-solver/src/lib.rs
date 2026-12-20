//! estru3D stiffness-method solver.
//!
//! Close port of `clc.module` (assembly, loads, boundary conditions, end
//! forces, section forces, reactions, combinations) and of the Gambas solver
//! in `Library/matrix8.module` (`solucionarXgaussBanda2`, `solucionarXgauss`).
//! The C library `libmatrix8` is not used by estru3D any more and is not
//! ported.
//!
//! Two modes ([`Options::compat`]):
//! * **fixed** (default): the intended behaviour. Differs from Gambas in
//!   [`FIXES`]; comparing with Gambas shows exactly where Gambas must be fixed.
//! * **Gambas-compatible**: reproduces the Gambas program, to check the port.
//!
//! Otherwise the port is deliberately literal, so results can be compared with
//! the Gambas program bit for bit:
//! * the same 12x12 work matrices are used for every structure type, with the
//!   same leftovers (e.g. the 3D rotation terms that remain in a plane truss);
//! * the same operation order (Gambas evaluates `* /` left to right, and
//!   `x ^ n` with -4 <= n <= 4 by multiplication, see [`gpow`]);
//! * bar loads are `Single` (f32) in Gambas, combinations too;
//! * the same quirks: see `docs/COMPARISON.md`, section "Solver".
//!
//! Function names keep the Gambas names in their doc comments.

pub mod elastic;
pub mod gpow;
pub mod diag;
pub mod plates;
pub mod sparse;

use e3d_core::units::UnitFactors;
use e3d_core::{MaterialLibrary, Model, NodeLoad, Support, Units};
use gpow::*;

pub(crate) type M12 = [[f64; 12]; 12];
type V12 = [f64; 12];

const Z12: M12 = [[0.0; 12]; 12];

/// `datos.tipo`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructureType {
    /// `reticuladoplano` = 1, 2 dof per node (ux, uy)
    PlaneTruss,
    /// `reticuladoespacial` = 2, 3 dof (ux, uy, uz)
    SpaceTruss,
    /// `porticoplano` = 3, 3 dof (ux, uy, rz)
    PlaneFrame,
    /// `porticoespacial` = 4, 6 dof
    SpaceFrame,
}

impl StructureType {
    /// `chequeoestructura` turns tipo <= 0 into 1, then `SetGL`.
    pub fn from_gambas(tipo: i32) -> Option<StructureType> {
        match tipo {
            t if t <= 1 => Some(StructureType::PlaneTruss),
            2 => Some(StructureType::SpaceTruss),
            3 => Some(StructureType::PlaneFrame),
            4 => Some(StructureType::SpaceFrame),
            _ => None,
        }
    }

    /// `clc.gr` – degrees of freedom per node.
    pub fn gr(self) -> usize {
        match self {
            StructureType::PlaneTruss => 2,
            StructureType::SpaceTruss | StructureType::PlaneFrame => 3,
            StructureType::SpaceFrame => 6,
        }
    }
}

/// `setting.solver`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverKind {
    /// "4-Banda": symmetric band storage, `solucionarXgaussBanda2`.
    Band,
    /// "1-Gauss": full storage, `solucionarXgauss`.
    Gauss,
    /// Not in Gambas: sparse LDLᵀ with a minimum degree node order.
    SparseLdl,
    /// Not in Gambas: conjugate gradients, node-block Jacobi preconditioner.
    Pcg,
}

impl SolverKind {
    pub const ALL: [SolverKind; 4] = [SolverKind::Band, SolverKind::Gauss, SolverKind::SparseLdl, SolverKind::Pcg];

    pub fn name(self) -> &'static str {
        match self {
            SolverKind::Band => "band",
            SolverKind::Gauss => "gauss",
            SolverKind::SparseLdl => "sparse",
            SolverKind::Pcg => "pcg",
        }
    }

    pub fn parse(s: &str) -> Option<SolverKind> {
        SolverKind::ALL.into_iter().find(|k| k.name().eq_ignore_ascii_case(s))
    }
}

/// Gambas bugs corrected in fixed mode (id, description). Keep in sync with
/// `docs/COMPARISON.md`.
pub const FIXES: &[(&str, &str)] = &[
    ("F1", "material E/G scaled with the file's units (Gambas: units in effect before the file was read, metr/kilo in a fresh session)"),
    ("F2", "bandwidth from |nf - ni| (Gambas: only positive differences; terms outside the band were dropped)"),
    ("F3", "point load, bar hinged at one end: end shear = P - start shear (Gambas used VecCarBarAux[2]/[3])"),
    ("F4", "uniform load, restriccion 2: end shear 3/8 qL (Gambas: 5/8 qL at both ends)"),
    ("F5", "deflected shape, global uniform load (type 22): z deflection with the uniform-load formula (Gambas: point-load formula)"),
    ("F6", "deflected shape, triangular loads: 7/360 l³ x term (Gambas: 84/4320 x, missing l³)"),
    ("F7", "displacements below 1e-100 (penalty residue at supports) reported as 0 for every node (Gambas: VerificarResultados stops at the first node that moves)"),
    ("F8", "deflected shape drawn with the local->global transpose (Gambas Local3D: mirrored on inclined and vertical bars)"),
];

#[derive(Debug, Clone)]
pub struct Options {
    pub solver: SolverKind,
    /// Reproduce the Gambas program, bugs included (see [`FIXES`]).
    pub compat: bool,
    /// Override the factors that scale material E/G from the library
    /// (kilo/cm2). `None`: the file's units (fixed) or metr/kilo, as a freshly
    /// started Gambas (compat).
    pub material_factors: Option<UnitFactors>,
    /// `setting.PasoCalcularEsfuerzos`: intervals per bar for section forces.
    pub section_steps: usize,
    /// Renumber the nodes: minimum degree for the sparse solver, reverse
    /// Cuthill–McKee (narrower band) for the others. Not in Gambas mode
    /// (the node order is part of what it reproduces).
    pub renumber: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { solver: SolverKind::SparseLdl, compat: false, material_factors: None, section_steps: 25, renumber: true }
    }
}

impl Options {
    /// Gambas-compatible options.
    pub fn gambas() -> Self {
        Options { solver: SolverKind::Band, compat: true, renumber: false, ..Options::default() }
    }

    fn factors(&self, model: &Model) -> UnitFactors {
        self.material_factors.unwrap_or_else(|| {
            if self.compat {
                UnitFactors::from_units(&Units::default())
            } else {
                UnitFactors::from_units(&model.units)
            }
        })
    }
}

#[derive(Debug)]
pub enum SolveError {
    UnsupportedType(i32),
    /// `chequeoestructura` errors (Gambas aborts the calculation).
    Check(Vec<String>),
    /// Zero pivot: a code error, or a mechanism such as a node where every
    /// connected bar is hinged (no stiffness for that dof, the 1e200 penalty
    /// of a support does not help: 0 * 1e200 = 0). See `error_rotulas`.
    ZeroPivot { row: usize },
    /// An error shared by several load states (see [`solve_all`]).
    Shared(String),
    /// [`SolveError::ZeroPivot`] located on a node.
    ZeroPivotAt { node: String, dof: usize, row: usize },
    /// Bad setup found before solving: a node displacement with zero
    /// stiffness (e.g. every bar hinged at that node). `bars` describes the
    /// bars reaching the node: (handle, releases, which end is the node).
    Mechanism { node: String, dof: &'static str, bars: Vec<(String, i32, &'static str)> },
}

impl std::fmt::Display for SolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SolveError::UnsupportedType(t) => write!(f, "unsupported structure type {t}"),
            SolveError::Check(e) => write!(f, "structure check failed: {}", e.join("; ")),
            SolveError::ZeroPivot { row } => write!(f, "zero pivot at equation {row}"),
            SolveError::Shared(m) => write!(f, "{m}"),
            SolveError::Mechanism { node, dof, bars } => {
                let list: Vec<String> = bars
                    .iter()
                    .map(|(h, r, end)| format!("bar {h} ({end} node, restriccion {r}{})", release_note(*r, end)))
                    .collect();
                write!(
                    f,
                    "structure is a mechanism: node {node} has no stiffness for {dof}. Bars at this node: {}",
                    list.join(", ")
                )
            }
            SolveError::ZeroPivotAt { node, dof, row } => write!(
                f,
                "zero pivot at node {node}, dof {dof} (equation {row}): no stiffness for that displacement. \
                 Either a code error or a mechanism, e.g. every bar hinged at that node (error_rotulas)"
            ),
        }
    }
}

impl std::error::Error for SolveError {}

/// Human hint for a bar end: is it hinged at that end?
fn release_note(r: i32, end: &str) -> &'static str {
    let hinged = match end {
        "start" => r & 1 == 1,
        _ => r & 2 == 2,
    };
    match (r, hinged) {
        (0, _) => "",
        (3, _) => ": hinged at both ends",
        (_, true) => ": hinged here",
        _ => "",
    }
}

impl StructureType {
    /// Names of the node dofs, in the order of the global vector.
    pub fn dof_names(self) -> &'static [&'static str] {
        match self {
            StructureType::PlaneTruss => &["ux", "uy"],
            StructureType::SpaceTruss => &["ux", "uy", "uz"],
            StructureType::PlaneFrame => &["ux", "uy", "rz"],
            StructureType::SpaceFrame => &["ux", "uy", "uz", "rx", "ry", "rz"],
        }
    }
}

/// `ClsCargaBarra` as the solver sees it (values already rounded to Single).
#[derive(Debug, Clone, Copy)]
pub struct Load {
    pub kind: i32,
    pub px: f64,
    pub py: f64,
    pub pz: f64,
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub state: i32,
}

#[derive(Debug, Clone)]
pub struct PNode {
    pub handle: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub support: Option<Support>,
    pub loads: Vec<NodeLoad>,
}

#[derive(Debug, Clone)]
pub struct PBar {
    pub handle: String,
    /// 0-based node indices (`indice - 1`)
    pub ni: usize,
    pub nf: usize,
    pub nf_handle: String,
    pub e: f64,
    pub g: f64,
    pub area: f64,
    pub ip: f64,
    pub iy: f64,
    pub iz: f64,
    pub releases: i32,
    /// `e3d.longitud`
    pub l: f64,
    pub lx: f64,
    pub ly: f64,
    pub lz: f64,
    pub loads: Vec<Load>,
}

/// Model data resolved for calculation (materials, sections, indices,
/// combinations), i.e. the state after `combinar` + `ReIndexNodes`.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub kind: StructureType,
    pub gr: usize,
    pub nodes: Vec<PNode>,
    pub bars: Vec<PBar>,
    /// Not in Gambas: shell elements.
    pub plates: Vec<PPlate>,
    pub warnings: Vec<String>,
    pub compat: bool,
    /// Number of load cases of the model (the generated combinations follow them)
    pub cases: usize,
}

/// A shell element ready for calculation.
#[derive(Debug, Clone)]
pub struct PPlate {
    pub handle: String,
    /// 0-based node indices
    pub nodes: [usize; 4],
    pub props: plates::ShellProps,
    pub loads: Vec<e3d_core::PlateLoad>,
}

impl PPlate {
    pub fn coords(&self, p: &Prepared) -> [[f64; 3]; 4] {
        self.nodes.map(|i| [p.nodes[i].x, p.nodes[i].y, p.nodes[i].z])
    }
}

/// Bar end forces in local axes (`EsfExtBar`): n, qy, qz, t, my, mz.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EndForces {
    pub ni: [f64; 6],
    pub nf: [f64; 6],
}

#[derive(Debug, Clone)]
pub struct StateResult {
    pub state: i32,
    /// Bandwidth used (`matrix8.anchobanda`).
    pub bandwidth: usize,
    /// Non-zero stiffness terms that fell outside the band and were dropped.
    pub dropped_terms: usize,
    /// Per node: dx, dy, dz, rx, ry, rz (`dezplazamientos`).
    pub displacements: Vec<[f64; 6]>,
    /// Per bar.
    pub end_forces: Vec<EndForces>,
    /// Per bar, per solicitation (N, Qy, Qz, T, My, Mz): `section_steps + 1`
    /// values (`EsfSec`).
    pub sections: Vec<[Vec<f64>; 6]>,
    /// (node index, fx, fy, fz, mx, my, mz) for nodes with supports.
    pub reactions: Vec<(usize, [f64; 6])>,
    /// Iterative solver only: iterations and residual.
    pub cg: Option<sparse::CgInfo>,
    /// Per plate: [mx, my, mxy, qx, qy] at its centre, local axes, moments
    /// positive with the bottom in tension.
    pub plates: Vec<[f64; 5]>,
}

// ---------------------------------------------------------------------------
// preparation: chequeoestructura, combinar, ReIndexNodes
// ---------------------------------------------------------------------------

/// `e3d.chequeoestructura(check_nudos Or check_barras Or check_datos Or check_apoyos)`
fn check(model: &Model, kind: StructureType, bars: &[(f64, f64, Option<&e3d_core::Section>, f64)]) -> Vec<String> {
    let mut errs = Vec::new();
    if model.nodes.len() < 2 {
        errs.push("not enough nodes (error_nudosinsuficientes)".to_string());
    }
    let loose: Vec<&str> = model
        .nodes
        .iter()
        .filter(|n| !model.bars.iter().any(|b| b.ni == n.handle || b.nf == n.handle) && !model.plates.iter().any(|q| q.nodes.contains(&n.handle)))
        .map(|n| n.handle.as_str())
        .collect();
    if !loose.is_empty() {
        errs.push(format!("nodes without bars: {} (error_nudossueltos)", loose.join(", ")));
    }
    if model.bars.is_empty() && model.plates.is_empty() {
        errs.push("not enough bars (error_barrasinsuficientes)".to_string());
    }
    for (b, &(l, e, sec, g)) in model.bars.iter().zip(bars) {
        let both_missing = model.node(&b.ni).is_none() && model.node(&b.nf).is_none();
        if both_missing || l == 0.0 {
            errs.push(format!("bar {}: undefined nodes or zero length (error_barrassueltas)", b.handle));
        }
        let Some(s) = sec else {
            errs.push(format!("bar {}: no section", b.handle));
            continue;
        };
        let mut bad = s.area <= 0.0 || e <= 0.0;
        if matches!(kind, StructureType::PlaneFrame | StructureType::SpaceFrame) {
            bad |= s.iz <= 0.0;
        }
        if kind == StructureType::SpaceFrame {
            bad |= s.ip <= 0.0 || s.iy <= 0.0 || s.iz <= 0.0 || g <= 0.0;
        }
        if bad {
            errs.push(format!("bar {}: missing section/material data (error_barrassindatos)", b.handle));
        }
    }
    errs
}

/// Builds the calculation data. Applies `BorrarEstado(11..20)` + `combinar`.
pub fn prepare(model: &Model, lib: &MaterialLibrary, opts: &Options) -> Result<Prepared, SolveError> {
    let kind = StructureType::from_gambas(model.structure_type).ok_or(SolveError::UnsupportedType(model.structure_type))?;
    let gr = kind.gr();
    let f = opts.factors(model);
    let mut warnings = Vec::new();

    let node_index = |h: &str| model.node_index(h);

    // geometry and properties as Gambas reads them
    let mut props = Vec::with_capacity(model.bars.len());
    for b in &model.bars {
        let (ni, nf) = (model.node(&b.ni), model.node(&b.nf));
        let l = match (ni, nf) {
            (Some(a), Some(c)) => pw(p2(c.x - a.x) + p2(c.y - a.y) + p2(c.z - a.z), 0.5),
            _ => 0.0, // Try ... Return 0
        };
        let m = lib.resolve(&b.material);
        props.push((l, m.e * f.factor_eg, model.section(b.section), m.g * f.factor_eg));
    }
    let mut errs = check(model, kind, &props);
    // a material that is not in the library must not be replaced by the first one: the results would be someone else's
    let mut unknown: Vec<&str> = model.bars.iter().map(|b| b.material.as_str()).filter(|m| !lib.materials.iter().any(|x| x.name == *m || x.handle == *m)).collect();
    unknown.sort();
    unknown.dedup();
    if !unknown.is_empty() {
        errs.push(format!("material not in the library: {}", unknown.join(", ")));
    }
    if !errs.is_empty() {
        return Err(SolveError::Check(errs));
    }

    let combos = &model.combinations;
    let ncase = model.n_cases() as i32;
    let is_combo = |s: i32| s > ncase && s <= 2 * ncase;

    let mut nodes = Vec::with_capacity(model.nodes.len());
    for n in &model.nodes {
        let mut loads: Vec<NodeLoad> = n.loads.iter().copied().filter(|c| !is_combo(c.state)).collect();
        let base = loads.clone();
        for comb in ncase + 1..=2 * ncase {
            for e in 1..=ncase {
                let k = combos[(comb - ncase - 1) as usize][(e - 1) as usize];
                if k == 0.0 {
                    continue;
                }
                for c in base.iter().filter(|c| c.state == e) {
                    loads.push(NodeLoad {
                        fx: 0.0 + c.fx * k,
                        fy: 0.0 + c.fy * k,
                        fz: 0.0 + c.fz * k,
                        mx: 0.0 + c.mx * k,
                        my: 0.0 + c.my * k,
                        mz: 0.0 + c.mz * k,
                        state: comb,
                    });
                }
            }
        }
        nodes.push(PNode { handle: n.handle.clone(), x: n.x, y: n.y, z: n.z, support: n.support, loads });
    }

    let mut bars = Vec::with_capacity(model.bars.len());
    for (b, &(l, e, sec, g)) in model.bars.iter().zip(&props) {
        let (Some(ni), Some(nf)) = (node_index(&b.ni), node_index(&b.nf)) else {
            // Gambas: runtime error (Null object) in GenMatRigEst
            return Err(SolveError::Check(vec![format!("bar {}: node '{}' or '{}' does not exist", b.handle, b.ni, b.nf)]));
        };
        let sec = sec.expect("checked above");
        let (a, c) = (&model.nodes[ni], &model.nodes[nf]);
        let mut loads: Vec<Load> = b
            .loads
            .iter()
            .filter(|c| !is_combo(c.state))
            .map(|c| Load {
                kind: c.kind,
                px: single(c.px),
                py: single(c.py),
                pz: single(c.pz),
                a: single(c.a),
                b: single(c.b),
                c: single(c.c),
                state: c.state,
            })
            .collect();
        let base = loads.clone();
        for comb in ncase + 1..=2 * ncase {
            for st in 1..=ncase {
                let k = combos[(comb - ncase - 1) as usize][(st - 1) as usize];
                if k == 0.0 {
                    continue;
                }
                for c in base.iter().filter(|c| c.state == st) {
                    loads.push(Load { px: single(c.px * k), py: single(c.py * k), pz: single(c.pz * k), state: comb, ..*c });
                }
            }
        }
        if opts.compat && nf < ni {
            warnings.push(format!(
                "bar {}: start node index {} > end node index {} (bandwidth ignores it, see error_nimayor)",
                b.handle,
                ni + 1,
                nf + 1
            ));
        }
        bars.push(PBar {
            handle: b.handle.clone(),
            ni,
            nf,
            nf_handle: b.nf.clone(),
            e,
            g,
            area: sec.area,
            ip: sec.ip,
            iy: sec.iy,
            iz: sec.iz,
            releases: b.releases,
            l,
            lx: c.x - a.x,
            ly: c.y - a.y,
            lz: c.z - a.z,
            loads,
        });
    }
    // shell elements (not in Gambas)
    let mut pplates = Vec::with_capacity(model.plates.len());
    if !model.plates.is_empty() && kind != StructureType::SpaceFrame {
        return Err(SolveError::Check(vec!["plates need a space frame (type 4)".into()]));
    }
    for q in &model.plates {
        let idx: Option<Vec<usize>> = q.nodes.iter().map(|h| node_index(h)).collect();
        let Some(idx) = idx else {
            return Err(SolveError::Check(vec![format!("plate {}: a node does not exist", q.handle)]));
        };
        let m = lib.resolve(&q.material);
        let e = m.e * f.factor_eg;
        // ν from the library's E and G when sensible (its concrete G is not), else 0.2
        let nu = { let v = m.e / (2.0 * m.g) - 1.0; if (0.0..0.5).contains(&v) { v } else { 0.2 } };
        if q.thickness <= 0.0 || e <= 0.0 {
            return Err(SolveError::Check(vec![format!("plate {}: no thickness or no material", q.handle)]));
        }
        let xyz = [idx[0], idx[1], idx[2], idx[3]].map(|i| [model.nodes[i].x, model.nodes[i].y, model.nodes[i].z]);
        let a = plates::area(&xyz);
        if !(a > 0.0) || !a.is_finite() {
            return Err(SolveError::Check(vec![format!("plate {}: no area (nodes in a line, or in the wrong order)", q.handle)]));
        }
        let mut loads: Vec<e3d_core::PlateLoad> = q.loads.iter().copied().filter(|c| !is_combo(c.state)).collect();
        let base = loads.clone();
        for comb in ncase + 1..=2 * ncase {
            for st in 1..=ncase {
                let k = combos[(comb - ncase - 1) as usize][(st - 1) as usize];
                if k != 0.0 {
                    for c in base.iter().filter(|c| c.state == st) {
                        loads.push(e3d_core::PlateLoad { qx: c.qx * k, qy: c.qy * k, qz: c.qz * k, state: comb });
                    }
                }
            }
        }
        pplates.push(PPlate { handle: q.handle.clone(), nodes: [idx[0], idx[1], idx[2], idx[3]], props: plates::ShellProps { e, nu, t: q.thickness }, loads });
    }
    Ok(Prepared { kind, gr, nodes, bars, plates: pplates, warnings, compat: opts.compat, cases: model.n_cases() })
}

impl Prepared {
    /// Load states (1..=20) that have at least one load.
    pub fn loaded_states(&self) -> Vec<i32> {
        (1..=self.cases as i32 * 2)
            .filter(|&s| self.nodes.iter().any(|n| n.loads.iter().any(|c| c.state == s)) || self.bars.iter().any(|b| b.loads.iter().any(|c| c.state == s)))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// matrix8 helpers (2D Gambas arrays, explicit order n)
// ---------------------------------------------------------------------------

/// `matrix8.matrizXmatriz`
fn matriz_x_matriz(m1: &M12, m2: &M12, n: usize) -> M12 {
    let mut r = Z12;
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                r[i][j] += m1[i][k] * m2[k][j];
            }
        }
    }
    r
}

/// `matrix8.vectorXmatriz` – despite the name, `res[i] = Σ v[j] * m[i][j]`.
fn vector_x_matriz(v: &V12, m: &M12, n: usize) -> V12 {
    let mut r = [0.0; 12];
    for i in 0..n {
        for j in 0..n {
            r[i] += v[j] * m[i][j];
        }
    }
    r
}

/// `matrix8.simetrizar`
fn simetrizar(m: &mut M12, n: usize) {
    for a in 0..n {
        for b in a..n {
            m[b][a] = m[a][b];
        }
    }
}

/// `matrix8.TRANSPUESTA`
fn transpuesta(m: &M12, n: usize) -> M12 {
    let mut t = Z12;
    for f in 0..n {
        for c in 0..n {
            t[c][f] = m[f][c];
        }
    }
    t
}

// ---------------------------------------------------------------------------
// bar matrices
// ---------------------------------------------------------------------------

/// `clc.GenMatBar` -> `MatRigLoc`
fn gen_mat_bar(b: &PBar, kind: StructureType, gr: usize) -> M12 {
    let mut k = Z12;
    let (e, l) = (b.e, b.l);
    match kind {
        StructureType::PlaneTruss | StructureType::SpaceTruss => {
            // GenMatRetPla / GenMatRetEsp
            let eal = e * b.area / l;
            let j = if kind == StructureType::PlaneTruss { 2 } else { 3 };
            k[0][0] = eal;
            k[j][j] = eal;
            k[0][j] = -eal;
            k[j][0] = -eal;
        }
        StructureType::PlaneFrame => {
            // GenMatPorPla
            let (i, a) = (b.iz, b.area);
            match b.releases {
                0 => {
                    k[0][0] = e * a / l;
                    k[1][1] = 12.0 * e * i / p3(l);
                    k[2][2] = 4.0 * e * i / l;
                    k[3][3] = e * a / l;
                    k[4][4] = 12.0 * e * i / p3(l);
                    k[5][5] = 4.0 * e * i / l;
                    k[0][3] = -e * a / l;
                    k[1][2] = 6.0 * e * i / p2(l);
                    k[1][4] = -12.0 * e * i / p3(l);
                    k[1][5] = 6.0 * e * i / p2(l);
                    k[2][4] = -6.0 * e * i / p2(l);
                    k[2][5] = 2.0 * e * i / l;
                    k[4][5] = -6.0 * e * i / p2(l);
                }
                1 => {
                    k[0][0] = e * a / l;
                    k[1][1] = 3.0 * e * i / p3(l);
                    k[3][3] = e * a / l;
                    k[4][4] = 3.0 * e * i / p3(l);
                    k[5][5] = 3.0 * e * i / l;
                    k[0][3] = -e * a / l;
                    k[1][4] = -3.0 * e * i / p3(l);
                    k[1][5] = 3.0 * e * i / p2(l);
                    k[4][5] = -3.0 * e * i / p2(l);
                }
                2 => {
                    k[0][0] = e * a / l;
                    k[1][1] = 3.0 * e * i / p3(l);
                    k[2][2] = 3.0 * e * i / l;
                    k[3][3] = e * a / l;
                    k[4][4] = 3.0 * e * i / p3(l);
                    k[0][3] = -e * a / l;
                    k[1][2] = 3.0 * e * i / p2(l);
                    k[1][4] = -3.0 * e * i / p3(l);
                    k[2][4] = -3.0 * e * i / p2(l);
                }
                3 => {
                    k[0][0] = e * a / l;
                    k[3][3] = e * a / l;
                    k[0][3] = -e * a / l;
                }
                _ => {} // other values: zero matrix (as Gambas)
            }
            simetrizar(&mut k, gr * 2);
        }
        StructureType::SpaceFrame => {
            // GenMatPorEsp
            let (g, it, iy, iz, a) = (b.g, b.ip, b.iy, b.iz, b.area);
            let r = b.releases;
            if r == 0 {
                k[0][0] = e * a / l;
                k[1][1] = 12.0 * e * iz / p3(l);
                k[2][2] = 12.0 * e * iy / p3(l);
                k[3][3] = g * it / l;
                k[4][4] = 4.0 * e * iy / l;
                k[5][5] = 4.0 * e * iz / l;
                k[6][6] = e * a / l;
                k[7][7] = 12.0 * e * iz / p3(l);
                k[8][8] = 12.0 * e * iy / p3(l);
                k[9][9] = g * it / l;
                k[10][10] = 4.0 * e * iy / l;
                k[11][11] = 4.0 * e * iz / l;
                k[1][5] = 6.0 * e * iz / p2(l);
                k[2][4] = -6.0 * e * iy / p2(l);
                k[7][11] = -6.0 * e * iz / p2(l);
                k[8][10] = 6.0 * e * iy / p2(l);
                k[0][6] = -e * a / l;
                k[1][7] = -12.0 * e * iz / p3(l);
                k[2][8] = -12.0 * e * iy / p3(l);
                k[3][9] = -g * it / l;
                k[4][10] = 2.0 * e * iy / l;
                k[5][11] = 2.0 * e * iz / l;
                k[1][11] = 6.0 * e * iz / p2(l);
                k[2][10] = -6.0 * e * iy / p2(l);
                k[4][8] = 6.0 * e * iy / p2(l);
                k[5][7] = -6.0 * e * iz / p2(l);
            } else if r & 1 == 1 {
                // also catches r = 3 (the `= 3` branch below is unreachable, as in Gambas)
                k[0][0] = e * a / l;
                k[1][1] = 3.0 * e * iz / p3(l);
                k[2][2] = 3.0 * e * iy / p3(l);
                k[6][6] = e * a / l;
                k[7][7] = 3.0 * e * iz / p3(l);
                k[8][8] = 3.0 * e * iy / p3(l);
                k[10][10] = 3.0 * e * iy / l;
                k[11][11] = 3.0 * e * iz / l;
                k[0][6] = -e * a / l;
                k[1][7] = -3.0 * e * iz / p3(l);
                k[2][8] = -3.0 * e * iy / p3(l);
                k[7][11] = -3.0 * e * iz / p2(l);
                k[8][10] = 3.0 * e * iy / p2(l);
                k[1][11] = 3.0 * e * iz / p2(l);
                k[2][10] = -3.0 * e * iy / p2(l);
            } else if r & 2 == 2 {
                k[0][0] = e * a / l;
                k[1][1] = 3.0 * e * iz / p3(l);
                k[2][2] = 3.0 * e * iy / p3(l);
                k[4][4] = 3.0 * e * iy / l;
                k[5][5] = 3.0 * e * iz / l;
                k[6][6] = e * a / l;
                k[7][7] = 3.0 * e * iz / p3(l);
                k[8][8] = 3.0 * e * iy / p3(l);
                k[0][6] = -e * a / l;
                k[1][5] = 3.0 * e * iz / p2(l);
                k[1][7] = -3.0 * e * iz / p3(l);
                k[2][4] = -3.0 * e * iy / p2(l);
                k[2][8] = -3.0 * e * iy / p3(l);
                k[4][8] = 3.0 * e * iy / p2(l);
                k[5][7] = -3.0 * e * iz / p2(l);
            } else if r == 3 {
                k[0][0] = e * a / l;
                k[6][6] = e * a / l;
                k[0][6] = -e * a / l;
            }
            simetrizar(&mut k, gr * 2);
        }
    }
    k
}

/// `clc.GenMatRot` -> (`matrot`, `matrotT`)
pub(crate) fn gen_mat_rot(b: &PBar, kind: StructureType, gr: usize) -> (M12, M12) {
    let (l, lxx, lyy, lzz) = (b.l, b.lx, b.ly, b.lz);
    let c = lxx / l;
    let s = lyy / l;
    let nn = lzz / l;
    let dx2z2 = (p2(lxx) + p2(lzz)).sqrt();
    let mut r = Z12;
    if dx2z2 != 0.0 {
        r[0][0] = c;
        r[0][1] = s;
        r[0][2] = nn;
        r[1][0] = -s * lxx / dx2z2;
        r[1][1] = dx2z2 / l;
        r[1][2] = -s * lzz / dx2z2;
        r[2][0] = -lzz / dx2z2;
        r[2][1] = 0.0;
        r[2][2] = lxx / dx2z2;
    } else if lyy > 0.0 {
        r[0][1] = 1.0;
        r[1][0] = -1.0;
        r[2][2] = 1.0;
    } else {
        r[0][1] = -1.0;
        r[1][0] = 1.0;
        r[2][2] = 1.0;
    }
    if kind == StructureType::SpaceFrame {
        for i in 0..3 {
            for j in 0..3 {
                r[i + 3][j + 3] = r[i][j];
            }
        }
    }
    for i in 0..gr {
        for j in 0..gr {
            r[i + gr][j + gr] = r[i][j];
        }
    }
    let t = transpuesta(&r, gr * 2);
    (r, t)
}

/// `clc.qLocal`: global load components to local (`v2 = matrot · v1`).
pub(crate) fn q_local(rot: &M12, gr: usize, gx: f64, gy: f64, gz: f64) -> (f64, f64, f64) {
    let mut v1 = [0.0; 12];
    v1[0] = gx;
    v1[1] = gy;
    v1[2] = gz;
    let v2 = vector_x_matriz(&v1, rot, gr * 2);
    (v2[0], v2[1], v2[2])
}

/// `clc.GenVecAccBar` -> `vecCarBar` (equivalent nodal loads, local axes).
fn gen_vec_acc_bar(b: &PBar, carga: &Load, kind: StructureType, gr: usize, rot: &M12, compat: bool) -> V12 {
    let mut v = [0.0; 12]; // VecCarBarAux
    let (area, e, iz, l) = (b.area, b.e, b.iz, b.l);
    let mut a = carga.a;
    let (mut px, mut py, mut pz) = (carga.px, carga.py, carga.pz);
    let mut bb = l - a;
    let mut ttt = carga.kind;
    if carga.kind > 20 {
        (px, py, pz) = q_local(rot, gr, px, py, pz);
        ttt = carga.kind - 20;
    }
    let r = b.releases;
    match ttt {
        1 => {
            // poresppun
            let b_ = bb;
            match r {
                0 => {
                    v[0] = px * b_ / l;
                    v[1] = py * p2(b_) / p3(l) * (l + 2.0 * a);
                    v[2] = pz * p2(b_) / p3(l) * (l + 2.0 * a);
                    v[4] = -pz * a * p2(b_) / p2(l);
                    v[5] = py * a * p2(b_) / p2(l);
                    v[6] = px * a / l;
                    v[7] = py * p2(a) / p3(l) * (l + 2.0 * b_);
                    v[8] = pz * p2(a) / p3(l) * (l + 2.0 * b_);
                    v[10] = pz * b_ * p2(a) / p2(l);
                    v[11] = -py * b_ * p2(a) / p2(l);
                }
                1 => {
                    v[0] = px * b_ / l;
                    v[1] = py * p2(b_) / (2.0 * p3(l)) * (2.0 * l + a);
                    v[2] = pz * p2(b_) / (2.0 * p3(l)) * (2.0 * l + a);
                    v[6] = px * a / l;
                    if compat {
                        v[7] = py - v[2]; // sic: Gambas uses [2], not [1]
                        v[8] = pz - v[3]; // sic: [3] is always 0
                    } else {
                        v[7] = py - v[1]; // F3
                        v[8] = pz - v[2];
                    }
                    v[10] = pz * a / (2.0 * p2(l)) * (p2(l) - p2(a));
                    v[11] = -py * a / (2.0 * p2(l)) * (p2(l) - p2(a));
                }
                2 => {
                    v[0] = px * b_ / l;
                    v[1] = py * b_ / (2.0 * p3(l)) * (3.0 * p2(l) - p2(b_));
                    v[2] = pz * b_ / (2.0 * p3(l)) * (3.0 * p2(l) - p2(b_));
                    v[4] = -pz * b_ * a / (2.0 * p2(l)) * (l + b_);
                    v[5] = py * b_ * a / (2.0 * p2(l)) * (l + b_);
                    v[6] = px * a / l;
                    if compat {
                        v[7] = py - v[2]; // sic
                        v[8] = pz - v[3]; // sic
                    } else {
                        v[7] = py - v[1]; // F3
                        v[8] = pz - v[2];
                    }
                }
                3 => {
                    v[0] = px * b_ / l;
                    v[1] = py * b_ / l;
                    v[2] = pz * b_ / l;
                    v[6] = px * a / l;
                    v[7] = py * a / l;
                    v[8] = pz * a / l;
                }
                _ => {}
            }
        }
        2 => match r {
            // poresprep
            0 => {
                v[0] = px * l / 2.0;
                v[1] = py * l / 2.0;
                v[2] = pz * l / 2.0;
                v[4] = -pz * l * l / 12.0;
                v[5] = py * l * l / 12.0;
                v[6] = px * l / 2.0;
                v[7] = py * l / 2.0;
                v[8] = pz * l / 2.0;
                v[10] = pz * l * l / 12.0;
                v[11] = -py * l * l / 12.0;
            }
            1 => {
                v[0] = px * l / 2.0;
                v[1] = py * l * 3.0 / 8.0;
                v[2] = pz * l * 3.0 / 8.0;
                v[6] = px * l / 2.0;
                v[7] = py * l * 5.0 / 8.0;
                v[8] = pz * l * 5.0 / 8.0;
                v[10] = pz * l * l / 8.0;
                v[11] = -py * l * l / 8.0;
            }
            2 => {
                v[0] = px * l / 2.0;
                v[1] = py * l * 5.0 / 8.0;
                v[2] = pz * l * 5.0 / 8.0;
                v[4] = -pz * l * l / 8.0;
                v[5] = py * l * l / 8.0;
                v[6] = px * l / 2.0;
                if compat {
                    v[7] = py * l * 5.0 / 8.0; // sic: 5/8 (3/8 expected)
                    v[8] = pz * l * 5.0 / 8.0; // sic
                } else {
                    v[7] = py * l * 3.0 / 8.0; // F4
                    v[8] = pz * l * 3.0 / 8.0;
                }
            }
            3 => {
                v[0] = px * l / 2.0;
                v[1] = py * l / 2.0;
                v[2] = pz * l / 2.0;
                v[6] = px * l / 2.0;
                v[7] = py * l / 2.0;
                v[8] = pz * l / 2.0;
            }
            _ => {}
        },
        3 => {
            // poresprepPARC
            a = carga.a;
            bb = carga.b;
            let mut c = l - a - bb;
            let mut d = a + bb;
            let b_ = bb;
            match r {
                0 => {
                    let aoy = py * b_ * (2.0 * c + b_) / l / 2.0;
                    let boy = py * b_ * (2.0 * a + b_) / l / 2.0;
                    let aoz = pz * b_ * (2.0 * c + b_) / l / 2.0;
                    let boz = pz * b_ * (2.0 * a + b_) / l / 2.0;
                    let t1 = 6.0 * p2(l) * (p2(d) - p2(a)) - 8.0 * l * (p3(d) - p3(a)) + 3.0 * (p4(d) - p4(a));
                    let t2 = 4.0 * l * (p3(d) - p3(a)) - 3.0 * (p4(d) - p4(a));
                    let may = py / 12.0 / p2(l) * t1;
                    let mby = -py / 12.0 / p2(l) * t2;
                    let maz = -pz / 12.0 / p2(l) * t1;
                    let mbz = pz / 12.0 / p2(l) * t2;
                    v[0] = px * b_ * (b_ / 2.0 + c) / l;
                    v[1] = aoy + (may + mby) / l;
                    v[2] = aoz - (maz + mbz) / l;
                    v[4] = maz;
                    v[5] = may;
                    v[6] = px * b_ * (b_ / 2.0 + a) / l;
                    v[7] = boy - (mby + may) / l;
                    v[8] = boz + (mbz + maz) / l;
                    v[10] = mbz;
                    v[11] = mby;
                }
                1 => {
                    let aoy = py * b_ * (2.0 * c + b_) / l / 2.0;
                    let boy = py * b_ * (2.0 * a + b_) / l / 2.0;
                    let aoz = pz * b_ * (2.0 * c + b_) / l / 2.0;
                    let boz = pz * b_ * (2.0 * a + b_) / l / 2.0;
                    let k3 = |p: f64| p / 8.0 / p3(l) * (p2(d) - p2(a)) * (2.0 * p2(l) - p2(d) - p2(a));
                    let k2 = |p: f64| p / 8.0 / p2(l) * (p2(d) - p2(a)) * (2.0 * p2(l) - p2(d) - p2(a));
                    v[0] = px * b_ * (b_ / 2.0 + c) / l;
                    v[1] = aoy - k3(py);
                    v[2] = aoz - k3(pz);
                    v[6] = px * b_ * (b_ / 2.0 + a) / l;
                    v[7] = boy + k3(py);
                    v[8] = boz + k3(pz);
                    v[10] = k2(pz);
                    v[11] = k2(-py);
                }
                2 => {
                    c = a;
                    a = l - c - b_;
                    d = a + b_;
                    let aoy = py * b_ * (2.0 * c + b_) / l / 2.0;
                    let boy = py * b_ * (2.0 * a + b_) / l / 2.0;
                    let aoz = pz * b_ * (2.0 * c + b_) / l / 2.0;
                    let boz = pz * b_ * (2.0 * a + b_) / l / 2.0;
                    let k3 = |p: f64| p / 8.0 / p3(l) * (p2(d) - p2(a)) * (2.0 * p2(l) - p2(d) - p2(a));
                    let k2 = |p: f64| p / 8.0 / p2(l) * (p2(d) - p2(a)) * (2.0 * p2(l) - p2(d) - p2(a));
                    v[0] = px * b_ * (b_ / 2.0 + a) / l;
                    v[1] = boy + k3(py);
                    v[2] = boz + k3(pz);
                    v[4] = k2(-pz);
                    v[5] = k2(py);
                    v[6] = px * b_ * (b_ / 2.0 + c) / l;
                    v[7] = aoy - k3(py);
                    v[8] = aoz - k3(pz);
                }
                3 => {
                    v[0] = px * b_ * (b_ / 2.0 + c) / l;
                    v[1] = py * b_ * (2.0 * c + b_) / 2.0 / l;
                    v[2] = pz * b_ * (2.0 * c + b_) / 2.0 / l;
                    v[6] = px * b_ * (b_ / 2.0 + a) / l;
                    v[7] = py * b_ * (2.0 * a + b_) / 2.0 / l;
                    v[8] = pz * b_ * (2.0 * a + b_) / 2.0 / l;
                }
                _ => {}
            }
        }
        4 => {
            // poresptem: px = t top, py = t bottom, a = height, b = alpha
            a = carga.a;
            bb = carga.b;
            let b_ = bb;
            match r {
                0 => {
                    v[0] = -(px + py) / 2.0 * e * area * b_;
                    v[5] = (px - py) * e * iz / a * b_;
                    v[6] = (px + py) / 2.0 * e * area * b_;
                    v[11] = -(px - py) * e * iz / a * b_;
                }
                1 => {
                    v[0] = -(px + py) / 2.0 * e * area * b_;
                    v[1] = -3.0 / 2.0 * (px - py) * iz * e * b_ / a / l;
                    v[6] = (px + py) / 2.0 * e * area * b_;
                    v[7] = 3.0 / 2.0 * (px - py) * iz * e * b_ / a / l;
                    v[11] = -3.0 / 2.0 * (px - py) * iz * e * b_ / a;
                }
                2 => {
                    v[0] = -(px + py) / 2.0 * e * area * b_;
                    v[1] = 3.0 / 2.0 * (px - py) * iz * e * b_ / a / l;
                    v[5] = 3.0 / 2.0 * (px - py) * iz * e * b_ / a;
                    v[6] = (px + py) / 2.0 * e * area * b_;
                    v[7] = -3.0 / 2.0 * (px - py) * iz * e * b_ / a / l;
                }
                3 => {
                    v[0] = -(px + py) / 2.0 * e * area * b_;
                    v[6] = (px + py) / 2.0 * e * area * b_;
                }
                _ => {}
            }
        }
        5 => match r {
            // poresptriang
            0 => {
                v[0] = px * l / 3.0;
                v[1] = py * l * 0.35;
                v[2] = pz * l * 0.35;
                v[4] = -pz * p2(l) / 20.0;
                v[5] = py * p2(l) / 20.0;
                v[6] = px * l / 6.0;
                v[7] = py * l * 0.15;
                v[8] = pz * l * 0.15;
                v[10] = pz * p2(l) / 30.0;
                v[11] = -py * p2(l) / 30.0;
            }
            1 => {
                v[0] = px * l / 3.0;
                v[1] = py * l * 0.275;
                v[2] = pz * l * 0.275;
                v[6] = px * l / 6.0;
                v[7] = py * l * 0.225;
                v[8] = pz * l * 0.225;
                v[10] = pz * p2(l) * 0.175 / 3.0;
                v[11] = -py * p2(l) * 0.175 / 3.0;
            }
            2 => {
                v[0] = px * l / 3.0;
                v[1] = py * l * 0.4;
                v[2] = pz * l * 0.4;
                v[4] = -pz * p2(l) / 15.0;
                v[5] = py * p2(l) / 15.0;
                v[6] = px * l / 6.0;
                v[7] = py * l * 0.1;
                v[8] = pz * l * 0.1;
            }
            3 => {
                v[0] = px * l / 3.0;
                v[1] = py * l / 3.0;
                v[2] = pz * l / 3.0;
                v[6] = px * l / 6.0;
                v[7] = py * l / 6.0;
                v[8] = pz * l / 6.0;
            }
            _ => {}
        },
        6 => match r {
            // poresptrianginv
            0 => {
                v[0] = px * l / 6.0;
                v[1] = py * l * 0.15;
                v[2] = pz * l * 0.15;
                v[4] = -pz * p2(l) / 30.0;
                v[5] = py * p2(l) / 30.0;
                v[6] = px * l / 3.0;
                v[7] = py * l * 0.35;
                v[8] = pz * l * 0.35;
                v[10] = pz * p2(l) / 20.0;
                v[11] = -py * p2(l) / 20.0;
            }
            1 => {
                v[0] = px * l / 6.0;
                v[1] = py * l * 0.1;
                v[2] = pz * l * 0.1;
                v[6] = px * l / 3.0;
                v[7] = py * l * 0.4;
                v[8] = pz * l * 0.4;
                v[10] = pz * p2(l) / 15.0;
                v[11] = -py * p2(l) / 15.0;
            }
            2 => {
                v[0] = px * l / 6.0;
                v[1] = py * l * 0.225;
                v[2] = pz * l * 0.225;
                v[4] = -pz * p2(l) * 0.175 / 3.0;
                v[5] = py * p2(l) * 0.175 / 3.0;
                v[6] = px * l / 3.0;
                v[7] = py * l * 0.275;
                v[8] = pz * l * 0.275;
            }
            3 => {
                v[0] = px * l / 6.0;
                v[1] = py * l / 6.0;
                v[2] = pz * l / 6.0;
                v[6] = px * l / 3.0;
                v[7] = py * l / 3.0;
                v[8] = pz * l / 3.0;
            }
            _ => {}
        },
        _ => {}
    }

    // 2º - take what the structure type needs
    let mut out = [0.0; 12];
    let pick: &[usize] = match kind {
        StructureType::PlaneFrame => &[0, 1, 5, 6, 7, 11],
        StructureType::SpaceFrame => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        StructureType::PlaneTruss => &[0, 1, 6, 7],
        StructureType::SpaceTruss => &[0, 1, 2, 6, 7, 8],
    };
    for (i, &k) in pick.iter().enumerate() {
        out[i] = v[k];
    }
    out
}

// ---------------------------------------------------------------------------
// global matrix storage (matrix8.deBanda / aBanda / addBanda)
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum Storage {
    /// solver = 4: row i holds columns i..i+ab-1 (upper band only)
    Band { ab: usize, data: Vec<f64> },
    /// solver = 1: full n x n
    Full { n: usize, data: Vec<f64> },
    /// sparse assembly (LDLᵀ and CG)
    Sparse(sparse::SymSparse),
    Ldl(sparse::Ldl),
    Cg(sparse::Cg),
}

impl Storage {
    fn de(&self, i: usize, j: usize) -> f64 {
        match self {
            Storage::Band { ab, data } => {
                let (fila, col) = if i <= j { (i, j - i) } else { (j, i - j) };
                if col < *ab {
                    data.get(fila * ab + col).copied().unwrap_or(0.0)
                } else {
                    0.0
                }
            }
            Storage::Full { n, data } => data[i * n + j],
            Storage::Sparse(a) => a.get(i, j),
            Storage::Ldl(_) | Storage::Cg(_) => unreachable!("factorized"),
        }
    }

    fn a(&mut self, i: usize, j: usize, v: f64) {
        match self {
            Storage::Band { ab, data } => {
                if j >= i && j - i < *ab {
                    data[i * *ab + (j - i)] = v;
                }
            }
            Storage::Full { n, data } => data[i * *n + j] = v,
            Storage::Sparse(a) => a.set(i, j, v),
            Storage::Ldl(_) | Storage::Cg(_) => unreachable!("factorized"),
        }
    }

    /// Returns false when a non-zero term above the diagonal was dropped
    /// because it lies outside the band.
    fn add(&mut self, i: usize, j: usize, v: f64) -> bool {
        match self {
            Storage::Band { ab, data } => {
                if j >= i {
                    if j - i < *ab {
                        data[i * *ab + (j - i)] += v;
                    } else {
                        return v == 0.0;
                    }
                }
                true
            }
            Storage::Full { n, data } => {
                data[i * *n + j] += v;
                true
            }
            Storage::Sparse(a) => {
                a.add(i, j, v);
                true
            }
            Storage::Ldl(_) | Storage::Cg(_) => unreachable!("factorized"),
        }
    }
}

/// `matrix8.solucionarXgaussBanda2` as originally ported (matrix and
/// right-hand side together); kept as reference for the tests.
#[cfg(test)]
#[allow(dead_code)]
fn solve_band(k: &mut Storage, x: &mut [f64], ti: &mut [f64], orden: usize) -> Result<(), SolveError> {
    let ab = match k {
        Storage::Band { ab, .. } => *ab as i64,
        _ => unreachable!(),
    };
    let n = orden as i64;
    for i in 0..(n - 1) {
        let aaa = k.de(i as usize, i as usize);
        let t1 = if i <= n - ab + 1 { i + ab - 1 } else { n };
        for j in (i + 1)..=t1 {
            let bbb = k.de(i as usize, j as usize);
            if bbb != 0.0 {
                if aaa == 0.0 {
                    return Err(SolveError::ZeroPivot { row: i as usize });
                }
                for l in j..=t1 {
                    let d = k.de(i as usize, l as usize);
                    let e = k.de(j as usize, l as usize);
                    if d != 0.0 {
                        k.a(j as usize, l as usize, e - d * bbb / aaa);
                    }
                }
                let (iu, ju) = (i as usize, j as usize);
                ti[ju] -= bbb / aaa * ti[iu];
            }
        }
    }
    let last = orden - 1;
    if k.de(last, last) == 0.0 {
        return Err(SolveError::ZeroPivot { row: last });
    }
    x[last] = ti[last] / k.de(last, last);
    for i in (0..last).rev() {
        let mut p1 = 0.0;
        for j in ((i + 1)..orden).rev() {
            p1 += x[j] * k.de(i, j);
        }
        let dii = k.de(i, i);
        if dii == 0.0 {
            return Err(SolveError::ZeroPivot { row: i });
        }
        x[i] = (ti[i] - p1) / dii;
    }
    Ok(())
}

/// `matrix8.solucionarXgauss` (full storage)
fn solve_gauss(k: &mut Storage, x: &mut [f64], ti: &mut [f64], n: usize) -> Result<(), SolveError> {
    for i in 0..n {
        if k.de(i, i) == 0.0 {
            return Err(SolveError::ZeroPivot { row: i });
        }
        for j in (i + 1)..n {
            if k.de(j, i) != 0.0 {
                let c1 = -k.de(j, i) / k.de(i, i);
                for h in i..n {
                    let v = c1 * k.de(i, h);
                    k.add(j, h, v);
                }
                ti[j] += c1 * ti[i];
            }
        }
    }
    x[n - 1] = ti[n - 1] / k.de(n - 1, n - 1);
    for i in (0..n.saturating_sub(1)).rev() {
        let mut p1 = 0.0;
        for j in (i + 1)..n {
            p1 -= x[j] * k.de(i, j);
        }
        p1 += ti[i];
        x[i] = p1 / k.de(i, i);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// section forces (EsfenBar & co., simply supported beam formulas, local axes)
// ---------------------------------------------------------------------------

/// `clc.esfPorCarPun`
fn esf_por_car_pun(px: f64, py: f64, pz: f64, l: f64, a: f64, x: f64, solic: usize) -> f64 {
    match solic {
        1 if x >= a => -px,
        2 if x >= a => -py,
        3 if x >= a => -pz,
        5 => {
            if x < a {
                pz * (l - a) / l * x
            } else {
                pz * (l - a) / l * x - pz * (x - a)
            }
        }
        6 => {
            if x < a {
                -py * (l - a) / l * x
            } else {
                -(py * (l - a) / l * x - py * (x - a))
            }
        }
        _ => 0.0,
    }
}

/// `clc.esfPorCarRep`
fn esf_por_car_rep(px: f64, py: f64, pz: f64, l: f64, x: f64, solic: usize) -> f64 {
    match solic {
        1 => -px * x,
        2 => -py * x,
        3 => -pz * x,
        5 => pz * l * x / 2.0 - pz * x * x / 2.0,
        6 => -(py * l * x / 2.0 - py * x * x / 2.0),
        _ => 0.0,
    }
}

/// `clc.esfPorCarRepParc`
#[allow(clippy::too_many_arguments)]
fn esf_por_car_rep_parc(px: f64, py: f64, pz: f64, l: f64, aa: f64, bb: f64, xx: f64, solic: usize) -> f64 {
    let a = aa + bb / 2.0;
    let b = l - a;
    let c = bb;
    let x = xx - aa;
    let lin = |p: f64| if x > 0.0 { if x <= c { -p * x } else { -p * c } } else { 0.0 };
    match solic {
        1 => lin(px),
        2 => lin(py),
        3 => lin(pz),
        5 => {
            if xx < aa {
                pz * c * b * xx / l
            } else if xx <= aa + c {
                pz * c * b * xx / l - pz * x * x / 2.0
            } else {
                pz * c * b * xx / l - pz * c * (xx - a)
            }
        }
        6 => {
            if xx < aa {
                -(py * c * b * xx / l)
            } else if xx <= aa + c {
                -(py * c * b * xx / l - py * x * x / 2.0)
            } else {
                -(py * c * b * xx / l - py * c * (xx - a))
            }
        }
        _ => 0.0,
    }
}

/// `clc.esfPorCarTri`
fn esf_por_car_tri(px: f64, py: f64, pz: f64, l: f64, x: f64, solic: usize) -> f64 {
    let s = |p: f64| -p * ((l - x) / l * x + (1.0 - (l - x) / l) * x / 2.0);
    match solic {
        1 => s(px),
        2 => s(py),
        3 => s(pz),
        5 => pz * (x * l / 3.0 - (p2(x) / 2.0 - p3(x) / 6.0 / l)),
        6 => -py * (x * l / 3.0 - (p2(x) / 2.0 - p3(x) / 6.0 / l)),
        _ => 0.0,
    }
}

/// `clc.esfPorCarTriInv`
fn esf_por_car_tri_inv(px: f64, py: f64, pz: f64, l: f64, x: f64, solic: usize) -> f64 {
    match solic {
        1 => -px * x / 2.0 * x / l,
        2 => -py * x / 2.0 * x / l,
        3 => -pz * x / 2.0 * x / l,
        5 => pz * (l / 6.0 * x - p3(x) / l / 6.0),
        6 => -py * (l / 6.0 * x - p3(x) / l / 6.0),
        _ => 0.0,
    }
}

/// `clc.EsfenBar`
fn esf_en_bar(b: &PBar, c: &Load, rot: &M12, gr: usize, x: f64, solic: usize) -> f64 {
    let l = b.l;
    match c.kind {
        21 => {
            let (px, py, pz) = q_local(rot, gr, c.px, c.py, c.pz);
            esf_por_car_pun(px, py, pz, l, c.a, x, solic)
        }
        22 => {
            let (px, py, pz) = q_local(rot, gr, c.px, c.py, c.pz);
            esf_por_car_rep(px, py, pz, l, x, solic)
        }
        1 => esf_por_car_pun(c.px, c.py, c.pz, l, c.a, x, solic),
        2 => esf_por_car_rep(c.px, c.py, c.pz, l, x, solic),
        3 => esf_por_car_rep_parc(c.px, c.py, c.pz, l, c.a, c.b, x, solic),
        5 => esf_por_car_tri(c.px, c.py, c.pz, l, x, solic),
        6 => esf_por_car_tri_inv(c.px, c.py, c.pz, l, x, solic),
        _ => 0.0, // 4 (temperature) and 23..26: no section forces
    }
}

// ---------------------------------------------------------------------------
// main calculation for one load state
// ---------------------------------------------------------------------------

/// Reverse Cuthill–McKee ordering of the nodes (bars as graph edges):
/// returns `pos[node] = position` in the equation system. Keeps connected
/// nodes close together, which narrows the band.
/// Node adjacency through the bars.
fn node_graph(p: &Prepared) -> Vec<Vec<usize>> {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); p.nodes.len()];
    for b in &p.bars {
        if b.ni != b.nf {
            adj[b.ni].push(b.nf);
            adj[b.nf].push(b.ni);
        }
    }
    for q in &p.plates {
        for &a in &q.nodes {
            for &b in &q.nodes {
                if a != b {
                    adj[a].push(b);
                }
            }
        }
    }
    for a in &mut adj {
        a.sort_unstable();
        a.dedup();
    }
    adj
}

pub fn rcm_order(p: &Prepared) -> Vec<usize> {
    let n = p.nodes.len();
    let adj = node_graph(p);
    let bfs_far = |start: usize, seen_global: &[bool]| -> (usize, usize) {
        // farthest node and its level
        let mut level = vec![usize::MAX; n];
        let mut q = std::collections::VecDeque::new();
        level[start] = 0;
        q.push_back(start);
        let mut last = start;
        while let Some(v) = q.pop_front() {
            last = v;
            for &w in &adj[v] {
                if level[w] == usize::MAX && !seen_global[w] {
                    level[w] = level[v] + 1;
                    q.push_back(w);
                }
            }
        }
        (last, level[last])
    };
    let mut seen = vec![false; n];
    let mut order = Vec::with_capacity(n);
    loop {
        // start of the next component: lowest degree unseen node, then a
        // pseudo-peripheral node (two BFS sweeps)
        let Some(s0) = (0..n).filter(|&v| !seen[v]).min_by_key(|&v| adj[v].len()) else { break };
        let (s1, _) = bfs_far(s0, &seen);
        let (start, _) = bfs_far(s1, &seen);
        let mut q = std::collections::VecDeque::new();
        seen[start] = true;
        q.push_back(start);
        while let Some(v) = q.pop_front() {
            order.push(v);
            let mut next: Vec<usize> = adj[v].iter().copied().filter(|&w| !seen[w]).collect();
            next.sort_by_key(|&w| adj[w].len());
            for w in next {
                seen[w] = true;
                q.push_back(w);
            }
        }
    }
    order.reverse();
    let mut pos = vec![0; n];
    for (k, &v) in order.iter().enumerate() {
        pos[v] = k;
    }
    pos
}

/// Assembled stiffness matrix with boundary conditions, factorized (band) or
/// ready to be eliminated (full Gauss). Reused for every load state.
pub struct Factored {
    storage: Storage,
    /// node -> position in the equation system
    pos: Vec<usize>,
    /// equations with a support (their right-hand side is set to 0)
    supported: Vec<usize>,
    pub bandwidth: usize,
    pub dropped_terms: usize,
    pub equations: usize,
    /// Stored terms: upper band / full matrix / L factor / matrix (CG).
    pub stored_terms: usize,
}

/// Band elimination on the stored upper band (`solucionarXgaussBanda2`,
/// matrix part). `exact`: the same operations as Gambas (bit-identical);
/// otherwise the factor bbb/aaa is computed once per row pair.
fn factor_band(data: &mut [f64], ab: usize, n: usize, exact: bool) -> Result<(), usize> {
    if n == 0 {
        return Ok(());
    }
    for i in 0..n - 1 {
        let aaa = data[i * ab];
        let t1 = if (i as i64) <= n as i64 - ab as i64 + 1 { i + ab - 1 } else { n };
        let t1 = t1.min(n - 1); // column n is never stored (always 0)
        for j in (i + 1)..=t1 {
            let bbb = data[i * ab + (j - i)];
            if bbb == 0.0 {
                continue;
            }
            if aaa == 0.0 {
                return Err(i);
            }
            let (head, tail) = data.split_at_mut(j * ab);
            let row_i = &head[i * ab..];
            let row_j = &mut tail[..ab];
            if exact {
                for l in j..=t1 {
                    let d = row_i[l - i];
                    if d != 0.0 {
                        row_j[l - j] -= d * bbb / aaa;
                    }
                }
            } else {
                let f = bbb / aaa;
                for l in j..=t1 {
                    row_j[l - j] -= row_i[l - i] * f;
                }
            }
        }
    }
    Ok(())
}

/// Right-hand side reduction and back substitution with a factorized band.
fn subst_band(data: &[f64], ab: usize, n: usize, ti: &mut [f64], x: &mut [f64]) -> Result<(), usize> {
    if n == 0 {
        return Ok(());
    }
    for i in 0..n - 1 {
        let aaa = data[i * ab];
        let t1 = if (i as i64) <= n as i64 - ab as i64 + 1 { i + ab - 1 } else { n };
        let t1 = t1.min(n - 1);
        for j in (i + 1)..=t1 {
            let bbb = data[i * ab + (j - i)];
            if bbb != 0.0 {
                ti[j] -= bbb / aaa * ti[i];
            }
        }
    }
    let last = n - 1;
    if data[last * ab] == 0.0 {
        return Err(last);
    }
    x[last] = ti[last] / data[last * ab];
    for i in (0..last).rev() {
        let mut p1 = 0.0;
        let jmax = (i + ab - 1).min(n - 1);
        for j in ((i + 1)..=jmax).rev() {
            p1 += x[j] * data[i * ab + (j - i)];
        }
        let dii = data[i * ab];
        if dii == 0.0 {
            return Err(i);
        }
        x[i] = (ti[i] - p1) / dii;
    }
    Ok(())
}

/// Assembly (`GenMatRigEst`), mechanism check, boundary conditions on the
/// matrix and factorization: everything that does not depend on the load
/// state.
pub fn factorize(p: &Prepared, opts: &Options) -> Result<Factored, SolveError> {
    let (kind, gr) = (p.kind, p.gr);
    let nn = p.nodes.len();
    let orden = nn * gr;
    // node renumbering: identity in Gambas mode
    let pos: Vec<usize> = if p.compat || !opts.renumber {
        (0..nn).collect()
    } else if opts.solver == SolverKind::SparseLdl {
        sparse::min_degree(&node_graph(p))
    } else {
        rcm_order(p)
    };
    let mut node_at = vec![0; nn];
    for (a, &q) in pos.iter().enumerate() {
        node_at[q] = a;
    }

    // matrix8.anchobanda = (maxdifnod + 1) * gr
    // Gambas counts only positive differences (compat); F2 uses |nf - ni|.
    let maxdif = p
        .bars
        .iter()
        .map(|b| {
            let d = pos[b.nf] as i64 - pos[b.ni] as i64;
            if p.compat { d } else { d.abs() }
        })
        .fold(0, i64::max) as usize;
    let maxdif = p.plates.iter().fold(maxdif, |m, q| {
        let ps = q.nodes.map(|i| pos[i]);
        m.max(ps.iter().max().unwrap() - ps.iter().min().unwrap())
    });
    let ab = (maxdif + 1) * gr;
    let mut k = match opts.solver {
        SolverKind::Band => Storage::Band { ab, data: vec![0.0; orden * ab] },
        SolverKind::Gauss => Storage::Full { n: orden, data: vec![0.0; orden * orden] },
        SolverKind::SparseLdl | SolverKind::Pcg => Storage::Sparse(sparse::SymSparse::new(orden)),
    };

    // GenMatRigEst
    let mut dropped = 0;
    for b in &p.bars {
        let kl = gen_mat_bar(b, kind, gr);
        let (rot, rot_t) = gen_mat_rot(b, kind, gr);
        let mataux = matriz_x_matriz(&rot_t, &kl, gr * 2);
        let kg = matriz_x_matriz(&mataux, &rot, gr * 2);
        let (ni, nf) = (pos[b.ni], pos[b.nf]);
        for f in 0..gr {
            for d in 0..gr {
                for (r, c, v) in [
                    (ni * gr + f, ni * gr + d, kg[f][d]),
                    (ni * gr + f, nf * gr + d, kg[f][d + gr]),
                    (nf * gr + f, ni * gr + d, kg[f + gr][d]),
                    (nf * gr + f, nf * gr + d, kg[f + gr][d + gr]),
                ] {
                    if !k.add(r, c, v) {
                        dropped += 1;
                    }
                }
            }
        }
    }

    // shell elements (not in Gambas)
    for q in &p.plates {
        let kg = plates::stiffness(&q.coords(p), &q.props);
        for a in 0..24 {
            for b in 0..24 {
                let v = kg[a * 24 + b];
                if v == 0.0 {
                    continue;
                }
                let (r, c) = (pos[q.nodes[a / 6]] * gr + a % 6, pos[q.nodes[b / 6]] * gr + b % 6);
                if !k.add(r, c, v) {
                    dropped += 1;
                }
            }
        }
    }

    // Not in Gambas: a zero on the diagonal always ends in a zero pivot, so
    // report it here with the bars that cause it.
    for d in 0..orden {
        if k.de(d, d) == 0.0 {
            let a = node_at[d / gr];
            let bars = p
                .bars
                .iter()
                .filter(|b| b.ni == a || b.nf == a)
                .map(|b| (b.handle.clone(), b.releases, if b.ni == a { "start" } else { "end" }))
                .collect();
            return Err(SolveError::Mechanism { node: p.nodes[a].handle.clone(), dof: kind.dof_names()[d % gr], bars });
        }
    }

    // CondicionesBorde (penalty), matrix part. Prescribed displacements and
    // springs of ClsApoyo (mx.., ex..) are not stored in the file: always 0,
    // so the right-hand side of a supported equation is 0.
    let mucho = pw(10.0, 200.0);
    let mut supported = Vec::new();
    for (a, n) in p.nodes.iter().enumerate() {
        let Some(s) = n.support else { continue };
        let fixed: Vec<bool> = match kind {
            StructureType::PlaneFrame => vec![s.rx != 0, s.ry != 0, s.rmz != 0],
            StructureType::SpaceFrame => vec![s.rx != 0, s.ry != 0, s.rz != 0, s.rmx != 0, s.rmy != 0, s.rmz != 0],
            StructureType::PlaneTruss => vec![s.rx != 0, s.ry != 0],
            StructureType::SpaceTruss => vec![s.rx != 0, s.ry != 0, s.rz != 0],
        };
        for (g, &fx) in fixed.iter().enumerate() {
            if fx {
                let d = pos[a] * gr + g;
                supported.push(d);
                let v = k.de(d, d) * mucho;
                k.a(d, d, v);
            }
        }
    }

    let pivot = |row: usize| SolveError::ZeroPivotAt { node: p.nodes[node_at[row / gr]].handle.clone(), dof: row % gr, row };
    let k = match k {
        Storage::Band { ab, mut data } => {
            factor_band(&mut data, ab, orden, p.compat).map_err(pivot)?;
            Storage::Band { ab, data }
        }
        Storage::Sparse(a) if opts.solver == SolverKind::SparseLdl => Storage::Ldl(sparse::Ldl::factor(&a).map_err(pivot)?),
        Storage::Sparse(a) => Storage::Cg(sparse::Cg::new(a, gr).map_err(pivot)?),
        other => other,
    };
    let stored_terms = match &k {
        Storage::Band { data, .. } | Storage::Full { data, .. } => data.len(),
        Storage::Ldl(l) => l.nnz(),
        Storage::Cg(c) => c.matrix_terms(),
        Storage::Sparse(a) => a.nnz(),
    };
    Ok(Factored { storage: k, pos, supported, bandwidth: ab, dropped_terms: dropped, equations: orden, stored_terms })
}

/// `IniciarCalculos` for `flags.Estado = state` (calculation part only):
/// `calcular` + `GenDezplazamientos` + `EsfuerzosBarras` + `CalcularReacciones`.
/// Factorizes and solves; use [`factorize`] + [`solve_factored`] (or
/// [`solve_all`]) to reuse the factorization for several load states.
pub fn solve(p: &Prepared, state: i32, opts: &Options) -> Result<StateResult, SolveError> {
    let f = factorize(p, opts)?;
    solve_factored(p, &f, state, opts)
}

/// Every given load state with a single factorization.
pub fn solve_all(p: &Prepared, states: &[i32], opts: &Options) -> Vec<Result<StateResult, SolveError>> {
    match factorize(p, opts) {
        Ok(f) => states.iter().map(|&s| solve_factored(p, &f, s, opts)).collect(),
        Err(e) => {
            let msg = e.to_string();
            states.iter().map(|_| Err(SolveError::Shared(msg.clone()))).collect()
        }
    }
}

/// `GenVecTerInd`: load vector of a state, original equation order.
fn load_vector(p: &Prepared, state: i32) -> Vec<f64> {
    let (kind, gr) = (p.kind, p.gr);
    let orden = p.nodes.len() * gr;
    let mut t0 = vec![0.0; orden];
    for (a, n) in p.nodes.iter().enumerate() {
        for c in n.loads.iter().filter(|c| c.state == state) {
            let o = a * gr;
            match kind {
                StructureType::PlaneTruss => {
                    t0[o] += c.fx;
                    t0[o + 1] += c.fy;
                }
                StructureType::PlaneFrame => {
                    t0[o] += c.fx;
                    t0[o + 1] += c.fy;
                    t0[o + 2] += c.mz;
                }
                StructureType::SpaceTruss => {
                    t0[o] += c.fx;
                    t0[o + 1] += c.fy;
                    t0[o + 2] += c.fz;
                }
                StructureType::SpaceFrame => {
                    t0[o] += c.fx;
                    t0[o + 1] += c.fy;
                    t0[o + 2] += c.fz;
                    t0[o + 3] += c.mx;
                    t0[o + 4] += c.my;
                    t0[o + 5] += c.mz;
                }
            }
        }
    }
    for b in &p.bars {
        for c in b.loads.iter().filter(|c| c.state == state) {
            let (rot, rot_t) = gen_mat_rot(b, kind, gr);
            let vcb = gen_vec_acc_bar(b, c, kind, gr, &rot, p.compat);
            let aux = vector_x_matriz(&vcb, &rot_t, gr * 2);
            for g in 0..gr {
                t0[b.ni * gr + g] += aux[g];
                t0[b.nf * gr + g] += aux[g + gr];
            }
        }
    }
    for q in &p.plates {
        for c in q.loads.iter().filter(|c| c.state == state) {
            let f = plates::area_load(&q.coords(p), [c.qx, c.qy, c.qz]);
            for a in 0..24 {
                t0[q.nodes[a / 6] * gr + a % 6] += f[a];
            }
        }
    }
    t0
}

/// Equilibrium check of solutions: ‖f − K·x‖ / ‖f‖ over the free
/// equations (supported ones hold the reactions), one per result.
pub fn residuals(p: &Prepared, results: &[StateResult]) -> Result<Vec<f64>, SolveError> {
    let f = factorize(p, &Options { solver: SolverKind::Pcg, renumber: false, ..Options::default() })?;
    let Storage::Cg(cg) = &f.storage else { unreachable!() };
    let gr = p.gr;
    let n = p.nodes.len() * gr;
    let free: Vec<bool> = {
        let mut v = vec![true; n];
        for &d in &f.supported {
            v[d] = false;
        }
        v
    };
    let comps: &[usize] = match p.kind {
        StructureType::PlaneTruss => &[0, 1],
        StructureType::PlaneFrame => &[0, 1, 5],
        StructureType::SpaceTruss => &[0, 1, 2],
        StructureType::SpaceFrame => &[0, 1, 2, 3, 4, 5],
    };
    let mut out = Vec::new();
    for r in results {
        let mut x = vec![0.0; n];
        for (a, d) in r.displacements.iter().enumerate() {
            for (g, &c) in comps.iter().enumerate() {
                x[a * gr + g] = d[c];
            }
        }
        let b = load_vector(p, r.state);
        let mut kx = vec![0.0; n];
        cg.matrix().mul(&x, &mut kx);
        let (mut num, mut den) = (0.0, 0.0);
        for i in (0..n).filter(|&i| free[i]) {
            num += (b[i] - kx[i]).powi(2);
            den += b[i] * b[i];
        }
        out.push(if den > 0.0 { (num / den).sqrt() } else { num.sqrt() });
    }
    Ok(out)
}

/// One load state with an existing factorization.
pub fn solve_factored(p: &Prepared, f: &Factored, state: i32, opts: &Options) -> Result<StateResult, SolveError> {
    let _ = opts;
    let (kind, gr) = (p.kind, p.gr);
    let nn = p.nodes.len();
    let orden = f.equations;
    let (ab, dropped) = (f.bandwidth, f.dropped_terms);

    // GenVecTerInd (in original node order; permuted below)
    let t0 = load_vector(p, state);
    let mut ti = vec![0.0; orden];
    for a in 0..nn {
        for g in 0..gr {
            ti[f.pos[a] * gr + g] = t0[a * gr + g];
        }
    }
    // CondicionesBorde, right-hand side: prescribed * mucho * K_dd = 0
    for &d in &f.supported {
        ti[d] = 0.0;
    }

    // solve
    let mut xp = vec![0.0; orden];
    let mut iterations = None;
    if orden > 0 {
        let res = match &f.storage {
            Storage::Band { ab, data } => subst_band(data, *ab, orden, &mut ti, &mut xp).map_err(|row| SolveError::ZeroPivot { row }),
            Storage::Full { .. } => {
                let mut k = f.storage.clone();
                solve_gauss(&mut k, &mut xp, &mut ti, orden)
            }
            Storage::Ldl(l) => {
                xp.copy_from_slice(&ti);
                l.solve(&mut xp);
                Ok(())
            }
            Storage::Cg(c) => {
                let info = c.solve(&ti, &mut xp);
                iterations = Some(info);
                Ok(())
            }
            Storage::Sparse(_) => unreachable!(),
        };
        if let Err(SolveError::ZeroPivot { row }) = res {
            let a = f.pos.iter().position(|&q| q == row / gr).unwrap_or(0);
            return Err(SolveError::ZeroPivotAt { node: p.nodes[a].handle.clone(), dof: row % gr, row });
        }
        res?;
    }
    // back to the original node order
    let mut x = vec![0.0; orden];
    for a in 0..nn {
        for g in 0..gr {
            x[a * gr + g] = xp[f.pos[a] * gr + g];
        }
    }

    // GenDezplazamientos
    let displacements: Vec<[f64; 6]> = (0..nn)
        .map(|a| {
            let o = a * gr;
            let mut d = [0.0; 6];
            d[0] = x[o];
            d[1] = x[o + 1];
            match kind {
                StructureType::PlaneFrame => d[5] = x[o + 2],
                StructureType::SpaceTruss => d[2] = x[o + 2],
                StructureType::SpaceFrame => {
                    d[2] = x[o + 2];
                    d[3] = x[o + 3];
                    d[4] = x[o + 4];
                    d[5] = x[o + 5];
                }
                StructureType::PlaneTruss => {}
            }
            d
        })
        .collect();

    // VerificarResultados: |d| < 1e-100 -> 0. In Gambas the loop returns at the
    // first node that moves, so only the nodes before it are cleaned (and the
    // comparison dump does not call it). F7: clean every node.
    let mut displacements = displacements;
    if !p.compat {
        for d in displacements.iter_mut() {
            for v in d.iter_mut() {
                if v.abs() < 1e-100 {
                    *v = 0.0;
                }
            }
        }
    }

    // EsfuerzosBarras: Esf local = MatRigLoc · (MatRot · VecDezBar) - VecCarBar
    let mut end_forces = Vec::with_capacity(p.bars.len());
    for b in &p.bars {
        let kl = gen_mat_bar(b, kind, gr);
        let (rot, _) = gen_mat_rot(b, kind, gr);
        let mut vdb = [0.0; 12];
        for a in 0..gr {
            vdb[a] = x[b.ni * gr + a];
            vdb[a + gr] = x[b.nf * gr + a];
        }
        let aux = vector_x_matriz(&vdb, &rot, gr * 2);
        let mut ve = vector_x_matriz(&aux, &kl, gr * 2);
        for c in b.loads.iter().filter(|c| c.state == state) {
            let vcb = gen_vec_acc_bar(b, c, kind, gr, &rot, p.compat);
            for ee in 0..gr * 2 {
                ve[ee] -= vcb[ee];
            }
        }
        // indices into [n, qy, qz, t, my, mz]
        let (map_i, map_f): (&[usize], &[usize]) = match kind {
            StructureType::PlaneTruss => (&[0, 1], &[0, 1]),
            StructureType::PlaneFrame => (&[0, 1, 5], &[0, 1, 5]),
            StructureType::SpaceTruss => (&[0, 1, 2], &[0, 1, 2]),
            StructureType::SpaceFrame => (&[0, 1, 2, 3, 4, 5], &[0, 1, 2, 3, 4, 5]),
        };
        let mut ef = EndForces::default();
        for (j, &slot) in map_i.iter().enumerate() {
            ef.ni[slot] = -ve[j];
        }
        for (j, &slot) in map_f.iter().enumerate() {
            ef.nf[slot] = ve[j + gr];
        }
        end_forces.push(ef);
    }

    // calcularesfuerzos
    let steps = opts.section_steps;
    let mut sections = Vec::with_capacity(p.bars.len());
    for (b, ef) in p.bars.iter().zip(&end_forces) {
        let (rot, _) = gen_mat_rot(b, kind, gr);
        let pasodia = b.l / steps as f64;
        let mut per: [Vec<f64>; 6] = Default::default();
        for solic in 1..=6usize {
            let (ini, dm) = match solic {
                1 => (ef.ni[0], 0.0),
                2 => (ef.ni[1], 0.0),
                3 => (ef.ni[2], 0.0),
                4 => (ef.ni[3], 0.0),
                5 => (ef.ni[4], (ef.nf[4] - ef.ni[4]) / steps as f64),
                _ => (ef.ni[5], (ef.nf[5] - ef.ni[5]) / steps as f64),
            };
            let mut vd: Vec<f64> = (0..=steps).map(|x| ini + dm * x as f64).collect();
            for c in b.loads.iter().filter(|c| c.state == state) {
                for (xi, v) in vd.iter_mut().enumerate() {
                    *v += esf_en_bar(b, c, &rot, gr, xi as f64 * pasodia, solic);
                }
            }
            per[solic - 1] = vd;
        }
        sections.push(per);
    }

    // plate element forces on their nodes (global): K_e d − F_eq (not in Gambas)
    let mut plate_node_force: Vec<[f64; 6]> = vec![[0.0; 6]; if p.plates.is_empty() { 0 } else { nn }];
    for q in &p.plates {
        if !q.nodes.iter().any(|&n| p.nodes[n].support.is_some()) {
            continue;
        }
        let xyz = q.coords(p);
        let kg = plates::stiffness(&xyz, &q.props);
        let mut d = [0.0; 24];
        for (i, &n) in q.nodes.iter().enumerate() {
            d[6 * i..6 * i + 6].copy_from_slice(&displacements[n]);
        }
        let mut f = [0.0; 24];
        for a in 0..24 {
            f[a] = (0..24).map(|b| kg[a * 24 + b] * d[b]).sum();
        }
        for c in q.loads.iter().filter(|c| c.state == state) {
            let fe = plates::area_load(&xyz, [c.qx, c.qy, c.qz]);
            for a in 0..24 {
                f[a] -= fe[a];
            }
        }
        for a in 0..24 {
            plate_node_force[q.nodes[a / 6]][a % 6] += f[a];
        }
    }

    // CalcularReacciones
    let mut reactions = Vec::new();
    for (a, n) in p.nodes.iter().enumerate() {
        if n.support.is_none() {
            continue;
        }
        let mut acc = [0.0; 12];
        for (b, ef) in p.bars.iter().zip(&end_forces) {
            if !(b.ni == a || b.nf == a) {
                continue;
            }
            let (_, rot_t) = gen_mat_rot(b, kind, gr);
            let mut va = [0.0; 12];
            let (si, sf): (&[usize], &[usize]) = match kind {
                StructureType::PlaneFrame => (&[0, 1, 5], &[0, 1, 5]),
                StructureType::PlaneTruss => (&[0, 1], &[0, 1]),
                StructureType::SpaceTruss => (&[0, 1, 2], &[0, 1, 2]),
                StructureType::SpaceFrame => (&[0, 1, 2, 3, 4, 5], &[0, 1, 2, 3, 4, 5]),
            };
            for (j, &slot) in si.iter().enumerate() {
                va[j] = -ef.ni[slot];
            }
            for (j, &slot) in sf.iter().enumerate() {
                va[j + gr] = ef.nf[slot];
            }
            let ve = vector_x_matriz(&va, &rot_t, gr * 2);
            // Gambas compares handles: `If b.nF = nudo1.handle`
            let off = if b.nf_handle == n.handle { gr } else { 0 };
            for g in 0..gr {
                acc[g] += ve[g + off];
            }
        }
        if let Some(pf) = plate_node_force.get(a) {
            for g in 0..6 {
                acc[g] += pf[g];
            }
        }
        for c in n.loads.iter().filter(|c| c.state == state) {
            match kind {
                StructureType::PlaneFrame => {
                    acc[0] -= c.fx;
                    acc[1] -= c.fy;
                    acc[2] -= c.mz;
                }
                StructureType::PlaneTruss => {
                    acc[0] -= c.fx;
                    acc[1] -= c.fy;
                }
                StructureType::SpaceTruss => {
                    acc[0] -= c.fx;
                    acc[1] -= c.fy;
                    acc[2] -= c.fz;
                }
                StructureType::SpaceFrame => {
                    acc[0] -= c.fx;
                    acc[1] -= c.fy;
                    acc[2] -= c.fz;
                    acc[3] -= c.mx;
                    acc[4] -= c.my;
                    acc[5] -= c.mz;
                }
            }
        }
        let mut r = [0.0; 6];
        match kind {
            StructureType::PlaneFrame => {
                r[0] = acc[0];
                r[1] = acc[1];
                r[5] = acc[2];
            }
            StructureType::PlaneTruss => {
                r[0] = acc[0];
                r[1] = acc[1];
            }
            StructureType::SpaceTruss => r[..3].copy_from_slice(&acc[..3]),
            StructureType::SpaceFrame => r.copy_from_slice(&acc[..6]),
        }
        reactions.push((a, r));
    }

    let plate_forces = p
        .plates
        .iter()
        .map(|q| {
            let mut d = [0.0; 24];
            for (i, &n) in q.nodes.iter().enumerate() {
                d[6 * i..6 * i + 6].copy_from_slice(&displacements[n]);
            }
            plates::resultants(&q.coords(p), &q.props, &d)
        })
        .collect();
    Ok(StateResult { state, bandwidth: ab, dropped_terms: dropped, displacements, end_forces, sections, reactions, cg: iterations, plates: plate_forces })
}

/// Section force `solic` (0..6: N, Qy, Qz, T, My, Mz) of a bar at distance
/// `x` from its start node: the formula of `clc.calcularesfuerzos` evaluated
/// at any point (the stored `sections` use `section_steps` points only).
pub fn section_force_at(p: &Prepared, r: &StateResult, bar: usize, solic: usize, x: f64) -> f64 {
    let (rot, _) = gen_mat_rot(&p.bars[bar], p.kind, p.gr);
    section_force_rot(p, r, bar, solic, x, &rot)
}

fn section_force_rot(p: &Prepared, r: &StateResult, bar: usize, solic: usize, x: f64, rot: &M12) -> f64 {
    let b = &p.bars[bar];
    let ef = &r.end_forces[bar];
    let base = match solic {
        4 | 5 => ef.ni[solic] + (ef.nf[solic] - ef.ni[solic]) * x / b.l,
        _ => ef.ni[solic],
    };
    b.loads.iter().filter(|c| c.state == r.state).fold(base, |acc, c| acc + esf_en_bar(b, c, rot, p.gr, x, solic + 1))
}

/// Largest positive and largest negative value of a section force along a
/// bar, sampled finely: `(x, value)` for each, `None` if there is none.
pub fn section_extremes(p: &Prepared, r: &StateResult, bar: usize, solic: usize, samples: usize) -> (Option<(f64, f64)>, Option<(f64, f64)>) {
    let l = p.bars[bar].l;
    let (rot, _) = gen_mat_rot(&p.bars[bar], p.kind, p.gr);
    let (mut pos, mut neg): (Option<(f64, f64)>, Option<(f64, f64)>) = (None, None);
    for k in 0..=samples {
        let x = l * k as f64 / samples as f64;
        let v = section_force_rot(p, r, bar, solic, x, &rot);
        if v > 0.0 && pos.is_none_or(|(_, m)| v > m) {
            pos = Some((x, v));
        }
        if v < 0.0 && neg.is_none_or(|(_, m)| v < m) {
            neg = Some((x, v));
        }
    }
    (pos, neg)
}

/// Resultant of the applied loads of a state (global force components):
/// nodal forces plus the resultant of every bar load (point: P, uniform:
/// p L, partial: p b, triangular: p L / 2, temperature: none). Used to
/// check equilibrium against the reactions.
pub fn applied_resultant(p: &Prepared, state: i32) -> [f64; 3] {
    let mut f = [0.0; 3];
    for n in &p.nodes {
        for c in n.loads.iter().filter(|c| c.state == state) {
            f[0] += c.fx;
            f[1] += c.fy;
            f[2] += c.fz;
        }
    }
    for b in &p.bars {
        let lm = elastic::local_matrix([p.nodes[b.ni].x, p.nodes[b.ni].y, p.nodes[b.ni].z], [p.nodes[b.nf].x, p.nodes[b.nf].y, p.nodes[b.nf].z]);
        for c in b.loads.iter().filter(|c| c.state == state) {
            let k = match c.kind % 20 {
                1 => 1.0,
                2 => b.l,
                3 => c.b,
                5 | 6 => b.l / 2.0,
                _ => 0.0,
            };
            let g = if c.kind > 20 { [c.px, c.py, c.pz] } else { [0, 1, 2].map(|q| lm[0][q] * c.px + lm[1][q] * c.py + lm[2][q] * c.pz) };
            for q in 0..3 {
                f[q] += g[q] * k;
            }
        }
    }
    for q in &p.plates {
        let area = plates::area(&q.coords(p));
        for c in q.loads.iter().filter(|c| c.state == state) {
            f[0] += c.qx * area;
            f[1] += c.qy * area;
            f[2] += c.qz * area;
        }
    }
    f
}

#[cfg(test)]
mod tests;
