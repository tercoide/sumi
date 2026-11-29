//! The data every entity has (`JsonFile.EntityToJson`, `EntityBase.SaveJsonData` / `ImportJson`).
//!
//! Each class's own data stays where the file has it: before version 48 in `fparam` / `iparam` / `sparam`
//! (positions named by each class's constants), from 48 in `data` (the class's `EntityData`). Typed views per
//! class come with the classes.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::serde_util::{floats, ints, is_empty, nstr, nstrs};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    /// The gender: LINE, WALL, COLUMN...
    #[serde(default, deserialize_with = "nstr")]
    pub entity: String,
    /// Hexadecimal handle; parts of a block have none. Copies of repeated floors are `<id>~<storey>`.
    #[serde(default, deserialize_with = "nstr", skip_serializing_if = "is_empty")]
    pub id: String,
    #[serde(default, deserialize_with = "nstr")]
    pub layer: String,
    #[serde(default, deserialize_with = "nstr")]
    pub linetype: String,
    #[serde(default)]
    pub color: i64,
    #[serde(default)]
    pub linewidth: i64,
    #[serde(default, deserialize_with = "nstr", skip_serializing_if = "is_empty")]
    pub dimstyle: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub visible: bool,
    /// The defining points, x,y,z triplets (Y up). The old `"p"` (x,y pairs) is turned into this on load.
    #[serde(default, deserialize_with = "floats")]
    pub pts: Vec<f64>,
    #[serde(
        default,
        deserialize_with = "floats",
        skip_serializing_if = "Option::is_none"
    )]
    pub fparam: Option<Vec<f64>>,
    #[serde(
        default,
        deserialize_with = "ints",
        skip_serializing_if = "Option::is_none"
    )]
    pub iparam: Option<Vec<i64>>,
    #[serde(
        default,
        deserialize_with = "nstrs",
        skip_serializing_if = "Option::is_none"
    )]
    pub sparam: Option<Vec<String>>,
    /// The plane's normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion: Option<[f64; 3]>,
    /// Named properties with slot `x` (EntityProps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<Map<String, Value>>,
    /// Version 48: the BIM element's own data (Entity.xData).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Map<String, Value>>,
    /// What this port doesn't read yet (texture, face_textures, a class's extra keys...), written back as it came.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn yes() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}

impl Entity {
    /// The defining points as `[x, y, z]`.
    pub fn points(&self) -> impl Iterator<Item = [f64; 3]> + '_ {
        self.pts.as_chunks::<3>().0.iter().copied()
    }

    /// Before version 48 the BIM elements' data is here, by position (each class's constants); missing = 0 / "".
    pub fn fparam(&self, i: usize) -> f64 {
        self.fparam
            .as_ref()
            .and_then(|v| v.get(i))
            .copied()
            .unwrap_or(0.0)
    }
    pub fn iparam(&self, i: usize) -> i64 {
        self.iparam
            .as_ref()
            .and_then(|v| v.get(i))
            .copied()
            .unwrap_or(0)
    }
    pub fn sparam(&self, i: usize) -> &str {
        self.sparam
            .as_ref()
            .and_then(|v| v.get(i))
            .map(String::as_str)
            .unwrap_or("")
    }

    /// A drawing entity's data (text, dimension, circle, arc, polyline), typed; None for anything else
    pub fn drawing(&self) -> Option<crate::drawing::Drawing> {
        crate::drawing::Drawing::of(self)
    }

    /// Replaces a drawing entity's data
    pub fn set_drawing(&mut self, d: &crate::drawing::Drawing) {
        d.write(self);
    }

    /// The BIM element's own data: its `"data"` (version 48), else its arrays through the class's `FromParams`.
    /// None for drawing entities.
    pub fn element(&self) -> Option<crate::data::ElementData> {
        use crate::data::ElementData;
        match &self.data {
            Some(d) => ElementData::from_json(&self.entity, d),
            None if self.sparam.is_some() => ElementData::from_params(
                &self.entity,
                self.fparam.as_deref().unwrap_or(&[]),
                self.iparam.as_deref().unwrap_or(&[]),
                self.sparam.as_deref().unwrap_or(&[]),
            ),
            None => ElementData::new(&self.entity),
        }
    }

    /// Replaces the element's data (writes `"data"`, drops the arrays, as Gambas saves since version 48).
    pub fn set_element(&mut self, d: &crate::data::ElementData) {
        self.data = Some(d.to_json());
        self.fparam = None;
        self.iparam = None;
        self.sparam = None;
    }

    /// Version 48 on a BIM element of an older file: its arrays become `"data"` (each class's `ImportJson`).
    pub fn upgrade_data(&mut self) {
        if self.data.is_none() {
            if let Some(d) = self.element() {
                self.set_element(&d);
            }
        }
    }

    /// `designer.IsCopy`: an element of a repeated floor's other storeys.
    pub fn is_copy(&self) -> bool {
        self.id.contains('~')
    }
}

/// `"p"` of old files: x,y pairs (at z = 0) for 2D entities, x,y,z for 3D ones.
/// The classes whose `Is3D` is False (EntityBase's default, not overridden by them or their parents).
pub fn is_2d_class(gender: &str) -> bool {
    matches!(
        gender,
        "LINE"
            | "RAY"
            | "CAMERA"
            | "ARC"
            | "ARC3POINT"
            | "CIRCLE"
            | "ELLIPSE"
            | "LWPOLYLINE"
            | "POLYGON"
            | "RECTANGLE"
            | "POINT"
            | "SPLINE"
            | "INSERT"
            | "LARGE_RADIAL_DIMENSION"
            | "ARC_DIMENSION"
    ) || gender.starts_with("DIMENSION")
}

pub(crate) fn upgrade_points(e: &mut Map<String, Value>) {
    if e.contains_key("pts") {
        return;
    }
    let Some(p) = e.remove("p") else { return };
    let v: Vec<f64> = p
        .as_array()
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_default();
    let gender = e.get("entity").and_then(Value::as_str).unwrap_or("");
    let pts: Vec<f64> = if is_2d_class(gender) {
        v.as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[x, y]| [x, y, 0.0])
            .collect()
    } else {
        v
    };
    e.insert("pts".into(), pts.into());
}
