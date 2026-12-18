//! La biblioteca de materiales que comparten ambos programas: el `materials.json` del usuario (el de sumi-e,
//! `Materials.LibraryFile`: `"materials"`, `"coats"` y `"finishes"`), si no los de fábrica (los `Materials.Defaults`,
//! `Coats.DefaultCoats`, `DefaultFinishes` de Gambas, iguales en sumi-e y sumi-designer).

use std::path::Path;

use serde_json::{json, Value};

use crate::model::{Finish, Material};

#[derive(Debug, Clone)]
pub struct Library {
    pub materials: Vec<Material>,
    pub coats: Vec<Value>,
    pub finishes: Vec<Finish>,
}

/// `Materials.Library`, `Coats.CoatLibrary`, `FinishLibrary`: cada parte del archivo del usuario cuando tiene filas
/// (con nombre, la primera de cada nombre), si no la parte de fábrica.
pub fn load(file: Option<&Path>) -> Library {
    let j: Option<Value> = file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str(&s).ok());
    let mut lib = defaults();
    let Some(j) = j else { return lib };
    // su propia lista, o una lista simple vieja de materiales
    let mats = j.get("materials").cloned().or_else(|| j.as_array().map(|a| Value::Array(a.clone())));
    if let Some(Value::Array(a)) = mats {
        let m: Vec<Material> = named(a.into_iter().filter_map(|v| serde_json::from_value(v).ok()), |m: &Material| &m.name);
        if !m.is_empty() {
            lib.materials = m;
        }
    }
    if let Some(Value::Array(a)) = j.get("coats") {
        let c = named(a.iter().filter(|v| v.is_object()).cloned(), |c: &Value| c["Name"].as_str().unwrap_or(""));
        if !c.is_empty() {
            lib.coats = c;
        }
    }
    if let Some(Value::Array(a)) = j.get("finishes") {
        let f: Vec<Finish> = named(a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()), |f: &Finish| &f.name);
        if !f.is_empty() {
            lib.finishes = f;
        }
    }
    lib
}

/// Las que tienen nombre, la primera de cada uno.
fn named<T>(items: impl Iterator<Item = T>, name: impl Fn(&T) -> &str) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for x in items {
        let n = name(&x).to_string();
        if !n.is_empty() && !out.iter().any(|y| name(y) == n) {
            out.push(x);
        }
    }
    out
}

pub fn defaults() -> Library {
    let m = |name: &str, tex: &str, cat: &str, dens: f64, lambda: f64, heat: f64, col: i64, e: f64, g: f64, st: f64| -> Material {
        serde_json::from_value(json!({"Name": name, "Texture": tex, "Category": cat, "Density": dens, "Conductivity": lambda,
            "SpecificHeat": heat, "Colour": col, "E": e, "G": g, "Strength": st}))
        .unwrap()
    };
    let materials = vec![
        m("H21", "Concrete", "concrete", 2400.0, 1.63, 1000.0, 0xA8A8A0, 26500.0, 11000.0, 21.0),
        m("H30", "Concrete", "concrete", 2400.0, 1.63, 1000.0, 0xB0B0A8, 28000.0, 11700.0, 30.0),
        m("F24", "Steel", "metal", 7850.0, 50.0, 450.0, 0x70757A, 210000.0, 81000.0, 235.0),
        m("Aluminum", "Aluminum", "metal", 2700.0, 160.0, 880.0, 0xC8CCD0, 70000.0, 26000.0, 150.0),
        m("Solid brick", "Brick", "masonry", 1600.0, 0.81, 840.0, 0xB0583A, 0.0, 0.0, 0.0),
        m("Hollow ceramic block", "Ceramic block", "masonry", 1000.0, 0.42, 840.0, 0xC0704A, 0.0, 0.0, 0.0),
        m("Concrete block", "Concrete block", "masonry", 1200.0, 0.9, 1000.0, 0x9A9A94, 0.0, 0.0, 0.0),
        m("Pine", "Wood", "wood", 500.0, 0.13, 1600.0, 0xD8B07A, 9000.0, 560.0, 10.0),
        m("Eucalyptus", "Dark wood", "wood", 750.0, 0.16, 1600.0, 0xA86A44, 13000.0, 800.0, 15.0),
        m("Plywood", "Plywood", "wood", 500.0, 0.13, 1600.0, 0xD4B48A, 0.0, 0.0, 0.0),
        m("Cement plaster", "Plaster", "plaster", 2000.0, 1.16, 1000.0, 0xC8C4BC, 0.0, 0.0, 0.0),
        m("Gypsum plaster", "White plaster", "plaster", 1200.0, 0.49, 1000.0, 0xEEEDE8, 0.0, 0.0, 0.0),
        m("Gypsum board", "White plaster", "plaster", 750.0, 0.25, 1000.0, 0xF2F0EA, 0.0, 0.0, 0.0),
        m("EPS", "", "insulation", 20.0, 0.035, 1450.0, 0xF4F4F0, 0.0, 0.0, 0.0),
        m("Mineral wool", "", "insulation", 40.0, 0.04, 1030.0, 0xE0C860, 0.0, 0.0, 0.0),
        m("Glass", "Glass", "glass", 2500.0, 1.0, 750.0, 0xA8C8C8, 70000.0, 29000.0, 0.0),
        m("PVC", "", "plastic", 1390.0, 0.17, 900.0, 0xF0F0F0, 0.0, 0.0, 0.0),
        m("Granite", "Granite", "stone", 2700.0, 2.8, 790.0, 0x8A8480, 0.0, 0.0, 0.0),
        m("Compacted soil", "Soil", "soil", 1800.0, 1.5, 1180.0, 0x8A6A48, 0.0, 0.0, 0.0),
    ];
    let c = |name: &str, kind: &str, mat: &str, th: f64, tex: &str, col: i64| {
        json!({"Name": name, "Kind": kind, "Material": mat, "Thickness": th, "Texture": tex, "Colour": col})
    };
    let coats = vec![
        c("Coarse plaster", "render", "Cement plaster", 0.02, "Plaster", 0xC8C4BC),
        c("Fine plaster", "render", "Cement plaster", 0.005, "White plaster", 0xEAE8E2),
        c("Gypsum plaster", "render", "Gypsum plaster", 0.01, "White plaster", 0xF0EEE8),
        c("Cement screed", "screed", "Cement plaster", 0.03, "Concrete", 0xB8B6B0),
        c("Waterproofing membrane", "membrane", "", 0.004, "", 0x303030),
        c("Ceramic tile", "tiles", "", 0.008, "Ceramic tile", 0xE8E4DC),
        c("Primer", "paint", "", 0.0, "", 0xF4F4F4),
        c("White latex paint", "paint", "", 0.0, "White paint", 0xF2F2EE),
        c("Exterior acrylic paint", "paint", "", 0.0, "Beige paint", 0xE0D2B4),
        c("Varnish", "varnish", "", 0.0, "", 0xE8D8B0),
    ];
    let f = |name: &str, layers: &[&str]| Finish {
        id: String::new(),
        name: name.into(),
        layers: layers.iter().map(|s| s.to_string()).collect(),
        extra: Default::default(),
    };
    let finishes = vec![
        f("Interior plaster and paint", &["Coarse plaster", "Fine plaster", "Primer", "White latex paint"]),
        f("Gypsum plaster and paint", &["Gypsum plaster", "Primer", "White latex paint"]),
        f("Exterior render and paint", &["Coarse plaster", "Fine plaster", "Primer", "Exterior acrylic paint"]),
        f("Plastered", &["Coarse plaster", "Fine plaster"]),
        f("Wall tiling", &["Coarse plaster", "Ceramic tile"]),
        f("Floor tiling", &["Cement screed", "Ceramic tile"]),
        f("Painted", &["Primer", "White latex paint"]),
        f("Varnished", &["Varnish"]),
    ];
    Library { materials, coats, finishes }
}

