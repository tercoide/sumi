//! `.struc3d-proj`: the sumi-struct3d project file (see `docs/FORMAT-struc3d-proj.md`).
//!
//! One JSON object, `"format": "struc3d"` and an integer `"version"`. `.struc3d-projz` is the same
//! gzipped (recognised by its first bytes). Written to `<name>.part` and renamed.
//!
//! Phase 1: the file layer. The in-memory model is still [`Model`] (load states 1..10, positional);
//! a [`Project`] is a `Model` plus what the file carries that the model does not: the project's own
//! **materials** and every field the reader does not know (`extra`), which are written back.
//!
//! Units: every number is in the file's working units (`"units"`): materials included
//! (E, G, fy: force/length², density: force/length³). In memory the materials stay in library units
//! (kilo/cm², kilo/m3) so the solver is untouched; they are converted here, with the same
//! [`UnitFactors`] the solver uses.

use crate::materials::{Material, MaterialLibrary};
use crate::model::*;
use crate::units::UnitFactors;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::path::Path;

pub const FORMAT: &str = "struc3d";
/// The newest version this code understands.
pub const VERSION: i64 = 1;
pub const EXTENSION: &str = "struc3d-proj";
pub const ZIP_EXTENSION: &str = "struc3d-projz";

#[derive(Debug)]
pub enum ProjectError {
    Io(std::io::Error),
    Json(serde_json::Error),
    /// `"format"` is not `struc3d`.
    Format(String),
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectError::Io(e) => write!(f, "{e}"),
            ProjectError::Json(e) => write!(f, "JSON: {e}"),
            ProjectError::Format(s) => write!(f, "not a sumi-struct3d project: format {s:?}"),
        }
    }
}

impl std::error::Error for ProjectError {}

impl From<std::io::Error> for ProjectError {
    fn from(e: std::io::Error) -> Self {
        ProjectError::Io(e)
    }
}
impl From<serde_json::Error> for ProjectError {
    fn from(e: serde_json::Error) -> Self {
        ProjectError::Json(e)
    }
}

/// A project: the model, its materials, and what the reader did not understand.
#[derive(Debug, Clone)]
pub struct Project {
    pub model: Model,
    /// The project's own materials (library units); bars, plates, slabs and walls name them.
    pub materials: Vec<Material>,
    /// Top-level fields this version does not know.
    pub extra: Map<String, Value>,
    /// Unknown fields of list items, by `"<list>/<id>"`.
    pub item_extra: HashMap<String, Map<String, Value>>,
    pub info: Map<String, Value>,
}

/// What a read found besides the project.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadInfo {
    /// The file's `"version"` (1 if missing).
    pub version: i64,
    pub gzip: bool,
    pub warnings: Vec<String>,
}

impl LoadInfo {
    /// A newer file still opens, with a warning.
    pub fn is_newer(&self) -> bool {
        self.version > VERSION
    }
}

pub fn is_project_path(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION) || e.eq_ignore_ascii_case(ZIP_EXTENSION))
}

// ------------------------------------------------------------------ names

fn unit_out(kind: &str, v: &str) -> String {
    match (kind, v) {
        ("l", "metr") => "m",
        ("l", "cent") => "cm",
        ("l", "inch") => "in",
        ("l", "feet") => "ft",
        ("f", "kilo") => "kgf",
        ("f", "tons") => "tf",
        ("f", "pndf") => "lbf",
        ("f", "knwt") => "kN",
        ("a", "rads") => "rad",
        ("a", "grad") => "deg",
        _ => v,
    }
    .to_string()
}

/// Accepts the new names and the `.ce5` ones.
fn unit_in(kind: &str, v: &str) -> String {
    match (kind, v) {
        ("l", "m") => "metr",
        ("l", "cm") => "cent",
        ("l", "in") => "inch",
        ("l", "ft") => "feet",
        ("f", "kgf") => "kilo",
        ("f", "tf") => "tons",
        ("f", "lbf") => "pndf",
        ("f", "kN") => "knwt",
        ("a", "rad") => "rads",
        ("a", "deg") => "grad",
        _ => v,
    }
    .to_string()
}

// -------------------------------------------------------------- json helpers

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str().map(String::from).or_else(|| x.as_f64().map(|n| n.to_string()))).unwrap_or_default()
}
fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}
fn i(v: &Value, k: &str) -> i32 {
    v.get(k).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|n| n as i64))).unwrap_or(0) as i32
}
fn b(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&[])
}
fn vec3(v: &Value, k: &str) -> [f64; 3] {
    let a = list(v, k);
    let g = |n: usize| a.get(n).and_then(Value::as_f64).unwrap_or(0.0);
    [g(0), g(1), g(2)]
}
fn ids4(v: &Value, k: &str) -> [String; 4] {
    let a = list(v, k);
    let g = |n: usize| a.get(n).and_then(Value::as_str).unwrap_or("").to_string();
    [g(0), g(1), g(2), g(3)]
}

