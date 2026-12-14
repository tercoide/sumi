//! `.ce5` / `.estru3d` file format: port of `e3d.cargar5`, `e3d.cargar6` and
//! `e3d.grabar`.
//!
//! The goal is *identical interpretation* to the Gambas program, so results of
//! both programs can be compared. Gambas behaviours reproduced on purpose:
//!
//! * Every line is `Trim`med (chars <= ' ' at both ends), then split on TAB.
//!   Each field is trimmed and every ',' is replaced by '.' (`Utils.GetParam`),
//!   also in text fields. A missing field reads as "0".
//! * Collections keyed by handle: adding an existing handle replaces the
//!   element in place (gb Collection semantics).
//! * Material lookup: name, then handle, then first material (v6 slabs: name,
//!   then first).
//! * The model starts as a fresh Gambas `Model`: it already holds the section
//!   "unitaria" (see [`Model::default`]); file shapes are appended after it.
//! * Section lookup (`GetSeccionByName`): by name among sections read *so far*,
//!   otherwise the first section, i.e. "unitaria". In v5 files the name lookup
//!   only happens if the text is also an existing collection key ("unitaria",
//!   "1", "2", ...).
//!
//! Differences from Gambas (reported as warnings so the comparison can account
//! for them):
//! * Gambas chooses the loader by file *extension* (`.ce5` -> cargar5), not by
//!   the magic line. We dispatch on the magic line.
//! * cargar5 raises a runtime error on `nLoad`, `Beam`, `Slab` and `Wall`
//!   lines; we load them the sensible way and warn.
//! * Numeric fields that Gambas could not convert (runtime error) read as 0.
//! * Fixed mode: shapes that share a name but differ in values are told apart (`name (2)`), so that a
//!   bar, which names its section, keeps its own when the file is written (see `disambiguate_section_names`).

use crate::materials::MaterialLibrary;
use crate::model::*;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

pub const MAGIC5: &str = "Estructural-5.0";
pub const MAGIC6: &str = "Estructural-6.0";

/// A non-fatal problem found while reading.
#[derive(Debug, Clone, PartialEq)]
pub struct Warning {
    /// 1-based line number in the file.
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for Warning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

#[derive(Debug)]
pub enum Ce5Error {
    Io(std::io::Error),
    /// First line is not a known magic string (Gambas: "Archivo no válido").
    BadMagic(String),
}

impl std::fmt::Display for Ce5Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ce5Error::Io(e) => write!(f, "{e}"),
            Ce5Error::BadMagic(m) => write!(f, "not an estru3D file (magic '{m}')"),
        }
    }
}

impl std::error::Error for Ce5Error {}

impl From<std::io::Error> for Ce5Error {
    fn from(e: std::io::Error) -> Self {
        Ce5Error::Io(e)
    }
}

#[derive(Debug)]
pub struct Loaded {
    pub model: Model,
    pub warnings: Vec<Warning>,
}

/// Gambas `Trim$`: strips characters with code <= 32 at both ends.
fn gtrim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// Number parsing used for every numeric field. Accepts what `CFloat` accepts
/// after `GetParam` (decimal point, optional exponent). Empty -> 0.
pub fn parse_float(s: &str) -> f64 {
    try_float(s).unwrap_or(0.0)
}

fn try_float(s: &str) -> Option<f64> {
    let s = gtrim(s).replace(',', ".");
    if s.is_empty() {
        return None;
    }
    s.parse::<f64>().ok()
}

/// One tab-separated line, read with `GetParam` semantics.
struct Fields<'a> {
    parts: Vec<&'a str>,
    line: usize,
}

impl<'a> Fields<'a> {
    fn new(entry: &'a str, line: usize) -> Self {
        Fields { parts: entry.split('\t').collect(), line }
    }

    /// 1-based, like `GetParam(entry, pos)`.
    fn text(&self, pos: usize) -> String {
        match self.parts.get(pos - 1) {
            None => "0".to_string(),
            Some(p) => gtrim(p).replace(',', "."),
        }
    }

    fn float(&self, pos: usize, w: &mut Vec<Warning>) -> f64 {
        let t = self.text(pos);
        try_float(&t).unwrap_or_else(|| {
            w.push(Warning { line: self.line, message: format!("field {pos}: '{t}' is not a number (Gambas: error), using 0") });
            0.0
        })
    }