/// `Materials.SaveLibraryPart`: escribe una parte del archivo del usuario (`"materials"`, `"coats"` o `"finishes"`),
/// dejando las otras como están; un archivo que aún no existe se crea (con su carpeta). Una lista simple vieja de
/// materiales pasa a ser la parte `"materials"`.
pub fn save_part(file: &Path, key: &str, rows: Vec<Value>) -> Result<(), String> {
    let old: Option<Value> = std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str(&s).ok());
    let mut obj = match old {
        Some(Value::Object(o)) => o,
        Some(Value::Array(a)) => {
            let mut o = serde_json::Map::new();
            o.insert("materials".into(), Value::Array(a));
            o
        }
        _ => {
            let mut o = serde_json::Map::new();
            o.insert("format".into(), "sumi-e materials".into());
            o
        }
    };
    obj.insert(key.into(), Value::Array(rows));
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string(&Value::Object(obj)).map_err(|e| e.to_string())?;
    std::fs::write(file, text).map_err(|e| e.to_string())
}

impl Library {
    /// Una parte como las filas que escribe `save_part`.
    pub fn rows(&self, g: u8) -> Vec<Value> {
        match g {
            0 => self.materials.iter().filter_map(|m| serde_json::to_value(m).ok()).collect(),
            1 => self.coats.clone(),
            _ => self.finishes.iter().filter_map(|f| serde_json::to_value(f).ok()).collect(),
        }
    }

    /// La clave de una parte en el archivo.
    pub fn key(g: u8) -> &'static str {
        ["materials", "coats", "finishes"][g.min(2) as usize]
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;

    /// Una parte escrita deja las otras, y `load` la lee de vuelta.
    #[test]
    fn a_saved_part_comes_back() {
        let dir = std::env::temp_dir().join(format!("sumi-lib-{}", std::process::id()));
        let file = dir.join("sub").join("materials.json");
        let mut lib = defaults();
        lib.materials.truncate(2);
        lib.materials[0].name = "Mine".into();
        save_part(&file, "materials", lib.rows(0)).unwrap();
        let coats = lib.coats.clone();
        save_part(&file, "coats", lib.rows(1)).unwrap();
        let back = load(Some(&file));
        assert_eq!(back.materials.len(), 2);
        assert_eq!(back.materials[0].name, "Mine");
        assert_eq!(back.coats, coats);
        // los acabados no se escribieron: los de fábrica
        assert_eq!(back.finishes.len(), defaults().finishes.len());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"format\":\"sumi-e materials\""));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
