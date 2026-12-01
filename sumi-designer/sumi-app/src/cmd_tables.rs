//! The table commands (`Cmd`: LEVEL, FLOOR, WALLTYPE, CORETYPE, FLOORTYPE, OPENINGTYPE, OPENING, SECTION, MATERIAL,
//! COAT, FINISH, DESTINATION) and WIRING, CIRCUIT. Tables are not undoable (as in Gambas); a renamed entry is renamed
//! where it is named, and one in use can't be deleted.

use serde_json::{json, Value};
use sumi_file::data::ElementData;

use super::App;

fn ok() -> Value {
    json!({"ok": true, "created": [], "modified": [], "deleted": []})
}

fn fail(msg: impl Into<String>) -> Value {
    json!({"ok": false, "error": msg.into(), "created": [], "modified": [], "deleted": []})
}

/// How an argument goes into the table: its key in the file, and whether it is a number
type Field = (&'static str, &'static str, bool);

/// What changing a table did: the entry, a rename (old, new), whether it was deleted
struct Edit {
    entry: Value,
    renamed: Option<(String, String)>,
    deleted: bool,
}

/// Creates, changes, renames or deletes the entry `name` of a table (a JSON array of objects with "Name")
fn edit(list: &mut Vec<Value>, what: &str, args: &Value, fields: &[Field], users: usize) -> Result<Edit, String> {
    let name = args["name"].as_str().ok_or_else(|| format!("{what} needs name"))?.to_string();
    let k = list.iter().position(|v| v["Name"].as_str() == Some(name.as_str()));
    let k = match (k, args["create"].as_bool().unwrap_or(false)) {
        (Some(k), _) => k,
        (None, true) => {
            let id = format!("{}", list.len() + 1);
            list.push(json!({"id": id, "Name": name}));
            list.len() - 1
        }
        (None, false) => return Err(format!("Unknown {} {name}", what.to_lowercase())),
    };
    if args["delete"].as_bool().unwrap_or(false) {
        if users > 0 {
            return Err(format!("{name} is used by {users} and can't be deleted"));
        }
        let entry = list.remove(k);
        return Ok(Edit { entry, renamed: None, deleted: true });
    }
    let e = list[k].as_object_mut().unwrap();
    for (arg, key, number) in fields {
        let v = &args[*arg];
        if v.is_null() {
            continue;
        }
        if *number {
            let f = match v {
                Value::Number(n) => n.as_f64(),
                Value::String(s) => s.trim().replace(',', ".").parse().ok(),
                _ => None,
            }
            .ok_or_else(|| format!("{arg} must be a number"))?;
            e.insert(key.to_string(), json!(f));
        } else {
            e.insert(key.to_string(), json!(v.as_str().map(String::from).unwrap_or_else(|| v.to_string())));
        }
    }
    let mut renamed = None;
    if let Some(n) = args["rename"].as_str() {
        if list.iter().any(|v| v["Name"].as_str() == Some(n)) {
            return Err(format!("{n} already exists"));
        }
        list[k]["Name"] = json!(n);
        renamed = Some((name, n.to_string()));
    }
    Ok(Edit { entry: list[k].clone(), renamed, deleted: false })
}

/// The data field `key` of these element types, renamed from old to new (`|`-separated lists and "type;..." texts too)
fn rename_in(d: &mut crate::doc::Doc, genders: &[&str], key: &str, old: &str, new: &str) {
    for e in d.entities_mut() {
        if !genders.contains(&e.entity.as_str()) {
            continue;
        }
        let Some(el) = e.element() else { continue };
        let mut j = el.to_json();
        let Some(v) = j.get(key).and_then(Value::as_str) else { continue };
        let changed = if key == "Openings" {
            v.split('|').map(|o| if o.split(';').next() == Some(old) { format!("{new}{}", &o[old.len()..]) } else { o.to_string() }).collect::<Vec<_>>().join("|")
        } else if v == old {
            new.to_string()
        } else {
            continue;
        };
        if changed == v {
            continue;
        }
        j.insert(key.into(), json!(changed));
        if let Some(x) = ElementData::from_json(&e.entity, &j) {
            e.set_element(&x);
        }
    }
}

