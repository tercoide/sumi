//! A design read and saved as sumi-e does it (`Design`) gives the same bytes as the Gambas sumi-e: compared with
//! what the Gambas program (the oracle, `docs/port-notes/sumi-e.md`) saved for the same file.
//! - `tests/data`: made by the oracle, checked everywhere: an empty design (every default Gambas gives one:
//!   tables, H21 and F24, the arrows, a Model, a scene with its sun and environment, the headers), texts that
//!   need escapes and numbers in every form, and ids missing or repeated everywhere.
//! - The user's projects and the synthetic scene file, when their references are in `target/gambas-check/sumie-rt`.

use std::path::{Path, PathBuf};

use se_core::Design;
use serde_json::Value;
use sumi_file::library;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

/// What Rust saves for `input`; the Gambas oracle ran with no user library: the factory materials.
fn saved(input: &Path) -> String {
    Design::load(input, &library::defaults()).unwrap().to_json().unwrap()
}

/// The first line that differs, for the message.
fn first_difference(a: &str, b: &str) -> String {
    for (i, (x, y)) in a.lines().zip(b.lines()).enumerate() {
        if x != y {
            let k = x.chars().zip(y.chars()).take_while(|(u, v)| u == v).count();
            let cut = |s: &str| s.chars().skip(k.saturating_sub(60)).take(140).collect::<String>();
            return format!("line {}:\n  gambas: {}\n  rust:   {}", i + 1, cut(x), cut(y));
        }
    }
    format!("line counts {} vs {}", a.lines().count(), b.lines().count())
}

/// Whether `file` was written after `reference` was made.
fn changed_since(file: &Path, reference: &Path) -> bool {
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    matches!((time(file), time(reference)), (Some(f), Some(r)) if f > r)
}

fn same_bytes(input: &Path, gambas: &Path) {
    let g = std::fs::read_to_string(gambas).unwrap();
    let r = saved(input);
    assert!(g == r, "{}: {}", input.display(), first_difference(&g, &r));
}

#[test]
fn an_empty_design_gets_what_gambas_gives_it() {
    same_bytes(&data("empty.sumi-proj"), &data("empty-gambas.sumi-proj"));
    // and it loads again into the same, but for the handles each load spends as Gambas' does: the four arrows
    // made again, the Model's and the Scene's constructors
    let d = Design::load(&data("empty-gambas.sumi-proj"), &library::defaults()).unwrap();
    let again = d.to_json().unwrap();
    let first = std::fs::read_to_string(data("empty-gambas.sumi-proj")).unwrap();
    assert_eq!(d.project.drawing["HandSeed"], 0x400D + 6);
    let first = first.replace("\"HandSeed\":16397", "\"HandSeed\":16403").replace("\"HANDSEED\":\"400D\"", "\"HANDSEED\":\"4013\"");
    assert!(again == first, "{}", first_difference(&first, &again));
    assert_eq!(d.scenes.scenes.len(), 1);
    assert_eq!(d.project.materials.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["H21", "F24"]);
}

#[test]
fn texts_and_numbers_as_gambas_writes_them() {
    same_bytes(&data("escapes.sumi-proj"), &data("escapes-gambas.sumi-proj"));
}

/// Without the entities' param lists: they come with the entity classes (a LINE always writes its empty
/// `fparam`, `iparam`, `sparam`).
fn without_params(v: &mut Value) {
    if let Some(models) = v.get_mut("Models").and_then(Value::as_array_mut) {
        for m in models {
            for e in m.get_mut("entities").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some(o) = e.as_object_mut() {
                    for k in ["fparam", "iparam", "sparam"] {
                        o.shift_remove(k);
                    }
                }
            }
        }
    }
}

