//! What each installation still lacks and what is wrong with it, as Gambas' tabs and commands report it:
//! `Plumbing.Check`, `Hvac.Check`, `Electrical.Missing`.

use glam::DVec3;
use sumi_i18n::{t, tf};
use sumi_file::data::{ElementData, PlumbFixData};
use sumi_file::{Entity, Project};

fn p0(e: &Entity) -> DVec3 {
    e.points().next().map(DVec3::from).unwrap_or_default()
}

fn area_of(s: &str) -> String {
    let s = s.trim();
    if s.eq_ignore_ascii_case("none") { String::new() } else { s.to_string() }
}

fn area_title(a: &str) -> String {
    if a.is_empty() { t("The house").to_string() } else { a.into() }
}

/// `Plumbing.KindValues`' liters
fn liters(f: &PlumbFixData) -> f64 {
    if f.liters > 0.0 {
        return f.liters;
    }
    match f.kind.as_str() {
        "heater" => 80.0,
        "boiler" => 300.0,
        "tank" => 1000.0,
        "cistern" => 1500.0,
        "biodigester" => 1300.0,
        _ => 0.0,
    }
}

/// The level an element is on (`Plumbing.LevelOf`): the highest at or under it, else the lowest
fn level_name(p: &Project, y: f64) -> String {
    let mut lv: Vec<(&str, f64)> = p.levels.iter().map(|l| (l.name.as_str(), l.elevation)).collect();
    lv.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut best = lv.first().map(|l| l.0).unwrap_or("");
    for l in &lv {
        if l.1 <= y + 0.01 {
            best = l.0;
        }
    }
    best.to_string()
}

/// The daily consumption and the reserve on top and at the bottom (`Plumbing.Reserve`)
pub fn reserve(p: &Project) -> (f64, f64) {
    let setup = p.plumbing.clone().unwrap_or_default();
    let daily: f64 = setup["consumption"]
        .as_array()
        .map(|a| a.iter().map(|r| r["liters"].as_f64().unwrap_or(0.0) * r["count"].as_f64().unwrap_or(0.0)).sum())
        .unwrap_or(0.0);
    match setup["supply"].as_str().unwrap_or("top") {
        "bottom" => (0.0, daily),
        "combined" => (daily / 3.0, daily * 2.0 / 3.0),
        _ => (daily, 0.0),
    }
}

