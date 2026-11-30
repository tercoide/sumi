//! What the building consumes, before the wiring (`Loads.module`): a device is the outlet feeding it (an ELECBOX
//! with its device, power and phases); HVAC units, fixtures and lifts with power count too. Each room use has its
//! typical outlets (`Proposal`); what a room lacks can be placed on its walls, on its side, where they fit.

use glam::{DVec2, DVec3};
use sumi_file::data::{ElecBoxData, ElementData};
use sumi_file::model::Room;
use sumi_file::{Entity, Project};

/// The catalog: device, title, outlet kind, W, phases, outlet height (typical values for the user to check)
pub const CATALOG: [(&str, &str, &str, f64, i64, f64); 18] = [
    ("general", "General-use outlet", "outlet", 0.0, 1, 0.30),
    ("counter", "Counter outlet", "outlet", 0.0, 1, 1.10),
    ("basin", "Bathroom outlet", "outlet", 0.0, 1, 1.10),
    ("fridge", "Refrigerator", "outlet", 300.0, 1, 0.60),
    ("microwave", "Microwave oven", "outlet", 1200.0, 1, 1.10),
    ("hood", "Extractor hood", "outlet", 200.0, 1, 2.00),
    ("tv", "TV", "outlet", 150.0, 1, 0.30),
    ("computer", "Computer", "outlet", 300.0, 1, 0.30),
    ("printer", "Printer", "outlet", 100.0, 1, 0.30),
    ("oven", "Electric oven", "special", 2500.0, 1, 0.60),
    ("cooktop", "Electric cooktop", "special", 6000.0, 1, 0.60),
    ("dishwasher", "Dishwasher", "special", 2000.0, 1, 0.30),
    ("washer", "Washing machine", "special", 2200.0, 1, 0.60),
    ("dryer", "Tumble dryer", "special", 2500.0, 1, 0.60),
    ("waterheater", "Electric water heater", "single", 2000.0, 1, 1.80),
    ("pump", "Pump", "single", 750.0, 1, 1.20),
    ("gate", "Gate motor", "single", 500.0, 1, 1.20),
    ("lift", "Lift", "single", 7500.0, 3, 1.50),
];

fn row(device: &str) -> Option<&'static (&'static str, &'static str, &'static str, f64, i64, f64)> {
    CATALOG.iter().find(|r| r.0 == device)
}

pub fn device_title(d: &str) -> &str {
    row(d).map(|r| r.1).unwrap_or(d)
}

fn device_kind(d: &str) -> &'static str {
    row(d).map(|r| r.2).unwrap_or("outlet")
}

/// The typical outlets of a room use (with repeats)
pub fn proposal(usage: &str) -> Vec<&'static str> {
    match usage {
        "bedroom" => vec!["general", "general", "general"],
        "living" | "meeting" => vec!["general", "general", "general", "general", "tv"],
        "dining" => vec!["general", "general"],
        "kitchen" => vec!["counter", "counter", "fridge", "microwave", "hood", "oven", "dishwasher"],
        "bathroom" => vec!["basin"],
        "toilet" | "stairs" => vec![],
        "laundry" => vec!["washer", "dryer", "general"],
        "office" => vec!["general", "general", "general", "general", "computer", "printer"],
        "garage" => vec!["general", "gate"],
        "shop" => vec!["general", "general", "general", "general"],
        _ => vec!["general"],
    }
}

/// What an outlet feeds: its device, "general" for a general one without device, "" if not an outlet
/// (`DeviceOf`)
pub fn device_of(e: &Entity) -> String {
    let Some(ElementData::ElecBox(b)) = e.element() else { return String::new() };
    if !(b.system.is_empty() || b.system == "power") || !matches!(b.kind.as_str(), "outlet" | "special" | "single") {
        return String::new();
    }
    if !b.device.is_empty() {
        return b.device;
    }
    if b.kind == "outlet" { "general".into() } else { b.kind }
}

