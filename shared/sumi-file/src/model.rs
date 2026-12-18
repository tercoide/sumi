//! El proyecto: el esqueleto de `JsonFile.SavePlain`, sus tablas y sus Modelos.
//!
//! Las tablas que usa el port están tipadas (con `extra` para el resto de cada fila); las demás quedan como JSON hasta que
//! se porten sus clases. Los nombres de campo son los del archivo (nombres de propiedad de Gambas), así serde los mapea uno a uno.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::entity::Entity;
use crate::serde_util::{nstr, nstrs};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(default, deserialize_with = "nstr")]
    pub format: String,
    /// Un archivo sin esto es la versión 1.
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
    /// Texturas PBR en la forma de material de glTF (Texture.ExportJson).
    #[serde(default)]
    pub textures: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plumbing: Option<Value>,
    /// Se escribe en cada guardado para sumi-sheets (JsonFile.QuantitiesJson).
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
    /// El Modelo principal (el primero que no es auxiliar: los Modelos auxiliares usan sus entidades).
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
    /// El material de las columnas y vigas nuevas (versión 49: una sección no tiene)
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

/// Versión 46: qué partes y pisos están apagados o bloqueados (designer.PartsJson).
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
    /// Una parte apagada en un solo piso, `"<piso>|<capa>"` (`"|<capa>"`: lo que no está en ningún piso).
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
    /// Y del nivel, m.
    #[serde(rename = "Elevation", default)]
    pub elevation: f64,
    /// Desde la versión 33, hasta el nivel de abajo (el más bajo: su profundidad de fundación).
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
    /// fundación, piso, techo, tanques
    #[serde(rename = "Kind", default, deserialize_with = "nstr")]
    pub kind: String,
    /// Uno por piso: varios son pisos idénticos (pisos repetidos).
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
    /// El "other" por omisión de Gambas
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
    /// El color liso (RGB), por omisión de Gambas 0x808080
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
    /// Nombres de los revestimientos desde la cara hacia afuera.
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
    /// El departamento.
    #[serde(rename = "Area", default, deserialize_with = "nstr")]
    pub area: String,
    #[serde(rename = "Members", default, deserialize_with = "nstrs")]
    pub members: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Un bloque reutilizable, o un Asset de malla que referencia su archivo (`Source`...).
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
    /// Los Modelos auxiliares no llevan entidades: usan las del principal.
    #[serde(rename = "IsAuxiliar", default)]
    pub is_auxiliar: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<Entity>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
