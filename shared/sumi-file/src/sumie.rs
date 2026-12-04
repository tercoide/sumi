//! sumi-e's own project files: the same `.sumi-proj` JSON, with sumi-e's version line.
//!
//! The Gambas reference is `~/sumi-e/.src/Json/JsonFile.module` (frozen). sumi-e and sumi-designer share the
//! file's skeleton and the early versions, but the two version lines went apart after the fork: sumi-e's
//! `FileVersion` is 30 while sumi-designer's is 49, and their numbers above 18 mean different things. So a
//! sumi-e file is read and written here, never through [`crate::io::load`] / [`crate::io::save`], which
//! would run sumi-designer's later steps on it and write it as a designer project.
//!
//! sumi-e's `Upgrade`: 3, 8, 14, 15 and 18 are the same as sumi-designer's ([`crate::upgrade::upgrade`]);
//! 27 drops the structure (NODE, COLUMN, BEAM, SLAB, FOOTING, `"levels"`, `"sections"`: designer-e's) and
//! 28 turns each scene's environment into a named one in `"Environments"`. The other versions only added
//! keys and need nothing.

use std::io::Read;
use std::path::Path;

use flate2::read::GzDecoder;
use serde_json::{Map, Value};

use crate::io::{write_atomic, Kind};
use crate::model::Project;
use crate::{upgrade, Error, Result, SUMI_FORMAT};

/// `JsonFile.FileVersion` of sumi-e.
pub const VERSION: i64 = 30;

/// What a load found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadInfo {
    /// The file's `"version"` (1 if missing).
    pub version: i64,
    pub kind: Kind,
    /// `JsonFile.DroppedBIM`: structure entities a file older than 27 had, left out.
    pub dropped_bim: usize,
}

impl LoadInfo {
    /// `JsonFile.LoadedIsNewer`: made by a newer sumi-e; it opens, but what this one doesn't know may be lost.
    pub fn is_newer(&self) -> bool {
        self.version > VERSION
    }
}

/// The top-level keys in `JsonFile.SaveFile`'s order.
const ORDER: [&str; 19] = [
    "format",
    "version",
    "drawing",
    "headers",
    "current",
    "linetypes",
    "layers",
    "dimstyles",
    "materials",
    "coats",
    "finishes",
    "textures",
    "Environments",
    "Sounds",
    "SoundMix",
    "Sprites",
    "Assets",
    "Models",
    "Scenes",
];

/// sumi-designer's tables, which [`Project`] always has: a sumi-e file leaves them out when they are empty.
const DESIGNER_TABLES: [&str; 10] = [
    "levels",
    "floors",
    "core_types",
    "wall_types",
    "opening_types",
    "floor_types",
    "destinations",
    "rooms",
    "circuits",
    "sections",
];

pub fn load(path: &Path) -> Result<(Project, LoadInfo)> {
    let bytes = std::fs::read(path)?;
    load_bytes(&bytes)
}

/// `JsonFile.LoadFile` up to the tables: the format checked, the version read, `Upgrade` done.
/// Plain or gzipped JSON. An old GambasCAD file (`"gambascad"` or no format) is taken as version 1.
pub fn load_bytes(bytes: &[u8]) -> Result<(Project, LoadInfo)> {
    let (text, kind) = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut s = Vec::new();
        GzDecoder::new(bytes).read_to_end(&mut s)?;
        (s, Kind::Gzip)
    } else {
        (bytes.to_vec(), Kind::Plain)
    };
    let mut data: Map<String, Value> = serde_json::from_slice(&text)?;
    let format = data.get("format").and_then(Value::as_str).unwrap_or("");
    if format != SUMI_FORMAT && format != "gambascad" && !format.is_empty() {
        return Err(Error::Format(format.into()));
    }
    let version = data.get("version").and_then(Value::as_i64).unwrap_or(1);
    let dropped_bim = upgrade_data(&mut data, version);
    let mut project: Project = serde_json::from_value(Value::Object(data))?;
    project.version = version;
    Ok((project, LoadInfo { version, kind, dropped_bim }))
}