    /// `CInt`: integer text, or a float truncated toward zero.
    fn int(&self, pos: usize, w: &mut Vec<Warning>) -> i32 {
        let t = self.text(pos);
        if let Ok(i) = t.parse::<i32>() {
            return i;
        }
        self.float(pos, w).trunc() as i32
    }
}

/// Insert-or-replace keyed by handle, like gb `Collection.Add`.
fn upsert<T>(list: &mut Vec<T>, index: &mut HashMap<String, usize>, key: String, item: T) {
    match index.get(&key) {
        Some(&i) => list[i] = item,
        None => {
            index.insert(key, list.len());
            list.push(item);
        }
    }
}

/// How to interpret the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReadMode {
    /// Intended behaviour (default). Differences from Gambas:
    /// * bar sections are resolved after the whole file is read: by name,
    ///   then by collection key ("1", "2", ... as v5 files use), then the
    ///   first section. Gambas only looks at shapes read *so far*, so every
    ///   v5 bar gets "unitaria" (A = I = 1);
    /// * old v6 files whose `lShapes` header has a "handle" column are read
    ///   with that column skipped.
    #[default]
    Fixed,
    /// Reproduce `cargar5`/`cargar6` exactly (for checking the port).
    GambasCompat,
}

pub fn read_file(path: &Path, lib: &MaterialLibrary) -> Result<Loaded, Ce5Error> {
    read_file_with(path, lib, ReadMode::Fixed)
}

pub fn read_file_with(path: &Path, lib: &MaterialLibrary, mode: ReadMode) -> Result<Loaded, Ce5Error> {
    let bytes = std::fs::read(path)?;
    // Old files may be Latin-1; map bytes 1:1 when not valid UTF-8.
    let text = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    };
    read_with(&text, lib, mode)
}

pub fn read(text: &str, lib: &MaterialLibrary) -> Result<Loaded, Ce5Error> {
    read_with(text, lib, ReadMode::Fixed)
}