#[test]
fn missing_and_repeated_ids_names_and_references() {
    let mut g: Value = serde_json::from_str(&std::fs::read_to_string(data("ids-gambas.sumi-proj")).unwrap()).unwrap();
    let mut r: Value = serde_json::from_str(&saved(&data("ids.sumi-proj"))).unwrap();
    without_params(&mut g);
    without_params(&mut r);
    assert_eq!(g, r);
    // the handles spent as Gambas spends them, and what came of each
    assert_eq!(r["drawing"]["HandSeed"], 20020);
    let names = |k: &str, n: &str| -> Vec<(String, String)> {
        r[k].as_array().unwrap().iter().map(|x| (x["id"].as_str().unwrap_or("").into(), x[n].as_str().unwrap().into())).collect()
    };
    assert_eq!(names("layers", "Name"), [("10".into(), "0".into()), ("".into(), "B".into())]);
    assert_eq!(
        names("Environments", "Name"),
        [("e1".into(), "E".into()), ("4E2F".into(), "Environment2".into()), ("4E30".into(), "Environment3".into())]
    );
    assert_eq!(
        names("Scenes", "Name"),
        [("s1".into(), "S".into()), ("4E33".into(), "<new scene>".into()), ("4E34".into(), "<new scene>".into())]
    );
    let ids: Vec<&str> = r["Models"][0]["entities"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["4E2D", "AA", "4E2E"]);
    assert_eq!(r["Models"][2]["IsAuxiliar"], true);
}

#[test]
fn the_users_projects_as_gambas_saves_them() {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
    let oracle = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/gambas-check/sumie-rt");
    let mut files = vec![home.join(".config/sumi-e/base/base.sumi-proj")];
    let mut found: Vec<PathBuf> = std::fs::read_dir(&home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "sumi-proj"))
        .collect();
    found.sort();
    files.extend(found);
    for (i, f) in files.iter().enumerate() {
        let g = oracle.join(format!("{}-gambas.sumi-proj", i + 1));
        // the reference is of the file as it was: one saved since (by sumi-e) has nothing to be compared with
        if f.exists() && g.exists() && !changed_since(f, &g) {
            same_bytes(f, &g);
            eprintln!("{}: as Gambas saves it", f.display());
        }
    }
    let (s, g) = (oracle.join("9-synthetic.sumi-proj"), oracle.join("9-gambas.sumi-proj"));
    if s.exists() && g.exists() {
        same_bytes(&s, &g);
    }
}

/// The user's "lote 60" project, a fixed copy (`tests/data/lote60.sumi-proj`): the live file may change, this does not.
/// The copy is kept only on the user's machine (the repository is public): without it there is nothing to check.
#[test]
fn the_lote_60_copy_reads_saves_and_reads_again() {
    let copy = data("lote60.sumi-proj");
    if !copy.exists() {
        return;
    }
    let d = Design::load(&copy, &library::defaults()).unwrap();
    assert!(d.entities().len() > 50, "{} entities", d.entities().len());
    assert!(!d.scenes.scenes.is_empty());
    // saving and reading what was saved changes nothing, and the bytes settle
    let once = d.to_json().unwrap();
    let again = Design::load_bytes(once.as_bytes(), &library::defaults()).unwrap();
    assert_eq!(again.entities().len(), d.entities().len());
    assert_eq!(again.scenes.scenes.len(), d.scenes.scenes.len());
    // (ids given to what had none are given at the first reading, so the bytes settle at the second saving)
    let twice = again.to_json().unwrap();
    let third = Design::load_bytes(twice.as_bytes(), &library::defaults()).unwrap().to_json().unwrap();
    // (a reading takes a few handles from the seed that the file keeps in two header lines; they are left out)
    let body = |t: &str| t.lines().filter(|l| !l.starts_with("\"drawing\"") && !l.starts_with("\"headers\"")).collect::<Vec<_>>().join("\n");
    assert!(body(&twice) == body(&third), "{}", first_difference(&body(&twice), &body(&third)));
    // every entity has an id and they are all different
    let mut ids: Vec<&str> = d.entities().iter().map(|e| e.id.as_str()).collect();
    assert!(ids.iter().all(|i| !i.is_empty()));
    ids.sort_unstable();
    let n = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), n);
}