/// `Plumbing.Check`
pub fn plumbing(p: &Project, ents: &[Entity]) -> Vec<String> {
    let mut a = Vec::new();
    let fix: Vec<(&Entity, PlumbFixData)> = ents
        .iter()
        .filter_map(|e| match e.element() {
            Some(ElementData::PlumbFix(f)) if e.entity == "PLUMBFIX" && e.points().next().is_some() && !crate::app::tabs::is_hvac_kind(&f.kind) => Some((e, f)),
            _ => None,
        })
        .collect();
    let ducts: Vec<&Entity> = ents
        .iter()
        .filter(|e| e.entity == "DUCT" && e.points().next().is_some())
        .filter(|e| matches!(e.element(), Some(ElementData::Duct(d)) if !matches!(d.usage.to_lowercase().as_str(), "cables" | "air")))
        .collect();
    if fix.is_empty() && ducts.is_empty() {
        return a;
    }
    let setup = p.plumbing.clone().unwrap_or_default();
    let get = |k: &str, d: &str| setup[k].as_str().unwrap_or(d).to_string();
    let (supply, hot, sewage) = (get("supply", "top"), get("hot_water", "individual"), get("sewage", "network"));
    let bidet = setup["bidet"].as_bool().unwrap_or(false);
    let how_many = |kind: &str, area: Option<&str>| fix.iter().filter(|(_, f)| f.kind == kind && area.is_none_or(|x| area_of(&f.area) == x)).count();
    let held = |kind: &str| fix.iter().filter(|(_, f)| f.kind == kind).map(|(_, f)| liters(f)).sum::<f64>();
    let (r_top, r_bottom) = reserve(p);
    // the water
    if supply != "bottom" && how_many("tank", None) == 0 {
        a.push(t("The water comes from a top tank: place it on the roof").to_string());
    }
    if supply != "top" {
        if how_many("cistern", None) == 0 {
            a.push(t("The water is pumped from a cistern: place it at the bottom").to_string());
        }
        if how_many("pump", None) == 0 {
            a.push(t("The cistern needs its pump").to_string());
        }
    }
    if r_top > 0.0 && how_many("tank", None) > 0 && held("tank") < r_top - 0.5 {
        a.push(tf("The top tanks hold {0} L and the reserve up there is {1} L", &[&format!("{:.0}", held("tank")), &format!("{r_top:.0}")]));
    }
    if r_bottom > 0.0 && how_many("cistern", None) > 0 && held("cistern") < r_bottom - 0.5 {
        a.push(tf("The cisterns hold {0} L and the reserve down there is {1} L", &[&format!("{:.0}", held("cistern")), &format!("{r_bottom:.0}")]));
    }
    // the hot water
    let uses_hot = |k: &str| matches!(k, "bidet" | "basin" | "shower" | "bathtub" | "sink" | "laundry");
    let mut areas: Vec<String> = Vec::new();
    for (_, f) in &fix {
        let x = area_of(&f.area);
        if !areas.contains(&x) {
            areas.push(x);
        }
    }
    areas.sort();
    if fix.iter().any(|(_, f)| uses_hot(&f.kind)) {
        if hot == "central" {
            if how_many("boiler", None) == 0 {
                a.push(t("Hot water is central: place the boiler").to_string());
            }
        } else if hot == "individual" {
            for x in &areas {
                let wants = fix.iter().any(|(_, f)| area_of(&f.area) == *x && uses_hot(&f.kind));
                if wants && how_many("heater", Some(x)) == 0 {
                    a.push(tf("{0} has no water heater", &[&area_title(x)]));
                }
            }
        }
    }
    // the served water
    if fix.iter().any(|(_, f)| crate::pipes::is_sanitary(&f.kind)) {
        if sewage == "network" {
            if how_many("network", None) == 0 {
                a.push(t("Served water goes to the sewer network: place the connection").to_string());
            }
        } else {
            if how_many("biodigester", None) == 0 {
                a.push(t("Served water goes to a biodigester: place it").to_string());
            }
            if how_many("bed", None) == 0 {
                a.push(t("The biodigester needs its nitrifying bed").to_string());
            }
        }
    }
    // the bathrooms
    if bidet {
        for (e, f) in &fix {
            if f.kind != "toilet" {
                continue;
            }
            let q = p0(e);
            let has = fix.iter().any(|(o, g)| {
                let r = p0(o);
                g.kind == "bidet" && (r.y - q.y).abs() <= 0.5 && ((r.x - q.x).powi(2) + (r.z - q.z).powi(2)).sqrt() <= 2.5
            });
            if !has {
                a.push(tf("The bathroom of toilet {0} ({1}) has no bidet", &[&e.id, &level_name(p, q.y)]));
            }
        }
    }
    // a duct on every storey with fixtures
    let mut seen: Vec<String> = Vec::new();
    for (e, f) in &fix {
        if !crate::pipes::is_sanitary(&f.kind) {
            continue;
        }
        let lv = level_name(p, p0(e).y);
        if lv.is_empty() || seen.contains(&lv) {
            continue;
        }
        seen.push(lv.clone());
        if !ducts.iter().any(|o| crate::pipes::duct_at(o, p0(e).y)) {
            a.push(tf("{0} has fixtures and no duct for their pipes", &[&lv]));
        }
    }
    // what is wrong
    for (e, f) in &fix {
        if !f.problem.is_empty() {
            a.push(format!("{}: {}", e.id, f.problem));
        }
    }
    for o in &ducts {
        if let Some(ElementData::Duct(d)) = o.element() {
            if !d.problem.is_empty() {
                a.push(format!("{}: {}", o.id, d.problem));
            }
        }
    }
    a
}