pub fn read_with(text: &str, lib: &MaterialLibrary, mode: ReadMode) -> Result<Loaded, Ce5Error> {
    let compat = mode == ReadMode::GambasCompat;
    // fixed mode: bar handle -> section text, resolved after reading
    let mut bar_sections: HashMap<String, String> = HashMap::new();
    // fixed mode: old v6 shapes carry a leading handle column
    let mut shape_shift = 0usize;
    let mut lines = text.split('\n');
    let magic = gtrim(lines.next().unwrap_or("")).to_string();
    let version = match magic.as_str() {
        MAGIC5 => FormatVersion::V5,
        MAGIC6 => FormatVersion::V6,
        _ => return Err(Ce5Error::BadMagic(magic)),
    };
    let v5 = version == FormatVersion::V5;

    let mut m = Model { version, ..Model::default() };
    let mut w: Vec<Warning> = Vec::new();

    let mut node_ix: HashMap<String, usize> = HashMap::new();
    let mut bar_ix: HashMap<String, usize> = HashMap::new();
    let mut slab_ix: HashMap<String, usize> = HashMap::new();
    // older files have no Sector column in lSlabs
    let mut slab_sector_col = true;
    let mut wall_ix: HashMap<String, usize> = HashMap::new();
    let mut beam_ix: HashMap<String, usize> = HashMap::new();
    let mut col_ix: HashMap<String, usize> = HashMap::new();

    for (i, raw) in lines.enumerate() {
        let ln = i + 2;
        let entry = gtrim(raw);
        if entry.is_empty() {
            continue;
        }
        let f = Fields::new(entry, ln);
        let key = f.text(1).to_lowercase();
        let warn = |w: &mut Vec<Warning>, msg: String| w.push(Warning { line: ln, message: msg });

        match key.as_str() {
            "nodes" | "bars" | "shapes" | "restrs" | "slabs" => {}
            "lslabs" => slab_sector_col = entry.to_lowercase().contains("sector"),
            "desc" => m.description = f.text(2),
            "groups" => m.total_groups = f.int(2, &mut w),
            "sectors" => m.total_sectors = f.int(2, &mut w),
            "nloads" => m.total_node_loads = f.int(2, &mut w),
            "bloads" => m.total_bar_loads = f.int(2, &mut w),
            "ploads" => m.total_plate_loads = f.int(2, &mut w),
            "tloadrep" => m.train.distributed = f.float(2, &mut w),
            "tstep" => m.train.step = f.float(2, &mut w),
            "type" => m.structure_type = f.int(2, &mut w),
            "units" => {
                m.units = Units { length: f.text(2), force: f.text(3), angle: f.text(4) };
            }
            k if k.starts_with("nstate") || k.starts_with("mstate") => {
                // Val(Mid$(key, 7))
                let a: usize = k[6..].parse().unwrap_or(0);
                if !(1..=NUM_STATES).contains(&a) {
                    warn(&mut w, format!("state index {a} out of range (Gambas: error), ignored"));
                    continue;
                }
                if k.starts_with('n') {
                    m.state_names[a - 1] = f.text(2);
                } else {
                    for b in 1..=NUM_STATES {
                        m.combinations[a - 1][b - 1] = f.float(b + 1, &mut w);
                    }
                }
            }
            "node" => {
                // v5: no handle, numbered by order (Count + 1)
                let (handle, o) = if v5 { ((m.nodes.len() + 1).to_string(), 1) } else { (f.text(2), 2) };
                let node = Node {
                    handle: handle.clone(),
                    x: f.float(o + 1, &mut w),
                    y: f.float(o + 2, &mut w),
                    z: f.float(o + 3, &mut w),
                    support: None,
                    loads: Vec::new(),
                };
                if node_ix.contains_key(&handle) {
                    warn(&mut w, format!("duplicated node handle '{handle}', replaces the previous one"));
                }
                upsert(&mut m.nodes, &mut node_ix, handle, node);
            }
            "bar" => {
                let (handle, o) = if v5 { ((m.bars.len() + 1).to_string(), 1) } else { (f.text(2), 2) };
                let mat_text = f.text(o + 3);
                let mat = lib.resolve(&mat_text);
                // by handle ("3" in v5 files) is normal; warn only on the fallback
                if mat.name != mat_text && mat.handle != mat_text {
                    warn(&mut w, format!("bar {handle}: material '{mat_text}' not found, using '{}'", mat.name));
                }
                let sec_text = f.text(o + 4);
                let section = if !compat {
                    bar_sections.insert(handle.clone(), sec_text.clone());
                    None
                } else if v5 {
                    // If e3d.model.secciones.Exist(text) Then GetSeccionByName(text)
                    // keys: "unitaria", then CStr(Count) at insertion: "1", "2", ...
                    let is_key = m.sections.iter().any(|s| s.handle == sec_text);
                    if is_key { m.sections.iter().position(|s| s.name == sec_text).or(Some(0)) } else { None }
                } else {
                    m.sections.iter().position(|s| s.name == sec_text).or(if m.sections.is_empty() { None } else { Some(0) })
                };
                let group = if v5 { f.int(o + 6, &mut w).to_string() } else { f.text(o + 6) };
                let bar = Bar {
                    handle: handle.clone(),
                    ni: f.text(o + 1),
                    nf: f.text(o + 2),
                    material: mat.name.clone(),
                    section,
                    releases: f.int(o + 5, &mut w),
                    group,
                    sector: f.int(o + 7, &mut w),
                    kind: f.int(o + 8, &mut w),
                    inverted: f.int(o + 9, &mut w) != 0,
                    axis: f.int(o + 10, &mut w),
                    pos_x: f.int(o + 11, &mut w),
                    pos_z: f.int(o + 12, &mut w),
                    loads: Vec::new(),
                };
                if compat && (section.is_none() || m.sections.get(section.unwrap_or(0)).map(|s| s.name != sec_text).unwrap_or(true)) {
                    // Resolved later (first section) or by fallback; record it.
                    warn(&mut w, format!("bar {handle}: section '{sec_text}' not matched by name, Gambas uses the first section (\"{}\")", m.sections.first().map(|s| s.name.as_str()).unwrap_or("")));
                }
                if bar_ix.contains_key(&handle) {
                    warn(&mut w, format!("duplicated bar handle '{handle}', replaces the previous one"));
                }
                upsert(&mut m.bars, &mut bar_ix, handle, bar);
            }
            "restr" => {
                let h = f.text(2);
                match node_ix.get(&h) {
                    Some(&i) => {
                        // CFloat assigned to Integer fields
                        let r = |p: usize, w: &mut Vec<Warning>| f.float(p, w).trunc() as i32;
                        m.nodes[i].support = Some(Support {
                            rx: r(3, &mut w),
                            ry: r(4, &mut w),
                            rz: r(5, &mut w),
                            rmx: r(6, &mut w),
                            rmy: r(7, &mut w),
                            rmz: r(8, &mut w),
                        });
                    }
                    None => warn(&mut w, format!("support on unknown node '{h}' ignored")),
                }
            }
            "nload" => {
                if v5 {
                    warn(&mut w, "Gambas cargar5 fails on nLoad lines (uses `nudou[...]`); loaded anyway".into());
                }
                let h = f.text(2);
                let load = NodeLoad {
                    fx: f.float(3, &mut w),
                    fy: f.float(4, &mut w),
                    fz: f.float(5, &mut w),
                    mx: f.float(6, &mut w),
                    my: f.float(7, &mut w),
                    mz: f.float(8, &mut w),
                    state: f.int(9, &mut w),
                };
                match node_ix.get(&h) {
                    Some(&i) => m.nodes[i].loads.push(load),
                    None => warn(&mut w, format!("load on unknown node '{h}' (Gambas: error), ignored")),
                }
            }
            "bload" => {
                let h = f.text(2);
                let load = BarLoad {
                    kind: f.int(3, &mut w),
                    px: f.float(4, &mut w),
                    py: f.float(5, &mut w),
                    pz: f.float(6, &mut w),
                    a: f.float(7, &mut w),
                    b: f.float(8, &mut w),
                    c: f.float(9, &mut w),
                    state: f.float(10, &mut w).trunc() as i32,
                };
                match bar_ix.get(&h) {
                    Some(&i) => m.bars[i].loads.push(load),
                    None => warn(&mut w, format!("load on unknown bar '{h}' ignored")),
                }
            }
            "tload" => m.train.loads.push((f.float(2, &mut w), f.float(3, &mut w))),
            "tpathbar" => m.train.path.push(f.int(2, &mut w)),
            "lshapes" if !compat => {
                shape_shift = usize::from(f.text(2).eq_ignore_ascii_case("handle"));
            }
            "shape" => {
                let k = shape_shift;
                let s = Section {
                    handle: m.sections.len().to_string(),
                    name: f.text(2 + k),
                    kind: f.text(3 + k),
                    area: f.float(4 + k, &mut w),
                    ip: f.float(5 + k, &mut w),
                    iy: f.float(6 + k, &mut w),
                    iz: f.float(7 + k, &mut w),
                    wp: f.float(8 + k, &mut w),
                    wy: f.float(9 + k, &mut w),
                    wz: f.float(10 + k, &mut w),
                    a: f.float(11 + k, &mut w),
                    b: f.float(12 + k, &mut w),
                    c: f.float(13 + k, &mut w),
                    d: f.float(14 + k, &mut w),
                    e: f.float(15 + k, &mut w),
                    f: f.float(16 + k, &mut w),
                };
                m.sections.push(s);
            }
            "slab" => {
                if v5 {
                    warn(&mut w, "Gambas cargar5 fails on Slab lines (model.losasAdd does not exist); loaded anyway".into());
                }
                // v6: name, numero, handle, piso, ... ; v5: no handle
                let (handle, o) = if v5 { ((m.slabs.len() + 1).to_string(), 0) } else { (f.text(4), 1) };
                // older v5 files without a Sector column: "Slab name numero
                // piso n1 n2 n3 n4 d [material g p alivianado]" (header
                // "lSlabs name p1 p2 p3 p4" or "... piso p1..p4 d material").
                // Fixed mode only. A missing alivianado means solid (1).
                if v5 && !compat && (!slab_sector_col || f.parts.len() <= 9) {
                    let n = f.parts.len();
                    let mat = lib.resolve(&if n >= 10 { f.text(10) } else { "0".into() });
                    let opt = |pos: usize, def: f64, w: &mut Vec<Warning>| if n >= pos { f.float(pos, w) } else { def };
                    let slab = Slab {
                        name: f.text(2),
                        number: f.int(3, &mut w),
                        handle: handle.clone(),
                        floor: f.int(4, &mut w),
                        sector: 0,
                        nodes: [f.text(5), f.text(6), f.text(7), f.text(8)],
                        d: f.float(9, &mut w),
                        material: mat.name.clone(),
                        g: opt(11, 0.0, &mut w),
                        p: opt(12, 0.0, &mut w),
                        lightening: opt(13, 1.0, &mut w),
                        ..Default::default()
                    };
                    upsert(&mut m.slabs, &mut slab_ix, handle, slab);
                    continue;
                }
                let mat_text = f.text(o + 11);
                let mat = if v5 { lib.resolve(&mat_text) } else { lib.by_name_or_first(&mat_text) };
                let slab = Slab {
                    name: f.text(2),
                    number: f.int(3, &mut w),
                    handle: handle.clone(),
                    floor: f.int(o + 4, &mut w),
                    sector: f.int(o + 5, &mut w),
                    nodes: [f.text(o + 6), f.text(o + 7), f.text(o + 8), f.text(o + 9)],
                    d: f.float(o + 10, &mut w),
                    material: mat.name.clone(),
                    g: f.float(o + 12, &mut w),
                    p: f.float(o + 13, &mut w),
                    lightening: f.float(o + 14, &mut w),
                    dx_grid: f.float(o + 15, &mut w),
                    dz_grid: f.float(o + 16, &mut w),
                    nx_grid: f.float(o + 17, &mut w),
                    nz_grid: f.float(o + 18, &mut w),
                };
                upsert(&mut m.slabs, &mut slab_ix, handle, slab);
            }
            "wall" => {
                if v5 {
                    warn(&mut w, "Gambas cargar5 fails on Wall lines (AddStruct on a Collection); loaded anyway".into());
                }
                let (handle, o) = if v5 { ((m.walls.len() + 1).to_string(), 0) } else { (f.text(4), 1) };
                let mat = lib.resolve(&f.text(o + 11));
                let wall = Wall {
                    name: f.text(2),
                    number: f.int(3, &mut w),
                    handle: handle.clone(),
                    floor: f.int(o + 4, &mut w),
                    sector: f.int(o + 5, &mut w),
                    nodes: [f.text(o + 6), f.text(o + 7), f.text(o + 8), f.text(o + 9)],
                    d: f.float(o + 10, &mut w),
                    material: mat.name.clone(),
                    g: f.float(o + 12, &mut w),
                    p: f.float(o + 13, &mut w),
                };
                upsert(&mut m.walls, &mut wall_ix, handle, wall);
            }
            "beam" => {
                if v5 {
                    warn(&mut w, "Gambas cargar5 fails on Beam lines (Collection.Add without key); loaded anyway".into());
                }
                let (handle, o) = if v5 { ((m.beams.len() + 1).to_string(), 0) } else { (f.text(4), 1) };
                let beam = Beam {
                    name: f.text(2),
                    number: f.int(3, &mut w),
                    handle: handle.clone(),
                    floor: f.int(o + 4, &mut w),
                    sector: f.int(o + 5, &mut w),
                    node1: f.text(o + 6),
                    node2: f.text(o + 7),
                    section_text: f.text(o + 8),
                    section: None,
                    g: f.float(o + 9, &mut w),
                };
                upsert(&mut m.beams, &mut beam_ix, handle, beam);
            }
            "column" if !v5 => {
                let handle = f.text(4);
                let col = Column {
                    name: f.text(2),
                    number: f.int(3, &mut w),
                    handle: handle.clone(),
                    floor: f.int(5, &mut w),
                    sector: f.int(6, &mut w),
                    node1: f.text(7),
                    node2: f.text(8),
                    section_text: f.text(9),
                    section: None,
                };
                upsert(&mut m.columns, &mut col_ix, handle, col);
            }
            _ => {} // headers (lNodes, lBars, ...), Material, WARNING, etc.
        }
    }

    // --- post-load fix-ups, same order as Gambas ---
    if !compat {
        disambiguate_section_names(&mut m, &mut w);
    }
    let first = if m.sections.is_empty() { None } else { Some(0) };
    // fixed: name, then collection key, then first
    let resolve = |m: &Model, t: &str| m.sections.iter().position(|s| s.name == t).or_else(|| m.sections.iter().position(|s| s.handle == t));
    for i in 0..m.bars.len() {
        if !compat {
            let t = bar_sections.get(&m.bars[i].handle).cloned().unwrap_or_default();
            let found = resolve(&m, &t);
            if found.is_none() {
                w.push(Warning {
                    line: 0,
                    message: format!("bar {}: section '{t}' not found, using the first section (\"{}\")", m.bars[i].handle, m.sections.first().map(|s| s.name.as_str()).unwrap_or("")),
                });
            }
            m.bars[i].section = found.or(first);
        } else if m.bars[i].section.is_none() {
            m.bars[i].section = first;
        }
    }
    for i in 0..m.beams.len() {
        let t = m.beams[i].section_text.clone();
        m.beams[i].section = if !compat {
            resolve(&m, &t).or(first)
        } else if v5 {
            // e3d.model.secciones[v.seccionTxt] – lookup by collection key
            m.sections.iter().position(|s| s.handle == t)
        } else {
            m.sections.iter().position(|s| s.name == t).or(first)
        };
    }
    for i in 0..m.columns.len() {
        let t = m.columns[i].section_text.clone();
        m.columns[i].section = m.sections.iter().position(|s| s.name == t).or(first);
    }
    for b in &m.bars {
        for (end, h) in [("ni", &b.ni), ("nf", &b.nf)] {
            if !node_ix.contains_key(h) {
                w.push(Warning { line: 0, message: format!("bar {}: {end} node '{h}' does not exist", b.handle) });
            }
        }
    }

    Ok(Loaded { model: m, warnings: w })
}

