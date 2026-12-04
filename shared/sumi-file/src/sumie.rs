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

use crate::io::{write_atomic, write_top, Kind};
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
/// them), sumi-designer's empty tables left out, one entity per line.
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
    write_top(&top)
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
