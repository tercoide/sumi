//! `JsonFile.Upgrade`: los archivos más viejos se convierten paso a paso sobre el JSON, antes de que sea un `Project`.
//!
//! Hecho aquí: 3 (las entidades del Modelo fuera de su bloque), 8 (marcas de plano), 10 (marca de ejes viejos de
//! columna), 14 (materiales de render -> texturas), 15 (nombres de materiales; el completado desde la biblioteca es de
//! quien llama, ver [`upgrade_materials`]), 18 (el suelo de las escenas apagado), y los puntos `"p"` viejos.
//! Sobre el proyecto tipado después de eso ([`upgrade_classes`]): el `StructMember.UpgradeAxes` del 10 y el
//! `Floors.UpgradeHeights` del 33, y el `UpgradeMemberMaterials` del 49. Queda a las clases cuando se lee el archivo: el
//! `DeExtrude` del 8 (la marca `_deextrude` queda en la entidad y Gambas la aplica en cualquier versión), las partes del
//! 46 (leídas desde las capas, `designer.LoadParts`, como hace `parts::Visibility`) y el `FromParams` del 48
//! (`Entity::element`, escrito como `"data"` al guardar).

use serde_json::{json, Map, Value};

use crate::data::ElementData;
use crate::entity::upgrade_points;
use crate::model::Project;

pub fn upgrade(data: &mut Map<String, Value>, version: i64) {
    // 3: las entidades del Modelo salen de su bloque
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

    // 8: el plano de cada entidad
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

    // 10: la rotación de columnas en los ejes de Estru3D
    if version < 10 {
        for c in list_mut(data, "Models") {
            for e in entities_mut(c) {
                if gender(e) == "COLUMN" {
                    e.insert("_oldaxes".into(), true.into());
                }
            }
        }
    }

    // 14: los materiales de render son texturas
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

    // 15: los materiales de cálculo son materiales reales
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

    // 18: el suelo de las escenas ahora se dibuja, y antes nadie lo veía
    if version < 18 {
        for s in list_mut(data, "Scenes") {
            s.insert("GroundEnabled".into(), false.into());
            s.insert("GroundColor".into(), 0x0080_8078.into());
        }
    }

    // puntos de archivos viejos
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

/// El resto de la versión 15: lo que le falta a un material viejo, desde un material de la biblioteca con su nombre.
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

/// Los pasos de `Upgrade` que Gambas corre sobre las clases cargadas, aquí sobre el proyecto tipado, así un archivo de
/// cualquier versión más vieja se escribe como la actual:
/// * 10 (`StructMember.UpgradeAxes`): una COLUMN marcada `_oldaxes` recibe su rotación en los ejes de Estru3D, y su
///   sección se da vuelta salvo que la forma sea simétrica;
/// * 33 (`Floors.UpgradeHeights`, `ClearLostLevels`): la altura de un nivel baja hasta el nivel de abajo, los niveles de
///   fundación se van (el nivel más bajo llega hasta la más profunda de ellas) y sus nodos quedan sin nivel;
/// * 49 (`JsonFile.UpgradeMemberMaterials`): una sección es sólo geometría, así que cada COLUMN y BEAM sin material propio
///   toma el que tenía su sección, los miembros nuevos el de las secciones actuales, y las secciones lo pierden;
///   una sección con nombre de su material también ("C80x30 H35") conserva sólo sus medidas ("C80x30"), y una que
///   entonces coincide con otra de la misma geometría se funde en ella (sus miembros toman esa).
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

/// La rotación nueva, y si el giro se mantiene (`UpgradeAxes`): la x vieja de la sección sin rotación era
/// u = Y × eje (X en un miembro vertical) girada hacia eje × u, y la sección se veía desde el otro lado.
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
    // RotationOf: medida como en MemberAxes (PlainAxes)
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
    drop_material_names(p, &mats);
}

