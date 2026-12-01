//! `JsonFile.Upgrade`: older files converted step by step on the JSON, before it becomes a `Project`.
//!
//! Done here: 3 (Model entities out of their block), 8 (plane marks), 10 (old column axes mark),
//! 14 (render materials -> textures), 15 (material names; the library fill-in is the caller's, see
//! [`upgrade_materials`]), 18 (scene ground off), and the old `"p"` points.
//! On the typed project after it ([`upgrade_classes`]): 10's `StructMember.UpgradeAxes` and 33's
//! `Floors.UpgradeHeights`, and 49's `UpgradeMemberMaterials`. Left to the classes when the file is read: 8's `DeExtrude` (the `_deextrude` mark stays
//! in the entity and Gambas applies it at any version), 46's parts (read from the layers, `designer.LoadParts`,
//! as `parts::Visibility` does) and 48's `FromParams` (`Entity::element`, written as `"data"` on save).

use serde_json::{json, Map, Value};

use crate::data::ElementData;
use crate::entity::upgrade_points;
use crate::model::Project;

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

/// The steps of `Upgrade` that Gambas runs on the loaded classes, here on the typed project, so a file of any
/// older version is written as the current one:
/// * 10 (`StructMember.UpgradeAxes`): a COLUMN marked `_oldaxes` gets its rotation in Estru3D's axes, and its
///   section flipped unless the shape is symmetric;
/// * 33 (`Floors.UpgradeHeights`, `ClearLostLevels`): a level's height goes down to the level below, the
///   foundation levels go (the lowest level reaching the deepest of them) and their nodes are left without level;
/// * 49 (`JsonFile.UpgradeMemberMaterials`): a section is only geometry, so each COLUMN and BEAM without its own
///   material takes the one its section had, new members the current sections' one, and the sections lose it.
pub fn upgrade_classes(p: &mut Project, version: i64) {
    if version < 49 {
        upgrade_member_materials(p);
    }
    if version < 10 {
        let shapes: std::collections::HashMap<String, String> =
            p.sections.iter().map(|s| (s.name.clone(), s.shape.clone())).collect();
        for m in &mut p.models {
            for e in &mut m.entities {
                if e.extra.remove("_oldaxes").is_none() || e.entity != "COLUMN" {
                    continue;
                }
                let pts: Vec<[f64; 3]> = e.points().collect();
                let Some(ElementData::Member(mut d)) = e.element() else { continue };
                if pts.len() < 2 {
                    continue;
                }
                let Some((rotation, keep_flip)) = old_axes(pts[0], pts[1], d.rotation, shapes.get(&d.section)) else {
                    continue;
                };
                d.rotation = rotation;
                if !keep_flip {
                    d.flip = if d.flip != 0 { 0 } else { 1 };
                }
                e.set_element(&ElementData::Member(d));
            }
        }
    }
    if version < 33 {
        upgrade_heights(p);
    }
}

/// The new rotation, and whether the flip stays (`UpgradeAxes`): the old x of the section with no rotation was
/// u = Y × axis (X on a vertical member) turned toward axis × u, and the section was seen from the other side.
fn old_axes(a: [f64; 3], b: [f64; 3], rotation: f64, shape: Option<&String>) -> Option<(f64, bool)> {
    let sub = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let cross = |p: [f64; 3], q: [f64; 3]| {
        [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]]
    };
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let unit = |p: [f64; 3]| {
        let l = dot(p, p).sqrt();
        (l > 0.0).then(|| [p[0] / l, p[1] / l, p[2] / l])
    };
    let w = unit(sub(b, a))?;
    let u0 = if w[1].abs() > 0.999999 {
        [1.0, 0.0, 0.0]
    } else {
        unit(cross([0.0, 1.0, 0.0], w))?
    };
    let wu = cross(w, u0);
    let (s, c) = rotation.to_radians().sin_cos();
    let sx = [
        -(u0[0] * c + wu[0] * s),
        -(u0[1] * c + wu[1] * s),
        -(u0[2] * c + wu[2] * s),
    ];
    // RotationOf: measured as in MemberAxes (PlainAxes)
    let d = (w[0] * w[0] + w[2] * w[2]).sqrt();
    let (y0, z0) = if d < 1e-9 {
        ([if w[1] > 0.0 { -1.0 } else { 1.0 }, 0.0, 0.0], [0.0, 0.0, 1.0])
    } else {
        let z0 = [-w[2] / d, 0.0, w[0] / d];
        (cross(z0, w), z0)
    };
    let rot = (-dot(sx, y0)).atan2(dot(sx, z0)).to_degrees();
    let symmetric = shape.is_some_and(|s| ["rect", "circle", "I", "T", "RHS", "CHS"].contains(&s.as_str()));
    Some((rot, symmetric))
}