/// How many elements of these types name `name` in their field `key`
fn users_of(d: &crate::doc::Doc, genders: &[&str], key: &str, name: &str) -> usize {
    d.entities()
        .iter()
        .filter(|e| genders.contains(&e.entity.as_str()) && !e.id.contains('~'))
        .filter(|e| {
            e.element().and_then(|el| el.to_json().get(key).and_then(Value::as_str).map(|v| {
                if key == "Openings" { v.split('|').any(|o| o.split(';').next() == Some(name)) } else { v == name }
            })).unwrap_or(false)
        })
        .count()
}

fn typed<T: serde::Serialize>(v: &[T]) -> Vec<Value> {
    v.iter().filter_map(|x| serde_json::to_value(x).ok()).collect()
}

fn back<T: serde::de::DeserializeOwned>(v: Vec<Value>) -> Result<Vec<T>, String> {
    v.into_iter().map(|x| serde_json::from_value(x).map_err(|e| e.to_string())).collect()
}

impl App {
    /// The table commands; None when `name` is not one of them
    pub(super) fn cmd_table(&mut self, name: &str, args: &Value) -> Option<Value> {
        let r = match name {
            "WALLTYPE" => self.t_walltype(args),
            "CORETYPE" => self.t_value("CORETYPE", args),
            "FLOORTYPE" => self.t_value("FLOORTYPE", args),
            "OPENINGTYPE" => self.t_value("OPENINGTYPE", args),
            "DESTINATION" => self.t_value("DESTINATION", args),
            "COAT" => self.t_value("COAT", args),
            "SECTION" => self.t_section(args),
            "MATERIAL" => self.t_material(args),
            "FINISH" => self.t_finish(args),
            "LEVEL" => self.t_level(args),
            "FLOOR" => self.t_floor(args),
            "OPENING" => self.t_opening(args),
            "WIRING" => self.t_wiring(args),
            "CIRCUIT" => self.t_circuit(args),
            _ => return None,
        };
        if r["ok"] == json!(true) {
            if let Some(d) = self.doc.as_mut() {
                d.dirty = true;
                d.rebuild_all();
            }
            self.mark_all();
        }
        Some(r)
    }

    /// The tables kept as JSON: core types, floor types, opening types, destinations, coats
    fn t_value(&mut self, which: &str, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let name = args["name"].as_str().unwrap_or("").to_string();
        let (fields, what): (&[Field], &str) = match which {
            "CORETYPE" => (&[("kind", "Kind", false), ("material", "Material", false), ("thickness", "Thickness", true), ("mass", "Mass", true), ("r", "Resistance", true)], "Core type"),
            "FLOORTYPE" => (&[("top", "FinishTop", false), ("bottom", "FinishBottom", false)], "Floor type"),
            "OPENINGTYPE" => (&[("kind", "Kind", false), ("width", "Width", true), ("height", "Height", true), ("sill", "Sill", true), ("material", "Material", false), ("u", "UValue", true), ("mass", "Mass", true)], "Opening type"),
            "DESTINATION" => (&[("p", "P", true)], "Destination"),
            _ => (&[("kind", "Kind", false), ("material", "Material", false), ("thickness", "Thickness", true), ("texture", "Texture", false), ("color", "Colour", true), ("mass", "Mass", true)], "Coat"),
        };
        let users = match which {
            "CORETYPE" => d.project.wall_types.iter().filter(|t| t.extra.get("Core").and_then(Value::as_str) == Some(name.as_str())).count(),
            "FLOORTYPE" => users_of(d, &["SLAB"], "FloorType", &name),
            "OPENINGTYPE" => users_of(d, &["WALL"], "Openings", &name),
            "DESTINATION" => users_of(d, &["SLAB"], "Destination", &name),
            _ => d.project.finishes.iter().filter(|f| f.layers.contains(&name)).count(),
        };
        let mut list = match which {
            "CORETYPE" => std::mem::take(&mut d.project.core_types),
            "FLOORTYPE" => std::mem::take(&mut d.project.floor_types),
            "OPENINGTYPE" => std::mem::take(&mut d.project.opening_types),
            "DESTINATION" => std::mem::take(&mut d.project.destinations),
            _ => std::mem::take(&mut d.project.coats),
        };
        let r = edit(&mut list, what, args, fields, users);
        match which {
            "CORETYPE" => d.project.core_types = list,
            "FLOORTYPE" => d.project.floor_types = list,
            "OPENINGTYPE" => d.project.opening_types = list,
            "DESTINATION" => d.project.destinations = list,
            _ => d.project.coats = list,
        }
        let e = match r {
            Ok(e) => e,
            Err(why) => return fail(why),
        };
        if let Some((old, new)) = &e.renamed {
            match which {
                "CORETYPE" => {
                    for t in &mut d.project.wall_types {
                        if t.extra.get("Core").and_then(Value::as_str) == Some(old.as_str()) {
                            t.extra.insert("Core".into(), json!(new));
                        }
                    }
                }
                "FLOORTYPE" => rename_in(d, &["SLAB"], "FloorType", old, new),
                "OPENINGTYPE" => rename_in(d, &["WALL"], "Openings", old, new),
                "DESTINATION" => rename_in(d, &["SLAB"], "Destination", old, new),
                _ => {
                    for f in &mut d.project.finishes {
                        for l in &mut f.layers {
                            if l == old {
                                *l = new.clone();
                            }
                        }
                    }
                }
            }
        }
        let mut out = ok();
        out[which.to_lowercase()] = e.entry;
        out
    }