/// Las secciones con nombre de su material viejo ("C80x30 H35" con H35) conservan sólo sus medidas ("C80x30"); donde ese
/// nombre lo toma una sección de la misma geometría, se funden en ella; si es de otra distinta, quedan.
fn drop_material_names(p: &mut Project, mats: &std::collections::HashMap<String, String>) {
    let geometry = |s: &crate::model::Section| {
        (s.shape.clone(), s.b, s.h, s.tw, s.tf, s.extra.get("Points").cloned().unwrap_or(Value::Null))
    };
    // nombre viejo -> nombre nuevo
    let mut to: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut k = 0;
    while k < p.sections.len() {
        let name = p.sections[k].name.clone();
        let base = mats.get(&name).and_then(|m| name.strip_suffix(m.as_str())).map(str::trim_end).unwrap_or("").to_string();
        if base.is_empty() || base == name {
            k += 1;
            continue;
        }
        match p.sections.iter().position(|s| s.name == base) {
            None => {
                p.sections[k].name = base.to_string();
                to.insert(name, base.to_string());
                k += 1;
            }
            Some(j) if geometry(&p.sections[j]) == geometry(&p.sections[k]) => {
                p.sections.remove(k);
                to.insert(name, base.to_string());
            }
            Some(_) => k += 1,
        }
    }
    if to.is_empty() {
        return;
    }
    for m in &mut p.models {
        for e in &mut m.entities {
            if e.entity != "COLUMN" && e.entity != "BEAM" {
                continue;
            }
            let Some(ElementData::Member(mut d)) = e.element() else { continue };
            if let Some(n) = to.get(&d.section) {
                d.section = n.clone();
                e.set_element(&ElementData::Member(d));
            }
        }
    }
    for c in [&mut p.current.section, &mut p.current.beam_section] {
        if let Some(n) = to.get(c.as_str()) {
            *c = n.clone();
        }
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
    // los pisos que quedan sin niveles se van (Floors.Reconcile)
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
        // una columna vertical con la rotación vieja 0: su x de sección era -u = -X; en ejes de Estru3D (y = -X, z = +Z)
        // la x de la sección es z girada por r (z cos r - y sin r), así que -X es r = -90
        let (r, keep) = old_axes([0.0; 3], [0.0, 3.0, 0.0], 0.0, Some(&"L".to_string())).unwrap();
        assert!((r + 90.0).abs() < 1e-9, "{r}");
        assert!(!keep);
        let (_, keep) = old_axes([0.0; 3], [0.0, 3.0, 0.0], 0.0, Some(&"rect".to_string())).unwrap();
        assert!(keep);
    }

    #[test]
    fn section_names_without_material() {
        // C80x30 H35 y C80x30 H45: un C80x30 para ambas, sus miembros conservan su hormigón; V20x50 H30 tiene un
        // V20x50 de otras medidas al lado, así que conserva su nombre; R30x30 nunca tuvo el nombre de su material
        let mut p: Project = serde_json::from_value(serde_json::json!({
            "current": {"section": "C80x30 H45", "beam_section": "V20x50 H30"},
            "materials": [{"Name": "H35"}, {"Name": "H45"}, {"Name": "H30"}],
            "sections": [
                {"Name": "C80x30 H35", "Shape": "rect", "B": 0.3, "H": 0.8, "Material": "H35"},
                {"Name": "C80x30 H45", "Shape": "rect", "B": 0.3, "H": 0.8, "Material": "H45"},
                {"Name": "V20x50", "Shape": "rect", "B": 0.2, "H": 0.6, "Material": "H30"},
                {"Name": "V20x50 H30", "Shape": "rect", "B": 0.2, "H": 0.5, "Material": "H30"},
                {"Name": "R30x30", "Shape": "rect", "B": 0.3, "H": 0.3, "Material": "H21"}],
            "Models": [{"name": "M", "entities": [
                {"entity": "COLUMN", "id": "1", "data": {"Section": "C80x30 H35"}},
                {"entity": "COLUMN", "id": "2", "data": {"Section": "C80x30 H45"}},
                {"entity": "BEAM", "id": "3", "data": {"Section": "V20x50 H30"}}]}]
        }))
        .unwrap();
        upgrade_classes(&mut p, 48);
        let names: Vec<&str> = p.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["C80x30", "V20x50", "V20x50 H30", "R30x30"]);
        let member = |i: usize| match p.models[0].entities[i].element() {
            Some(ElementData::Member(d)) => (d.section, d.material),
            _ => panic!(),
        };
        assert_eq!(member(0), ("C80x30".into(), "H35".into()));
        assert_eq!(member(1), ("C80x30".into(), "H45".into()));
        assert_eq!(member(2), ("V20x50 H30".into(), "H30".into()));
        assert_eq!((p.current.section.as_str(), p.current.beam_section.as_str()), ("C80x30", "V20x50 H30"));
    }
}