fn upgrade_member_materials(p: &mut Project) {
    let mats: std::collections::HashMap<String, String> = p
        .sections
        .iter_mut()
        .filter_map(|s| match s.extra.remove("Material") {
            Some(Value::String(m)) if !m.is_empty() => Some((s.name.clone(), m)),
            _ => None,
        })
        .collect();
    for m in &mut p.models {
        for e in &mut m.entities {
            if e.entity != "COLUMN" && e.entity != "BEAM" {
                continue;
            }
            let Some(ElementData::Member(mut d)) = e.element() else { continue };
            if !d.material.is_empty() {
                continue;
            }
            if let Some(mat) = mats.get(&d.section) {
                d.material = mat.clone();
                e.set_element(&ElementData::Member(d));
            }
        }
    }
    let known = |n: &str| p.materials.iter().any(|m| m.name == n);
    if let Some(m) = mats.get(&p.current.section).filter(|m| known(m)) {
        p.current.column_material = m.clone();
    }
    if let Some(m) = mats.get(&p.current.beam_section).filter(|m| known(m)) {
        p.current.beam_material = m.clone();
    }
}

fn upgrade_heights(p: &mut Project) {
    let mut deepest = f64::INFINITY;
    let mut gone: Vec<String> = Vec::new();
    for f in &mut p.floors {
        if f.kind == "foundation" {
            for l in &p.levels {
                if f.levels.contains(&l.name) {
                    deepest = deepest.min(l.elevation);
                    gone.push(l.name.clone());
                }
            }
            f.levels.clear();
        } else if f.kind == "top" {
            f.kind = "floor".into();
        }
    }
    p.levels.retain(|l| !gone.contains(&l.name));
    let mut order: Vec<usize> = (0..p.levels.len()).collect();
    order.sort_by(|&i, &j| p.levels[i].elevation.total_cmp(&p.levels[j].elevation));
    for k in (1..order.len()).rev() {
        p.levels[order[k]].height = p.levels[order[k]].elevation - p.levels[order[k - 1]].elevation;
    }
    if let Some(&low) = order.first() {
        let l = &mut p.levels[low];
        l.height = if deepest < l.elevation - 0.001 {
            l.elevation - deepest
        } else {
            1.0
        };
    }
    // floors left without levels go (Floors.Reconcile)
    p.floors.retain(|f| !f.levels.is_empty());
    // ClearLostLevels
    let names: Vec<String> = p.levels.iter().map(|l| l.name.clone()).collect();
    for m in &mut p.models {
        if m.is_auxiliar {
            continue;
        }
        for e in &mut m.entities {
            if e.entity != "NODE" {
                continue;
            }
            if let Some(ElementData::Node(mut d)) = e.element() {
                if !d.level.is_empty() && !names.contains(&d.level) {
                    d.level.clear();
                    e.set_element(&ElementData::Node(d));
                }
            }
        }
    }
}

#[cfg(test)]
mod class_tests {
    use super::*;

    #[test]
    fn old_column_axes() {
        // a vertical column with the old rotation 0: its section x was -u = -X; in Estru3D axes (y = -X, z = +Z)
        // the section's x is z turned by r (z cos r - y sin r), so -X is r = -90
        let (r, keep) = old_axes([0.0; 3], [0.0, 3.0, 0.0], 0.0, Some(&"L".to_string())).unwrap();
        assert!((r + 90.0).abs() < 1e-9, "{r}");
        assert!(!keep);
        let (_, keep) = old_axes([0.0; 3], [0.0, 3.0, 0.0], 0.0, Some(&"rect".to_string())).unwrap();
        assert!(keep);
    }
}
