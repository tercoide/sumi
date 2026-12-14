//! STAAD.Pro `.std` input importer (text input file, not the binary `.anl`).
//!
//! The file is read into a normal [`Model`] in metres and kN (`Units` metr /
//! knwt). What is imported:
//!
//! * `STAAD SPACE | PLANE | TRUSS | FLOOR`, `UNIT` (any length/force pair,
//!   everything is converted to m and kN), `JOB NAME`.
//! * `JOINT COORDINATES`, `MEMBER INCIDENCES` (nodes keep their STAAD number
//!   as handle, bars are `M<number>`).
//! * `MEMBER PROPERTY` `PRIS YD ZD` (rectangle), `PRIS YD` (circle), `PRIS AX
//!   IX IY IZ`; `CONSTANTS` `E`, `POISSON`, `DENSITY`, `MATERIAL`, `BETA 90/270`;
//!   `DEFINE MATERIAL` and the built-in STEEL, CONCRETE, ALUMINUM.
//! * `SUPPORTS` FIXED / PINNED / FIXED BUT ..., `MEMBER RELEASE`, `MEMBER TRUSS`.
//! * `LOAD n` cases (up to 10, as estru3D has 10 states) with `SELFWEIGHT`,
//!   `JOINT LOAD`, `MEMBER LOAD` UNI / CON (global and local axes, partial
//!   UNI), and `LOAD COMB` as combinations.
//!
//! * `ELEMENT INCIDENCES SHELL` (3 or 4 joints), `ELEMENT PROPERTY` `THICKNESS`, `ELEMENT LOAD` `PR GX/GY/GZ`,
//!   and the self weight of the plates; their material comes from `CONSTANTS` like a member's.
//!
//! Everything else is skipped with a warning (solid elements, steel tables,
//! tapered sections, offsets, `LIN`/`TRAP` loads, springs, ...).
//!
//! Materials: the library is separate from the model and `.ce5` stores only
//! the material name, so materials that are not in the library are added to
//! it (see [`read`]).

use crate::ce5::{Loaded, Warning};
use crate::materials::{Material, MaterialLibrary};
use crate::model::*;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug)]
pub enum StaadError {
    Io(std::io::Error),
    /// The first statement is not `STAAD ...`.
    NotStaad(String),
    /// No joints or no members.
    Empty,
}

impl std::fmt::Display for StaadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StaadError::Io(e) => write!(f, "{e}"),
            StaadError::NotStaad(s) => write!(f, "not a STAAD input file (first line '{s}')"),
            StaadError::Empty => write!(f, "the STAAD file has no joints or no members"),
        }
    }
}

impl std::error::Error for StaadError {}

impl From<std::io::Error> for StaadError {
    fn from(e: std::io::Error) -> Self {
        StaadError::Io(e)
    }
}

/// True for the extensions of STAAD input files.
pub fn is_staad_path(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("std"))
}

/// Names the user can pick for the units of the file's numbers.
pub const FILE_LENGTHS: &[&str] = &["METER", "CM", "MM", "INCHES", "FEET", "KM"];
pub const FILE_FORCES: &[&str] = &["KN", "NEWTON", "MNS", "KG", "MTON", "KIP", "POUND"];
/// Working units of the model (`Units` names) the user can pick.
pub const WORK_LENGTHS: &[&str] = &["metr", "cent", "inch", "feet"];
pub const WORK_FORCES: &[&str] = &["kilo", "tons", "pndf", "knwt"];

/// What a file says about its units: the first `UNIT` statement.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeclaredUnits {
    /// `None` when the file has no `UNIT` statement.
    pub length: Option<String>,
    pub force: Option<String>,
}

/// How to read: the units of the file's numbers (`None` = what the file
/// declares, metres and kN when it declares nothing) and the units the
/// model works in (every number is converted to them).
#[derive(Debug, Clone)]
pub struct ImportOptions {
    /// (length, force) names from [`FILE_LENGTHS`] / [`FILE_FORCES`]: replace the first `UNIT`.
    pub file_units: Option<(String, String)>,
    pub work: Units,
}

impl Default for ImportOptions {
    fn default() -> Self {
        ImportOptions { file_units: None, work: Units { length: "metr".into(), force: "knwt".into(), angle: "rads".into() } }
    }
}

/// (metres, kN) per working unit.
pub fn work_factors(u: &Units) -> (f64, f64) {
    let l = match u.length.as_str() {
        "cent" => 0.01,
        "inch" => 0.0254,
        "feet" => 0.3048,
        _ => 1.0,
    };
    let f = match u.force.as_str() {
        "kilo" => 0.00980665,
        "tons" => 9.80665,
        "pndf" => 0.0044482216,
        _ => 1.0,
    };
    (l, f)
}

/// The first `UNIT` statement of the text (upper case names).
pub fn detect_units(text: &str) -> DeclaredUnits {
    let mut d = DeclaredUnits::default();
    for (_, s) in statements(text) {
        let t: Vec<String> = s.split_whitespace().map(|x| x.to_uppercase()).collect();
        if t.first().is_some_and(|x| x == "UNIT" || x == "UNITS") {
            for tok in &t[1..] {
                if length_factor(tok).is_some() {
                    d.length = Some(tok.clone());
                } else if force_factor(tok).is_some() {
                    d.force = Some(tok.clone());
                }
            }
            break;
        }
    }
    d
}

fn read_text(path: &Path) -> Result<String, StaadError> {
    let bytes = std::fs::read(path)?;
    Ok(match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    })
}

pub fn detect_units_file(path: &Path) -> Result<DeclaredUnits, StaadError> {
    Ok(detect_units(&read_text(path)?))
}

pub fn read_file(path: &Path, lib: &mut MaterialLibrary) -> Result<Loaded, StaadError> {
    read_file_with(path, lib, &ImportOptions::default())
}

pub fn read_file_with(path: &Path, lib: &mut MaterialLibrary, opts: &ImportOptions) -> Result<Loaded, StaadError> {
    read_with(&read_text(path)?, lib, opts)
}

// ---------------------------------------------------------------- units

/// kN per force unit.
pub fn force_factor(t: &str) -> Option<f64> {
    Some(match t {
        "KN" | "KILONEWTON" | "KNS" => 1.0,
        "NEW" | "NEWTON" | "N" => 1e-3,
        "MNS" | "MNEWTON" | "MN" => 1e3,
        "KG" | "KGS" | "KILOGRAM" => 0.00980665,
        "MTON" | "MTONS" => 9.80665,
        "KIP" | "KIPS" => 4.4482216,
        "POUND" | "LB" | "LBS" => 0.0044482216,
        "DECANEW" | "DNS" => 0.01,
        _ => return None,
    })
}