/// The fields of `obj` that are not in `known`.
fn unknown(obj: &Value, known: &[&str]) -> Map<String, Value> {
    obj.as_object().map(|o| o.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
}

fn with_extra(mut o: Value, extra: Option<&Map<String, Value>>) -> Value {
    if let (Some(e), Some(m)) = (extra, o.as_object_mut()) {
        for (k, v) in e {
            m.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    o
}

// -------------------------------------------------------------- the model

impl Project {
    /// A project from a model; the materials it uses are copied out of `lib`.
    pub fn from_model(model: Model, lib: &MaterialLibrary) -> Project {
        let mut used: BTreeSet<String> = BTreeSet::new();
        used.extend(model.bars.iter().map(|b| b.material.clone()));
        used.extend(model.plates.iter().map(|p| p.material.clone()));
        used.extend(model.slabs.iter().map(|x| x.material.clone()));
        used.extend(model.walls.iter().map(|x| x.material.clone()));
        let mut materials: Vec<Material> = Vec::new();
        // library order, so the file does not depend on a set's order
        for m in &lib.materials {
            if used.contains(&m.name) && !materials.iter().any(|x| x.name == m.name) {
                materials.push(Material { handle: materials.len().to_string(), ..m.clone() });
            }
        }
        Project { model, materials, extra: Map::new(), item_extra: HashMap::new(), info: Map::new() }
    }

    /// The materials as a library (never empty: "Unitario" is the fallback of `resolve`).
    pub fn library(&self) -> MaterialLibrary {
        let mut materials = self.materials.clone();
        if materials.is_empty() {
            materials.push(Material { handle: "0".into(), name: "Unitario".into(), e: 1.0, g: 1.0, yield_stress: 1.0, density: 1.0 });
        }
        MaterialLibrary { materials }
    }

    fn extra_of(&self, list: &str, id: &str) -> Option<&Map<String, Value>> {
        self.item_extra.get(&format!("{list}/{id}"))
    }

    /// Section ids: the section's handle when they are all different, else its position.
    fn section_ids(m: &Model) -> Vec<String> {
        let handles: BTreeSet<&str> = m.sections.iter().map(|x| x.handle.as_str()).collect();
        if handles.len() == m.sections.len() && !m.sections.iter().any(|x| x.handle.is_empty()) {
            m.sections.iter().map(|x| x.handle.clone()).collect()
        } else {
            (0..m.sections.len()).map(|n| format!("s{n}")).collect()
        }
    }

    /// The JSON document.
    pub fn to_json(&self) -> Value {
        let m = &self.model;
        let uf = UnitFactors::from_units(&m.units);
        let sec_ids = Self::section_ids(m);
        let sec_id = |ix: Option<usize>| ix.and_then(|n| sec_ids.get(n)).cloned();

        let mut root = Map::new();
        root.insert("format".into(), FORMAT.into());
        root.insert("version".into(), VERSION.into());
        let mut info = self.info.clone();
        info.insert("description".into(), m.description.clone().into());
        root.insert("info".into(), Value::Object(info));
        root.insert("units".into(), json!({"length": unit_out("l", &m.units.length), "force": unit_out("f", &m.units.force), "angle": unit_out("a", &m.units.angle)}));
        root.insert("structure".into(), json!({"type": m.structure_type, "totalGroups": m.total_groups, "totalSectors": m.total_sectors}));

        // materials (library units -> the file's)
        let mats: Vec<Value> = self
            .materials
            .iter()
            .map(|x| {
                with_extra(
                    json!({"id": x.name, "name": x.name, "E": x.e * uf.factor_eg, "G": x.g * uf.factor_eg, "fy": x.yield_stress * uf.factor_eg, "density": x.density * uf.factor_den}),
                    self.extra_of("materials", &x.name),
                )
            })
            .collect();
        root.insert("materials".into(), Value::Array(mats));

        let secs: Vec<Value> = m
            .sections
            .iter()
            .enumerate()
            .map(|(n, x)| {
                let mut o = json!({"id": sec_ids[n], "name": x.name, "A": x.area, "Ip": x.ip, "Iy": x.iy, "Iz": x.iz, "Wp": x.wp, "Wy": x.wy, "Wz": x.wz});
                let obj = o.as_object_mut().unwrap();
                if x.kind == "G-Rectangular" {
                    // a = width (local z), b = depth (local y)
                    obj.insert("kind".into(), "rect".into());
                    obj.insert("dims".into(), json!({"b": x.a, "h": x.b, "c": x.c, "d": x.d, "e": x.e, "f": x.f}));
                } else {
                    obj.insert("kind".into(), "general".into());
                    obj.insert("shape".into(), x.kind.clone().into());
                    obj.insert("dims".into(), json!({"a": x.a, "b": x.b, "c": x.c, "d": x.d, "e": x.e, "f": x.f}));
                }
                with_extra(o, self.extra_of("sections", &sec_ids[n]))
            })
            .collect();
        root.insert("sections".into(), Value::Array(secs));

        let nodes: Vec<Value> = m
            .nodes
            .iter()
            .map(|n| {
                let mut o = json!({"id": n.handle, "x": n.x, "y": n.y, "z": n.z});
                if let Some(sp) = &n.support {
                    let t = |v: i32| v != 0;
                    o["support"] = json!({"dx": t(sp.rx), "dy": t(sp.ry), "dz": t(sp.rz), "rx": t(sp.rmx), "ry": t(sp.rmy), "rz": t(sp.rmz)});
                }
                with_extra(o, self.extra_of("nodes", &n.handle))
            })
            .collect();
        root.insert("nodes".into(), Value::Array(nodes));

        let hinge: &[&str] = if m.structure_type == 4 { &["ry", "rz"] } else { &["rz"] };
        let bars: Vec<Value> = m
            .bars
            .iter()
            .map(|x| {
                let r = x.releases;
                let mut o = json!({
                    "id": x.handle, "ni": x.ni, "nf": x.nf, "material": x.material,
                    "group": x.group, "sector": x.sector, "kind": x.kind, "inverted": x.inverted,
                    "axis": x.axis, "posX": x.pos_x, "posZ": x.pos_z,
                    "releases": {"start": if r == 1 || r == 3 { hinge } else { &[] }, "end": if r == 2 || r == 3 { hinge } else { &[] }},
                });
                if r == 4 {
                    o["tensor"] = true.into();
                }
                if !(0..=4).contains(&r) {
                    o["releaseCode"] = r.into();
                }
                if let Some(sid) = sec_id(x.section) {
                    o["section"] = sid.into();
                }
                with_extra(o, self.extra_of("bars", &x.handle))
            })
            .collect();
        root.insert("bars".into(), Value::Array(bars));

        let plates: Vec<Value> = m
            .plates
            .iter()
            .map(|p| {
                // a triangle repeats its last node in memory; the file has three
                let ids: Vec<&String> = if p.nodes[3] == p.nodes[2] { p.nodes[..3].iter().collect() } else { p.nodes.iter().collect() };
                with_extra(json!({"id": p.handle, "nodes": ids, "thickness": p.thickness, "material": p.material, "slab": p.slab}), self.extra_of("plates", &p.handle))
            })
            .collect();
        root.insert("plates".into(), Value::Array(plates));

        let slabs: Vec<Value> = m
            .slabs
            .iter()
            .map(|l| {
                with_extra(
                    json!({"id": l.handle, "name": l.name, "number": l.number, "floor": l.floor, "sector": l.sector, "nodes": l.nodes, "d": l.d, "material": l.material,
                        "g": l.g, "p": l.p, "lightening": l.lightening, "grid": {"dx": l.dx_grid, "dz": l.dz_grid, "nx": l.nx_grid, "nz": l.nz_grid}}),
                    self.extra_of("slabs", &l.handle),
                )
            })
            .collect();
        root.insert("slabs".into(), Value::Array(slabs));
        let walls: Vec<Value> = m
            .walls
            .iter()
            .map(|t| {
                with_extra(
                    json!({"id": t.handle, "name": t.name, "number": t.number, "floor": t.floor, "sector": t.sector, "nodes": t.nodes, "d": t.d, "material": t.material, "g": t.g, "p": t.p}),
                    self.extra_of("walls", &t.handle),
                )
            })
            .collect();
        root.insert("walls".into(), Value::Array(walls));
        let beams: Vec<Value> = m
            .beams
            .iter()
            .map(|v| {
                let mut o = json!({"id": v.handle, "name": v.name, "number": v.number, "floor": v.floor, "sector": v.sector, "node1": v.node1, "node2": v.node2, "sectionText": v.section_text, "g": v.g});
                if let Some(sid) = sec_id(v.section) {
                    o["section"] = sid.into();
                }
                with_extra(o, self.extra_of("beams", &v.handle))
            })
            .collect();
        root.insert("beams".into(), Value::Array(beams));
        let columns: Vec<Value> = m
            .columns
            .iter()
            .map(|c| {
                let mut o = json!({"id": c.handle, "name": c.name, "number": c.number, "floor": c.floor, "sector": c.sector, "node1": c.node1, "node2": c.node2, "sectionText": c.section_text});
                if let Some(sid) = sec_id(c.section) {
                    o["section"] = sid.into();
                }
                with_extra(o, self.extra_of("columns", &c.handle))
            })
            .collect();
        root.insert("columns".into(), Value::Array(columns));

        // load cases: the ten positional states of the solver, S1..S10
        let cases: Vec<Value> = (0..m.n_cases()).map(|n| json!({"id": format!("S{}", n + 1), "name": m.state_names[n]})).collect();
        root.insert("loadCases".into(), Value::Array(cases));
        let case = |st: i32| format!("S{st}");
        let mut loads: Vec<Value> = Vec::new();
        let ncase = m.n_cases() as i32;
        for n in &m.nodes {
            for c in n.loads.iter().filter(|c| c.state <= ncase) {
                loads.push(json!({"case": case(c.state), "on": "node", "ref": n.handle, "f": [c.fx, c.fy, c.fz], "m": [c.mx, c.my, c.mz]}));
            }
        }
        for x in &m.bars {
            // states > 10 are combinations, generated on load; state 0 is kept as it came
            for c in x.loads.iter().filter(|c| c.state <= ncase) {
                loads.push(json!({"case": case(c.state), "on": "bar", "ref": x.handle, "kind": c.kind, "q": [c.px, c.py, c.pz], "a": c.a, "b": c.b, "c": c.c}));
            }
        }
        for p in &m.plates {
            for c in p.loads.iter().filter(|c| c.state <= ncase) {
                loads.push(json!({"case": case(c.state), "on": "plate", "ref": p.handle, "q": [c.qx, c.qy, c.qz]}));
            }
        }
        root.insert("loads".into(), Value::Array(loads));

        let combos: Vec<Value> = (0..m.n_cases())
            .filter(|&r| m.combinations[r].iter().any(|&v| v != 0.0))
            .map(|r| {
                let terms: Vec<Value> = (0..m.n_cases()).filter(|&c| m.combinations[r][c] != 0.0).map(|c| json!({"case": format!("S{}", c + 1), "f": m.combinations[r][c]})).collect();
                json!({"id": format!("C{}", r + 1), "name": "", "terms": terms})
            })
            .collect();
        root.insert("combinations".into(), Value::Array(combos));

        root.insert(
            "train".into(),
            json!({"loads": m.train.loads.iter().map(|(a, d)| json!({"load": a, "distance": d})).collect::<Vec<_>>(), "path": m.train.path, "distributed": m.train.distributed, "step": m.train.step}),
        );

        for (k, v) in &self.extra {
            root.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(root)
    }

    /// From a JSON document (already upgraded). Returns the project and what it could not use.
    pub fn from_json(root: &Value) -> Result<(Project, Vec<String>), ProjectError> {
        let fmt = s(root, "format");
        if fmt != FORMAT {
            return Err(ProjectError::Format(fmt));
        }
        let mut warn: Vec<String> = Vec::new();
        let mut item_extra: HashMap<String, Map<String, Value>> = HashMap::new();
        let mut keep = |list: &str, id: &str, v: &Value, known: &[&str]| {
            let e = unknown(v, known);
            if !e.is_empty() {
                item_extra.insert(format!("{list}/{id}"), e);
            }
        };

        let mut m = Model::default();
        m.version = FormatVersion::V6;
        let info = root.get("info").cloned().unwrap_or(Value::Null);
        m.description = s(&info, "description");
        let un = root.get("units").cloned().unwrap_or(Value::Null);
        m.units = Units {
            length: if un.get("length").is_some() { unit_in("l", &s(&un, "length")) } else { "metr".into() },
            force: if un.get("force").is_some() { unit_in("f", &s(&un, "force")) } else { "kilo".into() },
            angle: if un.get("angle").is_some() { unit_in("a", &s(&un, "angle")) } else { "rads".into() },
        };
        let st = root.get("structure").cloned().unwrap_or(Value::Null);
        m.structure_type = if st.get("type").is_some() { i(&st, "type") } else { 4 };
        m.total_groups = i(&st, "totalGroups");
        m.total_sectors = i(&st, "totalSectors");
        let uf = UnitFactors::from_units(&m.units);

        let mut materials = Vec::new();
        for (n, x) in list(root, "materials").iter().enumerate() {
            let name = if x.get("name").is_some() { s(x, "name") } else { s(x, "id") };
            keep("materials", &s(x, "id"), x, &["id", "name", "E", "G", "fy", "density"]);
            materials.push(Material { handle: n.to_string(), name, e: f(x, "E") / uf.factor_eg, g: f(x, "G") / uf.factor_eg, yield_stress: f(x, "fy") / uf.factor_eg, density: f(x, "density") / uf.factor_den });
        }

        m.sections.clear();
        let mut sec_ix: HashMap<String, usize> = HashMap::new();
        for x in list(root, "sections") {
            let id = s(x, "id");
            keep("sections", &id, x, &["id", "name", "A", "Ip", "Iy", "Iz", "Wp", "Wy", "Wz", "kind", "shape", "dims"]);
            let d = x.get("dims").cloned().unwrap_or(Value::Null);
            let (kind, a, bb) = if s(x, "kind") == "rect" { ("G-Rectangular".to_string(), f(&d, "b"), f(&d, "h")) } else { (s(x, "shape"), f(&d, "a"), f(&d, "b")) };
            sec_ix.insert(id.clone(), m.sections.len());
            m.sections.push(Section {
                handle: id, name: s(x, "name"), kind, area: f(x, "A"), ip: f(x, "Ip"), iy: f(x, "Iy"), iz: f(x, "Iz"),
                wp: f(x, "Wp"), wy: f(x, "Wy"), wz: f(x, "Wz"), a, b: bb, c: f(&d, "c"), d: f(&d, "d"), e: f(&d, "e"), f: f(&d, "f"),
            });
        }
        let section_of = |v: &Value, warn: &mut Vec<String>, who: &str| -> Option<usize> {
            let id = s(v, "section");
            if id.is_empty() {
                return None;
            }
            let r = sec_ix.get(&id).copied();
            if r.is_none() {
                warn.push(format!("{who}: section '{id}' not found"));
            }
            r
        };

        for x in list(root, "nodes") {
            let id = s(x, "id");
            keep("nodes", &id, x, &["id", "x", "y", "z", "support"]);
            let support = x.get("support").map(|sp| {
                let t = |k: &str| i32::from(b(sp, k));
                Support { rx: t("dx"), ry: t("dy"), rz: t("dz"), rmx: t("rx"), rmy: t("ry"), rmz: t("rz") }
            });
            m.nodes.push(Node { handle: id, x: f(x, "x"), y: f(x, "y"), z: f(x, "z"), support, loads: Vec::new() });
        }

        for x in list(root, "bars") {
            let id = s(x, "id");
            keep("bars", &id, x, &["id", "ni", "nf", "material", "group", "sector", "kind", "inverted", "axis", "posX", "posZ", "releases", "tensor", "releaseCode", "section"]);
            let r = x.get("releases").cloned().unwrap_or(Value::Null);
            let (rs, re) = (!list(&r, "start").is_empty(), !list(&r, "end").is_empty());
            let releases = if x.get("releaseCode").is_some() {
                i(x, "releaseCode")
            } else if b(x, "tensor") {
                4
            } else {
                i32::from(rs) + 2 * i32::from(re)
            };
            let section = section_of(x, &mut warn, &format!("bar {id}"));
            m.bars.push(Bar {
                handle: id, ni: s(x, "ni"), nf: s(x, "nf"), material: s(x, "material"), section, releases, group: s(x, "group"),
                sector: i(x, "sector"), kind: i(x, "kind"), inverted: b(x, "inverted"), axis: i(x, "axis"), pos_x: i(x, "posX"), pos_z: i(x, "posZ"), loads: Vec::new(),
            });
        }

        for x in list(root, "plates") {
            let id = s(x, "id");
            keep("plates", &id, x, &["id", "nodes", "thickness", "material", "slab"]);
            let mut n = ids4(x, "nodes");
            if n[3].is_empty() {
                n[3] = n[2].clone(); // a triangle repeats its last node in memory
            }
            m.plates.push(Plate { handle: id, nodes: n, thickness: f(x, "thickness"), material: s(x, "material"), slab: s(x, "slab"), loads: Vec::new() });
        }

        for x in list(root, "slabs") {
            let id = s(x, "id");
            keep("slabs", &id, x, &["id", "name", "number", "floor", "sector", "nodes", "d", "material", "g", "p", "lightening", "grid"]);
            let g = x.get("grid").cloned().unwrap_or(Value::Null);
            m.slabs.push(Slab {
                name: s(x, "name"), number: i(x, "number"), handle: id, floor: i(x, "floor"), sector: i(x, "sector"), nodes: ids4(x, "nodes"), d: f(x, "d"),
                material: s(x, "material"), g: f(x, "g"), p: f(x, "p"), lightening: f(x, "lightening"), dx_grid: f(&g, "dx"), dz_grid: f(&g, "dz"), nx_grid: f(&g, "nx"), nz_grid: f(&g, "nz"),
            });
        }
        for x in list(root, "walls") {
            let id = s(x, "id");
            keep("walls", &id, x, &["id", "name", "number", "floor", "sector", "nodes", "d", "material", "g", "p"]);
            m.walls.push(Wall { name: s(x, "name"), number: i(x, "number"), handle: id, floor: i(x, "floor"), sector: i(x, "sector"), nodes: ids4(x, "nodes"), d: f(x, "d"), material: s(x, "material"), g: f(x, "g"), p: f(x, "p") });
        }
        for x in list(root, "beams") {
            let id = s(x, "id");
            keep("beams", &id, x, &["id", "name", "number", "floor", "sector", "node1", "node2", "sectionText", "g", "section"]);
            let section = section_of(x, &mut warn, &format!("beam {id}"));
            m.beams.push(Beam { name: s(x, "name"), number: i(x, "number"), handle: id, floor: i(x, "floor"), sector: i(x, "sector"), node1: s(x, "node1"), node2: s(x, "node2"), section_text: s(x, "sectionText"), section, g: f(x, "g") });
        }
        for x in list(root, "columns") {
            let id = s(x, "id");
            keep("columns", &id, x, &["id", "name", "number", "floor", "sector", "node1", "node2", "sectionText", "section"]);
            let section = section_of(x, &mut warn, &format!("column {id}"));
            m.columns.push(Column { name: s(x, "name"), number: i(x, "number"), handle: id, floor: i(x, "floor"), sector: i(x, "sector"), node1: s(x, "node1"), node2: s(x, "node2"), section_text: s(x, "sectionText"), section });
        }

        // load cases -> states: "S<n>" is state n; any other id takes the next free state
        let mut state_of: HashMap<String, i32> = HashMap::new();
        let number = |id: &str| id.strip_prefix('S').and_then(|n| n.parse::<i32>().ok()).filter(|n| *n >= 1);
        let lc = list(root, "loadCases");
        let wanted = lc.iter().enumerate().map(|(pos, x)| number(&s(x, "id")).unwrap_or(pos as i32 + 1) as usize).max().unwrap_or(0).max(list(root, "combinations").len());
        m.set_case_count(wanted);
        if wanted > m.n_cases() {
            warn.push(format!("{wanted} load cases or combinations: only {} are kept", m.n_cases()));
        }
        for (pos, x) in lc.iter().enumerate() {
            let id = s(x, "id");
            let st = number(&id).unwrap_or(pos as i32 + 1);
            if st as usize > m.n_cases() {
                continue;
            }
            state_of.insert(id, st);
            m.state_names[st as usize - 1] = s(x, "name");
        }
        let node_ix: HashMap<String, usize> = m.nodes.iter().enumerate().map(|(n, x)| (x.handle.clone(), n)).collect();
        let bar_ix: HashMap<String, usize> = m.bars.iter().enumerate().map(|(n, x)| (x.handle.clone(), n)).collect();
        let plate_ix: HashMap<String, usize> = m.plates.iter().enumerate().map(|(n, x)| (x.handle.clone(), n)).collect();
        for x in list(root, "loads") {
            // "S0": loads without a state, which Gambas files carry as they are
            let Some(state) = state_of.get(&s(x, "case")).copied().or_else(|| (s(x, "case") == "S0").then_some(0)) else {
                warn.push(format!("load on unknown case '{}' ignored", s(x, "case")));
                continue;
            };
            let r = s(x, "ref");
            match s(x, "on").as_str() {
                "node" => match node_ix.get(&r) {
                    Some(&n) => {
                        let (fo, mo) = (vec3(x, "f"), vec3(x, "m"));
                        m.nodes[n].loads.push(NodeLoad { fx: fo[0], fy: fo[1], fz: fo[2], mx: mo[0], my: mo[1], mz: mo[2], state });
                    }
                    None => warn.push(format!("load on unknown node '{r}' ignored")),
                },
                "bar" => match bar_ix.get(&r) {
                    Some(&n) => {
                        let q = vec3(x, "q");
                        m.bars[n].loads.push(BarLoad { kind: i(x, "kind"), px: q[0], py: q[1], pz: q[2], a: f(x, "a"), b: f(x, "b"), c: f(x, "c"), state });
                    }
                    None => warn.push(format!("load on unknown bar '{r}' ignored")),
                },
                "plate" => match plate_ix.get(&r) {
                    Some(&n) => {
                        let q = vec3(x, "q");
                        m.plates[n].loads.push(PlateLoad { qx: q[0], qy: q[1], qz: q[2], state });
                    }
                    None => warn.push(format!("load on unknown plate '{r}' ignored")),
                },
                o => warn.push(format!("load on '{o}' is not supported, ignored")),
            }
        }
        for (pos, x) in list(root, "combinations").iter().enumerate() {
            let row = s(x, "id").strip_prefix('C').and_then(|n| n.parse::<usize>().ok()).filter(|n| *n >= 1).map_or(pos, |n| n - 1);
            if row >= m.n_cases() {
                warn.push(format!("combination '{}' dropped: it is beyond the {} cases", s(x, "id"), m.n_cases()));
                continue;
            }
            for t in list(x, "terms") {
                match state_of.get(&s(t, "case")) {
                    Some(&st) => m.combinations[row][st as usize - 1] += f(t, "f"),
                    None => warn.push(format!("combination '{}': unknown case '{}'", s(x, "id"), s(t, "case"))),
                }
            }
        }

        let tr = root.get("train").cloned().unwrap_or(Value::Null);
        m.train.loads = list(&tr, "loads").iter().map(|t| (f(t, "load"), f(t, "distance"))).collect();
        m.train.path = list(&tr, "path").iter().filter_map(|v| v.as_i64().map(|n| n as i32)).collect();
        m.train.distributed = f(&tr, "distributed");
        m.train.step = f(&tr, "step");
        m.total_plate_loads = m.plates.iter().map(|p| p.loads.len() as i32).sum();
        m.refresh_totals();

        let known = [
            "format", "version", "info", "units", "structure", "materials", "sections", "nodes", "bars", "plates", "slabs", "walls", "beams", "columns", "loadCases", "loads", "combinations", "train",
        ];
        let extra = unknown(root, &known);
        let info_extra = unknown(&info, &["description"]);
        Ok((Project { model: m, materials, extra, item_extra, info: info_extra }, warn))
    }

    /// A project from a `.ce5` model: the materials it uses are copied out of `lib`.
    pub fn from_ce5(loaded: crate::ce5::Loaded, lib: &MaterialLibrary) -> (Project, Vec<crate::ce5::Warning>) {
        (Project::from_model(loaded.model, lib), loaded.warnings)
    }
}

// ------------------------------------------------------------------ upgrade

/// Older files converted step by step on the JSON. Version 1 is the first: nothing to do yet.
pub fn upgrade(_root: &mut Map<String, Value>, _version: i64) {}

// --------------------------------------------------------------------- I/O

pub fn to_string(p: &Project) -> String {
    serde_json::to_string_pretty(&p.to_json()).expect("a Value always serialises") + "\n"
}

/// Reads a project from bytes (plain JSON or gzip).
pub fn load_bytes(bytes: &[u8]) -> Result<(Project, LoadInfo), ProjectError> {
    let gzip = bytes.starts_with(&[0x1f, 0x8b]);
    let text = if gzip {
        let mut t = String::new();
        flate2::read::GzDecoder::new(bytes).read_to_string(&mut t)?;
        t
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    let mut v: Value = serde_json::from_str(&text)?;
    let version = v.get("version").and_then(Value::as_i64).unwrap_or(1);
    if let Some(o) = v.as_object_mut() {
        upgrade(o, version);
    }
    let (p, mut warnings) = Project::from_json(&v)?;
    if version > VERSION {
        warnings.push(format!("the file is version {version}, newer than this program's {VERSION}: some data may not be understood"));
    }
    Ok((p, LoadInfo { version, gzip, warnings }))
}

pub fn load(path: &Path) -> Result<(Project, LoadInfo), ProjectError> {
    load_bytes(&std::fs::read(path)?)
}

/// Writes plain JSON, or gzip for `.struc3d-projz`; to `<path>.part` first, then renamed.
pub fn save(path: &Path, p: &Project) -> Result<(), ProjectError> {
    let text = to_string(p);
    let gz = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ZIP_EXTENSION));
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = std::path::PathBuf::from(part);
    {
        let file = std::fs::File::create(&part)?;
        if gz {
            let mut enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            enc.write_all(text.as_bytes())?;
            enc.finish()?;
        } else {
            let mut file = file;
            file.write_all(text.as_bytes())?;
        }
    }
    std::fs::rename(&part, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Project {
        let lib = MaterialLibrary::builtin();
        let l = crate::ce5::read_file(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Examples/test.ce5")), &lib).unwrap();
        Project::from_model(l.model, &lib)
    }

    #[test]
    fn json_round_trip_keeps_the_model() {
        let mut p = sample();
        p.model.refresh_totals(); // the header counts are informational: .ce5 files carry stale ones
        let text = to_string(&p);
        let (q, info) = load_bytes(text.as_bytes()).unwrap();
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        assert!(crate::ce5::write(&p.model) == crate::ce5::write(&q.model), "model changed in the round trip");
        assert_eq!(to_string(&q), text); // stable
    }

    #[test]
    fn unknown_fields_survive() {
        let p = sample();
        let mut v = p.to_json();
        v["futureThing"] = json!({"a": 1});
        v["nodes"][0]["tag"] = "keep me".into();
        v["bars"][0]["color"] = json!([1, 2, 3]);
        let (q, _) = load_bytes(serde_json::to_string(&v).unwrap().as_bytes()).unwrap();
        let back = q.to_json();
        assert_eq!(back["futureThing"], json!({"a": 1}));
        assert_eq!(back["nodes"][0]["tag"], "keep me");
        assert_eq!(back["bars"][0]["color"], json!([1, 2, 3]));
    }

    #[test]
    fn newer_version_warns_and_other_formats_fail() {
        let mut v = sample().to_json();
        v["version"] = 99.into();
        let (_, info) = load_bytes(serde_json::to_string(&v).unwrap().as_bytes()).unwrap();
        assert!(info.is_newer() && !info.warnings.is_empty());
        assert!(matches!(load_bytes(br#"{"format":"designer-e"}"#), Err(ProjectError::Format(_))));
    }

    #[test]
    fn gzip_and_atomic_write() {
        let p = sample();
        let dir = std::env::temp_dir().join(format!("e3d-proj-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, z) = (dir.join("a.struc3d-proj"), dir.join("a.struc3d-projz"));
        save(&a, &p).unwrap();
        save(&z, &p).unwrap();
        assert!(!dir.join("a.struc3d-proj.part").exists());
        let (qa, ia) = load(&a).unwrap();
        let (qz, iz) = load(&z).unwrap();
        assert!(!ia.gzip && iz.gzip);
        assert_eq!(crate::ce5::write(&qa.model), crate::ce5::write(&qz.model));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn materials_are_in_the_file_in_its_units() {
        let mut p = sample();
        p.model.units = Units { length: "metr".into(), force: "tons".into(), angle: "rads".into() };
        p.materials = vec![Material { handle: "0".into(), name: "HORMIGON".into(), e: 239_627.0, g: 99_000.0, yield_stress: 1.0, density: 2549.0 }];
        let v = p.to_json();
        // kilo/cm2 -> ton/m2: x10 ; kg/m3 -> ton/m3: /1000
        assert!((v["materials"][0]["E"].as_f64().unwrap() - 2_396_270.0).abs() < 1e-6);
        assert!((v["materials"][0]["density"].as_f64().unwrap() - 2.549).abs() < 1e-12);
        let (q, _) = load_bytes(serde_json::to_string(&v).unwrap().as_bytes()).unwrap();
        assert!((q.materials[0].e - 239_627.0).abs() < 1e-6);
        assert_eq!(q.library().resolve("HORMIGON").name, "HORMIGON");
    }

    #[test]
    fn more_than_ten_cases_round_trip() {
        let mut m = Model::default();
        let a = m.add_node(0.0, 0.0, 0.0);
        m.set_case_count(14);
        m.state_names[12] = "Nieve".into();
        m.nodes[0].loads.push(NodeLoad { fy: -1.0, state: 13, ..Default::default() });
        m.combinations[1][12] = 1.5;
        m.combinations[1][0] = 1.0;
        let lib = MaterialLibrary::builtin();
        let back = Project::from_json(&Project::from_model(m.clone(), &lib).to_json()).unwrap().0.model;
        assert_eq!(back.n_cases(), 14);
        assert_eq!(back.state_names[12], "Nieve");
        assert_eq!(back.nodes[0].loads[0].state, 13);
        assert_eq!(back.combinations[1][12], 1.5);
        assert_eq!(back.combinations[1][0], 1.0);
        let _ = a;
    }

    #[test]
    fn absurd_case_numbers_do_not_allocate_a_huge_matrix() {
        let lib = MaterialLibrary::builtin();
        let mut j = Project::from_model(Model::default(), &lib).to_json();
        j["loadCases"].as_array_mut().unwrap().push(serde_json::json!({"id": "S999999999", "name": "x"}));
        let (p, warns) = Project::from_json(&j).unwrap();
        assert_eq!(p.model.n_cases(), MAX_CASES);
        assert!(warns.iter().any(|w| w.contains("only 200")), "{warns:?}");
    }

    #[test]
    fn plates_and_triangles_round_trip() {
        let mut p = sample();
        let n: Vec<String> = p.model.nodes.iter().take(4).map(|x| x.handle.clone()).collect();
        p.model.plates.push(Plate { handle: "P1".into(), nodes: [n[0].clone(), n[1].clone(), n[2].clone(), n[3].clone()], thickness: 0.15, material: "Unitario".into(), slab: String::new(), loads: vec![PlateLoad { qx: 0.0, qy: -3.0, qz: 0.0, state: 2 }] });
        p.model.plates.push(Plate { handle: "P2".into(), nodes: [n[0].clone(), n[1].clone(), n[2].clone(), n[2].clone()], thickness: 0.1, material: "Unitario".into(), slab: String::new(), loads: vec![] });
        let (q, _) = load_bytes(to_string(&p).as_bytes()).unwrap();
        assert_eq!(q.model.plates, p.model.plates);
    }
}