    fn t_walltype(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let name = args["name"].as_str().unwrap_or("").to_string();
        let users = users_of(d, &["WALL"], "TypeName", &name);
        let mut list = typed(&d.project.wall_types);
        let mut a = args.clone();
        // a colour: a number, or auto (-1)
        if a["color"].as_str() == Some("auto") {
            a["color"] = json!(-1);
        }
        let r = edit(&mut list, "Wall type", &a, &[("kind", "Kind", false), ("material", "Material", false), ("thickness", "Thickness", true), ("finisha", "FinishA", false), ("finishb", "FinishB", false), ("color", "Colour", true)], users);
        let e = match r {
            Ok(e) => e,
            Err(why) => return fail(why),
        };
        match back(list) {
            Ok(l) => d.project.wall_types = l,
            Err(why) => return fail(why),
        }
        if let Some((old, new)) = &e.renamed {
            rename_in(d, &["WALL"], "TypeName", old, new);
        }
        let ctx = sumi_geom::Ctx::new(&d.project);
        let total = sumi_geom::walls::total(&ctx, e.entry["Name"].as_str().unwrap_or(""));
        let mut out = ok();
        out["walltype"] = e.entry;
        out["thickness"] = json!(total);
        out
    }

    fn t_section(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let name = args["name"].as_str().unwrap_or("").to_string();
        let users = users_of(d, &["COLUMN", "BEAM"], "Section", &name);
        let mut list = typed(&d.project.sections);
        // a section is only geometry: `material` is ignored with a warning (the user 2026-12-01)
        let r = edit(&mut list, "Section", args, &[("shape", "Shape", false), ("b", "B", true), ("h", "H", true), ("tw", "Tw", true), ("tf", "Tf", true)], users);
        let mut e = match r {
            Ok(e) => e,
            Err(why) => return fail(why),
        };
        if let (false, Some(pts)) = (e.deleted, args["points"].as_array()) {
            if let Some(x) = list.iter_mut().find(|x| x["Name"] == e.entry["Name"]) {
                x["Points"] = json!(pts);
            }
        }
        match back::<sumi_file::model::Section>(list) {
            Ok(l) => d.project.sections = l,
            Err(why) => return fail(why),
        }
        if let Some((old, new)) = &e.renamed {
            rename_in(d, &["COLUMN", "BEAM"], "Section", old, new);
        }
        if args["current"].as_bool() == Some(true) {
            d.project.current.section = e.entry["Name"].as_str().unwrap_or("").into();
        }
        if args["current_beam"].as_bool() == Some(true) {
            d.project.current.beam_section = e.entry["Name"].as_str().unwrap_or("").into();
        }
        // its area and inertias (Section.Update)
        if !e.deleted {
            let ctx = sumi_geom::Ctx::new(&d.project);
            if let Some(s) = d.project.sections.iter().find(|s| Some(s.name.as_str()) == e.entry["Name"].as_str()) {
                let (a, ix, iy, j) = super::tabs::section_props(&ctx, s);
                e.entry["Area"] = json!(a);
                e.entry["Ix"] = json!(ix);
                e.entry["Iy"] = json!(iy);
                e.entry["J"] = json!(j);
            }
        }
        let mut out = ok();
        out["section"] = e.entry;
        if !args["material"].is_null() {
            out["warnings"] = json!(["A section has no material (only its shape and sizes): give it to the columns and beams, their prop material"]);
        }
        out
    }

