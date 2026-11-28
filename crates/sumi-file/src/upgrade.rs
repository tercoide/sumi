//! `JsonFile.Upgrade`: older files converted step by step on the JSON, before it becomes a `Project`.
//!
//! Done here: 3 (Model entities out of their block), 8 (plane marks), 10 (old column axes mark),
//! 14 (render materials -> textures), 15 (material names; the library fill-in is the caller's, see
//! [`upgrade_materials`]), 18 (scene ground off), and the old `"p"` points.
//! Not here, since they need the classes: 10's `StructMember.UpgradeAxes`, 8's `DeExtrude`, 33's
//! `Floors.UpgradeHeights`, 46's `designer.LoadParts` from the layers, and 48's per-class `FromParams`.

use serde_json::{json, Map, Value};

use crate::entity::upgrade_points;

pub fn upgrade(data: &mut Map<String, Value>, version: i64) {
    // 3: the Model's entities leave its block
    if version < 3 {
        for m in list_mut(data, "Models") {
            if m.contains_key("entities") {
                continue;
            }
            if let Some(Value::Object(mut a)) = m.remove("Asset") {
                if let Some(e) = a.remove("entities") {
                    m.insert("entities".into(), e);
                }
            }
        }
    }

    // 8: each entity's plane
    if version < 8 {
        for key in ["Models", "Assets"] {
            for c in list_mut(data, key) {
                for e in entities_mut(c) {
                    let deextrude = e
                        .get("extrusion")
                        .and_then(Value::as_array)
                        .is_some_and(|f| {
                            f.len() >= 3
                                && f[0].as_f64() == Some(0.0)
                                && f[1].as_f64() == Some(0.0)
                                && f[2].as_f64() == Some(-1.0)
                        });
                    if deextrude {
                        e.insert("_deextrude".into(), true.into());
                    } else if !e.contains_key("extrusion") && matches!(gender(e), "CIRCLE" | "ARC")
                    {
                        e.insert("extrusion".into(), json!([0.0, 1.0, 0.0]));
                    }
                }
            }
        }
    }

    // 10: column rotation in Estru3D's axes
    if version < 10 {
        for c in list_mut(data, "Models") {
            for e in entities_mut(c) {
                if gender(e) == "COLUMN" {
                    e.insert("_oldaxes".into(), true.into());
                }
            }
        }
    }

    // 14: render materials are textures
    if version < 14 {
        if let Some(v) = data.remove("render_materials") {
            data.insert("textures".into(), v);
        }
        for key in ["Models", "Assets"] {
            for c in list_mut(data, key) {
                for e in entities_mut(c) {
                    rename(e, "material", "texture");
                    rename(e, "face_materials", "face_textures");
                }
            }
        }
    }

    // 15: calculation materials are real materials
    if version < 15 {
        for m in list_mut(data, "materials") {
            if let Some(k) = m.remove("Kind") {
                let mut kind = k.as_str().unwrap_or("").to_lowercase();
                if kind == "steel" {
                    kind = "metal".into();
                }
                if kind == "timber" {
                    kind = "wood".into();
                }
                if !MATERIAL_CATEGORIES.contains(&kind.as_str()) {
                    kind = "other".into();
                }
                m.insert("Category".into(), kind.into());
            }
            rename(m, "Fy", "Strength");
        }
    }

    // 18: the scenes' ground is drawn now, and before nobody saw it
    if version < 18 {
        for s in list_mut(data, "Scenes") {
            s.insert("GroundEnabled".into(), false.into());
            s.insert("GroundColor".into(), 0x0080_8078.into());
        }
    }

    // points of old files
    for key in ["Models", "Assets"] {
        for c in list_mut(data, key) {
            for e in entities_mut(c) {
                upgrade_points(e);
            }
        }
    }
}

/// `Material.Categories`
pub const MATERIAL_CATEGORIES: [&str; 11] = [
    "concrete",
    "masonry",
    "wood",
    "metal",
    "plaster",
    "insulation",
    "glass",
    "plastic",
    "stone",
    "soil",
    "other",
];

/// The rest of version 15: what an old material lacks, from a library material with its name.
pub fn upgrade_materials(
    materials: &mut [crate::model::Material],
    library: &[crate::model::Material],
) {
    for m in materials {
        let Some(l) = library.iter().find(|l| l.name == m.name) else {
            continue;
        };
        for (key, v) in [
            ("Conductivity", l.extra.get("Conductivity").cloned()),
            ("SpecificHeat", l.extra.get("SpecificHeat").cloned()),
        ] {
            if let Some(v) = v {
                m.extra.entry(key).or_insert(v);
            }
        }
        if m.texture.is_empty() {
            m.texture = l.texture.clone();
        }
        if m.colour == 0 {
            m.colour = l.colour;
        }
    }
}

fn gender(e: &Map<String, Value>) -> &str {
    e.get("entity").and_then(Value::as_str).unwrap_or("")
}

fn rename(m: &mut Map<String, Value>, from: &str, to: &str) {
    if let Some(v) = m.remove(from) {
        m.insert(to.into(), v);
    }
}

fn list_mut<'a>(
    data: &'a mut Map<String, Value>,
    key: &str,
) -> impl Iterator<Item = &'a mut Map<String, Value>> {
    data.get_mut(key)
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
}

fn entities_mut(c: &mut Map<String, Value>) -> impl Iterator<Item = &mut Map<String, Value>> {
    c.get_mut("entities")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
}
