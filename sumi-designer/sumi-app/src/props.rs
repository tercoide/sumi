//! Named properties of the BIM elements (`EntityProps`): what the inspector, SET, GET, ADD and the assistant read
//! and write by name (`kind`, `along`, `height`...). The list is Gambas' own (`props_table.rs`, generated from its
//! classes): a slot `d.Field` is the element's data field, `p0`..`p5` the coordinates of its points.

use serde_json::{json, Map, Value};
use sumi_file::Entity;

pub struct Def {
    pub name: &'static str,
    pub ty: &'static str,
    pub slot: &'static str,
    pub default: &'static str,
    #[allow(dead_code)]
    pub help: &'static str,
    pub read_only: bool,
}

/// The properties of an entity type, in Gambas' order
pub fn defs(gender: &str) -> Vec<Def> {
    crate::props_table::PROPS
        .iter()
        .filter(|r| r.0 == gender)
        .map(|r| match own_input(gender, r.1) {
            // a stair's riser and tread: Gambas derives them; here they can be its own (`riser_set`, `tread_set`)
            Some(_) if r.1 == "riser" => Def { name: r.1, ty: r.2, slot: r.3, default: r.4, help: "Height of each riser, m; set it to fix it (the stair then climbs as many of them as fit, maybe short of the level above), 0 = from its height", read_only: false },
            Some(_) => Def { name: r.1, ty: r.2, slot: r.3, default: r.4, help: "Going of each step, m; set it to fix it, 0 = 2 risers + tread = 0.63 (a spiral's on its walking line, mid width)", read_only: false },
            None => Def { name: r.1, ty: r.2, slot: r.3, default: r.4, help: r.5, read_only: r.6 },
        })
        .collect()
}

/// A derived value that can also be the user's own: the field that keeps it. Shown is what it came to
/// (`Riser`), written is the user's (`RiserSet`, 0 = derived again)
pub fn own_input(gender: &str, name: &str) -> Option<&'static str> {
    match (gender, name.to_ascii_lowercase().as_str()) {
        ("STAIR", "riser") => Some("RiserSet"),
        ("STAIR", "tread") => Some("TreadSet"),
        _ => None,
    }
}

/// The data fields of a type that the program works out (read only), by their field name
pub fn derived_fields(gender: &str) -> Vec<&'static str> {
    defs(gender).into_iter().filter(|d| d.read_only).filter_map(|d| d.slot.strip_prefix("d.")).collect()
}

/// The writable property names of a type: a drawing entity's from its typed data, else Gambas' table
pub fn names(gender: &str) -> Vec<String> {
    if let Some(dr) = sumi_file::drawing::Drawing::new(gender) {
        return dr.props().keys().cloned().collect();
    }
    defs(gender).into_iter().filter(|p| !p.read_only && !p.slot.starts_with('p')).map(|p| p.name.to_string()).collect()
}

/// Whether a type has a property
pub fn has(gender: &str, name: &str) -> bool {
    match sumi_file::drawing::Drawing::new(gender) {
        Some(dr) => dr.props().contains_key(name),
        None => find(gender, name).is_some(),
    }
}

pub fn find(gender: &str, name: &str) -> Option<Def> {
    defs(gender).into_iter().find(|d| d.name.eq_ignore_ascii_case(name))
}

/// A property's name as the inspector shows it, in the current language: the data field it is stored in
/// (`waist` -> `Waist` -> "Espesor de losa"), else the name itself
pub fn label(gender: &str, name: &str) -> String {
    let field = find(gender, name).and_then(|d| d.slot.strip_prefix("d.").map(str::to_string));
    let field = field.unwrap_or_else(|| {
        let mut c = name.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    });
    match sumi_i18n::t(&field) {
        x if x != field => x.to_string(),
        _ => sumi_i18n::t(name).to_string(),
    }
}

fn data(e: &Entity) -> Map<String, Value> {
    e.element().map(|d| d.to_json()).unwrap_or_default()
}

/// A property's value, as JSON
pub fn get(e: &Entity, name: &str) -> Option<Value> {
    if let Some(dr) = e.drawing() {
        return dr.props().get(name).cloned();
    }
    let d = find(&e.entity, name)?;
    if let Some(field) = d.slot.strip_prefix("d.") {
        let v = data(e).get(field).cloned().unwrap_or(Value::Null);
        return Some(match d.ty {
            "bool" => json!(v.as_f64().unwrap_or(0.0) != 0.0 || v.as_bool().unwrap_or(false)),
            "string" if v.is_null() => json!(""),
            _ => v,
        });
    }
    if let Some(k) = d.slot.strip_prefix('p').and_then(|k| k.parse::<usize>().ok()) {
        return e.pts.get(k).map(|v| json!(v));
    }
    if d.slot == "x" {
        // Entity.Props: the entity's own named values, saved as "props"
        return Some(e.extra.get("props").and_then(|p| p.get(d.name)).cloned().unwrap_or_else(|| json!(d.default)));
    }
    None
}

/// Every property of an entity, name -> value (`ToCollection`)
pub fn all(e: &Entity) -> Map<String, Value> {
    if let Some(dr) = e.drawing() {
        return dr.props();
    }
    defs(&e.entity).iter().filter_map(|d| Some((d.name.to_string(), get(e, d.name)?))).collect()
}