/// An entity's power, W (`PowerOf`)
pub fn power_of(e: &Entity) -> f64 {
    match e.element() {
        Some(ElementData::ElecBox(b)) => b.power,
        Some(ElementData::PlumbFix(f)) => f.power,
        Some(ElementData::Lift(l)) => l.power,
        _ => 0.0,
    }
}

pub fn is_load(e: &Entity) -> bool {
    !device_of(e).is_empty() || (matches!(e.entity.as_str(), "PLUMBFIX" | "LIFT") && power_of(e) > 0.0)
}

fn level_of(p: &Project, y: f64) -> Option<(String, f64)> {
    let mut lv: Vec<(String, f64)> = p.levels.iter().map(|l| (l.name.clone(), l.elevation)).collect();
    lv.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut best = lv.first().cloned();
    for l in lv {
        if l.1 <= y + 0.01 {
            best = Some(l);
        }
    }
    best
}

fn members<'a>(ents: &'a [Entity], index: &std::collections::HashMap<&str, usize>, r: &Room) -> Vec<&'a Entity> {
    r.members.iter().filter_map(|id| index.get(id.as_str()).map(|&i| &ents[i])).collect()
}

/// A room's level: the lowest of its members' (`Rooms.LevelOf`)
fn room_level(p: &Project, ms: &[&Entity]) -> Option<(String, f64)> {
    ms.iter().filter_map(|e| e.points().next()).filter_map(|q| level_of(p, q[1])).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// How many times a repeated floor copies the room (`Rooms.Copies`)
fn copies(p: &Project, lv: &Option<(String, f64)>) -> usize {
    let Some((name, _)) = lv else { return 0 };
    p.floors.iter().find(|f| f.levels.len() > 1 && f.levels[0] == *name).map(|f| f.levels.len() - 1).unwrap_or(0)
}

#[allow(dead_code)] // the rest is for the assistant's power_loads
pub struct RoomLoads {
    pub room: String,
    pub usage: String,
    pub area: String,
    pub copies: usize,
    /// (id, what, device, power)
    pub loads: Vec<(String, String, String, f64)>,
    pub power: f64,
    pub power_with_copies: f64,
    pub missing: Vec<String>,
}

#[allow(dead_code)]
pub struct Info {
    pub rooms: Vec<RoomLoads>,
    /// apartment ("none" without one) -> power with copies
    pub areas: Vec<(String, f64)>,
    pub loose: Vec<(String, String, String, f64)>,
    pub loose_power: f64,
    pub power: f64,
}

fn round10(x: f64) -> f64 {
    (x / 10.0).round() * 10.0
}

fn what(e: &Entity) -> String {
    match e.element() {
        Some(ElementData::Lift(_)) => "Lift".into(),
        Some(ElementData::PlumbFix(f)) => crate::app::tabs::kind_title(&f.kind, "").to_string(),
        Some(ElementData::ElecBox(b)) => crate::app::tabs::kind_title(&b.kind, "power").to_string(),
        _ => String::new(),
    }
}

/// What a room lacks of its use's typical outlets (`MissingOf`)
pub fn missing_of(ms: &[&Entity], usage: &str) -> Vec<String> {
    let mut want: Vec<String> = proposal(usage).into_iter().map(String::from).collect();
    for e in ms {
        let s = device_of(e);
        if let Some(k) = want.iter().position(|w| *w == s) {
            want.remove(k);
        }
    }
    want
}

/// Every room's loads, per apartment and the building's, with what is in no room (`Loads.Info`)
pub fn info(p: &Project, ents: &[Entity]) -> Info {
    let index: std::collections::HashMap<&str, usize> = ents.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
    // Rooms.Sorted: by level, then name
    let mut order: Vec<(String, &Room)> = p
        .rooms
        .iter()
        .map(|r| {
            let f = room_level(p, &members(ents, &index, r)).map(|l| l.1 + 1e6).unwrap_or(2e6);
            (format!("{:014.3}|{}", f, r.name), r)
        })
        .collect();
    order.sort_by(|a, b| a.0.cmp(&b.0));
    let mut rooms = Vec::new();
    let mut areas: Vec<(String, f64)> = Vec::new();
    let mut total = 0.0;
    for (_, r) in order {
        let ms = members(ents, &index, r);
        let n = copies(p, &room_level(p, &ms));
        let loads: Vec<(String, String, String, f64)> = ms
            .iter()
            .filter(|e| is_load(e))
            .map(|e| {
                let dev = match e.element() {
                    Some(ElementData::Lift(_)) => "lift".into(),
                    Some(ElementData::PlumbFix(f)) => f.kind,
                    _ => device_of(e),
                };
                (e.id.clone(), what(e), dev, power_of(e))
            })
            .collect();
        let sum: f64 = loads.iter().map(|l| l.3).sum();
        let with = round10(sum * (1 + n) as f64);
        let a = if r.area.is_empty() { "none".to_string() } else { r.area.clone() };
        match areas.iter_mut().find(|x| x.0 == a) {
            Some(x) => x.1 += with,
            None => areas.push((a, with)),
        }
        total += with;
        rooms.push(RoomLoads {
            room: r.name.clone(),
            usage: r.usage.clone(),
            area: r.area.clone(),
            copies: n,
            loads,
            power: round10(sum),
            power_with_copies: with,
            missing: missing_of(&ms, &r.usage),
        });
    }
    // Rooms.RoomOf goes by the original id (a copy's id~k belongs to its original's room)
    let in_room: std::collections::HashSet<&str> = p.rooms.iter().flat_map(|r| r.members.iter().map(|s| s.as_str())).collect();
    let loose: Vec<(String, String, String, f64)> = ents
        .iter()
        .filter(|e| is_load(e) && !in_room.contains(e.id.split('~').next().unwrap_or("")))
        .map(|e| (e.id.clone(), what(e), device_of(e), power_of(e)))
        .collect();
    let lp: f64 = loose.iter().map(|l| l.3).sum();
    total += lp;
    Info { rooms, areas, loose, loose_power: round10(lp), power: round10(total) }
}

/// The boxes that put a room's missing outlets on its walls, spread along them on the room's side where they fit
/// (not on an opening nor on another box) (`Loads.Place`), and what had no room.
pub fn place(d: &mut crate::doc::Doc, room: &str) -> (Vec<Entity>, Vec<String>) {
    let (boxes, skipped) = place_data(d, room);
    let out = boxes
        .into_iter()
        .map(|(q, b)| {
            let mut e = crate::tools::base_entity("ELECBOX", "Electrical/Power", d.new_id(), &[q]);
            e.set_element(&ElementData::ElecBox(b));
            e
        })
        .collect();
    (out, skipped)
}

fn place_data(d: &crate::doc::Doc, room: &str) -> (Vec<(DVec3, ElecBoxData)>, Vec<String>) {
    let (p, ents) = (&d.project, d.entities());
    let mut skipped = Vec::new();
    let Some(r) = p.rooms.iter().find(|r| r.name == room) else { return (vec![], vec![format!("No room {room}")]) };
    let index: std::collections::HashMap<&str, usize> = ents.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
    let ms = members(ents, &index, r);
    let want = missing_of(&ms, &r.usage);
    if want.is_empty() {
        return (vec![], skipped);
    }
    let walls: Vec<&Entity> = ms.iter().copied().filter(|e| e.entity == "WALL" && crate::tools::wall_frame(e).is_some()).collect();
    // Rooms.Center: the middle of the box of what it holds, at its level
    let all: Vec<DVec3> = ms.iter().flat_map(|e| e.points().map(DVec3::from)).collect();
    if walls.is_empty() || all.is_empty() {
        skipped.push(format!("{} has no walls: add its walls to the room", r.name));
        return (vec![], skipped);
    }
    let (lo, hi) = all.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), q| (a.min(*q), b.max(*q)));
    let c = DVec2::new((lo.x + hi.x) / 2.0, (lo.z + hi.z) / 2.0);
    let lens: Vec<f64> = walls.iter().map(|w| (crate::tools::wall_frame(w).unwrap().2 - 0.6).max(0.0)).collect();
    let total: f64 = lens.iter().sum();
    let router = crate::route::Router::new(p, ents);
    // the boxes already on those walls, and the ones placed here
    let mut placed: Vec<(String, String, f64, f64, [f64; 2])> = Vec::new(); // host, side, along, height, size
    for e in ents {
        if let Some(ElementData::ElecBox(b)) = e.element() {
            let s = crate::tools::box_values(&b.kind);
            let low = !b.system.is_empty() && b.system != "power";
            let s = if low { crate::tools::low_values(&b.kind) } else { s };
            placed.push((b.host.clone(), b.side.clone(), b.along, b.height, [if b.width > 0.0 { b.width } else { s.0 }, if b.tall > 0.0 { b.tall } else { s.1 }]));
        }
    }
    let mut out = Vec::new();
    for (j, dev) in want.iter().enumerate() {
        let kind = device_kind(dev);
        let (w0, t0, _, _) = crate::tools::box_values(kind);
        let height = row(dev).map(|r| r.5).unwrap_or(0.3);
        let mut at = (j as f64 + 0.5) / want.len() as f64 * total;
        let mut iw = 0;
        while iw + 1 < walls.len() && at > lens[iw] {
            at -= lens[iw];
            iw += 1;
        }
        let mut done = false;
        'walls: for k in 0..walls.len() {
            let w = walls[(iw + k) % walls.len()];
            let (o, u, l) = crate::tools::wall_frame(w).unwrap();
            let Some(ElementData::Wall(wd)) = w.element() else { continue };
            let side = if u.perp_dot(c - DVec2::new(o.x, o.z)) < 0.0 { "B" } else { "A" };
            for i in 0..=80 {
                let s = if k == 0 {
                    0.3 + at + if i % 2 == 1 { 1.0 } else { -1.0 } * ((i + 1) / 2) as f64 * 0.15
                } else {
                    0.3 + i as f64 * 0.15
                };
                if s < 0.3 || s > l - 0.3 {
                    continue;
                }
                if router.wall_fits(w, &wd, s - w0 / 2.0, s + w0 / 2.0, height - t0 / 2.0, height + t0 / 2.0).is_some() {
                    continue;
                }
                let clash = placed.iter().any(|b| b.0 == w.id && b.1 == side && (b.2 - s).abs() < (w0 + b.4[0]) / 2.0 - 1e-6 && (b.3 - height).abs() < (t0 + b.4[1]) / 2.0 - 1e-6);
                if clash {
                    continue;
                }
                placed.push((w.id.clone(), side.into(), s, height, [w0, t0]));
                let mut b = ElecBoxData {
                    kind: kind.into(),
                    host: w.id.clone(),
                    side: side.into(),
                    along: (s * 1e4).round() / 1e4,
                    height,
                    power: row(dev).map(|r| r.3).unwrap_or(0.0),
                    phases: row(dev).map(|r| r.4).unwrap_or(1),
                    area: r.area.clone(),
                    system: "power".into(),
                    ..Default::default()
                };
                if *dev != "general" {
                    b.device = dev.clone();
                }
                let off = (sumi_geom::walls::type_thickness(&router.ctx, &wd.type_name).map(|(cc, a, bb)| cc / 2.0 + if side == "B" { bb } else { a }).unwrap_or(0.1)) * if side == "B" { -1.0 } else { 1.0 };
                let q = crate::route::wall_point(w, b.along, height, off);
                (b.x, b.y, b.z) = (q.x, q.y, q.z);
                out.push((q, b));
                done = true;
                break 'walls;
            }
        }
        if !done {
            skipped.push(format!("{}: no room for a {} on its walls", r.name, device_title(dev).to_lowercase()));
        }
    }
    (out, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rooms' loads and what each lacks, the apartments' and the building's power: as Gambas' LOADS reports.
    #[test]
    fn loads_as_gambas() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check");
        let Ok(text) = std::fs::read_to_string(dir.join("checks-gambas.json")) else { return };
        let g: serde_json::Value = serde_json::from_str(&text).unwrap();
        let files = [("base", std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj")), ("hotel", dir.join("hotel016-v48.designer-proj"))];
        let mut bad = Vec::new();
        for (name, f) in files {
            let Some(gl) = g.get(format!("{name} LOADS")) else { continue };
            if !f.exists() {
                continue;
            }
            let (p, _) = sumi_file::load(&f).unwrap();
            let d = crate::doc::Doc::from_project(p);
            let i = info(&d.project, d.entities());
            let theirs = gl["rooms"].as_array().unwrap();
            if theirs.len() != i.rooms.len() {
                bad.push(format!("{name}: {} rooms / gambas {}", i.rooms.len(), theirs.len()));
            }
            for (r, t) in i.rooms.iter().zip(theirs) {
                let tm: Vec<String> = t["missing"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
                if r.room != t["room"].as_str().unwrap() || (r.power_with_copies - t["power_with_copies"].as_f64().unwrap()).abs() > 1e-6 || r.missing != tm || r.copies as u64 != t["copies"].as_u64().unwrap() {
                    bad.push(format!("{name} {}: {} W, {:?}, {} copies / gambas {}", r.room, r.power_with_copies, r.missing, r.copies, t));
                }
            }
            if (i.power - gl["power"].as_f64().unwrap()).abs() > 1e-6 || (i.loose_power - gl["not_in_a_room_power"].as_f64().unwrap()).abs() > 1e-6 {
                bad.push(format!("{name}: power {} loose {} / gambas {} {}", i.power, i.loose_power, gl["power"], gl["not_in_a_room_power"]));
            }
        }
        assert!(bad.is_empty(), "{}", bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    /// The base project's outlets were placed by Gambas' LOADS place: without a room's, placing them again gives
    /// the same boxes (host, side, along within 5 mm, height, device).
    #[test]
    fn placing_as_gambas() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut checked = 0;
        for r in p.rooms.clone() {
            let mut q = p.clone();
            let ents = &q.models[0].entities;
            let mine: Vec<(String, ElecBoxData)> = ents
                .iter()
                .filter(|e| r.members.contains(&e.id) && !device_of(e).is_empty())
                .filter_map(|e| match e.element() {
                    Some(ElementData::ElecBox(b)) => Some((e.id.clone(), b)),
                    _ => None,
                })
                .collect();
            if mine.is_empty() {
                continue;
            }
            let gone: Vec<String> = mine.iter().map(|m| m.0.clone()).collect();
            q.models[0].entities.retain(|e| !gone.contains(&e.id));
            let mut d = crate::doc::Doc::from_project(q);
            let (new, skipped) = place(&mut d, &r.name);
            assert!(skipped.is_empty(), "{}: {skipped:?}", r.name);
            let mut got: Vec<ElecBoxData> = new.iter().filter_map(|e| match e.element() { Some(ElementData::ElecBox(b)) => Some(b), _ => None }).collect();
            let mut want: Vec<ElecBoxData> = mine.into_iter().map(|m| m.1).collect();
            let key = |b: &ElecBoxData| (b.host.clone(), b.side.clone(), (b.along * 100.0).round() as i64);
            got.sort_by_key(key);
            want.sort_by_key(key);
            assert_eq!(got.len(), want.len(), "{}", r.name);
            for (a, b) in got.iter().zip(&want) {
                assert!(a.host == b.host && a.side == b.side && (a.along - b.along).abs() < 0.005 && (a.height - b.height).abs() < 0.005 && a.device == b.device && a.kind == b.kind,
                    "{}: rust {} {} {} {} {} / gambas {} {} {} {} {}", r.name, a.host, a.side, a.along, a.height, a.device, b.host, b.side, b.along, b.height, b.device);
                checked += 1;
            }
        }
        assert!(checked > 5, "{checked}");
    }
}