/// sumi-e's `Upgrade` on the file's JSON; returns how many structure entities it left out.
pub fn upgrade_data(data: &mut Map<String, Value>, version: i64) -> usize {
    // 3, 8, 14, 15, 18 and the old "p" points: as sumi-designer's (10 only marks COLUMNs, which 27 drops)
    upgrade::upgrade(data, version);

    // 27: the structure is designer-e's
    let mut dropped = 0;
    if version < 27 {
        if let Some(Value::Array(models)) = data.get_mut("Models") {
            for m in models.iter_mut() {
                if let Some(Value::Array(list)) = m.get_mut("entities") {
                    let before = list.len();
                    list.retain(|e| {
                        !matches!(
                            e.get("entity").and_then(Value::as_str),
                            Some("NODE" | "COLUMN" | "BEAM" | "SLAB" | "FOOTING")
                        )
                    });
                    dropped += before - list.len();
                }
            }
        }
        data.remove("levels");
        data.remove("sections");
    }

    // 28: each scene's environment becomes a named one
    if version < 28 {
        upgrade_environments(data);
    }
    dropped
}

/// `JsonFile.UpgradeEnvironments`
fn upgrade_environments(data: &mut Map<String, Value>) {
    let Some(Value::Array(scenes)) = data.get_mut("Scenes") else {
        return;
    };
    let mut list = Vec::new();
    for (i, sc) in scenes.iter_mut().enumerate() {
        let Value::Object(c) = sc else { continue };
        let mut e = match c.get("environment") {
            Some(Value::Object(o)) => o.clone(),
            _ => Map::new(),
        };
        c.insert(
            "grass_area".into(),
            e.get("grass_area").cloned().unwrap_or(Value::Null),
        );
        if let Some(v) = c.get("BackGroundColor") {
            e.insert("background".into(), v.clone());
        }
        if let Some(Value::Object(a)) = c.get("ambient") {
            if let Some(v) = a.get("color") {
                e.insert("ambient_color".into(), v.clone());
            }
            if let Some(v) = a.get("intensity") {
                e.insert("ambient".into(), v.clone());
            }
        }
        if let Some(v) = c.get("GroundEnabled") {
            e.insert("ground".into(), v.clone());
        }
        if let Some(v) = c.get("GroundColor") {
            e.insert("ground_color".into(), v.clone());
        }
        // Gambas: If c["GroundTexture"] (a text that isn't empty)
        if let Some(v) = c.get("GroundTexture").filter(|v| truthy(v)) {
            e.insert("ground_texture".into(), v.clone());
        }
        e.insert("Name".into(), c.get("Name").cloned().unwrap_or(Value::Null));
        let id = format!("env{i}");
        e.insert("id".into(), id.clone().into());
        list.push(Value::Object(e));
        c.insert("environment".into(), id.into());
    }
    data.insert("Environments".into(), Value::Array(list));
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        _ => true,
    }
}

/// The version a save writes: the current one; a newer file keeps its own.
pub fn written_version(loaded: i64) -> i64 {
    loaded.max(VERSION)
}

