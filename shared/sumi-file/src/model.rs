//! The project: `JsonFile.SavePlain`'s skeleton, its tables and its Models.
//!
//! Tables the port uses are typed (with `extra` for the rest of each row); the others stay as JSON until their
//! classes are ported. Field names are the file's (Gambas property names), so serde maps them one to one.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::entity::Entity;
use crate::serde_util::{nstr, nstrs};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(default, deserialize_with = "nstr")]
    pub format: String,
    /// A file without it is version 1.
    #[serde(default = "one")]
    pub version: i64,
    #[serde(default)]
    pub drawing: Map<String, Value>,
    #[serde(default)]
    pub headers: Map<String, Value>,
    #[serde(default)]
    pub current: Current,
    #[serde(default)]
    pub linetypes: Vec<Value>,
    #[serde(default)]
    pub layers: Vec<Layer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Parts>,
    #[serde(default)]
    pub dimstyles: Vec<Value>,
    #[serde(default)]
    pub levels: Vec<Level>,
    #[serde(default)]
    pub floors: Vec<Floor>,
    #[serde(default)]
    pub core_types: Vec<Value>,
    #[serde(default)]
    pub wall_types: Vec<WallType>,
    #[serde(default)]
    pub opening_types: Vec<Value>,
    #[serde(default)]
    pub floor_types: Vec<Value>,
    #[serde(default)]
    pub destinations: Vec<Value>,
    #[serde(default)]
    pub rooms: Vec<Room>,
    #[serde(default)]
    pub circuits: Vec<Value>,
    #[serde(default)]
    pub sections: Vec<Section>,
    #[serde(default)]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub coats: Vec<Value>,
    #[serde(default)]
    pub finishes: Vec<Finish>,
    /// PBR textures in glTF material form (Texture.ExportJson).
    #[serde(default)]
    pub textures: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plumbing: Option<Value>,
    /// Written on every save for sumi-sheets (JsonFile.QuantitiesJson).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantities: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyses: Option<Value>,
    #[serde(rename = "Assets", default)]
    pub assets: Vec<Asset>,
    #[serde(rename = "Models", default)]
    pub models: Vec<Model>,
    #[serde(rename = "Scenes", default)]
    pub scenes: Vec<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn one() -> i64 {
    1
}

impl Project {
    /// The main Model (the first that is not auxiliary: auxiliary Models use its entities).
    pub fn model(&self) -> Option<&Model> {
        self.models.iter().find(|m| !m.is_auxiliar)
    }