/// metres per length unit.
pub fn length_factor(t: &str) -> Option<f64> {
    Some(match t {
        "METER" | "METRE" | "MET" | "M" | "METE" => 1.0,
        "CM" | "CENT" | "CENTIMETER" | "CMS" => 0.01,
        "MM" | "MMS" | "MILLIMETER" => 0.001,
        "DME" | "DECIMETER" => 0.1,
        "KM" | "KMS" | "KILOMETER" => 1000.0,
        "INCH" | "INCHES" | "IN" => 0.0254,
        "FT" | "FEET" | "FOOT" => 0.3048,
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct U {
    l: f64,
    f: f64,
}

// ------------------------------------------------------------- statements

/// Statements: comment lines dropped, `-` continuations joined, `;` splits.
fn statements(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_line = 0;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        if cur.is_empty() {
            cur_line = i + 1;
        }
        let (body, cont) = match line.strip_suffix('-') {
            Some(s) => (s, true),
            None => (line, false),
        };
        cur.push_str(body);
        cur.push(' ');
        if cont {
            continue;
        }
        for part in cur.split(';') {
            let p = part.trim();
            if !p.is_empty() {
                out.push((cur_line, p.to_string()));
            }
        }
        cur.clear();
    }
    if !cur.trim().is_empty() {
        out.push((cur_line, cur.trim().to_string()));
    }
    out
}

/// Keyword match with STAAD's abbreviations: `tok` is a prefix (3+ letters)
/// of `full`.
fn kw(tok: &str, full: &str) -> bool {
    tok.len() >= 3 && full.starts_with(tok)
}

fn num(s: &str) -> Option<f64> {
    s.parse::<f64>().ok()
}

fn uint(s: &str) -> Option<u32> {
    s.parse::<u32>().ok()
}

/// Reads a list of numbers (`1 3 5`, `1 TO 10 BY 2`, `ALL`) at the start of
/// `t`. Returns the ids and how many tokens were used.
fn id_list(t: &[String], all: &[u32]) -> (Vec<u32>, usize) {
    let mut ids: Vec<u32> = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let tok = t[i].as_str();
        if let Some(n) = uint(tok) {
            ids.push(n);
            i += 1;
        } else if tok == "ALL" {
            ids.extend_from_slice(all);
            i += 1;
        } else if tok == "TO" && !ids.is_empty() && i + 1 < t.len() {
            let (Some(from), Some(to)) = (ids.last().copied(), uint(&t[i + 1])) else { break };
            let mut step = 1;
            let mut used = 2;
            if i + 3 < t.len() + 0 && t[i + 2] == "BY" {
                if let Some(s) = uint(&t[i + 3]) {
                    step = s.max(1);
                    used = 4;
                }
            }
            let mut k = from + step;
            while k <= to {
                ids.push(k);
                k += step;
            }
            if from > to {
                // descending ranges are not valid STAAD; ignore
            }
            i += used;
        } else if tok.starts_with('-') && uint(&tok[1..]).is_some() {
            // "-n" removes from the list
            let n = uint(&tok[1..]).unwrap();
            ids.retain(|&x| x != n);
            i += 1;
        } else {
            break;
        }
    }
    (ids, i)
}

// ------------------------------------------------------------ parse state

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sec {
    None,
    Job,
    Joints,
    Members,
    Elements,
    ElementProp,
    ElementLoad,
    DefMat,
    Prop,
    Consts,
    Supports,
    Release,
    Truss,
    JointLoad,
    MemberLoad,
    Comb,
    Ignore,
}

#[derive(Clone, Default)]
struct MatDef {
    name: String,
    /// kN/m²
    e: Option<f64>,
    nu: Option<f64>,
    /// kN/m³
    dens: Option<f64>,
}

#[derive(Clone, Default)]
struct MProps {
    material: Option<String>,
    e: Option<f64>,
    nu: Option<f64>,
    dens: Option<f64>,
    beta: f64,
}

#[derive(Clone, Default)]
struct Prop {
    yd: Option<f64>,
    zd: Option<f64>,
    ax: Option<f64>,
    ix: Option<f64>,
    iy: Option<f64>,
    iz: Option<f64>,
    /// `TABLE ST <name>`
    table: Option<String>,
}

struct MLoad {
    members: Vec<u32>,
    /// 1 point, 2 uniform, 3 partial uniform (+20 global)
    kind: i32,
    comp: [f64; 3],
    /// distances from the start; `None` = default (mid span / end)
    d1: Option<f64>,
    d2: Option<f64>,
}

#[derive(Default)]
struct Case {
    number: u32,
    title: String,
    selfw: [f64; 3],
    has_selfw: bool,
    jloads: Vec<(u32, NodeLoad)>,
    mloads: Vec<MLoad>,
    /// element (plate) pressure: ids and the global components (force/area)
    ploads: Vec<(Vec<u32>, [f64; 3])>,
}

struct Combo {
    terms: Vec<(u32, f64)>,
}

fn builtin_material(name: &str) -> Option<MatDef> {
    let n = name.to_uppercase();
    Some(match n.as_str() {
        "STEEL" => MatDef { name: n, e: Some(2.05e8), nu: Some(0.3), dens: Some(76.8195) },
        "CONCRETE" => MatDef { name: n, e: Some(2.17185e7), nu: Some(0.17), dens: Some(23.5616) },
        "ALUMINUM" | "ALUMINIUM" => MatDef { name: n, e: Some(6.89476e7), nu: Some(0.33), dens: Some(26.6) },
        _ => return None,
    })
}

fn rel_eq(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4 * a.abs().max(b.abs()).max(1e-12)
}

/// kN/m² -> kilo/cm² (library unit) and kN/m³ -> kg/m³: the factors
/// `UnitFactors` applies for metr + knwt.
const E_FACTOR: f64 = 0.00980665 * 1e4;
const D_FACTOR: f64 = 0.00980665;

/// Imports STAAD text. Materials missing from `lib` are added to it.
pub fn read(text: &str, lib: &mut MaterialLibrary) -> Result<Loaded, StaadError> {
    read_with(text, lib, &ImportOptions::default())
}

pub fn read_with(text: &str, lib: &mut MaterialLibrary, opts: &ImportOptions) -> Result<Loaded, StaadError> {
    let stmts = statements(text);
    let mut w: Vec<Warning> = Vec::new();
    macro_rules! warn {
        ($line:expr, $($a:tt)*) => { w.push(Warning { line: $line, message: format!($($a)*) }) };
    }

    match stmts.first() {
        Some((_, s)) if s.to_uppercase().starts_with("STAAD") => {}
        Some((_, s)) => return Err(StaadError::NotStaad(s.chars().take(40).collect())),
        None => return Err(StaadError::NotStaad(String::new())),
    }
    let head = stmts[0].1.to_uppercase();
    let (structure_type, type_note) = if head.contains("PLANE") {
        (3, None)
    } else if head.contains("TRUSS") {
        (4, Some("STAAD TRUSS read as a space frame: pin the members with MEMBER TRUSS"))
    } else if head.contains("FLOOR") {
        (4, Some("STAAD FLOOR read as a space frame"))
    } else {
        (4, None)
    };
    if let Some(n) = type_note {
        warn!(1, "{n}");
    }

    let mut u = U { l: 1.0, f: 1.0 };
    // the user's choice of the file's units replaces its first UNIT statement
    let mut first_unit = true;
    if let Some((l, f)) = &opts.file_units {
        u = U { l: length_factor(l).unwrap_or(1.0), f: force_factor(f).unwrap_or(1.0) };
    } else if detect_units(text) == DeclaredUnits::default() {
        warn!(0, "the file has no UNIT statement: metres and kN assumed (check the units chosen when importing)");
    }
    let mut sec = Sec::None;
    let mut description = String::new();

    let mut nodes: Vec<(u32, [f64; 3])> = Vec::new();
    let mut members: Vec<(u32, u32, u32, usize)> = Vec::new();
    // shell elements: (id, joints, line); solids and the like are only counted
    let mut elements: Vec<(u32, Vec<u32>, usize)> = Vec::new();
    let mut skipped_elements = 0usize;
    let mut shell_block = true;
    let mut thickness: HashMap<u32, f64> = HashMap::new();
    let mut defs: Vec<MatDef> = Vec::new();
    let mut props: HashMap<u32, Prop> = HashMap::new();
    let mut mprops: HashMap<u32, MProps> = HashMap::new();
    let mut supports: HashMap<u32, Support> = HashMap::new();
    let mut releases: HashMap<u32, i32> = HashMap::new();
    let mut cases: Vec<Case> = Vec::new();
    let mut combos: Vec<Combo> = Vec::new();
    let mut unsupported: Vec<String> = Vec::new();

    for (line, stmt) in stmts.iter().skip(1) {
        let line = *line;
        let orig: Vec<&str> = stmt.split_whitespace().collect();
        let t: Vec<String> = orig.iter().map(|s| s.to_uppercase()).collect();
        if t.is_empty() {
            continue;
        }
        let all_nodes: Vec<u32> = nodes.iter().map(|n| n.0).collect();
        let all_members: Vec<u32> = members.iter().map(|m| m.0).collect();
        let all_elements: Vec<u32> = elements.iter().map(|e| e.0).collect();
        let all_ids: Vec<u32> = all_members.iter().chain(&all_elements).copied().collect();

        // ---- end of the analysis input: stop
        if t[0] == "PERFORM" || t[0] == "FINISH" {
            break;
        }

        // ---- inside DEFINE MATERIAL: only this block's keywords apply
        if sec == Sec::DefMat {
            if t[0] == "END" {
                sec = Sec::None;
                continue;
            }
            match t[0].as_str() {
                "ISOTROPIC" => defs.push(MatDef { name: t.get(1).cloned().unwrap_or_default(), ..Default::default() }),
                "E" | "POISSON" | "DENSITY" => {
                    let (Some(d), Some(v)) = (defs.last_mut(), t.get(1).and_then(|s| num(s))) else { continue };
                    match t[0].as_str() {
                        "E" => d.e = Some(v * u.f / (u.l * u.l)),
                        "POISSON" => d.nu = Some(v),
                        _ => d.dens = Some(v * u.f / (u.l * u.l * u.l)),
                    }
                }
                _ => {}
            }
            continue;
        }
        if t[0] == "END" && t.get(1).is_some_and(|x| kw(x, "JOB")) {
            sec = Sec::None;
            continue;
        }

        // ---- headers
        let mut rest_from = None::<usize>;
        let header: Option<Sec> = {
            let a = t[0].as_str();
            let b = t.get(1).map(|s| s.as_str()).unwrap_or("");
            if a == "UNIT" || a == "UNITS" {
                let skip = first_unit && opts.file_units.is_some();
                first_unit = false;
                for tok in t[1..].iter().filter(|_| !skip) {
                    if let Some(f) = length_factor(tok) {
                        u.l = f;
                    } else if let Some(f) = force_factor(tok) {
                        u.f = f;
                    } else {
                        warn!(line, "unknown unit '{tok}' kept as is");
                    }
                }
                sec = Sec::None;
                continue;
            } else if a == "START" && kw(b, "JOB") {
                Some(Sec::Job)
            } else if a == "JOINT" && kw(b, "COORDINATES") {
                rest_from = Some(2);
                Some(Sec::Joints)
            } else if a == "MEMBER" && kw(b, "INCIDENCES") {
                rest_from = Some(2);
                Some(Sec::Members)
            } else if a == "ELEMENT" && kw(b, "INCIDENCES") {
                // "ELEMENT INCIDENCES SHELL" (the word is optional); SOLID and others are skipped
                shell_block = t.get(2).is_none_or(|x| kw(x, "SHELL"));
                rest_from = Some(if t.get(2).is_some_and(|x| uint(x).is_none()) { 3 } else { 2 });
                Some(Sec::Elements)
            } else if a == "ELEMENT" && kw(b, "PROPERTY") {
                rest_from = Some(2);
                Some(Sec::ElementProp)
            } else if a == "ELEMENT" && kw(b, "LOAD") {
                rest_from = Some(2);
                Some(Sec::ElementLoad)
            } else if a == "DEFINE" && kw(b, "MATERIAL") {
                Some(Sec::DefMat)
            } else if a == "MEMBER" && kw(b, "PROPERTY") {
                rest_from = Some(2);
                // optional code word: AMERICAN, BRITISH, ...
                if t.get(2).is_some_and(|x| uint(x).is_none() && x != "ALL") {
                    rest_from = Some(3);
                }
                Some(Sec::Prop)
            } else if kw(a, "CONSTANTS") {
                rest_from = Some(1);
                Some(Sec::Consts)
            } else if kw(a, "SUPPORTS") {
                rest_from = Some(1);
                Some(Sec::Supports)
            } else if a == "MEMBER" && kw(b, "RELEASE") {
                rest_from = Some(2);
                Some(Sec::Release)
            } else if a == "MEMBER" && kw(b, "TRUSS") {
                rest_from = Some(2);
                Some(Sec::Truss)
            } else if a == "JOINT" && kw(b, "LOAD") {
                rest_from = Some(2);
                Some(Sec::JointLoad)
            } else if a == "MEMBER" && kw(b, "LOAD") {
                rest_from = Some(2);
                Some(Sec::MemberLoad)
            } else if a == "LOAD" && kw(b, "COMBINATION") {
                Some(Sec::Comb)
            } else if a == "LOAD" && uint(b).is_some() {
                // a new load case
                let number = uint(b).unwrap_or(0);
                let mut title = String::new();
                if let Some(p) = t.iter().position(|x| x == "TITLE") {
                    title = orig[p + 1..].join(" ");
                }
                cases.push(Case { number, title, ..Default::default() });
                sec = Sec::None;
                continue;
            } else if a == "SELFWEIGHT" || a == "SELF" {
                let Some(c) = cases.last_mut() else {
                    warn!(line, "SELFWEIGHT outside a load case ignored");
                    continue;
                };
                let (Some(dir), Some(fac)) = (t.get(1), t.get(2).and_then(|s| num(s))) else {
                    warn!(line, "SELFWEIGHT needs a direction and a factor");
                    continue;
                };
                if t.len() > 3 {
                    warn!(line, "SELFWEIGHT on a member list is not supported; applied to every member");
                }
                match dir.as_str() {
                    "X" => c.selfw[0] += fac,
                    "Y" => c.selfw[1] += fac,
                    "Z" => c.selfw[2] += fac,
                    _ => warn!(line, "SELFWEIGHT direction '{dir}' unknown"),
                }
                c.has_selfw = true;
                continue;
            } else if a == "JOB" && b == "NAME" {
                description = orig[2..].join(" ");
                continue;
            } else if sec == Sec::Job {
                continue;
            } else {
                None
            }
        };
        if let Some(h) = header {
            sec = h;
            if h == Sec::Comb {
                let number = t.get(2).and_then(|s| uint(s)).unwrap_or(0);
                // the combination keeps its number only for messages
                let _ = number;
                combos.push(Combo { terms: Vec::new() });
                // "LOAD COMB 3 TITLE a b c": data would follow on the next statement
                continue;
            }
            if h == Sec::Job || h == Sec::DefMat {
                continue;
            }
            match rest_from {
                Some(from) if t.len() > from => {} // data on the header line: fall through
                _ => continue,
            }
        }
        let from = if header.is_some() { rest_from.unwrap_or(0) } else { 0 };
        let t = &t[from..];
        let orig = &orig[from..];

        // ---- data
        match sec {
            Sec::None | Sec::Job | Sec::DefMat => {
                // unknown top-level statement
                let word = orig.iter().take(2).copied().collect::<Vec<_>>().join(" ");
                if !unsupported.contains(&word.to_uppercase()) {
                    unsupported.push(word.to_uppercase());
                    warn!(line, "'{word}' is not supported, skipped");
                }
                sec = Sec::Ignore;
            }
            Sec::Ignore => {
                // a new unknown header is told once; its data lines (numbers) are silent
                if num(&t[0]).is_none() && t[0] != "ALL" {
                    let word = orig.iter().take(2).copied().collect::<Vec<_>>().join(" ");
                    if !unsupported.contains(&word.to_uppercase()) {
                        unsupported.push(word.to_uppercase());
                        warn!(line, "'{word}' is not supported, skipped");
                    }
                }
            }
            Sec::Elements => {
                let v: Vec<u32> = t.iter().filter_map(|x| uint(x)).collect();
                if !shell_block || v.len() != t.len() || !(4..=5).contains(&v.len()) {
                    skipped_elements += 1;
                    continue;
                }
                elements.retain(|e| e.0 != v[0]);
                elements.push((v[0], v[1..].to_vec(), line));
            }
            Sec::ElementProp => {
                let (ids, used) = id_list(t, &all_elements);
                match (t.get(used).map(|x| x.as_str()), t.get(used + 1).and_then(|x| num(x))) {
                    (Some(k), Some(v)) if kw(k, "THICKNESS") => {
                        for id in ids {
                            thickness.insert(id, v * u.l);
                        }
                    }
                    _ => warn!(line, "element property '{stmt}' not supported (only THICKNESS)"),
                }
            }
            Sec::ElementLoad => {
                let Some(c) = cases.last_mut() else {
                    warn!(line, "ELEMENT LOAD outside a load case ignored");
                    continue;
                };
                let (ids, used) = id_list(t, &all_elements);
                let ty = t.get(used).map(|x| x.as_str()).unwrap_or("");
                let dir = t.get(used + 1).map(|x| x.as_str()).unwrap_or("");
                let v: Vec<f64> = t.iter().skip(used + 2).map_while(|x| num(x)).collect();
                let axis = match dir {
                    "GX" => Some(0),
                    "GY" => Some(1),
                    "GZ" => Some(2),
                    _ => None,
                };
                match (kw(ty, "PRESSURE") || ty == "PR", axis, v.as_slice()) {
                    (true, Some(k), [q]) => {
                        let mut comp = [0.0; 3];
                        comp[k] = q * u.f / (u.l * u.l);
                        c.ploads.push((ids, comp));
                    }
                    _ => warn!(line, "element load '{stmt}' not supported (only PR GX/GY/GZ over the whole element), skipped"),
                }
            }
            Sec::Joints => {
                let v: Vec<f64> = t.iter().filter_map(|s| num(s)).collect();
                if v.len() < 3 || v.len() != t.len() {
                    warn!(line, "joint line '{stmt}' not understood");
                    continue;
                }
                let Some(id) = uint(&t[0]) else {
                    warn!(line, "bad joint number '{}'", t[0]);
                    continue;
                };
                let z = if v.len() > 3 { v[3] } else { 0.0 };
                nodes.retain(|n| n.0 != id);
                nodes.push((id, [v[1] * u.l, v[2] * u.l, z * u.l]));
            }
            Sec::Members => {
                let v: Vec<u32> = t.iter().filter_map(|s| uint(s)).collect();
                if v.len() != 3 || t.len() != 3 {
                    warn!(line, "member incidence '{stmt}' not understood");
                    continue;
                }
                members.retain(|m| m.0 != v[0]);
                members.push((v[0], v[1], v[2], line));
            }
            Sec::Prop => {
                let (ids, used) = id_list(t, &all_members);
                if ids.is_empty() {
                    warn!(line, "member property without member list skipped");
                    continue;
                }
                let kind = t.get(used).map(|s| s.as_str()).unwrap_or("");
                if kw(kind, "PRISMATIC") || kind == "PRIS" {
                    let mut p = Prop::default();
                    let mut i = used + 1;
                    while i + 1 < t.len() {
                        let Some(v) = num(&t[i + 1]) else {
                            i += 1;
                            continue;
                        };
                        match t[i].as_str() {
                            "YD" => p.yd = Some(v * u.l),
                            "ZD" => p.zd = Some(v * u.l),
                            "AX" => p.ax = Some(v * u.l * u.l),
                            "IX" => p.ix = Some(v * u.l.powi(4)),
                            "IY" => p.iy = Some(v * u.l.powi(4)),
                            "IZ" => p.iz = Some(v * u.l.powi(4)),
                            "YB" | "ZB" | "AY" | "AZ" => {}
                            k => warn!(line, "property '{k}' ignored"),
                        }
                        i += 2;
                    }
                    for id in ids {
                        props.insert(id, p.clone());
                    }
                } else if kind == "TABLE" || kind == "TA" {
                    let mut i = used + 1;
                    if t.get(i).is_some_and(|x| matches!(x.as_str(), "ST" | "T" | "D" | "LD" | "SD" | "CT" | "UT" | "TC" | "BC")) {
                        i += 1;
                    }
                    let Some(first) = orig.get(i) else {
                        warn!(line, "TABLE without section name skipped");
                        continue;
                    };
                    let mut name = first.to_string();
                    if let Some(n) = t.get(i + 1).filter(|x| num(x).is_some()) {
                        name.push_str(n); // "IPE 200"
                    }
                    let p = Prop { table: Some(name), ..Default::default() };
                    for id in ids {
                        props.insert(id, p.clone());
                    }
                } else {
                    warn!(line, "section '{}' is not supported (tapered...): {} members left without section", orig.get(used).unwrap_or(&"?"), ids.len());
                    for id in ids {
                        props.remove(&id);
                    }
                }
            }
            Sec::Consts => {
                let key = t[0].as_str();
                let (ids, _) = |from: usize| -> (Vec<u32>, usize) {
                    let mut s = from;
                    if t.get(s).is_some_and(|x| kw(x, "MEMBER")) {
                        s += 1;
                    }
                    id_list(&t[s.min(t.len())..], &all_ids)
                }(match key {
                    "MATERIAL" => 2,
                    _ => 2,
                });
                match key {
                    "MATERIAL" => {
                        let Some(name) = t.get(1) else { continue };
                        for id in ids {
                            mprops.entry(id).or_default().material = Some(name.clone());
                        }
                    }
                    "E" | "POISSON" | "DENSITY" | "BETA" | "G" | "ALPHA" | "DAMP" | "CTE" => {
                        let Some(v) = t.get(1).and_then(|s| num(s)) else {
                            warn!(line, "'{}' needs a value", orig[0]);
                            continue;
                        };
                        if matches!(key, "ALPHA" | "DAMP" | "CTE") {
                            continue;
                        }
                        if key == "G" {
                            warn!(line, "G is taken from E and POISSON");
                            continue;
                        }
                        for id in ids {
                            let mp = mprops.entry(id).or_default();
                            match key {
                                "E" => mp.e = Some(v * u.f / (u.l * u.l)),
                                "POISSON" => mp.nu = Some(v),
                                "DENSITY" => mp.dens = Some(v * u.f / (u.l * u.l * u.l)),
                                _ => mp.beta = v,
                            }
                        }
                    }
                    _ => warn!(line, "constant '{}' ignored", orig[0]),
                }
            }
            Sec::Supports => {
                let (ids, used) = id_list(t, &all_nodes);
                if ids.is_empty() {
                    warn!(line, "support without joint list skipped");
                    continue;
                }
                let mut s = match t.get(used).map(|x| x.as_str()) {
                    Some("FIXED") => Support { rx: 1, ry: 1, rz: 1, rmx: 1, rmy: 1, rmz: 1 },
                    Some("PINNED") => Support { rx: 1, ry: 1, rz: 1, ..Default::default() },
                    other => {
                        warn!(line, "support type '{}' is not supported, skipped", other.unwrap_or("?"));
                        continue;
                    }
                };
                if t.get(used + 1).is_some_and(|x| x == "BUT") {
                    for d in &t[used + 2..] {
                        match d.as_str() {
                            "FX" => s.rx = 0,
                            "FY" => s.ry = 0,
                            "FZ" => s.rz = 0,
                            "MX" => s.rmx = 0,
                            "MY" => s.rmy = 0,
                            "MZ" => s.rmz = 0,
                            k if k.starts_with('K') => warn!(line, "spring '{k}' ignored"),
                            k => warn!(line, "'{k}' ignored in support"),
                        }
                    }
                }
                for id in ids {
                    supports.insert(id, s);
                }
            }
            Sec::Release => {
                let (ids, used) = id_list(t, &all_members);
                let mut bits = 0;
                let mut cur: Option<i32> = None;
                let (mut my, mut mz) = (false, false);
                for tok in &t[used..] {
                    match tok.as_str() {
                        "START" => cur = Some(1),
                        "END" => cur = Some(2),
                        "MY" | "MZ" => {
                            if tok == "MY" {
                                my = true;
                            } else {
                                mz = true;
                            }
                            bits |= cur.unwrap_or(3);
                        }
                        "MX" | "FX" | "FY" | "FZ" => warn!(line, "release '{tok}' ignored (only bending hinges are supported)"),
                        k => warn!(line, "'{k}' ignored in member release"),
                    }
                }
                if structure_type == 4 && (my != mz) && bits != 0 {
                    warn!(line, "a hinge in one bending plane only is imported as a hinge in both");
                }
                for id in ids {
                    *releases.entry(id).or_insert(0) |= bits;
                }
            }
            Sec::Truss => {
                let (ids, _) = id_list(t, &all_members);
                for id in ids {
                    releases.insert(id, 3);
                }
            }
            Sec::JointLoad => {
                let Some(c) = cases.last_mut() else {
                    warn!(line, "JOINT LOAD outside a load case ignored");
                    continue;
                };
                let (ids, used) = id_list(t, &all_nodes);
                let mut nl = NodeLoad::default();
                let mut i = used;
                while i + 1 < t.len() {
                    let Some(v) = num(&t[i + 1]) else {
                        warn!(line, "joint load '{}' has no value", t[i]);
                        i += 1;
                        continue;
                    };
                    match t[i].as_str() {
                        "FX" => nl.fx = v * u.f,
                        "FY" => nl.fy = v * u.f,
                        "FZ" => nl.fz = v * u.f,
                        "MX" => nl.mx = v * u.f * u.l,
                        "MY" => nl.my = v * u.f * u.l,
                        "MZ" => nl.mz = v * u.f * u.l,
                        k => warn!(line, "joint load '{k}' ignored"),
                    }
                    i += 2;
                }
                for id in ids {
                    c.jloads.push((id, nl));
                }
            }
            Sec::MemberLoad => {
                let Some(c) = cases.last_mut() else {
                    warn!(line, "MEMBER LOAD outside a load case ignored");
                    continue;
                };
                let (ids, used) = id_list(t, &all_members);
                let ty = t.get(used).map(|s| s.as_str()).unwrap_or("");
                let dir = t.get(used + 1).map(|s| s.as_str()).unwrap_or("");
                let v: Vec<f64> = t.iter().skip(used + 2).map_while(|s| num(s)).collect();
                let global = dir.starts_with('G');
                let axis = match dir.trim_start_matches('G') {
                    "X" => Some(0),
                    "Y" => Some(1),
                    "Z" => Some(2),
                    _ => None,
                };
                let Some(axis) = axis.filter(|_| !dir.starts_with('P')) else {
                    warn!(line, "member load direction '{dir}' is not supported (projected loads?), skipped");
                    continue;
                };
                let mut comp = [0.0; 3];
                let g = if global { 20 } else { 0 };
                if kw(ty, "UNIFORM") || ty == "UNI" {
                    let Some(&q) = v.first() else {
                        warn!(line, "UNI load without value");
                        continue;
                    };
                    comp[axis] = q * u.f / u.l;
                    let (d1, d2) = (v.get(1).map(|d| d * u.l), v.get(2).map(|d| d * u.l));
                    let kind = if d1.is_some() { 3 } else { 2 } + g;
                    c.mloads.push(MLoad { members: ids, kind, comp, d1, d2 });
                } else if kw(ty, "CONCENTRATED") || ty == "CON" {
                    let Some(&p) = v.first() else {
                        warn!(line, "CON load without value");
                        continue;
                    };
                    comp[axis] = p * u.f;
                    c.mloads.push(MLoad { members: ids, kind: 1 + g, comp, d1: v.get(1).map(|d| d * u.l), d2: None });
                } else {
                    warn!(line, "member load type '{ty}' is not supported, skipped");
                }
            }
            Sec::Comb => {
                let Some(c) = combos.last_mut() else { continue };
                let mut i = 0;
                while i + 1 < t.len() {
                    match (uint(&t[i]), num(&t[i + 1])) {
                        (Some(n), Some(f)) => c.terms.push((n, f)),
                        _ => {
                            warn!(line, "combination term '{} {}' not understood", t[i], t[i + 1]);
                        }
                    }
                    i += 2;
                }
            }
        }
    }

    if nodes.is_empty() || (members.is_empty() && elements.is_empty()) {
        return Err(StaadError::Empty);
    }
    if skipped_elements > 0 {
        warn!(0, "{skipped_elements} element statements skipped (only 3 and 4 node shells are imported; no solids)");
    }
    if !elements.is_empty() && structure_type != 4 {
        warn!(0, "plates need a space frame: set the structure type to space frame (type 4) before calculating");
    }

    // ------------------------------------------------------------ model
    let mut m = Model {
        structure_type,
        description,
        units: Units { length: "metr".into(), force: "knwt".into(), angle: "rads".into() },
        ..Model::default()
    };
    for (id, p) in &nodes {
        m.nodes.push(Node { handle: id.to_string(), x: p[0], y: p[1], z: p[2], support: supports.get(id).copied(), loads: Vec::new() });
    }
    for id in supports.keys() {
        if !nodes.iter().any(|n| n.0 == *id) {
            warn!(0, "support on unknown joint {id} ignored");
        }
    }

    // materials: one library entry per distinct (E, nu, density)
    struct Eff {
        e: f64,
        nu: f64,
        dens: f64,
        name: String,
    }
    let mut effs: Vec<Eff> = Vec::new();
    let mut member_eff: HashMap<u32, usize> = HashMap::new();
    let mut no_material = 0usize;
    let material_ids: Vec<u32> = members.iter().map(|m| m.0).chain(elements.iter().map(|e| e.0)).collect();
    for &id in &material_ids {
        let mp = mprops.get(&id).cloned().unwrap_or_default();
        let base = mp.material.as_ref().and_then(|n| defs.iter().rev().find(|d| &d.name == n).cloned().or_else(|| builtin_material(n)));
        if let (Some(n), None) = (&mp.material, &base) {
            warn!(0, "material '{n}' is not defined (member {id})");
        }
        let steel = builtin_material("STEEL").unwrap();
        if mp.material.is_none() && mp.e.is_none() {
            no_material += 1;
        }
        let e = mp.e.or(base.as_ref().and_then(|b| b.e)).unwrap_or_else(|| steel.e.unwrap());
        let nu = mp.nu.or(base.as_ref().and_then(|b| b.nu)).unwrap_or(0.3);
        let dens = mp.dens.or(base.as_ref().and_then(|b| b.dens)).unwrap_or_else(|| steel.dens.unwrap());
        let idx = match effs.iter().position(|x| rel_eq(x.e, e) && rel_eq(x.nu, nu) && rel_eq(x.dens, dens)) {
            Some(i) => i,
            None => {
                let pref = mp.material.clone().unwrap_or_else(|| "STAAD".into());
                let mut name = pref.clone();
                let mut k = 1;
                while effs.iter().any(|x| x.name == name) {
                    k += 1;
                    name = format!("{pref}_{k}");
                }
                effs.push(Eff { e, nu, dens, name });
                effs.len() - 1
            }
        };
        member_eff.insert(id, idx);
    }
    if no_material > 0 {
        warn!(0, "{no_material} members have no material (CONSTANTS): STEEL assumed");
    }
    // library names
    let mut lib_names: Vec<String> = Vec::new();
    for ef in &effs {
        let e_lib = ef.e / E_FACTOR;
        let d_lib = ef.dens / D_FACTOR;
        if let Some(found) = lib.materials.iter().find(|x| rel_eq(x.e, e_lib) && rel_eq(x.density, d_lib)) {
            lib_names.push(found.name.clone());
            continue;
        }
        let mut name = ef.name.replace(' ', "_");
        let mut k = 1;
        while lib.has_exact(&name) {
            k += 1;
            name = format!("{}_{k}", ef.name.replace(' ', "_"));
        }
        let handle = (lib.materials.iter().filter_map(|x| x.handle.parse::<u32>().ok()).max().unwrap_or(0) + 1).to_string();
        lib.materials.push(Material { handle, name: name.clone(), e: e_lib, g: e_lib / (2.0 * (1.0 + ef.nu)), yield_stress: 1.0, density: d_lib });
        warn!(0, "material {name} (E = {:.4e} kN/m², {:.2} kN/m³) was not in the library: added for this session. The .ce5 stores only the name", ef.e, ef.dens);
        lib_names.push(name);
    }

    // sections
    let mut section_cache: HashMap<(u32, bool), usize> = HashMap::new();
    let mut no_prop = 0usize;
    let mut bar_section: HashMap<u32, Option<usize>> = HashMap::new();
    for &(id, ..) in &members {
        let Some(p) = props.get(&id) else {
            no_prop += 1;
            bar_section.insert(id, None);
            continue;
        };
        let beta = mprops.get(&id).map_or(0.0, |x| x.beta);
        let rot = match ((beta % 360.0 + 360.0) % 360.0).round() as i32 {
            0 => false,
            90 | 270 => true,
            b => {
                warn!(0, "BETA {b} on member {id} is not supported (only 90 and 270)");
                false
            }
        };
        // identical property + rotation share the section; key by first member with it
        let key = props.iter().filter(|(_, q)| q.yd == p.yd && q.zd == p.zd && q.ax == p.ax && q.ix == p.ix && q.iy == p.iy && q.iz == p.iz && q.table == p.table).map(|(k, _)| *k).min().unwrap_or(id);
        let idx = *section_cache.entry((key, rot)).or_insert_with(|| build_section(&mut m, p, rot, &mut w));
        bar_section.insert(id, Some(idx));
    }
    if no_prop > 0 {
        warn!(0, "{no_prop} members have no usable section: they got the 'unitaria' section (A = I = 1), assign one");
    }

    // bars
    let node_pos: HashMap<u32, [f64; 3]> = nodes.iter().cloned().collect();
    let mut bar_of: HashMap<u32, usize> = HashMap::new();
    for &(id, a, b, line) in &members {
        let (Some(pa), Some(pb)) = (node_pos.get(&a), node_pos.get(&b)) else {
            warn!(line, "member {id} uses an unknown joint, skipped");
            continue;
        };
        if a == b || pa == pb {
            warn!(line, "member {id} has zero length, skipped");
            continue;
        }
        bar_of.insert(id, m.bars.len());
        m.bars.push(Bar {
            handle: format!("M{id}"),
            ni: a.to_string(),
            nf: b.to_string(),
            material: lib_names[member_eff[&id]].clone(),
            section: Some(bar_section.get(&id).copied().flatten().unwrap_or(0)),
            releases: releases.get(&id).copied().unwrap_or(0),
            group: "0".into(),
            ..Default::default()
        });
    }
    // plates (shell elements)
    let mut plate_of: HashMap<u32, usize> = HashMap::new();
    for (id, ns, line) in &elements {
        let hs: Vec<String> = ns.iter().map(|n| n.to_string()).collect();
        let distinct = ns.iter().collect::<std::collections::HashSet<_>>().len() == ns.len();
        if !distinct || ns.iter().any(|n| !node_pos.contains_key(n)) {
            warn!(*line, "element {id} uses unknown or repeated joints, skipped");
            continue;
        }
        let Some(&th) = thickness.get(id) else {
            warn!(*line, "element {id} has no THICKNESS (ELEMENT PROPERTY), skipped");
            continue;
        };
        plate_of.insert(*id, m.plates.len());
        let last = hs[hs.len() - 1].clone();
        m.plates.push(Plate {
            handle: format!("P{id}"),
            nodes: [hs[0].clone(), hs[1].clone(), hs[2].clone(), hs.get(3).cloned().unwrap_or(last)],
            thickness: th,
            material: lib_names[member_eff[id]].clone(),
            slab: String::new(),
            loads: Vec::new(),
        });
    }
    for id in releases.keys().chain(props.keys()) {
        if !members.iter().any(|x| x.0 == *id) {
            warn!(0, "member {id} is referenced but not defined");
            break;
        }
    }

    // load cases -> states
    if cases.len() > NUM_STATES {
        warn!(0, "{} load cases found, estru3D has {NUM_STATES} states: the last {} are dropped", cases.len(), cases.len() - NUM_STATES);
    }
    let mut state_of: HashMap<u32, i32> = HashMap::new();
    for (i, c) in cases.iter().enumerate().take(NUM_STATES) {
        let state = i as i32 + 1;
        state_of.insert(c.number, state);
        m.state_names[i] = if c.title.is_empty() { format!("Load {}", c.number) } else { c.title.clone() };
        for (id, nl) in &c.jloads {
            match m.nodes.iter_mut().find(|n| n.handle == id.to_string()) {
                Some(n) => n.loads.push(NodeLoad { state, ..*nl }),
                None => warn!(0, "load {}: joint {id} not found", c.number),
            }
        }
        if c.has_selfw {
            for bi in 0..m.bars.len() {
                let Some(sec) = m.section(m.bars[bi].section) else { continue };
                let id: u32 = m.bars[bi].handle[1..].parse().unwrap_or(0);
                let dens = effs[member_eff[&id]].dens;
                let q = sec.area * dens;
                m.bars[bi].loads.push(BarLoad { kind: 22, px: c.selfw[0] * q, py: c.selfw[1] * q, pz: c.selfw[2] * q, state, ..Default::default() });
            }
        }
        if c.has_selfw {
            // plates: thickness x density, per area
            for (id, &pi) in &plate_of {
                let q = m.plates[pi].thickness * effs[member_eff[id]].dens;
                m.plates[pi].loads.push(PlateLoad { qx: c.selfw[0] * q, qy: c.selfw[1] * q, qz: c.selfw[2] * q, state });
            }
        }
        for (ids, comp) in &c.ploads {
            for id in ids {
                match plate_of.get(id) {
                    Some(&pi) => m.plates[pi].loads.push(PlateLoad { qx: comp[0], qy: comp[1], qz: comp[2], state }),
                    None => warn!(0, "load {}: element {id} not found", c.number),
                }
            }
        }
        for ml in &c.mloads {
            for id in &ml.members {
                let Some(&bi) = bar_of.get(id) else {
                    warn!(0, "load {}: member {id} not found", c.number);
                    continue;
                };
                let len = m.bar_length(&m.bars[bi]).unwrap_or(0.0);
                let mut bl = BarLoad { kind: ml.kind, px: ml.comp[0], py: ml.comp[1], pz: ml.comp[2], state, ..Default::default() };
                match ml.kind % 20 {
                    1 => bl.a = ml.d1.unwrap_or(len / 2.0),
                    3 => {
                        let d1 = ml.d1.unwrap_or(0.0);
                        let d2 = ml.d2.unwrap_or(len);
                        bl.a = d1;
                        bl.b = d2 - d1;
                        if bl.b <= 0.0 {
                            warn!(0, "load {}: member {id} partial load has no length, skipped", c.number);
                            continue;
                        }
                    }
                    _ => {}
                }
                m.bars[bi].loads.push(bl);
            }
        }
    }

    // combinations -> rows of the state matrix
    if combos.len() > NUM_STATES {
        warn!(0, "{} combinations found, estru3D has {NUM_STATES}: the last {} are dropped", combos.len(), combos.len() - NUM_STATES);
    }
    for (row, c) in combos.iter().enumerate().take(NUM_STATES) {
        for &(n, f) in &c.terms {
            match state_of.get(&n) {
                Some(&s) => m.combinations[row][s as usize - 1] += f,
                None => warn!(0, "combination {}: load {n} is not an imported case", row + 1),
            }
        }
    }

    let (wl, wf) = work_factors(&opts.work);
    to_work_units(&mut m, wl, wf);
    m.units = opts.work.clone();
    m.refresh_totals();
    Ok(Loaded { model: m, warnings: w })
}

/// Converts a model built in m and kN to units of `wl` metres and `wf` kN.
fn to_work_units(m: &mut Model, wl: f64, wf: f64) {
    if wl == 1.0 && wf == 1.0 {
        return;
    }
    to_work_units_raw(m, wl, wf);
    // 12 significant digits: 0.1 m in cm is 10, not 10.000000000000002
    let clean = |v: &mut f64| *v = format!("{:.11e}", *v).parse().unwrap_or(*v);
    for n in &mut m.nodes {
        for v in [&mut n.x, &mut n.y, &mut n.z] {
            clean(v);
        }
    }
    for s in m.sections.iter_mut().skip(1) {
        for v in [&mut s.area, &mut s.ip, &mut s.iy, &mut s.iz, &mut s.wp, &mut s.wy, &mut s.wz, &mut s.a, &mut s.b] {
            clean(v);
        }
    }
    for b in &mut m.bars {
        for c in &mut b.loads {
            for v in [&mut c.px, &mut c.py, &mut c.pz, &mut c.a, &mut c.b] {
                clean(v);
            }
        }
    }
    for p in &mut m.plates {
        clean(&mut p.thickness);
        for c in &mut p.loads {
            for v in [&mut c.qx, &mut c.qy, &mut c.qz] {
                clean(v);
            }
        }
    }
}

fn to_work_units_raw(m: &mut Model, wl: f64, wf: f64) {
    for n in &mut m.nodes {
        n.x /= wl;
        n.y /= wl;
        n.z /= wl;
        for c in &mut n.loads {
            for v in [&mut c.fx, &mut c.fy, &mut c.fz] {
                *v /= wf;
            }
            for v in [&mut c.mx, &mut c.my, &mut c.mz] {
                *v /= wf * wl;
            }
        }
    }
    for b in &mut m.bars {
        for c in &mut b.loads {
            let per_len = c.kind % 20 != 1; // uniform / partial: force per length
            let k = if per_len { wl / wf } else { 1.0 / wf };
            c.px *= k;
            c.py *= k;
            c.pz *= k;
            c.a /= wl;
            c.b /= wl;
        }
    }
    for p in &mut m.plates {
        p.thickness /= wl;
        for c in &mut p.loads {
            // force per area
            for v in [&mut c.qx, &mut c.qy, &mut c.qz] {
                *v *= wl * wl / wf;
            }
        }
    }
    // section 0 is the dimensionless "unitaria"
    for s in m.sections.iter_mut().skip(1) {
        s.area /= wl * wl;
        for v in [&mut s.ip, &mut s.iy, &mut s.iz] {
            *v /= wl.powi(4);
        }
        for v in [&mut s.wp, &mut s.wy, &mut s.wz] {
            *v /= wl.powi(3);
        }
        s.a /= wl;
        s.b /= wl;
    }
}

/// Section of a `PRIS` property; `rot` swaps the local axes (BETA 90/270).
fn build_section(m: &mut Model, p: &Prop, rot: bool, w: &mut Vec<Warning>) -> usize {
    if let Some(name) = &p.table {
        let (prof, exact) = match find_profile(name) {
            Some(x) => x,
            None => {
                w.push(Warning { line: 0, message: format!("section TABLE {name} is unknown and its size cannot be guessed: 'unitaria' used, assign one") });
                return 0;
            }
        };
        if !exact {
            w.push(Warning { line: 0, message: format!("section {name} is not in the tables: replaced by the nearest, {} (A = {} cm², h = {} cm). Check it", prof.name, prof.area, prof.h) });
        }
        let c = |x: f64, k: i32| x * 10f64.powi(-2 * k); // cm^k -> m^k
        let (iy, iz) = if rot { (prof.iz, prof.iy) } else { (prof.iy, prof.iz) };
        let (wy, wz) = if rot { (prof.wz, prof.wy) } else { (prof.wy, prof.wz) };
        return intern(
            m,
            Section {
                name: prof.name.clone(),
                kind: "Perfil".into(),
                area: c(prof.area, 2),
                ip: c(prof.it, 4),
                iy: c(iy, 4),
                iz: c(iz, 4),
                wp: 0.0,
                wy: c(wy, 3),
                wz: c(wz, 3),
                a: c(prof.b, 1),
                b: c(prof.h, 1),
                ..Default::default()
            },
        );
    }
    let explicit = p.ax.is_some() || p.ix.is_some() || p.iy.is_some() || p.iz.is_some();
    match (p.yd, p.zd, explicit) {
        (Some(yd), Some(zd), false) => {
            // YD = depth (local y), ZD = width (local z); `rect_section(a = width, b = depth)`
            if rot {
                m.rect_section(yd, zd)
            } else {
                m.rect_section(zd, yd)
            }
        }
        (Some(d), None, false) => {
            let i = std::f64::consts::PI * d.powi(4) / 64.0;
            intern(
                m,
                Section {
                    name: format!("C{d:.3}"),
                    kind: "General".into(),
                    area: std::f64::consts::PI * d * d / 4.0,
                    ip: 2.0 * i,
                    iy: i,
                    iz: i,
                    wp: 2.0 * i / (d / 2.0),
                    wy: i / (d / 2.0),
                    wz: i / (d / 2.0),
                    a: d,
                    b: d,
                    ..Default::default()
                },
            )
        }
        _ => {
            // explicit properties (over a rectangle when YD and ZD are also given)
            let (yd, zd) = (p.yd.unwrap_or(0.0), p.zd.unwrap_or(0.0));
            let area = p.ax.unwrap_or(yd * zd);
            let iz = p.iz.unwrap_or(zd * yd.powi(3) / 12.0);
            let iy = p.iy.unwrap_or(yd * zd.powi(3) / 12.0);
            let ip = p.ix.unwrap_or(iy + iz);
            let (iy, iz) = if rot { (iz, iy) } else { (iy, iz) };
            let wz = if yd > 0.0 { iz / (yd / 2.0) } else { 0.0 };
            let wy = if zd > 0.0 { iy / (zd / 2.0) } else { 0.0 };
            intern(
                m,
                Section {
                    name: format!("P{area:.4e}"),
                    kind: "General".into(),
                    area,
                    ip,
                    iy,
                    iz,
                    wp: 0.0,
                    wy,
                    wz,
                    a: if rot { yd } else { zd },
                    b: if rot { zd } else { yd },
                    ..Default::default()
                },
            )
        }
    }
}

/// A row of the profile tables (`~/estru3d/Librerias`): lengths in cm.
struct Profile {
    name: String,
    h: f64,
    b: f64,
    area: f64,
    it: f64,
    iy: f64,
    iz: f64,
    wy: f64,
    wz: f64,
}

fn profiles() -> &'static Vec<Profile> {
    static P: std::sync::OnceLock<Vec<Profile>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let files = [
            include_str!("../../../data/perfiles/ipe.estru3d-lib"),
            include_str!("../../../data/perfiles/hea.estru3d-lib"),
            include_str!("../../../data/perfiles/heb.estru3d-lib"),
            include_str!("../../../data/perfiles/hem.estru3d-lib"),
            include_str!("../../../data/perfiles/ipn.estru3d-lib"),
            include_str!("../../../data/perfiles/upn.estru3d-lib"),
        ];
        let mut out = Vec::new();
        for f in files {
            for line in f.lines().skip(1) {
                let c: Vec<&str> = line.trim_end().split('\t').collect();
                if c.len() < 11 || c[0].trim().is_empty() {
                    continue;
                }
                let n = |i: usize| c[i].trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);
                // Nombre h b e A It Iy Iz Wt Wy Wz
                out.push(Profile { name: c[0].trim().to_string(), h: n(1), b: n(2), area: n(4), it: n(5), iy: n(6), iz: n(7), wy: n(9), wz: n(10) });
            }
        }
        out
    })
}