    fn t_material(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let name = args["name"].as_str().unwrap_or("").to_string();
        let users = users_of(d, &["SLAB", "FOOTING", "STAIR", "SHEARWALL", "STRIPFOOTING", "LIFT", "COLUMN", "BEAM"], "Material", &name)
            + d.project.wall_types.iter().filter(|t| t.material == name).count();
        let mut list = typed(&d.project.materials);
        // a library material comes with its values
        if args["create"].as_bool() == Some(true) && !list.iter().any(|m| m["Name"].as_str() == Some(name.as_str())) {
            if let Some(m) = super::materials::library().materials.into_iter().find(|m| m.name == name) {
                list.push(serde_json::to_value(m).unwrap_or_default());
            }
        }
        let mut a = args.clone();
        for (old, new) in [("kind", "category"), ("fy", "strength"), ("lambda", "conductivity"), ("specific_heat", "specificheat")] {
            if a[new].is_null() && !a[old].is_null() {
                a[new] = a[old].clone();
            }
        }
        let r = edit(&mut list, "Material", &a, &[("category", "Category", false), ("density", "Density", true), ("conductivity", "Conductivity", true), ("specificheat", "SpecificHeat", true), ("texture", "Texture", false), ("color", "Colour", true), ("e", "E", true), ("g", "G", true), ("strength", "Strength", true)], users);
        let e = match r {
            Ok(e) => e,
            Err(why) => return fail(why),
        };
        match back(list) {
            Ok(l) => d.project.materials = l,
            Err(why) => return fail(why),
        }
        if let Some((old, new)) = &e.renamed {
            rename_in(d, &["SLAB", "FOOTING", "STAIR", "SHEARWALL", "STRIPFOOTING", "LIFT", "COLUMN", "BEAM"], "Material", old, new);
            for c in [&mut d.project.current.column_material, &mut d.project.current.beam_material] {
                if *c == *old {
                    *c = new.clone();
                }
            }
            for t in &mut d.project.wall_types {
                if t.material == *old {
                    t.material = new.clone();
                }
            }
        }
        if !e.deleted {
            let n = e.entry["Name"].as_str().unwrap_or("").to_string();
            if args["current_column"].as_bool() == Some(true) {
                d.project.current.column_material = n.clone();
            }
            if args["current_beam"].as_bool() == Some(true) {
                d.project.current.beam_material = n;
            }
        } else {
            for c in [&mut d.project.current.column_material, &mut d.project.current.beam_material] {
                if *c == name {
                    c.clear();
                }
            }
        }
        let mut out = ok();
        out["material"] = e.entry;
        out
    }

    fn t_finish(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let name = args["name"].as_str().unwrap_or("").to_string();
        let users = d.project.wall_types.iter().filter(|t| t.finish_a == name || t.finish_b == name).count()
            + d.project.floor_types.iter().filter(|t| t["FinishTop"].as_str() == Some(name.as_str()) || t["FinishBottom"].as_str() == Some(name.as_str())).count();
        let mut list = typed(&d.project.finishes);
        let r = edit(&mut list, "Finish", args, &[], users);
        let e = match r {
            Ok(e) => e,
            Err(why) => return fail(why),
        };
        if let (false, Some(layers)) = (e.deleted, args["layers"].as_array()) {
            for l in layers {
                let Some(n) = l.as_str() else { continue };
                if !d.project.coats.iter().any(|c| c["Name"].as_str() == Some(n)) {
                    // a library coat comes in
                    match super::materials::library().coats.into_iter().find(|c| c["Name"].as_str() == Some(n)) {
                        Some(c) => d.project.coats.push(c),
                        None => return fail(format!("Unknown coat {n}")),
                    }
                }
            }
            if let Some(x) = list.iter_mut().find(|x| x["Name"] == e.entry["Name"]) {
                x["Layers"] = json!(layers);
            }
        }
        match back(list) {
            Ok(l) => d.project.finishes = l,
            Err(why) => return fail(why),
        }
        if let Some((old, new)) = &e.renamed {
            for t in &mut d.project.wall_types {
                if t.finish_a == *old {
                    t.finish_a = new.clone();
                }
                if t.finish_b == *old {
                    t.finish_b = new.clone();
                }
            }
            for t in &mut d.project.floor_types {
                for k in ["FinishTop", "FinishBottom"] {
                    if t[k].as_str() == Some(old.as_str()) {
                        t[k] = json!(new);
                    }
                }
            }
        }
        let mut out = ok();
        out["finish"] = d.project.finishes.iter().find(|f| Some(f.name.as_str()) == e.entry["Name"].as_str()).and_then(|f| serde_json::to_value(f).ok()).unwrap_or(e.entry);
        out
    }

