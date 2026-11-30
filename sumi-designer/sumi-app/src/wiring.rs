//! The power wiring (`Wiring.module`), by AEA 90364 as Gambas does it, as data for sumi-sheets (no single-line
//! diagram, no wires drawn):
//! - `build` remakes the program's circuits per board and kind (IUG lighting, TUG general outlets, TUE special ones,
//!   ACU single loads, HVAC); the user's stay, and what they feed is not taken again.
//! - `size` computes each circuit (demand, current, breaker, section by capacity and voltage drop, length along the
//!   power conduits from its board), balances the phases, sizes the feeders (meter to main board, main board to each
//!   secondary) with each dwelling's grade and the building's simultaneity, and says what each conduit carries and
//!   how full it is. Tables are typical values for the user to check.

use std::collections::{BTreeMap, HashMap};

use glam::DVec3;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sumi_file::data::ElementData;
use sumi_file::{Entity, Project};

pub const LIGHT_VA: f64 = 150.0;
pub const TUG_VA: f64 = 2200.0;
pub const TUE_VA: f64 = 3300.0;
pub const MAX_LIGHTS: usize = 15;
pub const MAX_OUTLETS: usize = 15;
pub const MAX_DROP: f64 = 3.0;
pub const MARGIN: f64 = 0.3;
pub const RHO: f64 = 0.0178;
pub const V1: f64 = 220.0;
pub const V3: f64 = 380.0;
pub const MAX_FILL: f64 = 35.0;
pub const THREE_PHASE_ABOVE: f64 = 10000.0;
pub const MAX_DROP_MAIN: f64 = 1.0;
pub const MAX_DROP_FEEDER: f64 = 1.0;
pub const KINDS: [&str; 5] = ["IUG", "TUG", "TUE", "ACU", "HVAC"];
const BREAKERS: [f64; 10] = [10.0, 16.0, 20.0, 25.0, 32.0, 40.0, 50.0, 63.0, 80.0, 100.0];
const SECTIONS: [f64; 9] = [1.5, 2.5, 4.0, 6.0, 10.0, 16.0, 25.0, 35.0, 50.0];

fn nstr<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// A circuit as the file keeps it (`Circuit`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Circuit {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    #[serde(rename = "Kind", default, deserialize_with = "nstr")]
    pub kind: String,
    #[serde(rename = "Board", default, deserialize_with = "nstr")]
    pub board: String,
    #[serde(rename = "Area", default, deserialize_with = "nstr")]
    pub area: String,
    #[serde(rename = "Auto", default)]
    pub auto: bool,
    #[serde(rename = "Members", default)]
    pub members: Vec<String>,
    #[serde(rename = "Phases", default)]
    pub phases: i64,
    #[serde(rename = "Phase", default, deserialize_with = "nstr")]
    pub phase: String,
    #[serde(rename = "Demand", default)]
    pub demand: f64,
    #[serde(rename = "Current", default)]
    pub current: f64,
    #[serde(rename = "Breaker", default)]
    pub breaker: f64,
    #[serde(rename = "Section", default)]
    pub section: f64,
    #[serde(rename = "Length", default)]
    pub length: f64,
    #[serde(rename = "Cable", default)]
    pub cable: f64,
    #[serde(rename = "Drop", default)]
    pub drop: f64,
    #[serde(rename = "Problem", default, deserialize_with = "nstr")]
    pub problem: String,
    #[serde(rename = "BreakerSet", default)]
    pub breaker_set: f64,
    #[serde(rename = "SectionSet", default)]
    pub section_set: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The board each of these entities is fed from (`Wiring.BoardFor`), or its apartment's main board (`main`)
pub fn boards_of(p: &Project, ents: &[Entity], ids: &[String], main: bool) -> Vec<Option<String>> {
    let m = Model::new(p, ents);
    let boards = m.boards();
    ids.iter()
        .map(|id| {
            let t = m.things.iter().find(|t| t.e.id == *id)?;
            if main {
                boards.iter().find(|b| b.box_kind() == "main" && b.area_key() == t.area_key()).map(|b| b.e.id.clone())
            } else {
                m.board_for(t, &boards)
            }
        })
        .collect()
}

pub fn circuits_of(p: &Project) -> Vec<Circuit> {
    p.circuits.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect()
}

/// Round to k decimals (Gambas' Round(x, -k)).
fn r(x: f64, k: i32) -> f64 {
    let m = 10f64.powi(k);
    (x * m).round() / m
}

pub fn kind_title(k: &str) -> &str {
    match k {
        "IUG" => "Lighting",
        "TUG" => "General outlets",
        "TUE" => "Special outlets",
        "ACU" => "Single load",
        "HVAC" => "Air conditioning",
        k => k,
    }
}

/// Current a single-core cable in conduit carries, two loaded conductors (A); three-phase x 0.88
pub fn capacity(section: f64, phases: i64) -> f64 {
    const A: [f64; 9] = [15.0, 21.0, 28.0, 36.0, 50.0, 66.0, 84.0, 104.0, 125.0];
    let Some(i) = SECTIONS.iter().position(|&s| (s - section).abs() < 1e-9) else { return 0.0 };
    if phases == 3 { A[i] * 0.88 } else { A[i] }
}

/// A single-core cable's outside diameter, mm
pub fn cable_diameter(section: f64) -> f64 {
    const D: [f64; 9] = [2.9, 3.5, 4.2, 4.8, 6.3, 7.6, 9.6, 11.0, 13.0];
    SECTIONS.iter().position(|&s| (s - section).abs() < 1e-9).map(|i| D[i]).unwrap_or(4.0)
}

fn min_breaker(k: &str) -> f64 {
    if k == "IUG" { 10.0 } else { 16.0 }
}

fn min_section(k: &str) -> f64 {
    if k == "IUG" { 1.5 } else { 2.5 }
}

/// What the wiring needs of an entity.
struct Thing<'a> {
    e: &'a Entity,
    p: DVec3,
    data: Option<ElementData>,
}