/// `JsonFile.SaveFile`'s JSON: sumi-e's format and version, its keys in its order (what it doesn't know after
/// them), sumi-designer's empty tables left out, one entity per line. Each row of a table, Asset, Model and
/// Scene is written as its Gambas class writes it ([`shape`] with its [`template`]), `current` as
/// `CurrentToJson`, and whole numbers without decimals, as Gambas' `JSON.Encode`.
pub fn to_json(project: &Project) -> Result<String> {
    let mut p = project.clone();
    p.format = SUMI_FORMAT.into();
    p.version = written_version(project.version);
    let Value::Object(mut all) = serde_json::to_value(&p)? else {
        unreachable!()
    };
    for k in DESIGNER_TABLES {
        if all.get(k).is_some_and(|v| v.as_array().is_some_and(Vec::is_empty)) {
            all.shift_remove(k);
        }
    }
    // Headers.class: ObjectToJson of what JsonToObject read
    if let Some(Value::Object(h)) = all.get_mut("headers") {
        *h = shape(h, &template("headers"));
    }
    if let Some(Value::Object(c)) = all.get_mut("current") {
        *c = current_json(c);
    }
    for (key, kind) in TABLES {
        let Some(Value::Array(rows)) = all.get_mut(key) else { continue };
        let tpl = template(kind);
        for r in rows.iter_mut() {
            let Value::Object(o) = r else { continue };
            let mut entities = o.shift_remove("entities");
            if let Some(Value::Array(list)) = entities.as_mut() {
                for e in list.iter_mut().filter_map(Value::as_object_mut) {
                    *e = entity_order(e);
                }
            }
            let mut shaped = shape(o, &tpl);
            // a Model writes its entities (none: an empty list), an auxiliary one doesn't; an Asset always
            match (key, entities) {
                ("Models", e) if !shaped.get("IsAuxiliar").is_some_and(|v| v == &Value::Bool(true)) => {
                    shaped.insert("entities".into(), e.unwrap_or_else(|| Value::Array(Vec::new())));
                }
                ("Assets", e) => {
                    shaped.insert("entities".into(), e.unwrap_or_else(|| Value::Array(Vec::new())));
                }
                (_, Some(e)) => {
                    shaped.insert("entities".into(), e);
                }
                _ => {}
            }
            *o = shaped;
        }
    }
    // what SaveFile always writes
    for k in ["coats", "finishes", "textures", "Environments", "Sounds", "Sprites", "Assets", "Models", "Scenes"] {
        all.entry(k).or_insert_with(|| Value::Array(Vec::new()));
    }
    all.entry("SoundMix")
        .or_insert_with(|| serde_json::json!({"master": 1, "volumes": [1, 1, 1, 1], "mutes": [false, false, false, false]}));
    let mut top = Map::new();
    for k in &ORDER[..16] {
        if let Some(v) = all.shift_remove(*k) {
            top.insert((*k).into(), v);
        }
    }
    let tail: Vec<(String, Value)> = ORDER[16..]
        .iter()
        .filter_map(|k| all.shift_remove(*k).map(|v| ((*k).to_string(), v)))
        .collect();
    top.extend(all);
    top.extend(tail);
    Ok(save_file_text(&top))
}

/// The lists `SaveFile` writes with `WriteTable`: one row per line.
const LISTS: [&str; 11] = [
    "linetypes",
    "layers",
    "dimstyles",
    "materials",
    "coats",
    "finishes",
    "textures",
    "Environments",
    "Sounds",
    "Sprites",
    "Scenes",
];

/// `SaveFile`'s text: each key on its line (`WriteKey`), each table one row per line (`WriteTable`), each
/// Asset and Model its head then one entity per line, the dimensions' own Assets (`*D...`) left out.
fn save_file_text(top: &Map<String, Value>) -> String {
    use crate::gambas_json::{encode, object, string};
    let mut o = String::from("{\n");
    let key = |o: &mut String, k: &str| {
        string(o, k);
        o.push_str(": ");
    };
    let container = |o: &mut String, c: &Value| {
        let Some(c) = c.as_object() else {
            o.push_str(&encode(c));
            return;
        };
        let mut head = c.clone();
        let entities = head.shift_remove("entities");
        if head.is_empty() {
            o.push('{');
        } else {
            let mut h = String::new();
            object(&mut h, &head);
            h.pop();
            o.push_str(&h);
            o.push_str(", ");
        }
        o.push_str("\"entities\": [\n");
        for (i, e) in entities.iter().filter_map(Value::as_array).flatten().enumerate() {
            if i > 0 {
                o.push_str(",\n");
            }
            o.push_str(&encode(e));
        }
        o.push_str("\n]}");
    };
    for (k, v) in top {
        key(&mut o, k);
        match (k.as_str(), v) {
            ("Assets" | "Models", Value::Array(list)) => {
                o.push_str("[\n");
                let mut first = true;
                for c in list {
                    if k == "Assets" {
                        let name = c.get("name").and_then(Value::as_str).unwrap_or("");
                        if name.starts_with("*D") || name.starts_with("*d") {
                            continue;
                        }
                    }
                    if !first {
                        o.push_str(",\n");
                    }
                    first = false;
                    if k == "Models" && c.get("IsAuxiliar") == Some(&Value::Bool(true)) {
                        o.push_str(&encode(c));
                    } else {
                        container(&mut o, c);
                    }
                }
                o.push_str("],\n");
            }
            ("Scenes", Value::Array(list)) => {
                o.push_str("[\n");
                let rows: Vec<String> = list.iter().map(encode).collect();
                o.push_str(&rows.join(",\n"));
                o.push_str("]\n");
            }
            (k, Value::Array(list)) if LISTS.contains(&k) => {
                o.push_str("[\n");
                let rows: Vec<String> = list.iter().map(encode).collect();
                o.push_str(&rows.join(",\n"));
                o.push_str("\n],\n");
            }
            _ => {
                o.push_str(&encode(v));
                o.push_str(",\n");
            }
        }
    }
    o.push_str("}\n");
    o
}