/// `Hvac.OutdoorKinds`
pub fn outdoor_kinds(kind: &str) -> &'static [&'static str] {
    match kind {
        "split" | "cassette" | "ducted" => &["condenser"],
        "fancoil" => &["chiller", "heatboiler"],
        "radiator" | "manifold" => &["heatboiler"],
        _ => &[],
    }
}

/// `Hvac.Check`
pub fn hvac(ents: &[Entity]) -> Vec<String> {
    let mut a = Vec::new();
    let index: std::collections::HashMap<&str, usize> = ents.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
    let units: Vec<(&Entity, PlumbFixData)> = ents
        .iter()
        .filter_map(|e| match e.element() {
            Some(ElementData::PlumbFix(f)) if e.entity == "PLUMBFIX" && e.points().next().is_some() && crate::app::tabs::is_hvac_kind(&f.kind) => Some((e, f)),
            _ => None,
        })
        .collect();
    let outdoor_of = |f: &PlumbFixData| -> Option<String> {
        let id = f.outdoor.as_str();
        if id.is_empty() || id.eq_ignore_ascii_case("none") {
            return None;
        }
        let o = &ents[*index.get(id)?];
        match o.element() {
            Some(ElementData::PlumbFix(g)) if crate::app::tabs::is_hvac_kind(&g.kind) => Some(id.to_string()),
            _ => None,
        }
    };
    let title = |k: &str| t(crate::app::tabs::kind_title(k, "")).to_string();
    for (e, f) in units.iter().filter(|(e, _)| !e.id.contains('~')) {
        if !f.problem.is_empty() {
            a.push(format!("{}: {}", e.id, f.problem));
        }
        let ok = outdoor_kinds(&f.kind);
        if !ok.is_empty() && outdoor_of(f).is_none() {
            if !f.outdoor.is_empty() && !f.outdoor.eq_ignore_ascii_case("none") {
                a.push(tf("{0} {1}: its outdoor unit is gone ({2})", &[&title(&f.kind), &e.id, &f.outdoor]));
            } else {
                a.push(tf("{0} {1} has no {2} yet", &[&title(&f.kind), &e.id, &ok.join(" or ")]));
            }
        }
        if f.power <= 0.0 && !matches!(f.kind.as_str(), "radiator" | "manifold" | "grille" | "diffuser") {
            a.push(tf("{0} {1} has no electrical power set: the wiring will need it", &[&title(&f.kind), &e.id]));
        }
    }
    // an outdoor unit with less capacity than its indoor ones
    for (o, g) in units.iter().filter(|(e, _)| !e.id.contains('~')) {
        if !matches!(g.kind.as_str(), "condenser" | "chiller" | "heatboiler") || g.cooling <= 0.0 {
            continue;
        }
        let sum: f64 = units.iter().filter(|(_, f)| outdoor_of(f).as_deref() == Some(o.id.as_str())).map(|(_, f)| f.cooling).sum();
        if sum > g.cooling * 1.3 + 1e-9 {
            a.push(format!(
                "{} {}: its indoor units add up to {} kW of cooling, over 130% of its {} kW",
                title(&g.kind),
                o.id,
                fmt2(sum),
                fmt2(g.cooling)
            ));
        }
    }
    a
}

