//! The drawing entities' own data as typed values: text, dimensions, circles, arcs and polylines.
//!
//! sumi-e (and so Gambas' sumi-designer) still keeps these in the parameter arrays and a dimension's `"dim"`
//! object. Only this module reads and writes that layout. The rest of the program asks
//! `Drawing::of(&entity)` and writes back with `Drawing::write`, so the arrays stay a file detail.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::Entity;

/// A text (`cadText`): its string, font and how it is laid out
#[derive(Debug, Clone, PartialEq)]
pub struct TextData {
    pub text: String,
    /// "" = the default font
    pub font: String,
    /// Height of the capitals, m
    pub height: f64,
    /// Radians, in the plane of the text
    pub rotation: f64,
    /// Extrusion depth; 0 = flat filled letters
    pub thickness: f64,
    pub width_factor: f64,
    /// Radians
    pub oblique: f64,
    /// 0 left, 1 center, 2 right
    pub h_justify: i64,
    /// 0 baseline, 1 bottom, 2 middle, 3 top
    pub v_justify: i64,
    /// Between lines, in text heights
    pub line_spacing: f64,
}

impl Default for TextData {
    fn default() -> Self {
        TextData { text: String::new(), font: String::new(), height: 1.0, rotation: 0.0, thickness: 0.0, width_factor: 1.0, oblique: 0.0, h_justify: 0, v_justify: 0, line_spacing: 1.0 }
    }
}

/// How a dimension is set (`Rdim`, saved as `"dim"`), with its style
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DimensionData {
    /// A linear one's direction, degrees (0 along X, 90 along -Z)
    pub rotation: f64,
    /// Text that replaces the measure ("" = the measure)
    #[serde(rename = "textoverride", deserialize_with = "null_string")]
    pub text_override: String,
    #[serde(rename = "textrotation")]
    pub text_rotation: f64,
    #[serde(rename = "attachpoint")]
    pub attach_point: i64,
    pub oblique: f64,
    #[serde(rename = "usertext")]
    pub user_text: bool,
    pub mode: i64,
    pub regen: i64,
    #[serde(rename = "arcstart")]
    pub arc_start: f64,
    #[serde(rename = "arcend")]
    pub arc_end: f64,
    pub measure: f64,
    #[serde(rename = "horizdir")]
    pub horiz_dir: f64,
    #[serde(rename = "jogangle")]
    pub jog_angle: f64,
    #[serde(rename = "ordinatex")]
    pub ordinate_x: bool,
    #[serde(rename = "leaderlength")]
    pub leader_length: f64,
    /// Its dimension style's name (outside `"dim"` in the file)
    #[serde(skip)]
    pub style: String,
}

impl Default for DimensionData {
    fn default() -> Self {
        DimensionData {
            rotation: 0.0, text_override: String::new(), text_rotation: 0.0, attach_point: 5, oblique: 0.0, user_text: false, mode: 0, regen: -1,
            arc_start: 0.0, arc_end: 0.0, measure: 0.0, horiz_dir: 0.0, jog_angle: 0.0, ordinate_x: false, leader_length: 0.0, style: "standard".into(),
        }
    }
}

fn null_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// A drawing entity's data, by its type; None for anything else
#[derive(Debug, Clone, PartialEq)]
pub enum Drawing {
    Text(TextData),
    Dimension(DimensionData),
    Circle { radius: f64 },
    /// Degrees, counterclockwise from +X
    Arc { radius: f64, start: f64, end: f64 },
    Polyline { closed: bool },
}

impl Drawing {
    /// A new one of a type, with Gambas' defaults
    pub fn new(gender: &str) -> Option<Drawing> {
        Some(match gender {
            "TEXT" => Drawing::Text(TextData::default()),
            g if g.starts_with("DIMENSION") => Drawing::Dimension(DimensionData::default()),
            "CIRCLE" => Drawing::Circle { radius: 1.0 },
            "ARC" => Drawing::Arc { radius: 1.0, start: 0.0, end: 360.0 },
            "POLYLINE" | "LWPOLYLINE" | "POLYGON" | "RECTANGLE" | "SPLINE" => Drawing::Polyline { closed: false },
            _ => return None,
        })
    }

    /// The entity's data, read from the file's layout
    pub fn of(e: &Entity) -> Option<Drawing> {
        let f = |i: usize, d: f64| e.fparam.as_ref().and_then(|a| a.get(i)).copied().unwrap_or(d);
        let s = |i: usize| e.sparam.as_ref().and_then(|a| a.get(i)).cloned().unwrap_or_default();
        Some(match Drawing::new(&e.entity)? {
            Drawing::Text(_) => Drawing::Text(TextData {
                text: s(0), font: s(1), height: f(0, 1.0), rotation: f(1, 0.0), thickness: f(2, 0.0), width_factor: f(3, 1.0), oblique: f(4, 0.0),
                h_justify: f(5, 0.0) as i64, v_justify: f(6, 0.0) as i64, line_spacing: f(7, 1.0),
            }),
            Drawing::Dimension(_) => {
                let mut d: DimensionData = e.extra.get("dim").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
                d.style = e.extra.get("dimstyle").and_then(Value::as_str).unwrap_or("standard").to_string();
                Drawing::Dimension(d)
            }
            Drawing::Circle { .. } => Drawing::Circle { radius: f(0, 1.0) },
            Drawing::Arc { .. } => Drawing::Arc { radius: f(0, 1.0), start: f(1, 0.0), end: f(2, 360.0) },
            Drawing::Polyline { .. } => Drawing::Polyline { closed: e.iparam.as_ref().and_then(|a| a.first()).is_some_and(|i| i & 1 == 1) },
        })
    }