/// The value converted to the property's type, or why not (`Convert`)
fn convert(d: &Def, v: &Value) -> Result<Value, String> {
    match d.ty {
        "float" | "length" | "deg" | "rad" | "int" => {
            let f = match v {
                Value::Number(n) => n.as_f64().unwrap_or(0.0),
                Value::String(s) => s.trim().replace(',', ".").parse::<f64>().map_err(|_| format!("{} must be a number, not '{s}'", d.name))?,
                Value::Bool(b) => *b as i64 as f64,
                Value::Null => return Err(format!("{} needs a value", d.name)),
                _ => return Err(format!("{} must be a number", d.name)),
            };
            Ok(if d.ty == "int" { json!(f.round() as i64) } else { json!(f) })
        }
        "bool" => Ok(json!(match v {
            Value::Bool(b) => *b as i64,
            Value::Number(n) => (n.as_f64().unwrap_or(0.0) != 0.0) as i64,
            Value::String(s) => matches!(s.trim().to_lowercase().as_str(), "yes" | "true" | "1" | "si" | "sí" | "on") as i64,
            _ => return Err(format!("{} must be yes or no", d.name)),
        })),
        _ => Ok(json!(match v {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        })),
    }
}

/// Sets a property (`SetValue`): "" or why not. Read-only ones only with `force`. It doesn't rebuild anything.
pub fn set(e: &mut Entity, name: &str, v: &Value, force: bool) -> Result<(), String> {
    if let Some(mut dr) = e.drawing() {
        dr.set(name, v).map_err(|x| format!("{}: {x}", e.entity))?;
        e.set_drawing(&dr);
        return Ok(());
    }
    let Some(d) = find(&e.entity, name) else { return Err(format!("{} has no property {name}", e.entity)) };
    if d.read_only && !force {
        return Err(format!("{} is read only", d.name));
    }
    let val = convert(&d, v)?;
    if let Some(field) = own_input(&e.entity, d.name).or_else(|| d.slot.strip_prefix("d.")) {
        let mut m = data(e);
        m.insert(field.to_string(), val);
        let el = sumi_file::data::ElementData::from_json(&e.entity, &m).ok_or_else(|| format!("{}: bad data", e.entity))?;
        e.set_element(&el);
        return Ok(());
    }
    if let Some(k) = d.slot.strip_prefix('p').and_then(|k| k.parse::<usize>().ok()) {
        if force {
            return Ok(()); // reading a file or an ADD: its points rule
        }
        if let (Some(slot), Some(f)) = (e.pts.get_mut(k), val.as_f64()) {
            *slot = f;
        }
        return Ok(());
    }
    if d.slot == "x" {
        let props = e.extra.entry("props").or_insert_with(|| json!({}));
        if !props.is_object() {
            *props = json!({});
        }
        props[d.name] = val;
        return Ok(());
    }
    Err(format!("{} can't be set", d.name))
}

/// Every property not given gets its default (`ApplyDefaults`, for ADD)
pub fn apply_defaults(e: &mut Entity, given: &Map<String, Value>) {
    for d in defs(&e.entity) {
        if d.read_only || d.slot.starts_with('p') || given.keys().any(|k| k.eq_ignore_ascii_case(d.name)) {
            continue;
        }
        let v = convert(&d, &json!(d.default)).unwrap_or_else(|_| match d.ty {
            "bool" | "int" => json!(0),
            "string" => json!(""),
            _ => json!(0.0),
        });
        let _ = set(e, d.name, &v, true);
    }
}

/// The properties as a JSON schema's "properties" (the assistant's tools)
#[allow(dead_code)]
pub fn schema(gender: &str) -> Map<String, Value> {
    defs(gender)
        .iter()
        .filter(|d| !d.read_only)
        .map(|d| {
            let ty = match d.ty {
                "string" => "string",
                "int" => "integer",
                "bool" => "boolean",
                _ => "number",
            };
            (d.name.to_string(), json!({"type": ty, "description": d.help}))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every data field a property names exists in the Rust data classes (the table and sumi-file agree)
    #[test]
    fn every_field_is_known() {
        let mut bad = Vec::new();
        for r in crate::props_table::PROPS {
            let Some(field) = r.3.strip_prefix("d.") else { continue };
            let Some(el) = sumi_file::data::ElementData::new(r.0) else {
                bad.push(format!("{}: no data class", r.0));
                continue;
            };
            // a sample value set through the JSON comes back: the data class has that field
            let sample = if r.2 == "string" { json!("x7") } else { json!(7) };
            let mut m = el.to_json();
            m.insert(field.to_string(), sample.clone());
            let back = sumi_file::data::ElementData::from_json(r.0, &m).map(|x| x.to_json()).unwrap_or_default();
            let same = back.get(field).is_some_and(|v| v == &sample || v.as_f64() == Some(7.0));
            if !same {
                bad.push(format!("{}.{} ({})", r.0, field, r.1));
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    fn set_and_get_by_name() {
        let mut e: Entity = serde_json::from_value(json!({"entity": "ELECBOX", "id": "1", "pts": [0.0, 1.0, 2.0]})).unwrap();
        e.set_element(&sumi_file::data::ElementData::new("ELECBOX").unwrap());
        set(&mut e, "kind", &json!("switch"), false).unwrap();
        set(&mut e, "height", &json!("1,25"), false).unwrap();
        assert_eq!(get(&e, "kind"), Some(json!("switch")));
        assert_eq!(get(&e, "height").and_then(|v| v.as_f64()), Some(1.25));
        assert!(set(&mut e, "problem", &json!("x"), false).is_err());
        assert!(set(&mut e, "nonsense", &json!(1), false).is_err());
    }
}