impl Thing<'_> {
    fn gender(&self) -> &str {
        &self.e.entity
    }

    fn power(&self) -> f64 {
        match &self.data {
            Some(ElementData::ElecBox(b)) => b.power,
            Some(ElementData::PlumbFix(f)) => f.power,
            Some(ElementData::Lift(l)) => l.power,
            _ => 0.0,
        }
    }

    fn phases(&self) -> i64 {
        let n = match &self.data {
            Some(ElementData::ElecBox(b)) => b.phases,
            Some(ElementData::PlumbFix(f)) => f.phases,
            _ => self.e.data.as_ref().and_then(|d| d.get("Phases")).and_then(Value::as_i64).unwrap_or(1),
        };
        if n == 3 { 3 } else { 1 }
    }

    /// Its system (boxes): empty = power
    fn system(&self) -> &str {
        match &self.data {
            Some(ElementData::ElecBox(b)) if !b.system.is_empty() => &b.system,
            _ => "power",
        }
    }

    fn box_kind(&self) -> &str {
        match &self.data {
            Some(ElementData::ElecBox(b)) => &b.kind,
            _ => "",
        }
    }

    /// `AreaKey`: its apartment and the storey of a repeated floor's copy
    fn area_key(&self) -> String {
        let a = match &self.data {
            Some(ElementData::ElecBox(b)) => b.area.trim().to_string(),
            Some(ElementData::PlumbFix(f)) => f.area.trim().to_string(),
            _ => String::new(),
        };
        let a = if a.eq_ignore_ascii_case("none") { String::new() } else { a };
        a + storey(&self.e.id)
    }

    /// `KindFor`: the circuit it asks for, "" none
    fn kind_for(&self) -> &'static str {
        match self.gender() {
            "PLUMBFIX" => {
                if self.power() <= 0.0 {
                    ""
                } else if matches!(&self.data, Some(ElementData::PlumbFix(f)) if super::tabs::is_hvac_kind(&f.kind)) {
                    "HVAC"
                } else {
                    "ACU"
                }
            }
            "LIFT" => {
                if self.power() <= 0.0 || self.e.id.contains('~') {
                    ""
                } else {
                    "ACU"
                }
            }
            "ELECBOX" if self.system() == "power" => match self.box_kind() {
                "light" | "switch" => "IUG",
                "outlet" => "TUG",
                "special" => "TUE",
                "single" => "ACU",
                _ => "",
            },
            _ => "",
        }
    }
}

/// A repeated floor's copy suffix ("~2"), or ""
fn storey(id: &str) -> &str {
    id.find('~').map(|i| &id[i..]).unwrap_or("")
}

pub fn area_title(k: &str) -> String {
    if k.is_empty() || k.starts_with('~') { format!("The building{k}") } else { k.to_string() }
}

/// The model's things by id, its power boards and its levels.
struct Model<'a> {
    things: Vec<Thing<'a>>,
    by_id: HashMap<&'a str, usize>,
    levels: Vec<(f64, String)>,
}

impl<'a> Model<'a> {
    fn new(p: &'a Project, ents: &'a [Entity]) -> Self {
        let things: Vec<Thing> = ents
            .iter()
            .map(|e| Thing { e, p: e.points().next().map(DVec3::from).unwrap_or_default(), data: e.element() })
            .collect();
        let by_id = ents.iter().enumerate().map(|(k, e)| (e.id.as_str(), k)).collect();
        let mut levels: Vec<(f64, String)> = p.levels.iter().map(|l| (l.elevation, l.name.clone())).collect();
        levels.sort_by(|a, b| a.0.total_cmp(&b.0));
        Model { things, by_id, levels }
    }

    fn get(&self, id: &str) -> Option<&Thing<'a>> {
        self.by_id.get(id).map(|&k| &self.things[k])
    }

    /// `Electrical.LevelOf`: the highest level at or below it (the lowest if under all)
    fn level_of(&self, t: &Thing) -> Option<usize> {
        let mut best = if self.levels.is_empty() { None } else { Some(0) };
        for (i, l) in self.levels.iter().enumerate() {
            if l.0 <= t.p.y + 0.001 {
                best = Some(i);
            }
        }
        best
    }

    /// The main and secondary power boards
    fn boards(&self) -> Vec<&Thing<'a>> {
        self.things.iter().filter(|t| t.gender() == "ELECBOX" && t.system() == "power" && matches!(t.box_kind(), "main" | "secondary")).collect()
    }

    /// `BoardFor`: a secondary of its apartment on its level, else its main board
    fn board_for(&self, t: &Thing, boards: &[&Thing<'a>]) -> Option<String> {
        let key = t.area_key();
        let lv = self.level_of(t);
        let mut main = None;
        for b in boards {
            if b.area_key() != key {
                continue;
            }
            if b.box_kind() == "main" {
                main = Some(b.e.id.clone());
            } else if lv.is_some() && self.level_of(b) == lv {
                return Some(b.e.id.clone());
            }
        }
        main
    }

    /// The power conduits' network: for each box its neighbours (id, length, conduit id)
    fn graph(&self) -> HashMap<String, Vec<(String, f64, String)>> {
        let mut g: HashMap<String, Vec<(String, f64, String)>> = HashMap::new();
        for t in &self.things {
            let Some(ElementData::Conduit(c)) = &t.data else { continue };
            if !(c.system.is_empty() || c.system == "power") {
                continue;
            }
            g.entry(c.from_id.clone()).or_default().push((c.to_id.clone(), c.length, t.e.id.clone()));
            g.entry(c.to_id.clone()).or_default().push((c.from_id.clone(), c.length, t.e.id.clone()));
        }
        g
    }
}

/// Dijkstra from `from`: the length to each box, the conduit it is reached by and the box before.
struct Paths {
    dist: HashMap<String, f64>,
    via: HashMap<String, String>,
    prev: HashMap<String, String>,
}