    fn t_level(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let Some(name) = args["name"].as_str() else { return fail("LEVEL needs name") };
        let exists = d.project.levels.iter().any(|l| l.name == name);
        if !exists {
            if args["create"].as_bool() != Some(true) {
                return fail(format!("Unknown level {name}"));
            }
            let elevation = args["elevation"].as_f64().unwrap_or_else(|| d.project.levels.iter().map(|l| l.elevation).fold(0.0, f64::max) + 3.0);
            let mut l: sumi_file::model::Level = serde_json::from_value(json!({"Name": name, "Elevation": elevation, "Height": args["height"].as_f64().unwrap_or(3.0)})).unwrap();
            l.id = format!("{}", d.project.levels.len() + 1);
            d.project.levels.push(l);
            crate::floors::reconcile_pub(d);
        } else {
            if args["delete"].as_bool() == Some(true) {
                let used = d.entities().iter().filter(|e| matches!(e.element(), Some(ElementData::Node(n)) if n.level == name)).count();
                if used > 0 {
                    return fail(format!("Level {name} has {used} nodes"));
                }
                d.project.levels.retain(|l| l.name != name);
                crate::floors::reconcile_pub(d);
                return ok();
            }
            if let Some(h) = args["height"].as_f64() {
                if let Err(why) = crate::floors::set_level_height(d, name, h) {
                    return fail(why);
                }
            }
            if let Some(y) = args["elevation"].as_f64() {
                let floor = d.project.floors.iter().find(|f| f.levels.first().map(String::as_str) == Some(name)).map(|f| f.name.clone());
                match floor {
                    Some(f) => {
                        if let Err(why) = crate::floors::move_to(d, &f, y) {
                            return fail(why);
                        }
                    }
                    None => return fail(format!("{name} is a storey inside a floor: change the floor's elevation")),
                }
            }
            if let Some(n) = args["rename"].as_str() {
                for l in &mut d.project.levels {
                    if l.name == name {
                        l.name = n.into();
                    }
                }
                for f in &mut d.project.floors {
                    for l in &mut f.levels {
                        if l == name {
                            *l = n.into();
                        }
                    }
                }
                rename_in(d, &["NODE"], "Level", name, n);
            }
        }
        if args["current"].as_bool() == Some(true) {
            d.project.current.level = args["rename"].as_str().unwrap_or(name).into();
        }
        let cur = args["rename"].as_str().unwrap_or(name);
        let mut out = ok();
        out["level"] = d.project.levels.iter().find(|l| l.name == cur).map(|l| json!({"name": l.name, "elevation": l.elevation, "height": l.height})).unwrap_or(Value::Null);
        out
    }

    fn t_floor(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let Some(name) = args["name"].as_str() else { return fail("FLOOR needs name") };
        let exists = d.project.floors.iter().any(|f| f.name == name);
        let r: Result<(), String> = (|| {
            if !exists {
                if args["create"].as_bool() != Some(true) {
                    return Err(format!("Unknown floor {name}"));
                }
                return crate::floors::add_floor(d, name, args["kind"].as_str().unwrap_or("floor"), args["storeys"].as_u64().unwrap_or(1) as usize, args["height"].as_f64().unwrap_or(3.0), args["above"].as_str());
            }
            if args["delete"].as_bool() == Some(true) {
                return crate::floors::delete_floor(d, name);
            }
            if args["explode"].as_bool() == Some(true) {
                return crate::copies::explode_floor(d, name).map(|_| ());
            }
            if let Some(k) = args["kind"].as_str() {
                crate::floors::set_kind(d, name, k)?;
            }
            if let Some(n) = args["storeys"].as_u64() {
                crate::floors::set_storeys(d, name, n as usize)?;
            }
            if let Some(h) = args["height"].as_f64() {
                let levels = d.project.floors.iter().find(|f| f.name == name).map(|f| f.levels.clone()).unwrap_or_default();
                for l in levels {
                    crate::floors::set_level_height(d, &l, h)?;
                }
            }
            if let Some(y) = args["elevation"].as_f64() {
                crate::floors::move_to(d, name, y)?;
            }
            if let Some(n) = args["rename"].as_str() {
                crate::floors::rename_floor(d, name, n)?;
            }
            Ok(())
        })();
        if let Err(why) = r {
            return fail(why);
        }
        let cur = args["rename"].as_str().unwrap_or(name);
        let mut out = ok();
        out["floor"] = d.project.floors.iter().find(|f| f.name == cur).map(|f| json!({"name": f.name, "kind": f.kind, "levels": f.levels})).unwrap_or(Value::Null);
        out
    }

