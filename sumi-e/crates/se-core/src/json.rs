//! Reading values the way Gambas' `ImportJson` does: `c.Exist(k)` keeps the default when a key is missing, and
//! a value is converted as Gambas converts it on assignment (a JSON `null` is an empty text, 0 or False).

use serde_json::{Map, Value};

pub type Obj = Map<String, Value>;

/// `CFloat`: numbers, booleans (True = -1) and numeric texts; anything else 0.
pub fn as_f64(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::Bool(b) => {
            if *b {
                -1.0
            } else {
                0.0
            }
        }
        Value::String(s) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// `CInt` (truncating toward zero, as Gambas does on assigning a Float to an Integer).
pub fn as_i64(v: &Value) -> i64 {
    match v {
        Value::Number(n) => n.as_i64().unwrap_or_else(|| as_f64(v) as i64),
        _ => as_f64(v) as i64,
    }
}

/// `CBool`: a number is True unless 0, a text unless empty.
pub fn as_bool(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Null => false,
        _ => true,
    }
}

pub fn as_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        _ => String::new(),
    }
}

/// Gambas' `If c[k] Then`: present and not null, empty, 0 or False.
pub fn truthy(c: &Obj, k: &str) -> bool {
    c.get(k).is_some_and(as_bool)
}

pub fn f64_if(c: &Obj, k: &str, out: &mut f64) {
    if let Some(v) = c.get(k) {
        *out = as_f64(v);
    }
}

pub fn i64_if(c: &Obj, k: &str, out: &mut i64) {
    if let Some(v) = c.get(k) {
        *out = as_i64(v);
    }
}

pub fn bool_if(c: &Obj, k: &str, out: &mut bool) {
    if let Some(v) = c.get(k) {
        *out = as_bool(v);
    }
}

/// `x = c[k]` without a check: missing reads as null, an empty text.
pub fn string(c: &Obj, k: &str) -> String {
    c.get(k).map(as_string).unwrap_or_default()
}

/// `JsonFile.ToFloats`: a list of numbers (null = none).
pub fn floats(v: Option<&Value>) -> Vec<f64> {
    match v {
        Some(Value::Array(a)) => a.iter().map(as_f64).collect(),
        _ => Vec::new(),
    }
}

/// A point `[x, y, z]` when the list has at least three numbers, else `keep`.
pub fn xyz(v: Option<&Value>, keep: [f64; 3]) -> [f64; 3] {
    let f = floats(v);
    if f.len() >= 3 {
        [f[0], f[1], f[2]]
    } else {
        keep
    }
}

/// A float as Gambas' JSON writes it: whole numbers as integers.
pub fn num(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        Value::from(x as i64)
    } else {
        Value::from(x)
    }
}

pub fn point(p: [f64; 3]) -> Value {
    Value::Array(p.iter().map(|x| num(*x)).collect())
}

/// An empty text is written as null, as Gambas' JSON.Encode writes a Null string.
pub fn text(s: &str) -> Value {
    if s.is_empty() {
        Value::Null
    } else {
        Value::from(s)
    }
}
