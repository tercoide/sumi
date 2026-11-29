//! More commands (`Cmd`): LAYER, SUPPORT, STAIRS, LIFTS, TERRAIN, STRUCTURE (the model, without the calculation),
//! BATHROOM.

use glam::DVec3;
use serde_json::{json, Value};
use sumi_file::data::ElementData;

use super::App;

fn ok() -> Value {
    json!({"ok": true, "created": [], "modified": [], "deleted": []})
}

fn fail(msg: impl Into<String>) -> Value {
    json!({"ok": false, "error": msg.into(), "created": [], "modified": [], "deleted": []})
}

impl App {
    pub(super) fn cmd_more(&mut self, name: &str, args: &Value) -> Option<Value> {
        Some(match name {
            "LAYER" => self.m_layer(args),
            "SUPPORT" => self.m_support(args),
            "STAIRS" => self.m_stairs(),
            "LIFTS" => self.m_lifts(),
            "TERRAIN" => self.m_terrain(),
            "STRUCTURE" => self.m_structure(args),
            "BATHROOM" => self.m_bathroom(args),
            "TRACE" => self.m_trace(args),
            _ => return None,
        })
    }

    fn m_layer(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let Some(name) = args["name"].as_str() else { return fail("LAYER needs name") };
        if !d.project.layers.iter().any(|l| l.name == name) {
            if args["create"].as_bool() != Some(true) {
                return fail(format!("Unknown layer {name}"));
            }
            let l: sumi_file::model::Layer = serde_json::from_value(json!({"Name": name, "Visible": true})).unwrap_or_default();
            d.project.layers.push(sumi_file::model::Layer { name: name.into(), visible: true, ..l });
        }
        let l = d.project.layers.iter_mut().find(|l| l.name == name).unwrap();
        if let Some(c) = args["color"].as_i64() {
            l.colour = c;
        }
        if let Some(v) = args["visible"].as_bool() {
            l.visible = v;
        }
        if let Some(v) = args["frozen"].as_bool() {
            l.frozen = v;
        }
        if let Some(v) = args["locked"].as_bool() {
            l.locked = v;
        }
        let out = json!({"name": l.name, "color": l.colour, "visible": l.visible, "frozen": l.frozen, "locked": l.locked});
        if args["current"].as_bool() == Some(true) {
            d.project.current.layer = name.into();
        }
        d.dirty = true;
        d.revision += 1;
        self.mark_all();
        let mut r = ok();
        r["layer"] = out;
        r
    }