fn profile_key(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase()
}

/// A profile by name (exact), or the nearest to what the name says when it
/// is an AISC `W14X30` style name (depth in inches, weight in lb/ft).
fn find_profile(name: &str) -> Option<(&'static Profile, bool)> {
    let key = profile_key(name);
    if let Some(p) = profiles().iter().find(|p| profile_key(&p.name) == key) {
        return Some((p, true));
    }
    // W/S/M/HP <depth>X<weight>
    let k = key.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let (d, wt) = k.split_once('X')?;
    let (d, wt): (f64, f64) = (d.parse().ok()?, wt.split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()?);
    let (h, a) = (d * 2.54, wt * 1.4882 / 0.785);
    profiles()
        .iter()
        .min_by(|x, y| {
            let s = |p: &Profile| (p.area / a).ln().abs() + (p.h / h).ln().abs();
            s(x).total_cmp(&s(y))
        })
        .map(|p| (p, false))
}

/// Adds a section unless an identical one exists.
fn intern(m: &mut Model, s: Section) -> usize {
    let same = |x: &Section| x.kind == s.kind && rel_eq(x.area, s.area) && rel_eq(x.iy, s.iy) && rel_eq(x.iz, s.iz) && rel_eq(x.ip, s.ip);
    match m.sections.iter().position(same) {
        Some(i) => i,
        None => {
            let n = m.sections.len();
            let mut s = s;
            s.name = format!("{}-{n}", s.name);
            m.add_section(s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "STAAD SPACE\nSTART JOB INFORMATION\nJOB NAME Portico\nEND JOB INFORMATION\nUNIT METER KN\nJOINT COORDINATES\n1 0 0 0; 2 0 3 0; 3 5 3 0; 4 5 0 0;\nMEMBER INCIDENCES\n1 1 2; 2 2 3; 3 3 4;\nDEFINE MATERIAL START\nISOTROPIC HORMIGON\nE 2.35e7\nPOISSON 0.2\nDENSITY 25\nEND DEFINE MATERIAL\nMEMBER PROPERTY\n1 3 PRIS YD 0.3 ZD 0.3\n2 PRIS YD 0.5 ZD 0.25\nCONSTANTS\nMATERIAL HORMIGON ALL\nSUPPORTS\n1 4 FIXED\nLOAD 1 LOADTYPE Dead TITLE PP\nSELFWEIGHT Y -1\nMEMBER LOAD\n2 UNI GY -10\n2 CON GY -20 1.5\nJOINT LOAD\n2 FX 5\nLOAD 2 LOADTYPE Live TITLE USO\nMEMBER LOAD\n2 UNI GY -4 1 3\nLOAD COMB 3 ULS\n1 1.35 2 1.5\nPERFORM ANALYSIS\nFINISH\n";

    #[test]
    fn imports_a_frame() {
        let mut lib = MaterialLibrary::builtin();
        let l = read(SAMPLE, &mut lib).unwrap();
        let m = &l.model;
        assert_eq!(m.nodes.len(), 4);
        assert_eq!(m.bars.len(), 3);
        assert_eq!(m.structure_type, 4);
        assert_eq!(m.description, "Portico");
        assert_eq!(m.count_supports(), 2);
        // 2 rectangular sections after "unitaria"
        assert_eq!(m.sections.len(), 3);
        let beam = m.section(m.bars[1].section).unwrap();
        assert!((beam.area - 0.125).abs() < 1e-12);
        assert!((beam.iz - 0.25 * 0.5f64.powi(3) / 12.0).abs() < 1e-12);
        // material added to the library, E converted
        let mat = lib.resolve(&m.bars[0].material);
        assert_eq!(mat.name, "HORMIGON");
        assert!((mat.e * E_FACTOR - 2.35e7).abs() < 1.0);
        // loads: self weight + uniform + point on state 1; partial on state 2
        let b2 = &m.bars[1];
        let q = beam.area * 25.0;
        assert!(b2.loads.iter().any(|x| x.state == 1 && x.kind == 22 && (x.py + q).abs() < 1e-9));
        assert!(b2.loads.iter().any(|x| x.state == 1 && x.kind == 22 && x.py == -10.0));
        assert!(b2.loads.iter().any(|x| x.state == 1 && x.kind == 21 && x.py == -20.0 && x.a == 1.5));
        assert!(b2.loads.iter().any(|x| x.state == 2 && x.kind == 23 && x.a == 1.0 && (x.b - 2.0).abs() < 1e-12));
        assert_eq!(m.nodes[1].loads[0].fx, 5.0);
        assert_eq!(m.state_names[0], "PP");
        assert_eq!(m.combinations[0][0], 1.35);
        assert_eq!(m.combinations[0][1], 1.5);
    }

    #[test]
    fn units_are_converted() {
        let src = "STAAD SPACE\nUNIT CM KG\nJOINT COORDINATES\n1 0 0 0; 2 300 0 0;\nMEMBER INCIDENCES\n1 1 2;\nMEMBER PROPERTY\n1 PRIS YD 30 ZD 20\nCONSTANTS\nE 250000 ALL\nDENSITY 0.0024 ALL\nPOISSON 0.2 ALL\nLOAD 1\nMEMBER LOAD\n1 UNI GY -10\n";
        let mut lib = MaterialLibrary::builtin();
        let m = read(src, &mut lib).unwrap().model;
        assert!((m.nodes[1].x - 3.0).abs() < 1e-12);
        let s = m.section(m.bars[0].section).unwrap();
        assert!((s.area - 0.06).abs() < 1e-12);
        // -10 kg/cm = -10 * 0.00980665 kN / 0.01 m
        assert!((m.bars[0].loads[0].py + 9.80665).abs() < 1e-9);
    }

    #[test]
    fn tables() {
        let src = "STAAD SPACE\nJOINT COORDINATES\n1 0 0 0; 2 4 0 0;\nMEMBER INCIDENCES\n1 1 2;\nMEMBER PROPERTY EUROPEAN\n1 TABLE ST IPE200\n";
        let mut lib = MaterialLibrary::builtin();
        let l = read(src, &mut lib).unwrap();
        let s = l.model.section(l.model.bars[0].section).unwrap();
        assert_eq!(s.name, "IPE 200-1");
        assert!((s.iz - 1940e-8).abs() < 1e-9, "{}", s.iz);
        let (p, exact) = find_profile("W14X30").unwrap();
        assert!(!exact);
        assert!(p.h > 25.0 && p.h < 50.0, "{}", p.name);
    }

    #[test]
    fn work_units_and_file_units() {
        let src = "STAAD SPACE\nUNIT METER KN\nJOINT COORDINATES\n1 0 0 0; 2 4 0 0;\nMEMBER INCIDENCES\n1 1 2;\nMEMBER PROPERTY\n1 PRIS YD 0.3 ZD 0.2\nCONSTANTS\nE 2e7 ALL\nDENSITY 25 ALL\nPOISSON 0.2 ALL\nLOAD 1\nMEMBER LOAD\n1 UNI GY -10\n1 CON GY -5 1\n";
        let mut lib = MaterialLibrary::builtin();
        let opts = ImportOptions { work: Units { length: "cent".into(), force: "tons".into(), angle: "rads".into() }, ..Default::default() };
        let m = read_with(src, &mut lib, &opts).unwrap().model;
        assert!((m.nodes[1].x - 400.0).abs() < 1e-9);
        let s = m.section(m.bars[0].section).unwrap();
        assert!((s.area - 600.0).abs() < 1e-9); // 0.06 m2 = 600 cm2
        // -10 kN/m = -10/9.80665 t / 100 cm
        assert!((m.bars[0].loads[0].py + 10.0 / 9.80665 / 100.0).abs() < 1e-12);
        assert!((m.bars[0].loads[1].py + 5.0 / 9.80665).abs() < 1e-12);
        assert!((m.bars[0].loads[1].a - 100.0).abs() < 1e-9);
        assert_eq!(m.units.length, "cent");
        // the user says the numbers are centimetres, not metres: the first UNIT is replaced
        let o2 = ImportOptions { file_units: Some(("CM".into(), "KN".into())), ..Default::default() };
        let m2 = read_with(src, &mut lib, &o2).unwrap().model;
        assert!((m2.nodes[1].x - 0.04).abs() < 1e-12);
        assert_eq!(detect_units(src), DeclaredUnits { length: Some("METER".into()), force: Some("KN".into()) });
    }

    #[test]
    fn shells_become_plates() {
        let text = "STAAD SPACE\nUNIT METER KN\nJOINT COORDINATES\n1 0 0 0; 2 2 0 0; 3 2 0 2; 4 0 0 2; 5 4 0 0\n\
            ELEMENT INCIDENCES SHELL\n1 1 2 3 4\n2 2 5 3\n\
            ELEMENT PROPERTY\n1 2 THICKNESS 0.2\n\
            DEFINE MATERIAL START\nISOTROPIC CONC\nE 2.5E7\nPOISSON 0.2\nDENSITY 25\nEND DEFINE MATERIAL\n\
            CONSTANTS\nMATERIAL CONC ALL\nSUPPORTS\n1 2 3 4 5 FIXED\n\
            LOAD 1 DL\nSELFWEIGHT Y -1\nELEMENT LOAD\n1 PR GY -3\nPERFORM ANALYSIS\nFINISH\n";
        let mut lib = MaterialLibrary::builtin();
        let l = read(text, &mut lib).unwrap();
        let m = &l.model;
        assert_eq!(m.plates.len(), 2, "{:?}", l.warnings);
        assert_eq!(m.plates[0].nodes, ["1", "2", "3", "4"]);
        assert_eq!(m.plates[1].nodes[3], m.plates[1].nodes[2]);
        assert!((m.plates[0].thickness - 0.2).abs() < 1e-12);
        // self weight 0.2 m x 25 kN/m3 = 5 kN/m2 down, plus the pressure of -3 on plate 1
        let qy: f64 = m.plates[0].loads.iter().map(|c| c.qy).sum();
        assert!((qy + 8.0).abs() < 1e-9, "{qy}");
        assert_eq!(m.plates[1].loads.len(), 1);
    }

    #[test]
    fn rejects_other_files() {
        let mut lib = MaterialLibrary::builtin();
        assert!(matches!(read("Estructural-6.0\n", &mut lib), Err(StaadError::NotStaad(_))));
    }

    #[test]
    fn real_sample_if_present() {
        let p = Path::new("/home/martin/Descargas/tincho/estructura.std");
        if !p.exists() {
            return;
        }
        let mut lib = MaterialLibrary::builtin();
        let l = read_file(p, &mut lib).unwrap();
        assert_eq!(l.model.nodes.len(), 40);
        assert_eq!(l.model.bars.len(), 64);
        assert_eq!(l.model.count_supports(), 12);
        assert!(l.model.bars.iter().all(|b| b.section != Some(0)));
    }
}