fn same_section(a: &Section, b: &Section) -> bool {
    a.kind == b.kind
        && [(a.area, b.area), (a.ip, b.ip), (a.iy, b.iy), (a.iz, b.iz), (a.wp, b.wp), (a.wy, b.wy), (a.wz, b.wz), (a.a, b.a), (a.b, b.b), (a.c, b.c), (a.d, b.d), (a.e, b.e), (a.f, b.f)]
            .iter()
            .all(|(x, y)| x == y)
}

/// A bar names its section (v6) and the file is written that way, so a name must mean one section.
/// v5 files refer to shapes by key ("4"), and some have several shapes with one name and different
/// values (the same `R0.33x0.08` twice): written back by name, a bar would find the first one. The
/// later ones are renamed `name (2)`, `name (3)`...; a repeat with the same values keeps its name
/// (either is the same section). Fixed mode only: Gambas looks the name up and finds the first.
fn disambiguate_section_names(m: &mut Model, w: &mut Vec<Warning>) {
    for i in 1..m.sections.len() {
        let same_name: Vec<usize> = (0..i).filter(|&j| m.sections[j].name == m.sections[i].name).collect();
        if same_name.is_empty() || same_name.iter().any(|&j| same_section(&m.sections[j], &m.sections[i])) {
            continue;
        }
        let base = m.sections[i].name.clone();
        let new = (2..).map(|k| format!("{base} ({k})")).find(|c| !m.sections.iter().any(|s| &s.name == c)).unwrap();
        w.push(Warning { line: 0, message: format!("section '{base}' appears again with other values: the later one (key '{}') is named '{new}'", m.sections[i].handle) });
        m.sections[i].name = new;
    }
}