/// Gambas' `Format$(x, "0.##")`
fn fmt2(x: f64) -> String {
    let s = format!("{:.2}", x);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `Hvac.OutdoorProblem`: "" or why its outdoor unit can't be that
pub fn outdoor_problem(ents: &[Entity], f: &PlumbFixData) -> String {
    let id = f.outdoor.as_str();
    if id.is_empty() || id.eq_ignore_ascii_case("none") {
        return String::new();
    }
    let title = t(crate::app::tabs::kind_title(&f.kind, "")).to_lowercase();
    if !crate::app::tabs::is_hvac_kind(&f.kind) {
        return t("Only HVAC units have an outdoor unit").to_string();
    }
    let ok = outdoor_kinds(&f.kind);
    if ok.is_empty() {
        return tf("A {0} is not served by an outdoor unit", &[&title]);
    }
    let Some(o) = ents.iter().find(|e| e.id == id) else { return tf("Unknown outdoor unit {0}", &[&id]) };
    match o.element() {
        Some(ElementData::PlumbFix(g)) if crate::app::tabs::is_hvac_kind(&g.kind) && ok.contains(&g.kind.as_str()) => String::new(),
        _ => tf("A {0} is served by a {1}: {2} is not one", &[&title, &ok.join(" or "), &id]),
    }
}

/// For each apartment and level with power boxes (in the boxes' order), what it lacks before its conduits
/// (`Electrical.Info`'s areas, `Electrical.Missing`): (apartment, level, "" or what)
pub fn electrical(p: &Project, ents: &[Entity]) -> Vec<(String, String, String)> {
    let boxes: Vec<(String, String, String)> = ents
        .iter()
        .filter_map(|e| match e.element() {
            Some(ElementData::ElecBox(b)) if e.entity == "ELECBOX" && e.points().next().is_some() && (b.system.is_empty() || b.system == "power") => {
                Some((area_of(&b.area), level_name(p, p0(e).y), b.kind))
            }
            _ => None,
        })
        .collect();
    let mut areas: Vec<&str> = Vec::new();
    for b in &boxes {
        if !areas.contains(&b.0.as_str()) {
            areas.push(&b.0);
        }
    }
    let mut out: Vec<(String, String, String)> = Vec::new();
    for (area, level, _) in &boxes {
        if out.iter().any(|o| o.0 == *area && o.1 == *level) {
            continue;
        }
        let missing = if !boxes.iter().any(|b| b.2 == "main" && b.0 == *area) {
            tf("{0} has no main board yet: place it before the conduits", &[&area_title(area)])
        } else if areas.len() > 1 && !boxes.iter().any(|b| b.2 == "storey" && b.1 == *level) {
            tf("Several apartments: {0} needs a storey distribution box before the conduits", &[&level])
        } else {
            String::new()
        };
        out.push((area.clone(), level.clone(), missing));
    }
    out
}

/// The low-current systems (`LowCurrent.Systems`), the shared boxes' last
pub const LOW_SYSTEMS: [&str; 10] = ["alarm", "fire", "cctv", "data", "intercom", "tv", "audio", "access", "automation", "low"];

pub fn low_title(s: &str) -> &str {
    match s {
        "alarm" => "Alarm",
        "fire" => "Fire detection",
        "cctv" => "CCTV",
        "data" => "Data / internet",
        "intercom" => "Intercom",
        "tv" => "TV",
        "audio" => "Audio",
        "access" => "Access control",
        "automation" => "Home automation",
        "low" => "Shared boxes",
        "power" => "Power",
        _ => s,
    }
}

/// A box's or unit's system (`Electrical.SystemOf`): its own, "" being power; an HVAC unit's "hvac"
pub fn system_of(e: &Entity) -> String {
    match e.element() {
        Some(ElementData::ElecBox(b)) => if b.system.is_empty() { "power".into() } else { b.system },
        Some(ElementData::PlumbFix(_)) => "hvac".into(),
        _ => String::new(),
    }
}

/// A system's head end (`LowCurrent.HeadKind`): its first kind; none for power and the shared boxes
pub fn head_kind(s: &str) -> &'static str {
    if s == "low" || !LOW_SYSTEMS.contains(&s) {
        return "";
    }
    crate::tools::low_kinds(s).first().copied().unwrap_or("")
}

/// `LowCurrent.JoinProblem`: whether a conduit may join these two
pub fn join_problem(a: &Entity, b: &Entity) -> String {
    let (sa, sb) = (system_of(a), system_of(b));
    if sa == "hvac" || sb == "hvac" {
        if sa != sb {
            return t("A conduit joins electrical boxes; an HVAC line joins units: not one with the other").to_string();
        }
        let unit = |e: &Entity| matches!(e.element(), Some(ElementData::PlumbFix(f)) if crate::app::tabs::is_hvac_kind(&f.kind));
        if !unit(a) && !unit(b) {
            return t("A line starts or ends on an HVAC unit").to_string();
        }
        return String::new();
    }
    if sa == sb {
        return String::new();
    }
    if sa == "power" || sb == "power" {
        return tf("Power and low currents never share a conduit: {0} is {1} and {2} is {3}", &[&a.id, &t(low_title(&sa)).to_lowercase(), &b.id, &t(low_title(&sb)).to_lowercase()]);
    }
    if sa == "fire" || sb == "fire" {
        return t("Fire detection goes in its own conduits and boxes: use a pass box of the fire system").to_string();
    }
    if sa == "low" || sb == "low" {
        return String::new();
    }
    tf("{0} and {1} are different systems: join them through a shared pass box (system low, kind pass)", &[&t(low_title(&sa)), &t(low_title(&sb))])
}