    /// `OPENING`: add, change or remove an opening of a wall (its `openings` text), checked as the wall editor does
    fn t_opening(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let Some(id) = args["id"].as_str() else { return fail("OPENING needs id (the WALL)") };
        let Some(i) = d.entities().iter().position(|e| e.id == id) else { return fail(format!("No entity {id}")) };
        let Some(ElementData::Wall(mut w)) = d.entities()[i].element() else { return fail(format!("{id} is not a WALL")) };
        let mut list: Vec<(String, f64, f64)> = w
            .openings
            .split('|')
            .filter(|o| !o.trim().is_empty() && *o != "none")
            .filter_map(|o| {
                let v: Vec<&str> = o.split(';').collect();
                Some((v.first()?.to_string(), v.get(1)?.trim().parse().ok()?, v.get(2).and_then(|x| x.trim().parse().ok()).unwrap_or(f64::NAN)))
            })
            .collect();
        let find_type = |n: &str| d.project.opening_types.iter().find(|t| t["Name"].as_str() == Some(n)).cloned();
        if let Some(k) = args["remove"].as_u64() {
            if k as usize >= list.len() {
                return fail(format!("The wall has {} openings", list.len()));
            }
            list.remove(k as usize);
        } else {
            let ty = args["type"].as_str().map(String::from).or_else(|| d.project.opening_types.first().and_then(|t| t["Name"].as_str().map(String::from))).unwrap_or_default();
            let Some(t) = find_type(&ty) else { return fail(format!("Unknown opening type {ty}")) };
            let width = t["Width"].as_f64().unwrap_or(0.9);
            let q: Vec<glam::DVec3> = d.entities()[i].points().map(glam::DVec3::from).collect();
            let len = glam::DVec2::new(q[1].x - q[0].x, q[1].z - q[0].z).length();
            let at = args["at"].as_f64().unwrap_or((len - width) / 2.0);
            let sill = args["sill"].as_f64().unwrap_or(t["Sill"].as_f64().unwrap_or(0.0));
            let height = t["Height"].as_f64().unwrap_or(2.0);
            if at < -1e-6 || at + width > len + 1e-6 {
                return fail("It falls outside the wall");
            }
            let index = args["index"].as_u64().map(|x| x as usize);
            for (k, o) in list.iter().enumerate() {
                if Some(k) == index {
                    continue;
                }
                let Some(ot) = find_type(&o.0) else { continue };
                let (ow, oh) = (ot["Width"].as_f64().unwrap_or(0.0), ot["Height"].as_f64().unwrap_or(0.0));
                let os = if o.2.is_nan() { ot["Sill"].as_f64().unwrap_or(0.0) } else { o.2 };
                if at < o.1 + ow - 1e-6 && at + width > o.1 + 1e-6 && sill < os + oh - 1e-6 && sill + height > os + 1e-6 {
                    return fail(format!("It overlaps opening {k}"));
                }
            }
            match index {
                Some(k) if k < list.len() => list[k] = (ty, at, sill),
                Some(_) => return fail("No such opening"),
                None => list.push((ty, at, sill)),
            }
        }
        let num = |x: f64| format!("{}", (x * 1e4).round() / 1e4);
        w.openings = if list.is_empty() { "none".into() } else { list.iter().map(|o| format!("{};{};{}", o.0, num(o.1), num(o.2))).collect::<Vec<_>>().join("|") };
        let mut e = d.entities()[i].clone();
        e.set_element(&ElementData::Wall(w.clone()));
        let step = vec![crate::tools::Change::Set { at: i, old: Box::new(d.entities()[i].clone()), new: Box::new(e) }];
        crate::tools::apply(d, &step);
        self.history.push(step);
        let mut out = ok();
        out["modified"] = json!([id]);
        out["openings"] = json!(w.openings);
        out
    }