fn paths(g: &HashMap<String, Vec<(String, f64, String)>>, from: &str) -> Paths {
    let mut p = Paths { dist: HashMap::new(), via: HashMap::new(), prev: HashMap::new() };
    p.dist.insert(from.to_string(), 0.0);
    let mut open = vec![from.to_string()];
    while !open.is_empty() {
        let (i, best) = open.iter().enumerate().fold((0, f64::MAX), |acc, (i, s)| {
            let d = p.dist[s];
            if d < acc.1 { (i, d) } else { acc }
        });
        let id = open.remove(i);
        let Some(next) = g.get(&id) else { continue };
        for (n, l, c) in next {
            let f = best + l;
            match p.dist.get(n) {
                Some(&d) if d <= f + 1e-9 => continue,
                Some(_) => {}
                None => open.push(n.clone()),
            }
            p.dist.insert(n.clone(), f);
            p.via.insert(n.clone(), c.clone());
            p.prev.insert(n.clone(), id.clone());
        }
    }
    p
}

fn drop_of(t: &Circuit, section: f64) -> f64 {
    if t.phases == 3 {
        r(3f64.sqrt() * t.length * t.current * RHO / section / V3 * 100.0, 2)
    } else {
        r(2.0 * t.length * t.current * RHO / section / V1 * 100.0, 2)
    }
}

/// A board's figures after balancing (`Balance`)
#[derive(Debug, Clone, Default, Serialize)]
pub struct Board {
    pub board: String,
    pub area: String,
    pub demand: f64,
    pub circuits: usize,
    pub phases: i64,
    pub phase: String,
    pub lines: [f64; 3],
    pub feeder: Option<Feeder>,
    pub feeder_problem: String,
}

/// A feeder or a main line (`LineInfo`)
#[derive(Debug, Clone, Default, Serialize)]
pub struct Feeder {
    pub kind: &'static str,
    pub from: String,
    pub to: String,
    pub demand: f64,
    pub phases: i64,
    pub current: f64,
    pub breaker: f64,
    pub section: f64,
    pub length: f64,
    pub drop: f64,
    pub problem: String,
}