/// One low-current system in use (`LowCurrent.Report`)
pub struct LowSystem {
    pub system: String,
    pub devices: usize,
    pub head: String,
    pub has_head: bool,
    pub not_reached: Vec<String>,
    pub missing: String,
    pub conduits: usize,
    pub length: f64,
}

/// The systems in use: devices, head end, the devices that don't reach it through conduits and boxes (shared ones
/// carry), conduits and their length
pub fn low_report(ents: &[Entity]) -> Vec<LowSystem> {
    let boxes: Vec<(&Entity, String, String)> = ents
        .iter()
        .filter_map(|e| match e.element() {
            Some(ElementData::ElecBox(b)) if e.entity == "ELECBOX" && e.points().next().is_some() => Some((e, if b.system.is_empty() { "power".to_string() } else { b.system }, b.kind)),
            _ => None,
        })
        .collect();
    let conduits: Vec<(&Entity, sumi_file::data::ConduitData)> = ents
        .iter()
        .filter_map(|e| match e.element() {
            Some(ElementData::Conduit(c)) if e.entity == "CONDUIT" => Some((e, c)),
            _ => None,
        })
        .collect();
    let sys_of: std::collections::HashMap<&str, &str> = boxes.iter().map(|(e, s, _)| (e.id.as_str(), s.as_str())).collect();
    let mut next: std::collections::HashMap<&str, Vec<&str>> = Default::default();
    for (e, c) in &conduits {
        if e.id.contains('~') {
            continue;
        }
        next.entry(c.from_id.as_str()).or_default().push(c.to_id.as_str());
        next.entry(c.to_id.as_str()).or_default().push(c.from_id.as_str());
    }
    let mut out = Vec::new();
    for s in LOW_SYSTEMS {
        let head = head_kind(s);
        let n = boxes.iter().filter(|b| b.1 == s).count();
        let heads = boxes.iter().filter(|b| b.1 == s && !head.is_empty() && b.2 == head).count();
        let mine: Vec<&(&Entity, sumi_file::data::ConduitData)> = conduits.iter().filter(|(_, c)| c.system == s).collect();
        if n == 0 && mine.is_empty() {
            continue;
        }
        // LowCurrent.NotReached: from the head ends through conduits and boxes of the system or shared ones
        let mut not = Vec::new();
        if !head.is_empty() {
            let mut seen: std::collections::HashSet<&str> = Default::default();
            let mut todo: Vec<&str> = Vec::new();
            for (e, bs, k) in &boxes {
                if !e.id.contains('~') && bs == s && k == head {
                    seen.insert(e.id.as_str());
                    todo.push(e.id.as_str());
                }
            }
            while let Some(id) = todo.pop() {
                for o in next.get(id).into_iter().flatten() {
                    if seen.contains(o) {
                        continue;
                    }
                    let Some(os) = sys_of.get(o) else { continue };
                    if *os != s && *os != "low" {
                        continue;
                    }
                    seen.insert(o);
                    todo.push(o);
                }
            }
            for (e, bs, k) in &boxes {
                if !e.id.contains('~') && bs == s && k != head && !seen.contains(e.id.as_str()) {
                    not.push(e.id.clone());
                }
            }
        }
        let head_title = t(crate::app::tabs::kind_title(head, s)).to_lowercase();
        let missing = if !head.is_empty() && heads == 0 {
            tf("{0} has no {1} yet: place it before its conduits", &[&t(low_title(s)), &head_title])
        } else if !not.is_empty() {
            tf("{0}: {1} device(s) don't reach the {2} by conduits", &[&t(low_title(s)), &not.len(), &head_title])
        } else {
            String::new()
        };
        out.push(LowSystem {
            system: s.into(),
            devices: n,
            head: head.into(),
            has_head: head.is_empty() || heads > 0,
            not_reached: not,
            missing,
            conduits: mine.len(),
            length: (mine.iter().map(|(_, c)| c.length).sum::<f64>() * 1e4).round() / 1e4,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gambas' own reports (its PLUMBING, HVAC and ELECTRICAL commands, run on the same files: checks-gambas.json),
    /// numbers compared with a dot (Gambas ran with decimal commas)
    #[test]
    fn checks_as_gambas() {
        sumi_i18n::set(sumi_i18n::Lang::En);
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check");
        let Ok(text) = std::fs::read_to_string(dir.join("checks-gambas.json")) else { return };
        let g: serde_json::Value = serde_json::from_str(&text).unwrap();
        let norm = |s: &str| {
            let b: Vec<char> = s.chars().collect();
            (0..b.len()).map(|i| if b[i] == ',' && i > 0 && i + 1 < b.len() && b[i - 1].is_ascii_digit() && b[i + 1].is_ascii_digit() { '.' } else { b[i] }).collect::<String>()
        };
        let strs = |v: &serde_json::Value| -> Vec<String> { v.as_array().map(|a| a.iter().map(|x| norm(x.as_str().unwrap_or(""))).collect()).unwrap_or_default() };
        let files = [("base", std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj")), ("hotel", dir.join("hotel016-v48.designer-proj"))];
        let mut bad = Vec::new();
        for (name, f) in files {
            if !f.exists() {
                continue;
            }
            let (p, _) = sumi_file::load(&f).unwrap();
            let d = crate::doc::Doc::from_project(p);
            let (p, ents) = (&d.project, d.entities());
            let cmp = |what: &str, mine: Vec<String>, theirs: Vec<String>, bad: &mut Vec<String>| {
                if mine != theirs {
                    let only_mine: Vec<&String> = mine.iter().filter(|x| !theirs.contains(x)).take(4).collect();
                    let only_theirs: Vec<&String> = theirs.iter().filter(|x| !mine.contains(x)).take(4).collect();
                    bad.push(format!("{name} {what}: rust {} / gambas {}\n  only rust {only_mine:?}\n  only gambas {only_theirs:?}", mine.len(), theirs.len()));
                }
            };
            if let Some(v) = g.get(format!("{name} PLUMBING")).and_then(|x| x.get("missing")) {
                cmp("plumbing", plumbing(p, ents), strs(v), &mut bad);
            }
            if let Some(v) = g.get(format!("{name} HVAC")).and_then(|x| x.get("missing")) {
                cmp("hvac", hvac(ents), strs(v), &mut bad);
            }
            if let Some(v) = g.get(format!("{name} ELECTRICAL")).and_then(|x| x.get("systems")) {
                let theirs: Vec<String> = v.as_array().unwrap().iter().map(|a| format!("{}|{}|{}|{}|{}|{}", a["system"].as_str().unwrap(), a["devices"], a["has_head"], a["not_reached"].as_array().unwrap().len(), norm(a["missing"].as_str().unwrap_or("")), a["conduits"])).collect();
                let mine: Vec<String> = low_report(ents).iter().map(|x| format!("{}|{}|{}|{}|{}|{}", x.system, x.devices, x.has_head, x.not_reached.len(), x.missing, x.conduits)).collect();
                cmp("low currents", mine, theirs, &mut bad);
            }
            if let Some(v) = g.get(format!("{name} ELECTRICAL")).and_then(|x| x.get("areas")) {
                let theirs: Vec<String> = v.as_array().unwrap().iter().map(|a| format!("{}|{}|{}", a["area"].as_str().unwrap_or(""), a["level"].as_str().unwrap_or(""), a["missing"].as_str().unwrap_or(""))).collect();
                let mine: Vec<String> = electrical(p, ents).into_iter().map(|(a, l, m)| format!("{a}|{l}|{m}")).collect();
                cmp("electrical", mine, theirs, &mut bad);
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }
}