    /// Writes it into the entity in the file's layout (sumi-e reads it so)
    pub fn write(&self, e: &mut Entity) {
        match self {
            Drawing::Text(t) => {
                e.fparam = Some(vec![t.height, t.rotation, t.thickness, t.width_factor, t.oblique, t.h_justify as f64, t.v_justify as f64, t.line_spacing]);
                e.sparam = Some(vec![t.text.clone(), t.font.clone()]);
                e.iparam.get_or_insert_with(Vec::new);
            }
            Drawing::Dimension(d) => {
                e.extra.insert("dim".into(), serde_json::to_value(d).unwrap_or(json!({})));
                e.extra.insert("dimstyle".into(), json!(d.style));
                e.extra.entry("dimver").or_insert(json!(3));
            }
            Drawing::Circle { radius } => e.fparam = Some(vec![*radius]),
            Drawing::Arc { radius, start, end } => e.fparam = Some(vec![*radius, *start, *end]),
            Drawing::Polyline { closed } => {
                let mut a = e.iparam.take().unwrap_or_default();
                if a.is_empty() {
                    a.push(0);
                }
                a[0] = (a[0] & !1) | *closed as i64;
                e.iparam = Some(a);
            }
        }
    }

    /// Its values by Gambas' property names (the inspector, GET, the assistant)
    pub fn props(&self) -> Map<String, Value> {
        let v = match self {
            Drawing::Text(t) => json!({"text": t.text, "font": t.font, "height": t.height, "rotation": t.rotation, "thickness": t.thickness,
                "widthFactor": t.width_factor, "oblique": t.oblique, "hJustify": t.h_justify, "vJustify": t.v_justify, "lineSpacing": t.line_spacing}),
            Drawing::Dimension(d) => json!({"rotation": d.rotation, "text": d.text_override, "style": d.style}),
            Drawing::Circle { radius } => json!({"radius": radius}),
            Drawing::Arc { radius, start, end } => json!({"radius": radius, "start": start, "end": end}),
            Drawing::Polyline { closed } => json!({"closed": closed}),
        };
        v.as_object().cloned().unwrap_or_default()
    }

    /// Sets one value by its property name: Err if it has no such property or the value doesn't fit
    pub fn set(&mut self, name: &str, v: &Value) -> Result<(), String> {
        let num = || v.as_f64().or_else(|| v.as_str().and_then(|s| s.replace(',', ".").parse().ok())).ok_or_else(|| format!("{name}: a number"));
        let text = || v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
        match (self, name) {
            (Drawing::Text(t), "text") => t.text = text(),
            (Drawing::Text(t), "font") => t.font = text(),
            (Drawing::Text(t), "height") => t.height = num()?,
            (Drawing::Text(t), "rotation") => t.rotation = num()?,
            (Drawing::Text(t), "thickness") => t.thickness = num()?,
            (Drawing::Text(t), "widthFactor") => t.width_factor = num()?,
            (Drawing::Text(t), "oblique") => t.oblique = num()?,
            (Drawing::Text(t), "hJustify") => t.h_justify = num()? as i64,
            (Drawing::Text(t), "vJustify") => t.v_justify = num()? as i64,
            (Drawing::Text(t), "lineSpacing") => t.line_spacing = num()?,
            (Drawing::Dimension(d), "rotation") => d.rotation = num()?,
            (Drawing::Dimension(d), "text") => {
                d.text_override = text();
                d.user_text = !d.text_override.is_empty();
            }
            (Drawing::Dimension(d), "style") => d.style = text(),
            (Drawing::Circle { radius }, "radius") | (Drawing::Arc { radius, .. }, "radius") => *radius = num()?,
            (Drawing::Arc { start, .. }, "start") => *start = num()?,
            (Drawing::Arc { end, .. }, "end") => *end = num()?,
            (Drawing::Polyline { closed }, "closed") => *closed = v.as_bool().unwrap_or_else(|| v.as_f64().is_some_and(|x| x != 0.0) || matches!(v.as_str(), Some("yes" | "true"))),
            (_, n) => return Err(format!("no property {n}")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Gambas wrote reads back and writes the same layout
    #[test]
    fn round_trip() {
        let j = json!({"entity": "TEXT", "id": "1", "layer": "0", "pts": [1, 0, 1], "fparam": [0.3, 0, 0, 1, 0, 0, 0, 1], "iparam": [], "sparam": ["Hola", ""]});
        let mut e: Entity = serde_json::from_value(j).unwrap();
        let Some(Drawing::Text(t)) = Drawing::of(&e) else { panic!() };
        assert_eq!((t.text.as_str(), t.height), ("Hola", 0.3));
        let before = (e.fparam.clone(), e.sparam.clone());
        Drawing::Text(t).write(&mut e);
        assert_eq!((e.fparam.clone(), e.sparam.clone()), before);
        let j = json!({"entity": "DIMENSION_LINEAR", "id": "2", "layer": "0", "pts": [], "dimstyle": "standard", "dimver": 3,
            "dim": {"mode": 0, "regen": -1, "arcend": 0, "measure": 0, "oblique": 0, "arcstart": 0, "horizdir": 0, "jogangle": 0, "rotation": 90,
            "usertext": false, "ordinatex": false, "attachpoint": 5, "leaderlength": 0, "textoverride": null, "textrotation": 0}});
        let mut e: Entity = serde_json::from_value(j).unwrap();
        let Some(Drawing::Dimension(d)) = Drawing::of(&e) else { panic!() };
        assert_eq!(d.rotation, 90.0);
        Drawing::Dimension(d).write(&mut e);
        assert_eq!(e.extra["dim"]["attachpoint"], json!(5));
        assert_eq!(e.extra["dim"]["rotation"], json!(90.0));
    }
}
