//! Copy and paste (`CadClipboard`): a copy is `{"format": "sumi-e", "version", "entities", "units": 6, "storey"}`
//! with the file's entity JSON; a paste takes that (in place, new ids), or GambasCAD's entities (its own format, a
//! list, one entity, or the old objects glued one after another): a plan in XY goes into the current level's plan,
//! (x, y, z) -> (x, elevation + z, -y), scaled to meters by its units, on the layer BASE PLAN; what this program
//! lacks (INSERT, hatches, images, dimensions) is skipped and reported.

use serde_json::{json, Value};
use sumi_file::Entity;

use super::App;

/// Meters in one unit of DXF's $INSUNITS (`UnitScale`): 0 if unknown
fn unit_scale(u: i64) -> f64 {
    match u {
        1 => 0.0254,
        2 => 0.3048,
        4 => 0.001,
        5 => 0.01,
        6 => 1.0,
        7 => 1000.0,
        _ => 0.0,
    }
}

/// The drawing entities a paste keeps
const KEEP: [&str; 13] = ["LINE", "POLYLINE", "LWPOLYLINE", "CIRCLE", "ARC", "ELLIPSE", "SPLINE", "POINT", "TEXT", "RECTANGLE", "POLYGON", "3DFACE", "MESH"];

/// "{...}{...}": the objects, counting braces outside strings (`SplitObjects`)
fn split_objects(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start, mut in_str, mut esc) = (Vec::new(), 0i32, 0usize, false, false);
    for (i, ch) in s.char_indices() {
        if in_str {
            match ch {
                '\\' if !esc => esc = true,
                '"' if !esc => in_str = false,
                _ => esc = false,
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    out.push(&s[start..=i]);
                }
            }
            _ => {}
        }
    }
    out
}

impl App {
    /// The selection as the clipboard's text (`CopyText`)
    pub(super) fn copy_text(&self) -> Option<String> {
        let d = self.doc.as_ref()?;
        if self.selection.is_empty() {
            return None;
        }
        let ents: Vec<Value> = self.selection.iter().filter_map(|&i| d.entities().get(i)).filter_map(|e| serde_json::to_value(e).ok()).collect();
        let level = d.project.levels.iter().find(|l| l.name == d.project.current.level);
        let mut c = json!({"format": "sumi-e", "version": sumi_file::FILE_VERSION, "entities": ents, "units": 6, "unit_name": "m"});
        if let Some(l) = level {
            c["storey"] = json!({"level": l.name, "top": l.elevation, "file": d.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()});
        }
        Some(c.to_string())
    }