/// `CStr(Float)`: Gambas general format (gbx_local.c, LF_GENERAL_NUMBER):
/// at most 15 significant digits (MAX_FLOAT_DIGIT); scientific notation
/// ("1.5E-5", "2E+10") when |v| < 1e-4 or |v| >= 1e10.
pub fn fmt_float(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v.is_finite() { "0".into() } else { v.to_string() };
    }
    let sci = format!("{:.14e}", v); // d.dddddddddddddde±x
    let (mant, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if (1e-4..1e10).contains(&v.abs()) {
        // plain notation from the rounded mantissa
        let rounded: f64 = format!("{mant}e{exp}").parse().unwrap();
        let decimals = (14 - exp).max(0) as usize;
        let s = format!("{rounded:.decimals$}");
        let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
        if s == "-0" { "0".into() } else { s }
    } else {
        let mant = mant.trim_end_matches('0').trim_end_matches('.');
        format!("{mant}E{}{}", if exp < 0 { "-" } else { "+" }, exp.abs())
    }
}

/// Port of `e3d.grabar` (always writes v6).
pub fn write(m: &Model) -> String {
    let mut o = String::new();
    let f = fmt_float;
    macro_rules! row {
        ($($x:expr),* $(,)?) => {{
            let parts: Vec<String> = vec![$($x.to_string()),*];
            o.push_str(&parts.join("\t"));
            o.push('\n');
        }};
    }
    let sec_name = |i: Option<usize>| m.section(i).map(|s| s.name.clone()).unwrap_or_default();

    row!(MAGIC6);
    row!("\r"); // Print #f, gb.Cr
    row!("WARNING: This file is not meant to edit manually as it can get unreadable.");
    row!("\r");
    row!("Desc", m.description);
    row!("Nodes", m.nodes.len());
    row!("Bars", m.bars.len());
    row!("Slabs", m.slabs.len());
    row!("Walls", m.walls.len());
    row!("Groups", m.total_groups);
    row!("Sectors", m.total_sectors);
    row!("Shapes", m.sections.len());
    row!("nLoads", m.total_node_loads);
    row!("bLoads", m.total_bar_loads);
    row!("pLoads", m.total_plate_loads);
    row!("tLoads", m.train.loads.len());
    row!("Beams", m.beams.len());
    row!("Columns", m.columns.len());
    row!("Type", m.structure_type);

    row!("lSlabs", "name", "numero", "piso", "Sector", "p1", "p2", "p3", "p4", " d", " material", "g", "p", "alivianado");
    for l in &m.slabs {
        row!(
            "Slab", l.name, l.number, l.handle, l.floor, l.sector, l.nodes[0], l.nodes[1], l.nodes[2], l.nodes[3],
            f(l.d), l.material, f(l.g), f(l.p), f(l.lightening), f(l.dx_grid), f(l.dz_grid), f(l.nx_grid), f(l.nz_grid)
        );
    }
    row!("lWalls", "name", "numero", "piso", "p1", "p2", "p3", "p4", " d", " material");
    for t in &m.walls {
        row!("Wall", t.name, t.number, t.handle, t.floor, t.sector, t.nodes[0], t.nodes[1], t.nodes[2], t.nodes[3], f(t.d), t.material, f(t.g), f(t.p));
    }
    row!("lBeams", "name", "number", "floor", "sector", "p1", "p2", "secc", "g");
    for v in &m.beams {
        row!("Beam", v.name, v.number, v.handle, v.floor, v.sector, v.node1, v.node2, sec_name(v.section), f(v.g));
    }
    row!("lColumn", "name", "number", "group", "floor", "sector", "p1", "p2", "secc");
    for c in &m.columns {
        row!("Column", c.name, c.number, c.handle, c.floor, c.sector, c.node1, c.node2, sec_name(c.section));
    }
    row!("Units", m.units.length, m.units.force, m.units.angle);
    for a in 0..NUM_STATES {
        row!(format!("nState{:02}", a + 1), m.state_names[a]);
    }
    for a in 0..NUM_STATES {
        let mut s = format!("mState{:02}", a + 1);
        for b in 0..NUM_STATES {
            let _ = write!(s, "\t{}", f(m.combinations[a][b]));
        }
        row!(s);
    }
    row!("lShapes", "Name", "Type", "Area", "Ipolar", "Iy", "Iz", "Wp", "Wy", "Wz", "a", "b", "c", "d", "e", "f");
    for s in &m.sections {
        row!(
            "Shape", s.name, s.kind, f(s.area), f(s.ip), f(s.iy), f(s.iz), f(s.wp), f(s.wy), f(s.wz),
            f(s.a), f(s.b), f(s.c), f(s.d), f(s.e), f(s.f)
        );
    }
    row!("lNodes", "X", "Y", "Z", "Group", "Sector");
    for n in &m.nodes {
        row!("Node", n.handle, f(n.x), f(n.y), f(n.z));
    }
    row!("lBars", "handle", "Ni", "Nf", "Mat", "Shape", "Restr", "Group", "Sector", "Tipo", "Inv", "Eje", "PosX", "PosY");
    for b in &m.bars {
        row!(
            "Bar", b.handle, b.ni, b.nf, b.material, sec_name(b.section), b.releases, b.group, b.sector, b.kind,
            if b.inverted { -1 } else { 0 }, b.axis, b.pos_x, b.pos_z
        );
    }
    row!("lRestr", "Node", "rX", "rY", "rZ", "rmX", "rmY", "rmZ");
    for n in &m.nodes {
        if let Some(s) = &n.support {
            row!("Restr", n.handle, s.rx, s.ry, s.rz, s.rmx, s.rmy, s.rmz);
        }
    }
    row!("lnLoads", "Node", "Fx", "Fy", "Fz", "Mx", "My", "Mz", "State");
    for n in &m.nodes {
        // combinations (state > 10) are regenerated on load
        for c in n.loads.iter().filter(|c| c.state <= 10) {
            row!("nLoad", n.handle, f(c.fx), f(c.fy), f(c.fz), f(c.mx), f(c.my), f(c.mz), c.state);
        }
    }
    row!("lbLoads", "Bar", "Type", "Px", "Py", "Pz", "a", "b", "c", "State");
    for b in &m.bars {
        for c in &b.loads {
            // combinations (state > 10) are regenerated on load
            if c.state <= 10 {
                row!("bLoad", b.handle, c.kind, f(c.px), f(c.py), f(c.pz), f(c.a), f(c.b), f(c.c), c.state);
            }
        }
    }
    row!("tLoadRep", f(m.train.distributed));
    row!("tStep", f(m.train.step));
    row!("tLoads", "tLoad", "tDistance");
    for (load, dist) in &m.train.loads {
        row!("tLoad", f(*load), f(*dist));
    }
    row!("tPathBars", "tBar");
    for p in &m.train.path {
        row!("tPathBar", p);
    }
    o
}