    fn t_wiring(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        if args["build"].as_bool() == Some(true) || super::wiring::circuits_of(&d.project).is_empty() {
            let n = d.entities().len();
            let ents = d.entities().to_vec();
            let mut ids: Vec<String> = (0..n.max(64)).map(|_| d.new_id()).collect();
            ids.reverse();
            let mut next = || ids.pop().unwrap_or_default();
            super::wiring::build(&mut d.project, &ents, &mut next);
        }
        let s = super::wiring::size(&d.project, d.entities());
        let model = d.model;
        super::wiring::apply(&mut d.project, model, &s);
        if args["fit"].as_bool() == Some(true) {
            // every overfull power conduit gets the diameter it needs
            let mut step = Vec::new();
            for (i, e) in d.entities().iter().enumerate() {
                let Some(ElementData::Conduit(mut c)) = e.element() else { continue };
                if c.fill <= super::wiring::MAX_FILL + 1e-6 {
                    continue;
                }
                let area = c.fill / 100.0 * (0.8 * c.diameter / 2.0).powi(2);
                let Some(f) = [16.0, 20.0, 25.0, 32.0, 40.0, 50.0].into_iter().find(|f: &f64| area <= super::wiring::MAX_FILL / 100.0 * (0.8 * f / 2.0).powi(2) + 1e-9) else { continue };
                c.diameter = f;
                let mut n = e.clone();
                n.set_element(&ElementData::Conduit(c));
                step.push(crate::tools::Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(n) });
            }
            if !step.is_empty() {
                crate::tools::apply(d, &step);
                self.history.push(step);
            }
        }
        let d = self.doc.as_ref().unwrap();
        let s = super::wiring::size(&d.project, d.entities());
        let mut cable: std::collections::BTreeMap<String, f64> = Default::default();
        for c in &s.circuits {
            *cable.entry(super::wiring::gstr(c.section)).or_default() += c.cable;
        }
        json!({"ok": true, "circuits": s.circuits, "boards": s.boards, "feeders": s.feeders, "dwellings": s.dwellings, "building": s.building,
            "cable": cable, "conduits": s.wires.iter().map(|(id, (w, f))| json!({"id": id, "wires": w, "fill": f})).collect::<Vec<_>>()})
    }

    fn t_circuit(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let Some(name) = args["name"].as_str().or_else(|| args["id"].as_str()) else { return fail("CIRCUIT needs name") };
        let mut list = super::wiring::circuits_of(&d.project);
        let k = list.iter().position(|c| c.name == name || c.id == name);
        let k = match (k, args["create"].as_bool() == Some(true)) {
            (Some(k), _) => k,
            (None, true) => {
                let mut c = super::wiring::Circuit { name: name.into(), id: d.new_id(), kind: args["kind"].as_str().unwrap_or("TUG").into(), ..Default::default() };
                c.board = args["board"].as_str().unwrap_or("").into();
                list.push(c);
                list.len() - 1
            }
            (None, false) => return fail(format!("No circuit {name}")),
        };
        if args["delete"].as_bool() == Some(true) {
            list.remove(k);
        } else {
            let c = &mut list[k];
            c.auto = false;
            if let Some(x) = args["kind"].as_str() {
                if !super::wiring::KINDS.contains(&x) {
                    return fail(format!("kind is one of {}", super::wiring::KINDS.join(", ")));
                }
                c.kind = x.into();
            }
            if let Some(x) = args["board"].as_str() {
                c.board = x.into();
            }
            if let Some(x) = args["breaker"].as_f64() {
                c.breaker_set = x;
            }
            if let Some(x) = args["section"].as_f64() {
                c.section_set = x;
            }
            let ids = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
            let add = ids(&args["add"]);
            let remove = ids(&args["remove"]);
            // a box is in one circuit
            let me = list[k].id.clone();
            for c in list.iter_mut() {
                if c.id != me {
                    c.members.retain(|m| !add.contains(m));
                }
            }
            let c = &mut list[k];
            for m in add {
                if !c.members.contains(&m) {
                    c.members.push(m);
                }
            }
            c.members.retain(|m| !remove.contains(m));
        }
        d.project.circuits = list.iter().filter_map(|c| serde_json::to_value(c).ok()).collect();
        let s = super::wiring::size(&d.project, d.entities());
        let model = d.model;
        super::wiring::apply(&mut d.project, model, &s);
        let mut out = ok();
        out["circuit"] = s.circuits.iter().find(|c| c.name == name || c.id == name).and_then(|c| serde_json::to_value(c).ok()).unwrap_or(Value::Null);
        out
    }
}
