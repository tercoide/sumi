//! Los archivos de proyecto propios de sumi-e: el mismo JSON `.sumi-proj`, con la línea de versión de sumi-e.
//!
//! La referencia de Gambas es `~/sumi-e/.src/Json/JsonFile.module` (congelado). sumi-e y sumi-designer comparten el
//! esqueleto del archivo y las primeras versiones, pero las dos líneas de versión se separaron tras la bifurcación: el
//! `FileVersion` de sumi-e es 30 mientras el de sumi-designer es 49, y sus números por encima de 18 significan cosas
//! distintas. Así que un archivo de sumi-e se lee y escribe aquí, nunca por [`crate::io::load`] / [`crate::io::save`],
//! que le aplicarían los pasos posteriores de sumi-designer y lo escribirían como un proyecto de designer.
//!
//! El `Upgrade` de sumi-e: 3, 8, 14, 15 y 18 son los mismos que los de sumi-designer ([`crate::upgrade::upgrade`]);
//! 27 descarta la estructura (NODE, COLUMN, BEAM, SLAB, FOOTING, `"levels"`, `"sections"`: los de designer-e) y 28
//! convierte el entorno de cada escena en uno con nombre en `"Environments"`. Las demás versiones sólo agregaron
//! claves y no necesitan nada.

use std::io::Read;
use std::path::Path;

use flate2::read::GzDecoder;
use serde_json::{Map, Value};

use crate::io::{write_atomic, Kind};
use crate::model::Project;
use crate::{upgrade, Error, Result, SUMI_FORMAT};

/// `JsonFile.FileVersion` de sumi-e.
pub const VERSION: i64 = 30;

/// Lo que encontró una carga.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadInfo {
    /// El `"version"` del archivo (1 si falta).
    pub version: i64,
    pub kind: Kind,
    /// `JsonFile.DroppedBIM`: entidades de estructura que tenía un archivo anterior a la 27, dejadas afuera.
    pub dropped_bim: usize,
}

impl LoadInfo {
    /// `JsonFile.LoadedIsNewer`: hecho por un sumi-e más nuevo; se abre, pero lo que éste no conoce puede perderse.
    pub fn is_newer(&self) -> bool {
        self.version > VERSION
    }
}

/// Las claves de nivel superior en el orden de `JsonFile.SaveFile`.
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

/// Las tablas de sumi-designer, que [`Project`] siempre tiene: un archivo de sumi-e las omite cuando están vacías.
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

/// `JsonFile.LoadFile` hasta las tablas: el formato revisado, la versión leída, `Upgrade` hecho.
/// JSON plano o comprimido con gzip. Un archivo viejo de GambasCAD (`"gambascad"` o sin formato) se toma como versión 1.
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

/// El `Upgrade` de sumi-e sobre el JSON del archivo; devuelve cuántas entidades de estructura dejó afuera.
pub fn upgrade_data(data: &mut Map<String, Value>, version: i64) -> usize {
    // 3, 8, 14, 15, 18 y los puntos "p" viejos: como los de sumi-designer (el 10 sólo marca COLUMNs, que el 27 descarta)
    upgrade::upgrade(data, version);

    // 27: la estructura es de designer-e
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

    // 28: el entorno de cada escena pasa a ser uno con nombre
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
        // Gambas: If c["GroundTexture"] (un texto que no está vacío)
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

/// La versión que escribe un guardado: la actual; un archivo más nuevo conserva la suya.
pub fn written_version(loaded: i64) -> i64 {
    loaded.max(VERSION)
}

/// El JSON de `JsonFile.SaveFile`: formato y versión de sumi-e, sus claves en su orden (lo que no conoce después de ellas),
/// las tablas vacías de sumi-designer omitidas, una entidad por línea. Cada fila de una tabla, Asset, Modelo y Escena se
/// escribe como la escribe su clase de Gambas ([`shape`] con su [`template`]), `current` como `CurrentToJson`, y los
/// números enteros sin decimales, como el `JSON.Encode` de Gambas.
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
    // Headers.class: ObjectToJson de lo que leyó JsonToObject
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
            // un Modelo escribe sus entidades (ninguna: una lista vacía), uno auxiliar no; un Asset siempre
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
    // lo que SaveFile siempre escribe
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

/// Las listas que `SaveFile` escribe con `WriteTable`: una fila por línea.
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

/// El texto de `SaveFile`: cada clave en su línea (`WriteKey`), cada tabla una fila por línea (`WriteTable`), cada Asset
/// y Modelo su cabecera y luego una entidad por línea, los Assets propios de las cotas (`*D...`) omitidos.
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

/// Las tablas escritas por el `ExportJson` de su clase (`JsonFile.ObjectToJson`), y la plantilla de esa clase.
/// Las texturas son materiales glTF (`Texture.ExportJson`) y los entornos, sonidos y sprites están tipados en se-core:
/// se escriben tal cual.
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

/// Lo que escribe Gambas para una fila nueva de una tabla (`headers`, `linetype`, `layer`, `dimstyle`, `material`, `coat`,
/// `finish`, `asset` sin sus entidades, `model`, `scene` sin sus listas), sus claves en el orden de Gambas (los símbolos de
/// una clase: por largo, luego por nombre sin distinguir mayúsculas) con los valores por omisión de la clase, id y nombre
/// nulos. Hecho a partir de lo que guarda el sumi-e de Gambas para un archivo con una fila de cada una (el oráculo,
/// `docs/port-notes/sumi-e.md`); también `common_assets`, los cuatro Assets de flecha que `sumi.LoadCommon` da a un diseño que no los tiene.
pub fn template(kind: &str) -> Map<String, Value> {
    match TEMPLATES.get(kind) {
        Some(Value::Object(o)) => o.clone(),
        _ => Map::new(),
    }
}

/// Los Assets de flecha de las cotas (`sumi.LoadCommon`), como los escribe Gambas.
pub fn common_assets() -> Vec<Value> {
    TEMPLATES.get("common_assets").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Una fila leída y escrita por una clase de Gambas (`JsonToObject` y luego `ObjectToJson`): las claves de la plantilla en
/// su orden, cada una con el valor de la fila convertido al tipo de la plantilla (uno que falta, nulo o vacío conserva el
/// valor por omisión: el `JSON.Decode` de Gambas da ambos como Null, que `JsonToObject` no puede asignar) y un objeto
/// (`printstyle`) con la forma de la plantilla propia; lo que la clase no conoce viene después, como vino (Gambas lo descartaría).
pub fn shape(row: &Map<String, Value>, tpl: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, def) in tpl {
        let v = match (row.get(k), def) {
            // el JSON.Decode de Gambas da null y "" como Null: la propiedad conserva su valor por omisión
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

/// `CurrentToJson`: la capa, tipo de línea, estilo de cota, color y ancho de línea actuales; las claves de sumi-designer
/// cuando están vacías se omiten, todo lo demás queda después.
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

/// El orden de `JsonFile.EntityToJson`: las claves comunes, las propias de la clase (`SaveJsonData`: el `dimver` de una cota
/// va antes de sus puntos), las propiedades con nombre, luego las texturas y acabados de sus caras; lo que sumi-e no
/// escribe (el `data` de sumi-designer...) después.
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

/// Guarda JSON plano, o comprimido con gzip cuando el nombre del archivo termina en `.gz` / el tipo cargado lo pide por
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
