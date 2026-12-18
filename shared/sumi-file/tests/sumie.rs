//! Los proyectos de sumi-e leídos y escritos con la línea de versión de sumi-e no pierden nada: los proyectos del usuario
//! cuando están en esta máquina (`~/.config/sumi-e/base/base.sumi-proj`, `~/*.sumi-proj`).

use std::path::PathBuf;

use serde_json::{json, Map, Value};
use sumi_file::sumie;

/// Los mismos datos como los entiende el archivo: null y "" son uno, 0 y 0.0 son uno.
fn normalize(v: &Value) -> Value {
    match v {
        Value::Null => Value::String(String::new()),
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        Value::Object(o) => {
            let mut m = Map::new();
            for (k, x) in o {
                let x = normalize(x);
                if x == Value::String(String::new()) {
                    continue;
                }
                m.insert(k.clone(), x);
            }
            Value::Object(m)
        }
        x => x.clone(),
    }
}

/// `added`: un archivo más viejo puede ganar las claves que su versión no tenía (el SaveFile de Gambas escribe todas las tablas).
fn difference(a: &Value, b: &Value, path: &str, added: bool) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return Some(format!("{path}/{k}: missing after the round trip")),
                    Some(w) => {
                        if let Some(d) = difference(v, w, &format!("{path}/{k}"), added) {
                            return Some(d);
                        }
                    }
                }
            }
            if added {
                return None;
            }
            y.keys()
                .find(|k| !x.contains_key(*k))
                .map(|k| format!("{path}/{k}: added by the round trip"))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}: {} items, then {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (v, w))| difference(v, w, &format!("{path}[{i}]"), added))
        }
        _ if a == b => None,
        _ => Some(format!("{path}: {a} became {b}")),
    }
}

fn user_files() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return vec![];
    };
    let mut v = vec![home.join(".config/sumi-e/base/base.sumi-proj")];
    if let Ok(rd) = std::fs::read_dir(&home) {
        let mut found: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "sumi-proj"))
            .collect();
        found.sort();
        v.extend(found);
    }
    v.retain(|p| p.exists());
    v
}

#[test]
fn user_projects_round_trip() {
    for path in user_files() {
        let bytes = std::fs::read(&path).unwrap();
        let (p, info) = sumie::load_bytes(&bytes).unwrap();
        // lo que el archivo significa después del Upgrade propio de sumi-e
        let mut original: Map<String, Value> = serde_json::from_slice(&bytes).unwrap();
        sumie::upgrade_data(&mut original, info.version);
        original.insert("version".into(), json!(sumie::VERSION));
        original.insert("format".into(), json!("sumi-e"));
        let text = sumie::to_json(&p).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        let added = info.version < sumie::VERSION;
        if let Some(d) = difference(&normalize(&Value::Object(original)), &normalize(&written), "", added) {
            panic!("{}: {d}", path.display());
        }
        // y otra vez: estable
        let (p2, info2) = sumie::load_bytes(text.as_bytes()).unwrap();
        assert_eq!(info2.version, sumie::VERSION);
        assert_eq!(sumie::to_json(&p2).unwrap(), text, "{}", path.display());
        eprintln!("{}: version {}, {} entities", path.display(), info.version, p.entity_count());
    }
}
