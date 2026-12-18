//! Los datos que tiene toda entidad (`JsonFile.EntityToJson`, `EntityBase.SaveJsonData` / `ImportJson`).
//!
//! Los datos propios de cada clase quedan donde los tiene el archivo: antes de la versión 48 en `fparam` / `iparam` /
//! `sparam` (posiciones nombradas por las constantes de cada clase), desde la 48 en `data` (el `EntityData` de la
//! clase). Las vistas tipadas por clase llegan con las clases.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::serde_util::{floats, ints, is_empty, nstr, nstrs};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    /// El género: LINE, WALL, COLUMN...
    #[serde(default, deserialize_with = "nstr")]
    pub entity: String,
    /// Handle hexadecimal; las partes de un bloque no tienen. Las copias de pisos repetidos son `<id>~<piso>`.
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
    /// Los puntos que lo definen, tríos x,y,z (Y arriba). El viejo `"p"` (pares x,y) se convierte en esto al cargar.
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
    /// La normal del plano.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion: Option<[f64; 3]>,
    /// Propiedades con nombre con la ranura `x` (EntityProps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<Map<String, Value>>,
    /// Versión 48: los datos propios del elemento BIM (Entity.xData).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Map<String, Value>>,
    /// Lo que este port aún no lee (textura, face_textures, claves extra de una clase...), escrito de vuelta como vino.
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
    /// Los puntos que lo definen como `[x, y, z]`.
    pub fn points(&self) -> impl Iterator<Item = [f64; 3]> + '_ {
        self.pts.as_chunks::<3>().0.iter().copied()
    }

    /// Antes de la versión 48 los datos de los elementos BIM están aquí, por posición (las constantes de cada clase); falta = 0 / "".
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

    /// Los datos de una entidad de dibujo (texto, cota, círculo, arco, polilínea), tipados; None para cualquier otra
    pub fn drawing(&self) -> Option<crate::drawing::Drawing> {
        crate::drawing::Drawing::of(self)
    }

    /// Reemplaza los datos de una entidad de dibujo
    pub fn set_drawing(&mut self, d: &crate::drawing::Drawing) {
        d.write(self);
    }

    /// Los datos propios del elemento BIM: su `"data"` (versión 48), si no sus arreglos por el `FromParams` de la clase.
    /// None para las entidades de dibujo.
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

    /// Reemplaza los datos del elemento (escribe `"data"`, descarta los arreglos, como guarda Gambas desde la versión 48).
    pub fn set_element(&mut self, d: &crate::data::ElementData) {
        self.data = Some(d.to_json());
        self.fparam = None;
        self.iparam = None;
        self.sparam = None;
    }

    /// Versión 48 sobre un elemento BIM de un archivo más viejo: sus arreglos pasan a `"data"` (el `ImportJson` de cada clase).
    pub fn upgrade_data(&mut self) {
        if self.data.is_none() {
            if let Some(d) = self.element() {
                self.set_element(&d);
            }
        }
    }

    /// `designer.IsCopy`: un elemento de los otros pisos de un piso repetido.
    pub fn is_copy(&self) -> bool {
        self.id.contains('~')
    }
}

/// El `"p"` de los archivos viejos: pares x,y (en z = 0) para entidades 2D, x,y,z para las 3D.
/// Las clases cuyo `Is3D` es False (el valor por omisión de EntityBase, no reemplazado por ellas ni por sus padres).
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