    /// `SUPPORT`: nodes' restraints, by ids (a member: its first node), points or level; one undo step
    fn m_support(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let ents = d.entities();
        let mut which: Vec<usize> = Vec::new();
        let node_of = |id: &str| -> Option<usize> {
            let e = ents.iter().find(|e| e.id == id)?;
            match e.element()? {
                ElementData::Node(_) => ents.iter().position(|x| x.id == id),
                ElementData::Member(m) => ents.iter().position(|x| x.id == m.node_i),
                _ => None,
            }
        };
        if let Some(a) = args["ids"].as_array() {
            for v in a {
                match v.as_str().and_then(node_of) {
                    Some(i) => which.push(i),
                    None => return fail(format!("{v} is not a node, column or beam")),
                }
            }
        }
        let points: Vec<DVec3> = match &args["at"] {
            Value::Array(a) if a.first().is_some_and(Value::is_number) => a.as_slice().chunks(3).filter_map(|q| Some(DVec3::new(q.first()?.as_f64()?, q.get(1)?.as_f64()?, q.get(2)?.as_f64()?))).collect(),
            Value::Array(a) => a.iter().filter_map(|q| { let q = q.as_array()?; Some(DVec3::new(q.first()?.as_f64()?, q.get(1)?.as_f64()?, q.get(2)?.as_f64()?)) }).collect(),
            _ => vec![],
        };
        for p in points {
            match ents.iter().position(|e| e.entity == "NODE" && e.points().next().is_some_and(|q| DVec3::from(q).distance(p) < 0.005)) {
                Some(i) => which.push(i),
                None => return fail(format!("No node at {p:?}")),
            }
        }
        if let Some(l) = args["level"].as_str() {
            which.extend(ents.iter().enumerate().filter(|(_, e)| matches!(e.element(), Some(ElementData::Node(n)) if n.level == l)).map(|(i, _)| i));
        }
        which.sort_unstable();
        which.dedup();
        if which.is_empty() {
            return fail("SUPPORT needs ids, at or level");
        }
        let kind = args["kind"].as_str();
        let mut step = Vec::new();
        for &i in &which {
            let e = &d.entities()[i];
            let Some(ElementData::Node(mut n)) = e.element() else { continue };
            match kind {
                Some("free") => n.set_restraints([0; 6]),
                Some("pinned") => n.set_restraints([1, 1, 1, 0, 0, 0]),
                Some("fixed") => n.set_restraints([1; 6]),
                Some(k) => return fail(format!("kind is free, pinned or fixed, not {k}")),
                None => {}
            }
            for (k, key) in ["ux", "uy", "uz", "rx", "ry", "rz"].iter().enumerate() {
                if let Some(b) = args[*key].as_bool() {
                    let mut r = n.restraints();
                    r[k] = b as i64;
                    n.set_restraints(r);
                }
            }
            let mut x = e.clone();
            x.set_element(&ElementData::Node(n));
            step.push(crate::tools::Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(x) });
        }
        let ids: Vec<String> = which.iter().map(|&i| d.entities()[i].id.clone()).collect();
        crate::tools::apply(d, &step);
        self.history.push(step);
        self.mark_all();
        let mut r = ok();
        r["modified"] = json!(ids);
        r
    }

    fn m_stairs(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        let list: Vec<Value> = d
            .entities()
            .iter()
            .filter_map(|e| match e.element() {
                Some(ElementData::Stair(s)) => {
                    let p = e.points().next().map(DVec3::from).unwrap_or_default();
                    Some(json!({"id": e.id, "shape": s.shape, "bottom": s.bottom, "top": s.top, "height": s.height, "risers": sumi_geom::holes::stair_count(&s),
                        "riser": s.riser, "tread": s.tread, "blondel": s.blondel, "width": s.width, "headroom": s.headroom,
                        "volume": sumi_geom::stairs::volume(p, &s), "material": s.material, "problem": s.problem}))
                }
                _ => None,
            })
            .collect();
        let problems = list.iter().filter(|s| s["problem"].as_str().is_some_and(|x| !x.is_empty())).count();
        json!({"ok": true, "stairs": list, "problems": problems})
    }

    fn m_lifts(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        let list: Vec<Value> = d
            .entities()
            .iter()
            .filter_map(|e| match e.element() {
                Some(ElementData::Lift(l)) => Some(json!({"id": e.id, "bottom": l.bottom, "top": l.top, "machine": l.machine, "shaft": [l.width, l.depth],
                    "car": [l.car_width, l.car_depth], "door": [l.door_width, l.door_height], "pit": l.pit, "overhead": l.overhead,
                    "persons": l.persons, "power": l.power, "phases": l.phases, "problem": l.problem,
                    "walls": d.entities().iter().filter(|w| matches!(w.element(), Some(ElementData::ShearWall(s)) if s.lift == e.id)).count()})),
                _ => None,
            })
            .collect();
        let problems = list.iter().filter(|s| s["problem"].as_str().is_some_and(|x| !x.is_empty())).count();
        json!({"ok": true, "lifts": list, "problems": problems})
    }

    fn m_terrain(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        let Some(r) = d.earthworks() else { return json!({"ok": true, "terrain": Value::Null}) };
        json!({"ok": true, "terrain": r.terrain, "points": r.points, "triangles": r.triangles, "area": r.area, "lowest": r.lowest, "highest": r.highest,
            "plot": r.plot, "auto": r.auto, "platform": r.platform, "margin": r.margin, "site_margin": r.site_margin, "swell": r.swell,
            "work_area": r.work_area, "footprint": r.footprint, "cut": r.cut, "fill": r.fill, "basement": r.basement, "pits": r.pits,
            "trenches": r.trenches, "backfill": r.backfill, "surplus": r.surplus, "haul": r.haul,
            "pit_list": r.pit_list.iter().map(|p| json!({"footing": p.footing, "trench": p.trench, "bottom": p.bottom, "volume": p.volume})).collect::<Vec<_>>(),
            "warnings": r.warnings})
    }

    /// `STRUCTURE` (the model's part, the calculation is not in this version): levels, materials, sections with their
    /// properties, nodes, members, slabs, footings
    fn m_structure(&self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let p = &d.project;
        let limit = args["limit"].as_u64().unwrap_or(1000) as usize;
        let ctx = sumi_geom::Ctx::new(p);
        let ents = d.entities();
        let pos = |id: &str| ents.iter().find(|e| e.id == id).and_then(|e| e.points().next()).map(DVec3::from);
        let (mut nodes, mut members, mut slabs, mut footings) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for e in ents {
            match e.element() {
                Some(ElementData::Node(n)) if nodes.len() < limit => {
                    nodes.push(json!({"id": e.id, "position": e.pts, "level": n.level, "label": n.label, "restraints": n.restraints()}));
                }
                Some(ElementData::Member(m)) if members.len() < limit => {
                    let (a, b) = (pos(&m.node_i), pos(&m.node_j));
                    let axes = match (a, b) {
                        (Some(a), Some(b)) => sumi_geom::elements::member_axes(a, b, m.rotation).map(|x| x.map(|v| [v.x, v.y, v.z])),
                        _ => None,
                    };
                    members.push(json!({"id": e.id, "type": e.entity, "nodes": [m.node_i, m.node_j], "section": m.section, "rotation": m.rotation,
                        "releaseI": m.release_i != 0, "releaseJ": m.release_j != 0, "length": a.zip(b).map(|(a, b)| a.distance(b)), "axes": axes}));
                }
                Some(ElementData::Slab(s)) => {
                    slabs.push(json!({"id": e.id, "nodes": [s.node1, s.node2, s.node3, s.node4], "props": crate::props::all(e)}));
                }
                Some(ElementData::Footing(f)) => {
                    footings.push(json!({"id": e.id, "node": f.node, "props": crate::props::all(e), "area": f.b * f.l, "volume": f.b * f.l * f.h}));
                }
                _ => {}
            }
        }
        let sections: Vec<Value> = p
            .sections
            .iter()
            .map(|s| {
                let (a, ix, iy, j) = super::tabs::section_props(&ctx, s);
                json!({"name": s.name, "shape": s.shape, "b": s.b, "h": s.h, "tw": s.tw, "tf": s.tf, "material": s.material, "area": a, "Ix": ix, "Iy": iy, "J": j})
            })
            .collect();
        let mut r = json!({"ok": true,
            "levels": p.levels.iter().map(|l| json!({"name": l.name, "elevation": l.elevation, "height": l.height})).collect::<Vec<_>>(),
            "materials": p.materials.iter().map(|m| json!({"name": m.name, "category": m.category, "density": m.density, "e": m.e, "g": m.g, "strength": m.strength})).collect::<Vec<_>>(),
            "sections": sections, "nodes": nodes, "members": members, "slabs": slabs, "footings": footings});
        if args["analytical"].as_bool() == Some(true) {
            r["analytical"] = json!("The calculation model is not in this version yet");
        }
        r
    }

    /// `BATHROOM`: toilet, bidet (if asked), basin and shower in a row against a wall; the other way if they don't fit
    fn m_bathroom(&mut self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let (wall, along) = match (args["wall"].as_str(), args["at"].as_array()) {
            (Some(w), _) => (w.to_string(), args["along"].as_f64().unwrap_or(0.2)),
            (None, Some(a)) => {
                let p = DVec3::new(a.first().and_then(Value::as_f64).unwrap_or(0.0), a.get(1).and_then(Value::as_f64).unwrap_or(0.0), a.get(2).and_then(Value::as_f64).unwrap_or(0.0));
                // the nearest wall to the point, and where along it
                let best = d
                    .entities()
                    .iter()
                    .filter(|e| e.entity == "WALL")
                    .filter_map(|e| {
                        let (o, u, l) = crate::tools::wall_frame(e)?;
                        let q = glam::DVec2::new(p.x - o.x, p.z - o.z);
                        let s = q.dot(u);
                        ((-0.02..=l + 0.02).contains(&s) && (p.y - o.y).abs() < 3.0).then(|| (u.perp_dot(q).abs(), e.id.clone(), s.clamp(0.0, l)))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                match best {
                    Some(b) => (b.1, b.2),
                    None => return fail("No wall near that point"),
                }
            }
            _ => return fail("BATHROOM needs wall and along, or at"),
        };
        let side = args["side"].as_str().unwrap_or("A").to_string();
        let bidet = args["bidet"].as_bool().unwrap_or_else(|| d.project.plumbing.as_ref().and_then(|p| p["bidet"].as_bool()).unwrap_or(false));
        let mut kinds = vec!["toilet", "basin", "shower"];
        if bidet {
            kinds.insert(1, "bidet");
        }
        let area = args["area"].as_str().unwrap_or("").to_string();
        let mut why = String::new();
        for dir in [1.0, -1.0] {
            let mut s = along;
            let mut ents = Vec::new();
            for k in &kinds {
                let w = sumi_geom::fixtures::kind_values(k).0;
                let mut props = json!({"kind": k, "wall": wall, "side": side, "along": ((s + dir * w / 2.0) * 1e4).round() / 1e4});
                if !area.is_empty() {
                    props["area"] = json!(area);
                }
                ents.push(json!({"entity": "PLUMBFIX", "props": props}));
                s += dir * (w + 0.15);
            }
            let r = self.cmd("ADD", &json!({"entities": ents}));
            if r["ok"] != json!(true) {
                return r;
            }
            // the syncs judged them: a problem means it doesn't fit this way
            let d = self.doc.as_ref().unwrap();
            let bad: Vec<String> = r["created"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|id| {
                    let e = d.entities().iter().find(|e| Some(e.id.as_str()) == id.as_str())?;
                    let p = crate::props::get(e, "problem")?.as_str()?.to_string();
                    (!p.is_empty()).then(|| format!("{}: {p}", crate::props::get(e, "kind").and_then(|k| k.as_str().map(String::from)).unwrap_or_default()))
                })
                .collect();
            if bad.is_empty() {
                return r;
            }
            if !why.is_empty() {
                why.push_str(" | the other way: ");
            }
            why.push_str(&bad.join("; "));
            self.cmd("UNDO", &json!({}));
        }
        fail(format!("The bathroom doesn't fit there: {why}"))
    }

    /// `TRACE`: the shortest way through the networks (conduits, HVAC lines, pipes, air ducts, the structure node to
    /// node) from each of `from` to the nearest of `to` (ids, board, main) or all it reaches (`Views.Trace`)
    fn m_trace(&mut self, args: &Value) -> Value {
        let list = |v: &Value| -> Vec<String> {
            match v {
                Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                Value::String(s) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                _ => vec![],
            }
        };
        let from = list(&args["from"]);
        if from.is_empty() {
            return fail("TRACE needs from: one or more ids");
        }
        let mut to = list(&args["to"]).join(",");
        if to.is_empty() {
            to = "reach".into();
        }
        if ["board", "main", "reach"].contains(&to.to_lowercase().as_str()) {
            to = to.to_lowercase();
        }
        let system = args["system"].as_str().unwrap_or("").to_lowercase();
        let d = self.doc.as_ref().unwrap();
        let ents = d.entities();
        // the graph: every link with FromId / ToId, members between their nodes, a footing under its node
        let mut g: std::collections::HashMap<String, Vec<(String, f64, String)>> = Default::default();
        for e in ents {
            let Some(el) = e.element() else { continue };
            let j = el.to_json();
            let (a, b) = match (j.get("FromId").and_then(Value::as_str), j.get("ToId").and_then(Value::as_str)) {
                (Some(a), Some(b)) => (a.to_string(), b.to_string()),
                _ => match &el {
                    ElementData::Member(m) => (m.node_i.clone(), m.node_j.clone()),
                    ElementData::Footing(f) => (f.node.clone(), e.id.clone()),
                    _ => continue,
                },
            };
            if a.is_empty() || b.is_empty() {
                continue;
            }
            if !system.is_empty() && crate::props::get(e, "system").and_then(|v| v.as_str().map(str::to_lowercase)).as_deref() != Some(system.as_str()) {
                continue;
            }
            let len = j.get("Length").and_then(Value::as_f64).filter(|l| *l > 0.0).unwrap_or_else(|| {
                let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
                if q.len() < 2 { 0.0 } else { q[0].distance(q[q.len() - 1]) }
            });
            g.entry(a.clone()).or_default().push((b.clone(), len, e.id.clone()));
            g.entry(b).or_default().push((a, len, e.id.clone()));
        }
        let spread = |starts: &[String]| {
            let mut dist: std::collections::HashMap<String, f64> = Default::default();
            let mut via: std::collections::HashMap<String, String> = Default::default();
            let mut prev: std::collections::HashMap<String, String> = Default::default();
            let mut open: Vec<String> = Vec::new();
            for s in starts {
                dist.insert(s.clone(), 0.0);
                open.push(s.clone());
            }
            while !open.is_empty() {
                let (k, _) = open.iter().enumerate().fold((0, f64::MAX), |b, (k, s)| if dist[s] < b.1 { (k, dist[s]) } else { b });
                let id = open.remove(k);
                let base = dist[&id];
                for (n, l, v) in g.get(&id).cloned().unwrap_or_default() {
                    let f = base + l;
                    match dist.get(&n) {
                        Some(&x) if x <= f + 1e-9 => continue,
                        Some(_) => {}
                        None => open.push(n.clone()),
                    }
                    dist.insert(n.clone(), f);
                    via.insert(n.clone(), v);
                    prev.insert(n, id.clone());
                }
            }
            (dist, via, prev)
        };
        let length_of = |id: &str| -> f64 {
            ents.iter().find(|e| e.id == id).map(|e| {
                crate::props::get(e, "length").and_then(|v| v.as_f64()).filter(|l| *l > 0.0).unwrap_or_else(|| {
                    let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
                    if q.len() < 2 { 0.0 } else { q[0].distance(q[q.len() - 1]) }
                })
            }).unwrap_or(0.0)
        };
        // a group per destination
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        let mut unreached: Vec<String> = Vec::new();
        let targets = if to == "board" || to == "main" { super::wiring::boards_of(&d.project, ents, &from, to == "main") } else { vec![Some(to.clone()); from.len()] };
        for (id, key) in from.iter().zip(targets) {
            let Some(key) = key else {
                unreached.push(id.clone());
                continue;
            };
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(g) => g.1.push(id.clone()),
                None => groups.push((key, vec![id.clone()])),
            }
        }
        let (mut ids, mut paths, mut links): (Vec<String>, Vec<Value>, std::collections::HashSet<String>) = Default::default();
        let mut total = 0.0;
        let note = |x: &str, ids: &mut Vec<String>| {
            if !ids.iter().any(|i| i == x) {
                ids.push(x.to_string());
            }
        };
        for (key, group) in groups {
            if key == "reach" {
                let (dist, via, _) = spread(&group);
                for at in dist.keys() {
                    note(at, &mut ids);
                    if let Some(v) = via.get(at) {
                        note(v, &mut ids);
                        if links.insert(v.clone()) {
                            total += length_of(v);
                        }
                    }
                }
                continue;
            }
            let ts: Vec<String> = key.split(',').map(String::from).collect();
            let (dist, via, prev) = spread(&ts);
            for id in group {
                let Some(&dd) = dist.get(&id) else {
                    unreached.push(id);
                    continue;
                };
                let mut path = vec![id.clone()];
                let mut at = id.clone();
                while let Some(p) = prev.get(&at) {
                    let v = via[&at].clone();
                    if links.insert(v.clone()) {
                        total += length_of(&v);
                    }
                    path.push(v);
                    at = p.clone();
                    path.push(at.clone());
                }
                for x in &path {
                    note(x, &mut ids);
                }
                paths.push(json!({"from": id, "to": at, "length": (dd * 1e3).round() / 1e3, "ids": path}));
            }
        }
        let mut message = format!("{} elements along {:.1} m", ids.len(), total);
        if !unreached.is_empty() {
            message += &format!("; {} not reached", unreached.len());
        }
        let mut r = json!({"ok": true, "ids": ids, "paths": paths, "length": (total * 1e3).round() / 1e3, "unreached": unreached, "message": message});
        if args["view"].as_bool() == Some(true) {
            let shown = self.ai_view_ids(&r["ids"], args);
            r["shown"] = json!(shown);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TRACE on the base project as Gambas traces it: each box to its board (every path's ends and length), and all
    /// the main board reaches (the same set and length)
    #[test]
    fn trace_as_gambas() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check");
        let (Ok(text), Ok(steps)) = (std::fs::read_to_string(dir.join("trace-gambas.txt")), std::fs::read_to_string(dir.join("trace-steps.json"))) else { return };
        let steps: Value = serde_json::from_str(&steps).unwrap();
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut app = App::with_renderer(None);
        app.doc = Some(crate::doc::Doc::from_project(p));
        for (k, line) in text.lines().enumerate() {
            let g: Value = serde_json::from_str(line).unwrap();
            let r = app.cmd("TRACE", &steps[k + 1]["args"]);
            assert!((r["length"].as_f64().unwrap() - g["length"].as_f64().unwrap()).abs() < 0.005, "length {} / gambas {}", r["length"], g["length"]);
            let mut a: Vec<String> = r["ids"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            let mut b: Vec<String> = g["ids"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            a.sort();
            b.sort();
            assert_eq!(a, b, "step {k}");
            let key = |v: &Value| -> Vec<(String, String, i64)> {
                let mut x: Vec<(String, String, i64)> = v["paths"].as_array().unwrap().iter().map(|p| (p["from"].as_str().unwrap().into(), p["to"].as_str().unwrap().into(), (p["length"].as_f64().unwrap() * 200.0).round() as i64)).collect();
                x.sort();
                x
            };
            assert_eq!(key(&r), key(&g), "step {k}");
            assert_eq!(r["unreached"], g["unreached"]);
        }
    }
}