impl Feeder {
    pub fn wires(&self) -> String {
        format!("{}x{} + PE {} mm2", if self.phases == 3 { 4 } else { 2 }, gstr(self.section), gstr(self.section))
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Dwelling {
    pub area: String,
    pub floor_area: f64,
    pub common: bool,
    pub grade: String,
    pub circuits: usize,
    pub circuits_needed: usize,
    pub circuits_demand: f64,
    pub demand: f64,
    pub phases: i64,
    pub main_line: Option<Feeder>,
    pub problem: String,
    pub circuits_problem: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Building {
    pub dwellings: usize,
    pub coefficient: f64,
    pub dwellings_demand: f64,
    pub common_demand: f64,
    pub demand: f64,
    pub phases: i64,
    pub current: f64,
}

/// What `size` computes.
#[derive(Debug, Clone, Default)]
pub struct Sized {
    pub circuits: Vec<Circuit>,
    pub boards: Vec<Board>,
    pub feeders: Vec<Feeder>,
    pub dwellings: Vec<Dwelling>,
    pub building: Building,
    /// Each power conduit's wires text and fill % (all conduits: "" and 0 when it carries nothing)
    pub wires: BTreeMap<String, (String, f64)>,
}

pub fn gstr(f: f64) -> String {
    super::quantities::gstr(f)
}

pub fn grade(area: f64) -> &'static str {
    match area {
        a if a <= 0.0 => "",
        a if a <= 60.0 => "minimum",
        a if a <= 130.0 => "medium",
        a if a <= 200.0 => "high",
        _ => "superior",
    }
}

pub fn grade_demand(g: &str) -> f64 {
    match g {
        "minimum" => 3700.0,
        "medium" => 7000.0,
        "high" | "superior" => 11000.0,
        _ => 0.0,
    }
}

pub fn grade_circuits(g: &str) -> usize {
    match g {
        "minimum" => 2,
        "medium" => 3,
        "high" => 5,
        "superior" => 6,
        _ => 0,
    }
}

pub fn coefficient(n: usize) -> f64 {
    match n {
        0..=4 => 1.0,
        5..=15 => 0.8,
        16..=25 => 0.6,
        _ => 0.5,
    }
}

/// `Line`: a feeder from a to b with that demand, computed as a circuit; the conduits it runs in go to `ids`
#[allow(clippy::too_many_arguments)]
fn line(g: &HashMap<String, Vec<(String, f64, String)>>, a: &Thing, b: &Thing, demand: f64, phases: i64, min_sec: f64, max_drop: f64, ids: &mut Vec<String>) -> Circuit {
    let mut t = Circuit { kind: "FEEDER".into(), board: a.e.id.clone(), members: vec![b.e.id.clone()], phases, demand, ..Default::default() };
    t.current = r(demand / if phases == 3 { 3f64.sqrt() * V3 } else { V1 }, 2);
    t.breaker = BREAKERS.iter().copied().find(|&f| f >= t.current - 1e-9 && f >= 16.0).unwrap_or(BREAKERS[BREAKERS.len() - 1]);
    t.section = SECTIONS.iter().copied().find(|&f| f >= min_sec && capacity(f, phases) >= t.breaker - 1e-9).unwrap_or(SECTIONS[SECTIONS.len() - 1]);
    let p = paths(g, &a.e.id);
    if let Some(&d) = p.dist.get(&b.e.id) {
        t.length = r(d + 2.0 * MARGIN, 2);
        let mut s = b.e.id.clone();
        while let Some(c) = p.via.get(&s) {
            if !ids.contains(c) {
                ids.push(c.clone());
            }
            s = p.prev[&s].clone();
        }
    } else {
        t.length = r(((a.p - b.p).abs().element_sum()) * 1.2, 2);
        t.problem = format!("{} is not reached by conduits from {} (length estimated)", b.e.id, a.e.id);
    }
    t.cable = t.length;
    t.drop = drop_of(&t, t.section);
    for f in SECTIONS {
        if f < t.section || t.drop <= max_drop {
            continue;
        }
        t.section = f;
        t.drop = drop_of(&t, f);
    }
    if t.problem.is_empty() && t.drop > max_drop {
        t.problem = format!("Voltage drop {:.1}% over {}%", t.drop, gstr(max_drop));
    }
    t
}

fn info(t: &Circuit, kind: &'static str) -> Feeder {
    Feeder {
        kind,
        from: t.board.clone(),
        to: t.members[0].clone(),
        demand: t.demand.round(),
        phases: t.phases,
        current: t.current,
        breaker: t.breaker,
        section: t.section,
        length: t.length,
        drop: t.drop,
        problem: t.problem.clone(),
    }
}

/// A dwelling's floor area: its rooms' wall boxes (a repeated floor's copy: its original's) (`DwellingArea`)
fn dwelling_area(p: &Project, m: &Model, key: &str) -> f64 {
    let area = key.split('~').next().unwrap_or("");
    p.rooms
        .iter()
        .filter(|t| t.area == area)
        .map(|t| {
            let walls: Vec<&Thing> = t.members.iter().filter_map(|id| m.get(id)).filter(|x| x.gender() == "WALL").collect();
            if walls.is_empty() {
                return 0.0;
            }
            let (mut x0, mut x1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for w in walls {
                for q in w.e.points() {
                    (x0, x1, z0, z1) = (x0.min(q[0]), x1.max(q[0]), z0.min(q[2]), z1.max(q[2]));
                }
            }
            (x1 - x0).max(0.0) * (z1 - z0).max(0.0)
        })
        .sum()
}

/// `Size`
pub fn size(p: &Project, ents: &[Entity]) -> Sized {
    let m = Model::new(p, ents);
    let g = m.graph();
    let mut out = Sized::default();
    let mut loads: HashMap<String, Vec<(f64, f64)>> = HashMap::new();
    let mut by_board: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut circuits = circuits_of(p);
    for (ci, t) in circuits.iter_mut().enumerate() {
        t.problem.clear();
        let mut bad = Vec::new();
        t.phases = 1;
        let (mut f, mut lights) = (0.0, 0);
        for id in &t.members {
            let Some(e) = m.get(id) else { continue };
            if e.phases() == 3 {
                t.phases = 3;
            }
            if e.gender() == "ELECBOX" && e.box_kind() == "light" {
                lights += 1;
            }
            f += e.power();
        }
        t.demand = match t.kind.as_str() {
            "IUG" => (lights as f64 * LIGHT_VA).max(f),
            "TUG" => TUG_VA.max(f),
            "TUE" => TUE_VA.max(f),
            _ => f,
        };
        t.current = r(t.demand / if t.phases == 3 { 3f64.sqrt() * V3 } else { V1 }, 2);
        t.breaker = BREAKERS.iter().copied().find(|&b| b >= t.current - 1e-9 && b >= min_breaker(&t.kind)).unwrap_or(min_breaker(&t.kind));
        if t.breaker_set > 0.0 {
            t.breaker = t.breaker_set;
        }
        t.section = SECTIONS.iter().copied().find(|&s| s >= min_section(&t.kind) && capacity(s, t.phases) >= t.breaker - 1e-9).unwrap_or(min_section(&t.kind));
        // the length, along the conduits from the board
        let board = m.get(&t.board).filter(|b| b.gender() == "ELECBOX");
        let ps = match (t.members.is_empty(), board) {
            (true, _) => {
                t.problem = "It feeds nothing".into();
                None
            }
            (false, None) => {
                t.problem = if t.board.is_empty() { format!("{} has no main board", area_title(&t.area)) } else { format!("Its board {} is gone", t.board) };
                None
            }
            (false, Some(b)) => Some(paths(&g, &b.e.id)),
        };
        let mut ids: Vec<String> = Vec::new();
        let mut far: f64 = 0.0;
        for id in &t.members {
            let Some(e) = m.get(id) else { continue };
            let mut reach = None;
            let mut len = 0.0;
            if let (Some(b), Some(ps)) = (board, &ps) {
                if let Some(&d) = ps.dist.get(id) {
                    reach = Some(id.clone());
                    len = d;
                } else if matches!(e.gender(), "PLUMBFIX" | "LIFT") {
                    // equipment has no conduits of its own: through the nearest reached box within 2 m
                    let mut best = 2.0;
                    for k in ps.dist.keys() {
                        let Some(o) = m.get(k) else { continue };
                        let dd = o.p.distance(e.p);
                        if dd <= best {
                            best = dd;
                            reach = Some(k.clone());
                        }
                    }
                    if let Some(k) = &reach {
                        let o = m.get(k).unwrap();
                        len = ps.dist[k] + (e.p - o.p).abs().element_sum();
                    }
                }
                match &reach {
                    Some(k) => {
                        let mut s = k.clone();
                        while let Some(c) = ps.via.get(&s) {
                            if !ids.contains(c) {
                                ids.push(c.clone());
                            }
                            s = ps.prev[&s].clone();
                        }
                    }
                    None => {
                        len = (e.p - b.p).abs().element_sum() * 1.2;
                        bad.push(id.clone());
                    }
                }
            }
            far = far.max(len + MARGIN);
        }
        let cable: f64 = ids.iter().filter_map(|c| m.get(c)).map(|c| match &c.data {
            Some(ElementData::Conduit(x)) => x.length,
            _ => 0.0,
        }).sum();
        t.length = r(far, 2);
        t.cable = r(cable + MARGIN * t.members.len() as f64, 2);
        if t.section_set > 0.0 {
            t.section = t.section_set;
        }
        t.drop = drop_of(t, t.section);
        if t.section_set == 0.0 {
            for f in SECTIONS {
                if f < t.section || t.drop <= MAX_DROP {
                    continue;
                }
                t.section = f;
                t.drop = drop_of(t, f);
            }
        }
        for c in &ids {
            loads.entry(c.clone()).or_default().push((if t.phases == 3 { 4.0 } else { 2.0 }, t.section));
        }
        if !bad.is_empty() && t.problem.is_empty() {
            t.problem = format!("{} not reached by conduits from the board (length estimated): {}", bad.len(), bad.join(", "));
        }
        if t.problem.is_empty() && t.drop > MAX_DROP {
            t.problem = format!("Voltage drop {:.1}% over {}%", t.drop, gstr(MAX_DROP));
        }
        if t.problem.is_empty() && capacity(t.section, t.phases) < t.breaker - 1e-9 {
            t.problem = format!("{} mm2 can't carry {} A", gstr(t.section), gstr(t.breaker));
        }
        let key = if t.board.is_empty() { format!("-{}", t.area) } else { t.board.clone() };
        by_board.entry(key).or_default().push(ci);
    }
    // the phases (`Balance`): boards by key, sorted
    let mut fb = [0.0f64; 3];
    let least = |f: &[f64; 3]| (1..3).fold(0, |k, i| if f[i] < f[k] - 1e-9 { i } else { k });
    for (key, list) in &by_board {
        let f: f64 = list.iter().map(|&i| circuits[i].demand).sum();
        let three = list.iter().any(|&i| circuits[i].phases == 3) || f > THREE_PHASE_ABOVE;
        let mut b = Board { board: key.clone(), demand: f.round(), circuits: list.len(), phases: if three { 3 } else { 1 }, ..Default::default() };
        if let Some(a) = key.strip_prefix('-') {
            b.board.clear();
            b.area = a.to_string();
        } else if let Some(x) = m.get(key) {
            b.area = x.area_key();
        }
        if three {
            let mut fl = [0.0f64; 3];
            let mut order = list.clone();
            // by demand, largest first (a stable selection as Gambas' ByDemand)
            for i in 0..order.len() {
                for j in i + 1..order.len() {
                    if circuits[order[j]].demand > circuits[order[i]].demand {
                        order.swap(i, j);
                    }
                }
            }
            for &i in &order {
                if circuits[i].phases == 3 {
                    circuits[i].phase = "L123".into();
                    for v in fl.iter_mut() {
                        *v += circuits[i].demand / 3.0;
                    }
                    continue;
                }
                let k = least(&fl);
                circuits[i].phase = format!("L{}", k + 1);
                fl[k] += circuits[i].demand;
            }
            b.phase = "L123".into();
            b.lines = fl.map(f64::round);
            for k in 0..3 {
                fb[k] += fl[k];
            }
        } else {
            let k = least(&fb);
            fb[k] += f;
            b.phase = format!("L{}", k + 1);
            for &i in list {
                circuits[i].phase = b.phase.clone();
            }
        }
        out.boards.push(b);
    }
    // the feeders and the demand (`Feeders`)
    let all_boards = m.boards();
    let mut keys: Vec<String> = Vec::new();
    for b in &out.boards {
        if !keys.contains(&b.area) {
            keys.push(b.area.clone());
        }
    }
    for b in &all_boards {
        let k = b.area_key();
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    keys.sort();
    let common = keys.len() > 1;
    let add_wires = |ids: &[String], t: &Circuit, loads: &mut HashMap<String, Vec<(f64, f64)>>| {
        for c in ids {
            loads.entry(c.clone()).or_default().push((if t.phases == 3 { 4.0 } else { 2.0 }, t.section));
        }
    };
    for key in &keys {
        let main = all_boards.iter().filter(|b| b.area_key() == *key && b.box_kind() == "main").last().copied();
        let mine: Vec<usize> = (0..out.boards.len()).filter(|&i| out.boards[i].area == *key).collect();
        let sum: f64 = mine.iter().map(|&i| out.boards[i].demand).sum();
        let ncirc: usize = mine.iter().map(|&i| out.boards[i].circuits).sum();
        let mut three = mine.iter().any(|&i| out.boards[i].phases == 3);
        for &i in &mine {
            let Some(e) = m.get(&out.boards[i].board) else { continue };
            if e.box_kind() != "secondary" {
                continue;
            }
            let Some(mn) = main else {
                out.boards[i].feeder_problem = format!("{} has no main board to feed it", area_title(key));
                continue;
            };
            let mut ids = Vec::new();
            let t = line(&g, mn, e, out.boards[i].demand, out.boards[i].phases, 2.5, MAX_DROP_FEEDER, &mut ids);
            add_wires(&ids, &t, &mut loads);
            let fi = info(&t, "feeder");
            out.boards[i].feeder = Some(fi.clone());
            out.feeders.push(fi);
        }
        let floor = dwelling_area(p, &m, key);
        let is_common = common && (key.is_empty() || key.starts_with('~'));
        let gr = if is_common { "" } else { grade(floor) };
        let f = sum.max(grade_demand(gr));
        if f > THREE_PHASE_ABOVE {
            three = true;
        }
        let mut dw = Dwelling {
            area: key.clone(),
            floor_area: r(floor, 2),
            common: is_common,
            grade: gr.into(),
            circuits: ncirc,
            circuits_needed: grade_circuits(gr),
            circuits_demand: sum.round(),
            demand: f.round(),
            phases: if three { 3 } else { 1 },
            ..Default::default()
        };
        let meter = m.things.iter().find(|e| e.gender() == "ELECBOX" && e.box_kind() == "meter" && e.system() == "power" && e.area_key() == *key);
        match (main, meter) {
            (None, _) => dw.problem = format!("{} has no main board", area_title(key)),
            (Some(_), None) => dw.problem = format!("{} has no meter: its main line can't be sized", area_title(key)),
            (Some(mn), Some(mt)) => {
                let mut ids = Vec::new();
                let t = line(&g, mt, mn, f, if three { 3 } else { 1 }, 4.0, MAX_DROP_MAIN, &mut ids);
                add_wires(&ids, &t, &mut loads);
                let fi = info(&t, "main line");
                for &i in &mine {
                    if out.boards[i].board == mn.e.id {
                        out.boards[i].feeder = Some(fi.clone());
                    }
                }
                out.feeders.push(fi.clone());
                dw.main_line = Some(fi);
            }
        }
        if !gr.is_empty() && ncirc < grade_circuits(gr) {
            dw.circuits_problem = format!(
                "{}: a dwelling of {:.0} m2 ({} grade) needs {} circuits, it has {}",
                area_title(key),
                floor,
                gr,
                grade_circuits(gr),
                ncirc
            );
        }
        out.dwellings.push(dw);
    }
    let (mut sum, mut com, mut n, mut three) = (0.0, 0.0, 0, false);
    for d in &out.dwellings {
        if d.common {
            com += d.demand;
        } else {
            sum += d.demand;
            n += 1;
        }
        three |= d.phases == 3;
    }
    let f = sum * coefficient(n) + com;
    let phases = if three || f > THREE_PHASE_ABOVE { 3 } else { 1 };
    out.building = Building {
        dwellings: n,
        coefficient: coefficient(n),
        dwellings_demand: sum.round(),
        common_demand: com.round(),
        demand: f.round(),
        phases,
        current: r(f / if phases == 3 { 3f64.sqrt() * V3 } else { V1 }, 1),
    };
    // what each conduit carries (`Wires`)
    for t in &m.things {
        let Some(ElementData::Conduit(c)) = &t.data else { continue };
        let entry = match loads.get(&t.e.id) {
            None => (String::new(), 0.0),
            Some(load) => {
                let mut count: BTreeMap<String, f64> = BTreeMap::new();
                let mut max: f64 = 0.0;
                for &(n, s) in load {
                    *count.entry(gstr(s)).or_default() += n;
                    max = max.max(s);
                }
                let mut parts = Vec::new();
                let mut area = 0.0;
                for &s in SECTIONS.iter().rev() {
                    if let Some(&n) = count.get(&gstr(s)) {
                        parts.push(format!("{}x{}", gstr(n), gstr(s)));
                        area += n * std::f64::consts::PI * (cable_diameter(s) / 2.0).powi(2);
                    }
                }
                parts.push(format!("PE {}", gstr(max)));
                area += std::f64::consts::PI * (cable_diameter(max) / 2.0).powi(2);
                let inner = c.diameter * 0.8;
                (format!("{} mm2", parts.join(" + ")), r(area / (std::f64::consts::PI * (inner / 2.0).powi(2)) * 100.0, 1))
            }
        };
        out.wires.insert(t.e.id.clone(), entry);
    }
    out.circuits = circuits;
    out
}

/// By board, kind and number (`Sorted`)
pub fn sorted(list: &[Circuit]) -> Vec<&Circuit> {
    let mut v: Vec<&Circuit> = list.iter().collect();
    let key = |c: &Circuit| {
        let n: u32 = c.name.strip_prefix(c.kind.as_str()).and_then(|x| x.parse().ok()).unwrap_or(0);
        (c.board.clone(), KINDS.iter().position(|k| *k == c.kind).map_or(0, |i| i + 1), n, c.name.clone())
    };
    v.sort_by_key(|c| key(c));
    v
}

/// `Build`: remakes the program's circuits (the user's stay, what they feed is not taken), then `size`. How many.
pub fn build(p: &mut Project, ents: &[Entity], new_id: &mut dyn FnMut() -> String) -> usize {
    let m = Model::new(p, ents);
    let boards = m.boards();
    let mut circuits: Vec<Circuit> = circuits_of(p).into_iter().filter(|t| !t.auto).collect();
    let taken: std::collections::HashSet<String> = circuits.iter().flat_map(|t| t.members.iter().cloned()).collect();
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (k, t) in m.things.iter().enumerate() {
        if taken.contains(&t.e.id) || t.e.pts.is_empty() {
            continue;
        }
        let kind = t.kind_for();
        if kind.is_empty() {
            continue;
        }
        let key = match m.board_for(t, &boards) {
            Some(b) => format!("{b}|{kind}"),
            None => format!("-{}|{kind}", t.area_key()),
        };
        groups.entry(key).or_default().push(k);
    }
    let mut n = 0;
    for (key, list) in groups {
        let (board, kind) = key.split_once('|').unwrap();
        // the near ones together: by level, then the nearest to the one before
        let mut left = list.clone();
        let mut sorted: Vec<usize> = Vec::new();
        while !left.is_empty() {
            let pick = if sorted.is_empty() {
                let mut best = left[0];
                for &e in &left {
                    let (pe, pb) = (m.things[e].p, m.things[best].p);
                    if pe.y < pb.y - 0.5 || ((pe.y - pb.y).abs() <= 0.5 && pe.x + pe.z < pb.x + pb.z) {
                        best = e;
                    }
                }
                best
            } else {
                let last = m.things[*sorted.last().unwrap()].p;
                *left.iter().min_by(|&&a, &&b| {
                    let f = |e: usize| m.things[e].p.distance(last) + (m.things[e].p.y - last.y).abs() * 10.0;
                    f(a).total_cmp(&f(b))
                }).unwrap()
            };
            sorted.push(pick);
            left.retain(|&e| e != pick);
        }
        let limit = if kind == "IUG" { MAX_LIGHTS } else { MAX_OUTLETS };
        let mut cur: Vec<usize> = Vec::new();
        let (mut sum, mut count) = (0.0, 0);
        let mut add = |cur: &mut Vec<usize>, circuits: &mut Vec<Circuit>| {
            let mut i = 1;
            while circuits.iter().any(|t| t.name == format!("{kind}{i}")) {
                i += 1;
            }
            circuits.push(Circuit {
                id: new_id(),
                name: format!("{kind}{i}"),
                kind: kind.into(),
                auto: true,
                board: if board.starts_with('-') { String::new() } else { board.to_string() },
                members: cur.iter().map(|&e| m.things[e].e.id.clone()).collect(),
                area: cur.first().map(|&e| m.things[e].area_key()).unwrap_or_default(),
                phases: 1,
                ..Default::default()
            });
            cur.clear();
        };
        for e in sorted {
            let f = m.things[e].power();
            match kind {
                "ACU" => {
                    if !cur.is_empty() {
                        add(&mut cur, &mut circuits);
                        n += 1;
                    }
                    cur.push(e);
                    continue;
                }
                "TUE" | "HVAC" => {
                    if !cur.is_empty() && sum + f > TUE_VA {
                        add(&mut cur, &mut circuits);
                        n += 1;
                        sum = 0.0;
                    }
                    sum += f;
                }
                _ => {
                    if m.things[e].gender() == "ELECBOX" && m.things[e].box_kind() != "switch" {
                        count += 1;
                        if count > limit {
                            add(&mut cur, &mut circuits);
                            n += 1;
                            count = 1;
                        }
                    }
                }
            }
            cur.push(e);
        }
        if !cur.is_empty() {
            add(&mut cur, &mut circuits);
            n += 1;
        }
    }
    p.circuits = circuits.iter().filter_map(|t| serde_json::to_value(t).ok()).collect();
    n
}

/// Writes what `size` computed into the design: the circuits and each conduit's wires and fill. True if anything
/// changed.
pub fn apply(p: &mut Project, model: usize, s: &Sized) -> bool {
    let mut changed = false;
    let circuits: Vec<Value> = s.circuits.iter().filter_map(|t| serde_json::to_value(t).ok()).collect();
    if circuits != p.circuits {
        p.circuits = circuits;
        changed = true;
    }
    for e in p.models[model].entities.iter_mut() {
        let Some(ElementData::Conduit(mut c)) = e.element() else { continue };
        let Some((w, f)) = s.wires.get(&e.id) else { continue };
        if c.wires != *w || (c.fill - f).abs() > 1e-9 {
            c.wires = w.clone();
            c.fill = *f;
            e.set_element(&ElementData::Conduit(c));
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The base project's circuits and conduits as Gambas saved them, computed again here.
    #[test]
    fn size_as_gambas() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let ents = &p.models[0].entities;
        let s = size(&p, ents);
        let saved = circuits_of(&p);
        let mut bad = Vec::new();
        for (a, b) in s.circuits.iter().zip(&saved) {
            let same = |x: f64, y: f64| (x - y).abs() < 1e-6;
            if !(same(a.demand, b.demand) && same(a.current, b.current) && same(a.breaker, b.breaker) && same(a.section, b.section) && same(a.length, b.length) && same(a.cable, b.cable) && same(a.drop, b.drop) && a.phase == b.phase && a.problem == b.problem) {
                bad.push(format!("{}: rust {} {} {} {} {} {} {} {} '{}' / gambas {} {} {} {} {} {} {} {} '{}'", a.name, a.demand, a.current, a.breaker, a.section, a.length, a.cable, a.drop, a.phase, a.problem, b.demand, b.current, b.breaker, b.section, b.length, b.cable, b.drop, b.phase, b.problem));
            }
        }
        for e in ents {
            let Some(ElementData::Conduit(c)) = e.element() else { continue };
            let (w, fill) = s.wires.get(&e.id).cloned().unwrap_or_default();
            if c.wires != w || (c.fill - fill).abs() > 1e-6 {
                bad.push(format!("{}: rust '{w}' {fill} / gambas '{}' {}", e.id, c.wires, c.fill));
            }
        }
        for fd in &s.feeders {
            println!("{} {} -> {}: {} A {} mm2 {} m drop {}", fd.kind, fd.from, fd.to, fd.breaker, fd.section, fd.length, fd.drop);
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }

    /// Building the circuits again gives the ones Gambas made (all the program's), with the same members.
    #[test]
    fn build_as_gambas() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        if !f.exists() {
            return;
        }
        let (mut p, _) = sumi_file::load(&f).unwrap();
        let saved = circuits_of(&p);
        let ents = p.models[0].entities.clone();
        let mut k = 0;
        build(&mut p, &ents, &mut || {
            k += 1;
            format!("X{k}")
        });
        let made = circuits_of(&p);
        let key = |c: &Circuit| (c.name.clone(), c.kind.clone(), c.board.clone(), c.members.clone());
        let mut a: Vec<_> = made.iter().map(key).collect();
        let mut b: Vec<_> = saved.iter().map(key).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }
}

/// The Wiring tab's state: what `size` computed, kept for one revision of the design.
#[derive(Default)]
pub struct WiringUi {
    cache: Option<(u64, Sized)>,
    pub last: String,
}

impl super::App {
    pub(super) fn wiring_tab(&mut self, ui: &mut egui::Ui) {
        use egui_extras::{Column, TableBuilder};
        use sumi_i18n::{t, tf};
        let Some(d) = &mut self.doc else { return };
        let mut rebuild = false;
        ui.horizontal(|ui| {
            if ui.button(t("Build circuits")).on_hover_text(t("Remakes the program's circuits for every board (yours stay): lighting, general and special outlets, single loads, air conditioning")).clicked() {
                rebuild = true;
            }
            ui.label(t("The power wiring by AEA 90364: typical values, check them against your code."));
        });
        if rebuild {
            let ents = d.project.models[d.model].entities.clone();
            let mut ids = Vec::new();
            for _ in 0..200 {
                ids.push(d.new_id());
            }
            let mut it = ids.into_iter();
            let n = build(&mut d.project, &ents, &mut || it.next().unwrap_or_default());
            self.wiring_ui.last = tf("{0} circuits made by the program", &[&n.to_string()]);
            self.wiring_ui.cache = None;
            d.dirty = true;
        }
        if !self.wiring_ui.last.is_empty() {
            ui.label(&self.wiring_ui.last);
        }
        if self.wiring_ui.cache.as_ref().is_none_or(|c| c.0 != d.revision) {
            let s = size(&d.project, &d.project.models[d.model].entities);
            // what it computed goes into the design (Gambas' Refresh): the circuits and the conduits' wires
            if apply(&mut d.project, d.model, &s) {
                d.dirty = true;
            }
            self.wiring_ui.cache = Some((d.revision, s));
        }
        let Some((_, s)) = &self.wiring_ui.cache else { return };
        let label = |id: &str| -> String {
            match d.project.models[d.model].entities.iter().find(|e| e.id == id).and_then(|e| e.element()) {
                Some(ElementData::ElecBox(b)) if !b.label.is_empty() => format!("{} ({id})", b.label),
                _ => id.to_string(),
            }
        };
        let b = &s.building;
        ui.label(tf(
            "Building: {0} dwellings, {1} VA x {2} + common services {3} VA = {4} VA, {5}-phase, {6} A",
            &[&b.dwellings.to_string(), &format!("{:.0}", b.dwellings_demand), &gstr(b.coefficient), &format!("{:.0}", b.common_demand), &format!("{:.0}", b.demand), &b.phases.to_string(), &format!("{:.1}", b.current)],
        ));
        let mut problems: Vec<String> = Vec::new();
        for c in &s.circuits {
            if !c.problem.is_empty() {
                problems.push(format!("{}: {}", c.name, c.problem));
            }
        }
        for dw in &s.dwellings {
            for p in [&dw.problem, &dw.circuits_problem] {
                if !p.is_empty() {
                    problems.push(p.clone());
                }
            }
        }
        for f in &s.feeders {
            if !f.problem.is_empty() {
                problems.push(format!("{} {} -> {} ({:.0} VA, {} A): {}", t(if f.kind == "feeder" { "Feeder" } else { "Main line" }), f.from, f.to, f.demand, gstr(f.current), f.problem));
            }
        }
        for bd in &s.boards {
            if !bd.feeder_problem.is_empty() {
                problems.push(bd.feeder_problem.clone());
            }
            if bd.circuits > 12 {
                problems.push(format!("Board {} has {} circuits: add a secondary board", bd.board, bd.circuits));
            }
        }
        for (id, (_, fill)) in &s.wires {
            if *fill > MAX_FILL + 1e-6 {
                problems.push(format!("{id}: its wires fill {}% (more than {}%)", gstr(*fill), gstr(MAX_FILL)));
            }
        }
        let tables: Vec<(&str, Vec<&str>, Vec<Vec<String>>)> = vec![
            (
                "Circuits",
                vec!["Circuit", "Kind", "Board", "Feeds", "VA", "A", "Breaker A", "Wires", "Length m", "Cable m", "Drop %", "Phase", "By", "Problem"],
                sorted(&s.circuits)
                    .into_iter()
                    .map(|c| {
                        vec![
                            c.name.clone(),
                            t(kind_title(&c.kind)).to_string(),
                            label(&c.board),
                            c.members.len().to_string(),
                            format!("{:.0}", c.demand),
                            format!("{:.2}", c.current),
                            gstr(c.breaker),
                            format!("{}x{} + PE {}", if c.phases == 3 { 4 } else { 2 }, gstr(c.section), gstr(c.section)),
                            format!("{:.2}", c.length),
                            format!("{:.2}", c.cable),
                            format!("{:.2}", c.drop),
                            c.phase.clone(),
                            if c.auto { t("program").to_string() } else { t("you").to_string() },
                            c.problem.clone(),
                        ]
                    })
                    .collect(),
            ),
            (
                "Boards and their feeders",
                vec!["Board", "Apartment", "Circuits", "VA", "Phases", "Phase", "Fed by", "Wires", "Breaker A", "Length m", "Drop %"],
                s.boards
                    .iter()
                    .map(|bd| {
                        let f = bd.feeder.as_ref();
                        vec![
                            label(&bd.board),
                            area_title(&bd.area),
                            bd.circuits.to_string(),
                            format!("{:.0}", bd.demand),
                            bd.phases.to_string(),
                            if bd.phases == 3 { format!("L1 {:.0} / L2 {:.0} / L3 {:.0}", bd.lines[0], bd.lines[1], bd.lines[2]) } else { bd.phase.clone() },
                            f.map(|f| label(&f.from)).unwrap_or_default(),
                            f.map(|f| f.wires()).unwrap_or_default(),
                            f.map(|f| gstr(f.breaker)).unwrap_or_default(),
                            f.map(|f| format!("{:.2}", f.length)).unwrap_or_default(),
                            f.map(|f| format!("{:.2}", f.drop)).unwrap_or_default(),
                        ]
                    })
                    .collect(),
            ),
            (
                "Dwellings",
                vec!["Apartment", "Floor m2", "Grade", "Circuits", "Needed", "Circuits VA", "Demand VA", "Phases"],
                s.dwellings
                    .iter()
                    .map(|dw| {
                        vec![
                            area_title(&dw.area),
                            format!("{:.1}", dw.floor_area),
                            if dw.common { t("common services").to_string() } else { t(&dw.grade).to_string() },
                            dw.circuits.to_string(),
                            dw.circuits_needed.to_string(),
                            format!("{:.0}", dw.circuits_demand),
                            format!("{:.0}", dw.demand),
                            dw.phases.to_string(),
                        ]
                    })
                    .collect(),
            ),
        ];
        let avail = ui.available_height() - 60.0 - 18.0 * problems.len().min(6) as f32;
        let heights = [avail * 0.55, avail * 0.25, avail * 0.2];
        for (k, (title, headers, rows)) in tables.iter().enumerate() {
            ui.strong(t(title));
            ui.push_id(k, |ui| {
                TableBuilder::new(ui)
                    .max_scroll_height(heights[k].max(60.0))
                    .min_scrolled_height(heights[k].max(60.0).min(22.0 * rows.len() as f32 + 4.0))
                    .striped(true)
                    .resizable(true)
                    .auto_shrink([false, true])
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .columns(Column::initial(90.0).clip(true), headers.len() - 1)
                    .column(Column::remainder().clip(true))
                    .header(22.0, |mut h| {
                        for c in headers {
                            h.col(|ui| {
                                ui.strong(t(c));
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(20.0, rows.len(), |mut row| {
                            for c in &rows[row.index()] {
                                row.col(|ui| {
                                    ui.add(egui::Label::new(c).truncate());
                                });
                            }
                        });
                    });
            });
        }
        if !problems.is_empty() {
            ui.strong(t("What is missing or wrong"));
            egui::ScrollArea::vertical().id_salt("wiring problems").max_height(110.0).show(ui, |ui| {
                for p in &problems {
                    ui.colored_label(egui::Color32::from_rgb(230, 170, 60), p);
                }
            });
        }
    }
}