    pub fn entity_count(&self) -> usize {
        self.models.iter().map(|m| m.entities.len()).sum()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Current {
    #[serde(default, deserialize_with = "nstr")]
    pub layer: String,
    #[serde(default, deserialize_with = "nstr")]
    pub linetype: String,
    #[serde(default, deserialize_with = "nstr")]
    pub dimstyle: String,
    #[serde(default, deserialize_with = "nstr")]
    pub level: String,
    #[serde(default, deserialize_with = "nstr")]
    pub section: String,
    #[serde(default, deserialize_with = "nstr")]
    pub beam_section: String,
    /// The material of new columns and beams (version 49: a section has none)
    #[serde(default, deserialize_with = "nstr", skip_serializing_if = "String::is_empty")]
    pub column_material: String,
    #[serde(default, deserialize_with = "nstr", skip_serializing_if = "String::is_empty")]
    pub beam_material: String,
    #[serde(default, deserialize_with = "nstr")]
    pub wall_type: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    #[serde(rename = "Colour", default)]
    pub colour: i64,
    #[serde(rename = "Visible", default = "yes")]
    pub visible: bool,
    #[serde(rename = "Frozen", default)]
    pub frozen: bool,
    #[serde(rename = "Locked", default)]
    pub locked: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Version 46: which parts and storeys are off or locked (designer.PartsJson).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Parts {
    #[serde(default, deserialize_with = "nstrs")]
    pub off: Vec<String>,
    #[serde(default, deserialize_with = "nstrs")]
    pub storeys_off: Vec<String>,
    #[serde(default, deserialize_with = "nstrs")]
    pub locked: Vec<String>,
    #[serde(default, deserialize_with = "nstrs")]
    pub storeys_locked: Vec<String>,
    /// A part off on one storey only, `"<storey>|<layer>"` (`"|<layer>"`: what is on no storey).
    #[serde(default, deserialize_with = "nstrs", skip_serializing_if = "Vec::is_empty")]
    pub cells_off: Vec<String>,
    #[serde(default, deserialize_with = "nstrs", skip_serializing_if = "Vec::is_empty")]
    pub cells_locked: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Level {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    /// Y of the level, m.
    #[serde(rename = "Elevation", default)]
    pub elevation: f64,
    /// Since version 33, down to the level below (the lowest: its foundation depth).
    #[serde(rename = "Height", default)]
    pub height: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Floor {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    /// foundation, floor, roof, tanks
    #[serde(rename = "Kind", default, deserialize_with = "nstr")]
    pub kind: String,
    /// One per storey: several are identical storeys (repeated floors).
    #[serde(rename = "Levels", default, deserialize_with = "nstrs")]
    pub levels: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Section {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    /// rect circle I T L C RHS CHS poly
    #[serde(rename = "Shape", default, deserialize_with = "nstr")]
    pub shape: String,
    #[serde(rename = "B", default)]
    pub b: f64,
    #[serde(rename = "H", default)]
    pub h: f64,
    #[serde(rename = "Tw", default)]
    pub tw: f64,
    #[serde(rename = "Tf", default)]
    pub tf: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Material {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    /// Gambas default "other"
    #[serde(rename = "Category", default = "other", deserialize_with = "nstr")]
    pub category: String,
    /// kg/m3
    #[serde(rename = "Density", default)]
    pub density: f64,
    /// MPa
    #[serde(rename = "E", default)]
    pub e: f64,
    #[serde(rename = "G", default)]
    pub g: f64,
    #[serde(rename = "Strength", default)]
    pub strength: f64,
    #[serde(rename = "Texture", default, deserialize_with = "nstr")]
    pub texture: String,
    /// The plain colour (RGB), Gambas default 0x808080
    #[serde(rename = "Colour", default = "grey")]
    pub colour: i64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn other() -> String {
    "other".into()
}
fn grey() -> i64 {
    0x80_8080
}
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WallType {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    #[serde(rename = "Kind", default, deserialize_with = "nstr")]
    pub kind: String,
    #[serde(rename = "Material", default, deserialize_with = "nstr")]
    pub material: String,
    #[serde(rename = "Thickness", default)]
    pub thickness: f64,
    #[serde(rename = "FinishA", default, deserialize_with = "nstr")]
    pub finish_a: String,
    #[serde(rename = "FinishB", default, deserialize_with = "nstr")]
    pub finish_b: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Finish {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    /// Coat names from the face outward.
    #[serde(rename = "Layers", default, deserialize_with = "nstrs")]
    pub layers: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Room {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    #[serde(rename = "Use", default, deserialize_with = "nstr")]
    pub usage: String,
    /// The apartment.
    #[serde(rename = "Area", default, deserialize_with = "nstr")]
    pub area: String,
    #[serde(rename = "Members", default, deserialize_with = "nstrs")]
    pub members: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A reusable block, or a mesh Asset that references its file (`Source`...).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    #[serde(default, deserialize_with = "nstr")]
    pub name: String,
    #[serde(default)]
    pub entities: Vec<Entity>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Model {
    #[serde(default, deserialize_with = "nstr")]
    pub id: String,
    #[serde(rename = "Name", default, deserialize_with = "nstr")]
    pub name: String,
    /// Auxiliary Models carry no entities: they use the main one's.
    #[serde(rename = "IsAuxiliar", default)]
    pub is_auxiliar: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<Entity>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