pub fn write_file(path: &Path, m: &Model) -> std::io::Result<()> {
    std::fs::write(path, write(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> MaterialLibrary {
        MaterialLibrary::builtin()
    }

    #[test]
    fn repeated_section_names_with_other_values_are_told_apart() {
        // v5: bars name the shape by key; shapes 2 and 3 are both "R" but differ; shape 4 repeats 2
        let text = "Estructural-5.0\nType\t3\nNode\t0\t0\t0\nNode\t1\t0\t0\nNode\t2\t0\t0\n\
            Shape\tR\tG-Rectangular\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0\n\
            Shape\tR\tG-Rectangular\t2\t2\t2\t2\t2\t2\t2\t0\t0\t0\t0\t0\t0\n\
            Shape\tR\tG-Rectangular\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0\n\
            Bar\t1\t2\t2\t1\t0\t0\t0\t0\t0\t0\t0\t0\n\
            Bar\t2\t3\t2\t2\t0\t0\t0\t0\t0\t0\t0\t0\n";
        let lib = lib();
        let l = read(text, &lib).unwrap();
        let names: Vec<&str> = l.model.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["unitaria", "R", "R (2)", "R"]);
        assert_eq!(l.model.bars[0].section, Some(1));
        assert_eq!(l.model.bars[1].section, Some(2));
        assert!(l.warnings.iter().any(|w| w.message.contains("R (2)")));
        // written and read back: each bar still has its own section
        let back = read(&write(&l.model), &lib).unwrap().model;
        assert_eq!(back.section(back.bars[0].section).unwrap().area, 1.0);
        assert_eq!(back.section(back.bars[1].section).unwrap().area, 2.0);
        // Gambas mode keeps what Gambas does: the first one by name
        let g = read_with(text, &lib, ReadMode::GambasCompat).unwrap().model;
        assert!(g.sections.iter().all(|s| s.name != "R (2)"));
    }

    #[test]
    fn float_format() {
        assert_eq!(fmt_float(8.2), "8.2");
        assert_eq!(fmt_float(0.1 + 0.2), "0.3");
        assert_eq!(fmt_float(-10.0), "-10");
        assert_eq!(fmt_float(0.0013), "0.0013");
        assert_eq!(fmt_float(2_100_000.0), "2100000");
        assert_eq!(fmt_float(1e-7), "1E-7");
        assert_eq!(fmt_float(-2.5e12), "-2.5E+12");
        assert_eq!(fmt_float(0.0001), "0.0001");
    }

    #[test]
    fn getparam_semantics() {
        let f = Fields::new("Shape\tx\t\t0,08", 1);
        assert_eq!(f.text(3), "");
        assert_eq!(f.text(4), "0.08");
        assert_eq!(f.text(9), "0"); // missing field
    }

    #[test]
    fn bad_magic() {
        assert!(matches!(read("hello\n", &lib()), Err(Ce5Error::BadMagic(_))));
    }

    #[test]
    fn v6_minimal() {
        let txt = "Estructural-6.0\nNode\t1\t0\t0\t0\nNode\t2\t8.2\t0\t0\nBar\t1\t1\t2\t1\t0\t0\t0\t0\t0\t-1\t0\t0\t0\n\
                   Restr\t1\t1\t1\t1\t0\t0\t0\nbLoad\t1\t2\t0\t-10\t0\t0\t0\t0\t1\nShape\tUnitaria\t\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0\n";
        let l = read(txt, &lib()).unwrap();
        let m = &l.model;
        assert_eq!(m.nodes.len(), 2);
        assert_eq!(m.bars[0].material, "Acero_ADN420"); // by handle "1"
        assert_eq!(m.bars[0].section, Some(0)); // shape after bars -> first
        assert!(m.bars[0].inverted);
        assert_eq!(m.nodes[0].support.unwrap().rz, 1);
        assert_eq!(m.bars[0].loads[0].py, -10.0);
        assert_eq!(m.bar_length(&m.bars[0]), Some(8.2));
    }
}
