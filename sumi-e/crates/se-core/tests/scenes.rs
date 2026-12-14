//! The scenes, environments, sounds and sprites of the user's sumi-e projects, read and written again, are what
//! Gambas writes for them: compared with Gambas' own save of each file when it is in `target/gambas-check/sumie-rt`
//! (`<n>-gambas.sumi-proj`, made by the oracle hook, see `docs/port-notes/sumi-e.md`), else with the file.

use std::path::PathBuf;

use se_core::SceneData;
use serde_json::{json, Map, Value};
use sumi_file::sumie;

fn normalize(v: &Value) -> Value {
    match v {
        Value::Null => Value::String(String::new()),
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        Value::Object(o) => {
            let mut m = Map::new();
            for (k, x) in o {
                let x = normalize(x);
                if x != Value::String(String::new()) {
                    m.insert(k.clone(), x);
                }
            }
            Value::Object(m)
        }
        x => x.clone(),
    }
}

fn difference(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                let Some(w) = y.get(k) else {
                    return Some(format!("{path}/{k}: missing"));
                };
                if let Some(d) = difference(v, w, &format!("{path}/{k}")) {
                    return Some(d);
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| format!("{path}/{k}: added"))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (v, w))| difference(v, w, &format!("{path}[{i}]"))),
        (Value::Number(x), Value::Number(y))
            if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= 1e-9 =>
        {
            None
        }
        _ if a == b => None,
        _ => Some(format!("{path}: {a} vs {b}")),
    }
}

fn files() -> Vec<(PathBuf, Option<PathBuf>)> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return vec![];
    };
    let mut v = vec![home.join(".config/sumi-e/base/base.sumi-proj")];
    let mut found: Vec<PathBuf> = std::fs::read_dir(&home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "sumi-proj"))
        .collect();
    found.sort();
    v.extend(found);
    let oracle = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/gambas-check/sumie-rt");
    let mut out: Vec<(PathBuf, Option<PathBuf>)> = v
        .into_iter()
        .enumerate()
        .filter(|(_, p)| p.exists())
        .map(|(i, p)| {
            let g = oracle.join(format!("{}-gambas.sumi-proj", i + 1));
            // a file saved since the reference was made (by sumi-e) is compared with itself
            let stale = g.exists() && matches!((std::fs::metadata(&p).and_then(|m| m.modified()), std::fs::metadata(&g).and_then(|m| m.modified())), (Ok(f), Ok(r)) if f > r);
            (p, (g.exists() && !stale).then_some(g))
        })
        .collect();
    // every kind of scene data (sounds, billboards, saved cameras, a sun study, a lost environment...)
    let synthetic = oracle.join("9-synthetic.sumi-proj");
    let g = oracle.join("9-gambas.sumi-proj");
    if synthetic.exists() && g.exists() {
        out.push((synthetic, Some(g)));
    }
    out
}

const KEYS: [&str; 5] = ["Environments", "Sounds", "SoundMix", "Sprites", "Scenes"];

#[test]
fn scenes_as_gambas_writes_them() {
    for (path, gambas) in files() {
        let (mut p, _) = sumie::load(&path).unwrap();
        let d = SceneData::from_project(&p);
        d.write_into(&mut p);
        let written: Value = serde_json::from_str(&sumie::to_json(&p).unwrap()).unwrap();
        let reference: Value = match &gambas {
            Some(g) => serde_json::from_str(&std::fs::read_to_string(g).unwrap()).unwrap(),
            None => serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap(),
        };
        for k in KEYS {
            if let Some(diff) = difference(&normalize(&reference[k]), &normalize(&written[k]), k) {
                panic!("{} ({}): {diff}", path.display(), if gambas.is_some() { "Gambas' save" } else { "the file" });
            }
        }
        eprintln!(
            "{}: {} scenes, {} environments, {} lights{}",
            path.display(),
            d.scenes.len(),
            d.environments.len(),
            d.scenes.iter().map(|s| s.lights.len()).sum::<usize>(),
            if gambas.is_some() { ", as Gambas' save" } else { "" }
        );
    }
}