/// The tables written by their class's `ExportJson` (`JsonFile.ObjectToJson`), and that class's template.
/// The textures are glTF materials (`Texture.ExportJson`) and the environments, sounds and sprites are
/// typed in se-core: they are written as they are.
const TABLES: [(&str, &str); 9] = [
    ("linetypes", "linetype"),
    ("layers", "layer"),
    ("dimstyles", "dimstyle"),
    ("materials", "material"),
    ("coats", "coat"),
    ("finishes", "finish"),
    ("Assets", "asset"),
    ("Models", "model"),
    ("Scenes", "scene"),
];

static TEMPLATES: std::sync::LazyLock<Map<String, Value>> =
    std::sync::LazyLock::new(|| serde_json::from_str(include_str!("sumie_templates.json")).expect("sumie_templates.json"));

/// What Gambas writes for a new row of a table (`headers`, `linetype`, `layer`, `dimstyle`, `material`, `coat`, `finish`,
/// `asset` without its entities, `model`, `scene` without its lists), its keys in Gambas' order (a class's
/// symbols: by length, then by name ignoring case) with the class's defaults, id and name null. Made from what
/// the Gambas sumi-e saves for a file with one row of each (the oracle, `docs/port-notes/sumi-e.md`); also
/// `common_assets`, the four arrow Assets `sumi.LoadCommon` gives a design that hasn't them.
pub fn template(kind: &str) -> Map<String, Value> {
    match TEMPLATES.get(kind) {
        Some(Value::Object(o)) => o.clone(),
        _ => Map::new(),
    }
}