    /// Pastes the clipboard's text (`Paste`): the reply as Cmd gives it
    pub(super) fn paste_text(&mut self, text: &str) -> Value {
        let Some(d) = self.doc.as_ref() else { return json!({"ok": false, "error": "No design open"}) };
        let text = text.trim();
        if !text.starts_with('{') && !text.starts_with('[') {
            return json!({"ok": false, "error": "The clipboard has no entities (copy them in sumi or GambasCAD)"});
        }
        // its entities, and whether it is ours
        let (mut list, mut sumi, mut units) = (Vec::<Value>::new(), false, 0i64);
        let parts = split_objects(text);
        if parts.len() > 1 {
            for p in parts {
                if let Ok(v) = serde_json::from_str::<Value>(p) {
                    if v.get("entity").is_some() {
                        list.push(v);
                    }
                }
            }
        } else {
            let Ok(v) = serde_json::from_str::<Value>(text) else { return json!({"ok": false, "error": "The clipboard has no entities"}) };
            match &v {
                Value::Object(o) if o.contains_key("entities") => {
                    sumi = v["format"] == json!("sumi-e");
                    units = v["units"].as_i64().unwrap_or(0);
                    list = v["entities"].as_array().cloned().unwrap_or_default();
                }
                Value::Object(o) if o.contains_key("entity") => list.push(v.clone()),
                Value::Array(a) => list = a.iter().filter(|x| x.get("entity").is_some()).cloned().collect(),
                _ => {}
            }
        }
        if list.is_empty() {
            return json!({"ok": false, "error": "The clipboard has no entities (copy them in sumi or GambasCAD)"});
        }
        let scale = if sumi { 1.0 } else { unit_scale(units).max(0.0) };
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let elev = d.project.levels.iter().find(|l| l.name == d.project.current.level).map(|l| l.elevation).unwrap_or(0.0);
        let mut skipped: std::collections::BTreeMap<String, usize> = Default::default();
        let mut out: Vec<Value> = Vec::new();
        for mut c in list {
            let mut g = c["entity"].as_str().unwrap_or("").to_uppercase();
            if !sumi {
                // GambasCAD's: what this program draws, adapted
                match g.as_str() {
                    "DXFTEXT" | "ATTRIB" => g = "TEXT".into(),
                    "SOLID" => {
                        g = "3DFACE".into();
                        if let Some(p) = c["pts"].as_array().cloned() {
                            if p.len() >= 12 {
                                let q: Vec<Value> = [0, 1, 2, 3, 4, 5, 9, 10, 11, 6, 7, 8].iter().map(|&k| p[k].clone()).collect();
                                c["pts"] = json!(q);
                            }
                        }
                    }
                    _ => {}
                }
                if !KEEP.contains(&g.as_str()) {
                    *skipped.entry(g).or_default() += 1;
                    continue;
                }
                c["entity"] = json!(g);
                // the plan (XY) into the level's plan: x, y, z -> x, elevation + z, -y, scaled
                let pts: Vec<f64> = match (c["pts"].as_array(), c["p"].as_array()) {
                    (Some(a), _) => a.iter().filter_map(Value::as_f64).collect(),
                    (None, Some(a)) => a.iter().filter_map(Value::as_f64).collect::<Vec<_>>().chunks(2).flat_map(|q| [q[0], q.get(1).copied().unwrap_or(0.0), 0.0]).collect(),
                    _ => vec![],
                };
                let moved: Vec<f64> = pts.chunks(3).filter(|q| q.len() == 3).flat_map(|q| [q[0] * scale, elev + q[2] * scale, -q[1] * scale]).collect();
                c["pts"] = json!(moved);
                if let Some(o) = c.as_object_mut() {
                    o.remove("p");
                }
                c["layer"] = json!("BASE PLAN");
                c["scale"] = json!(scale);
            }
            out.push(c);
        }
        // GambasCAD's plans go on BASE PLAN, created grey if missing
        if !sumi && !self.doc.as_ref().unwrap().project.layers.iter().any(|l| l.name == "BASE PLAN") {
            self.cmd("LAYER", &json!({"name": "BASE PLAN", "create": true, "color": 8}));
        }
        let d = self.doc.as_mut().unwrap();
        let mut new: Vec<Entity> = Vec::new();
        for c in out {
            let scale = c["scale"].as_f64().unwrap_or(1.0);
            let Ok(mut e) = serde_json::from_value::<Entity>(c) else { continue };
            e.extra.remove("scale");
            e.id = d.new_id();
            // a circle's or an arc's radius, a text's height, in meters
            use sumi_file::drawing::Drawing;
            match e.drawing() {
                Some(Drawing::Circle { radius }) => e.set_drawing(&Drawing::Circle { radius: radius * scale }),
                Some(Drawing::Arc { radius, start, end }) => e.set_drawing(&Drawing::Arc { radius: radius * scale, start, end }),
                Some(Drawing::Text(mut t)) => {
                    t.height *= scale;
                    e.set_drawing(&Drawing::Text(t));
                }
                _ => {}
            }
            // a copy is its own: links to nodes and hosts are found again by the syncs
            if let Some(el) = e.element() {
                let mut j = el.to_json();
                for k in ["NodeI", "NodeJ", "Node1", "Node2", "Node3", "Node4", "Node", "Sign"] {
                    j.remove(k);
                }
                if let Some(x) = sumi_file::data::ElementData::from_json(&e.entity, &j) {
                    e.set_element(&x);
                }
            }
            new.push(e);
        }
        let ids: Vec<String> = new.iter().map(|e| e.id.clone()).collect();
        if !new.is_empty() {
            let idx = crate::tools::append(d, &mut self.history, new);
            self.selection = idx;
            self.mark_all();
        }
        json!({"ok": true, "created": ids, "scale": scale, "skipped": skipped})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_and_paste() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        let Ok((p, _)) = sumi_file::load(&f) else { return };
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let n = app.doc_ref().entities().len();
        // a copy of two walls pastes two walls
        app.selection = app.doc_ref().entities().iter().enumerate().filter(|(_, e)| e.entity == "WALL").map(|(i, _)| i).take(2).collect();
        let text = app.copy_text().unwrap();
        let r = app.paste_text(&text);
        assert_eq!(r["created"].as_array().unwrap().len(), 2, "{r}");
        assert_eq!(app.doc_ref().entities().len(), n + 2);
        // GambasCAD's plan in mm: a line (1000, 0) -> (1000, 2000) becomes x 1, z 0 to -2 on the level, and an
        // INSERT is skipped
        let g = r#"{"format": "gambascad", "units": 4, "entities": [{"entity": "LINE", "pts": [1000, 0, 0, 1000, 2000, 0]}, {"entity": "INSERT", "pts": [0, 0, 0]}, {"entity": "CIRCLE", "pts": [0, 0, 0], "fparam": [500]}]}"#;
        let r = app.paste_text(g);
        assert_eq!(r["created"].as_array().unwrap().len(), 2, "{r}");
        assert_eq!(r["skipped"]["INSERT"], json!(1));
        let d = app.doc_ref();
        let line = d.entities().iter().rfind(|e| e.entity == "LINE").unwrap();
        assert_eq!(line.pts, vec![1.0, 0.0, -0.0, 1.0, 0.0, -2.0]);
        assert_eq!(line.layer, "BASE PLAN");
        let Some(sumi_file::drawing::Drawing::Circle { radius }) = d.entities().iter().rfind(|e| e.entity == "CIRCLE").unwrap().drawing() else { panic!() };
        assert!((radius - 0.5).abs() < 1e-12);
    }
}