/// The arrow Assets of the dimensions (`sumi.LoadCommon`), as Gambas writes them.
pub fn common_assets() -> Vec<Value> {
    TEMPLATES.get("common_assets").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// A row read and written by a Gambas class (`JsonToObject` then `ObjectToJson`): the template's keys in its
/// order, each the row's value converted to the template's type (a missing, null or empty one keeps the
/// default: Gambas' `JSON.Decode` gives both as Null, which `JsonToObject` can't assign) and an object (`printstyle`) shaped by the template's own;
/// what the class doesn't know comes after, as it came (Gambas would drop it).
pub fn shape(row: &Map<String, Value>, tpl: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, def) in tpl {
        let v = match (row.get(k), def) {
            // Gambas' JSON.Decode gives null and "" as Null: the property keeps its default
            (None | Some(Value::Null), _) => def.clone(),
            (Some(Value::String(s)), _) if s.is_empty() => def.clone(),
            (Some(v), Value::Bool(_)) => Value::Bool(truthy(v)),
            (Some(v), Value::Number(_)) => match v {
                Value::Number(_) => v.clone(),
                Value::Bool(b) => Value::from(if *b { -1 } else { 0 }),
                Value::String(s) => s.trim().parse::<f64>().map(Value::from).unwrap_or(Value::from(0)),
                _ => def.clone(),
            },
            (Some(v), Value::Null | Value::String(_)) => match v {
                Value::String(_) => v.clone(),
                Value::Number(n) => Value::String(n.to_string()),
                Value::Bool(b) => Value::String(if *b { "True" } else { "False" }.into()),
                _ => def.clone(),
            },
            (Some(Value::Object(o)), Value::Object(t)) => Value::Object(shape(o, t)),
            (Some(v @ Value::Array(_)), Value::Array(_)) => v.clone(),
            (Some(_), _) => def.clone(),
        };
        out.insert(k.clone(), v);
    }
    for (k, v) in row {
        if !tpl.contains_key(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// `CurrentToJson`: the current layer, linetype, dimension style, colour and line width; sumi-designer's
/// keys when they are empty are left out, anything else stays after.
fn current_json(c: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for k in ["layer", "linetype", "dimstyle"] {
        if let Some(v) = c.get(k).filter(|v| truthy(v)) {
            out.insert(k.into(), v.clone());
        }
    }
    for k in ["color", "linewidth"] {
        out.insert(k.into(), c.get(k).cloned().unwrap_or(Value::from(0)));
    }
    for (k, v) in c {
        if out.contains_key(k) || ["layer", "linetype", "dimstyle"].contains(&k.as_str()) {
            continue;
        }
        if matches!(k.as_str(), "level" | "section" | "beam_section" | "wall_type") && !truthy(v) {
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    out
}

/// `JsonFile.EntityToJson`'s order: the common keys, the class's own (`SaveJsonData`: a dimension's
/// `dimver` comes before its points), the named properties, then the textures and finishes of its faces;
/// what sumi-e doesn't write (sumi-designer's `data`...) after.
fn entity_order(e: &Map<String, Value>) -> Map<String, Value> {
    const HEAD: [&str; 8] = ["entity", "id", "layer", "linetype", "color", "linewidth", "dimstyle", "visible"];
    const OWN: [&str; 10] = ["pts", "fparam", "iparam", "sparam", "extrusion", "faces", "Asset", "attribs", "spline", "nurbs"];
    const DIMENSION: [&str; 5] = ["dimver", "pts", "dim", "overrides", "Assetdata"];
    const TAIL: [&str; 4] = ["props", "texture", "face_textures", "face_finishes"];
    let own: &[&str] = if e.contains_key("dimver") { &DIMENSION } else { &OWN };
    let mut out = Map::new();
    for k in HEAD.iter().chain(own).chain(&TAIL) {
        if let Some(v) = e.get(*k) {
            out.insert((*k).into(), v.clone());
        }
    }
    for (k, v) in e {
        if !out.contains_key(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// Saves plain JSON, or gzipped when the file name ends in `.gz` / the loaded kind asks for it through
/// [`save_as`].
pub fn save(path: &Path, project: &Project) -> Result<()> {
    save_as(path, project, Kind::Plain)
}

pub fn save_as(path: &Path, project: &Project, kind: Kind) -> Result<()> {
    let json = to_json(project)?;
    let bytes = match kind {
        Kind::Gzip => {
            use std::io::Write;
            let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
            z.write_all(json.as_bytes())?;
            z.finish()?
        }
        _ => json.into_bytes(),
    };
    write_atomic(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn environments_from_old_scenes() {
        let mut d = json!({
            "format": "sumi-e", "version": 20,
            "Scenes": [{"Name": "Patio", "BackGroundColor": 123, "ambient": {"color": 7, "intensity": 0.4},
                        "GroundEnabled": true, "GroundColor": 9, "GroundTexture": "",
                        "environment": {"kind": "sky", "grass_area": [0, 0, 5, 5]}}]
        });
        let data = d.as_object_mut().unwrap();
        upgrade_data(data, 20);
        let env = &data["Environments"][0];
        assert_eq!(env["id"], "env0");
        assert_eq!(env["Name"], "Patio");
        assert_eq!(env["kind"], "sky");
        assert_eq!(env["background"], 123);
        assert_eq!(env["ambient_color"], 7);
        assert_eq!(env["ambient"], 0.4);
        assert_eq!(env["ground"], true);
        assert_eq!(env["ground_color"], 9);
        assert!(env.get("ground_texture").is_none());
        let sc = &data["Scenes"][0];
        assert_eq!(sc["environment"], "env0");
        assert_eq!(sc["grass_area"], json!([0, 0, 5, 5]));
    }

    #[test]
    fn structure_dropped_before_27() {
        let mut d = json!({
            "format": "sumi-e", "version": 26, "levels": [], "sections": [],
            "Models": [{"id": "m", "entities": [{"entity": "NODE"}, {"entity": "LINE"}, {"entity": "BEAM"}]}]
        });
        let data = d.as_object_mut().unwrap();
        assert_eq!(upgrade_data(data, 26), 2);
        assert_eq!(data["Models"][0]["entities"].as_array().unwrap().len(), 1);
        assert!(!data.contains_key("levels") && !data.contains_key("sections"));
    }

    #[test]
    fn written_as_sumi_e() {
        let (p, info) = load_bytes(br#"{"format": "sumi-e", "version": 30, "Models": []}"#).unwrap();
        assert_eq!(info.version, 30);
        let s = to_json(&p).unwrap();
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["format"], "sumi-e");
        assert_eq!(v["version"], VERSION);
        assert!(v.get("wall_types").is_none() && v.get("levels").is_none());
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys.last().map(|k| k.as_str()), Some("Scenes"));
        assert!(load_bytes(br#"{"format": "designer-e"}"#).is_err());
    }
}
