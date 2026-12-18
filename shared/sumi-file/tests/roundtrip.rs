//! Leer y escribir no pierde nada: en proyectos chicos hechos aquí (corre en todos lados, también en CI) y en los
//! proyectos reales del usuario cuando están en esta máquina (`~/hotel`, `~/mesas.sumi-proj`, `~/test 1.sumi-proj`;
//! `SUMI_TEST_FILES` = una carpeta agrega sus archivos de proyecto).

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use sumi_file::io::{self, Kind};
use sumi_file::{load, load_bytes, save, Project};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sumi-file-tests-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

/// Los mismos datos como los entiende el archivo: un texto que falta, "" y null son uno; 0 y 0.0 son uno; una entidad es
/// visible salvo que diga otra cosa; un Modelo sin entidades puede omitirlas.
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
                if k == "visible" && x == Value::Bool(true) {
                    continue;
                }
                if k == "entities" && x == json!([]) {
                    continue;
                }
                m.insert(k.clone(), x);
            }
            Value::Object(m)
        }
        x => x.clone(),
    }
}

/// `added`: si la ida y vuelta puede agregar claves (un archivo viejo recibe los campos que su versión no tenía, con los
/// valores por omisión de las clases, como los escribe todos el ExportJson de Gambas).
fn first_difference(a: &Value, b: &Value, path: &str, added: bool) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return Some(format!("{path}/{k}: missing after the round trip")),
                    Some(w) => {
                        if let Some(d) = first_difference(v, w, &format!("{path}/{k}"), added) {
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
                return Some(format!("{path}: {} items, {} after", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (v, w))| first_difference(v, w, &format!("{path}[{i}]"), added))
        }
        _ if a == b => None,
        _ => Some(format!("{path}: {a} became {b}")),
    }
}

/// Todo guardado escribe todas las tablas; una tabla que falta en un archivo es una vacía.
fn drop_empty_tables(mut v: Map<String, Value>) -> Map<String, Value> {
    v.retain(|_, x| !(x == &json!([]) || x == &json!({})));
    v
}

/// El archivo como se leyó, menos las claves que reescribe todo guardado.
fn file_value(bytes: &[u8]) -> Value {
    let (p, info) = load_bytes(bytes).unwrap();
    assert!(info.version >= 1);
    let mut v: Map<String, Value> = serde_json::from_slice(bytes).unwrap();
    sumi_file::upgrade::upgrade(&mut v, info.version);
    if info.version < 49 {
        // los pasos sobre las clases (ejes de columnas viejas, alturas de niveles, materiales de miembros) cambian lo que cambian
        let mut q: sumi_file::Project = serde_json::from_value(Value::Object(v)).unwrap();
        sumi_file::upgrade::upgrade_classes(&mut q, info.version);
        v = match serde_json::to_value(&q).unwrap() {
            Value::Object(m) => m,
            _ => unreachable!(),
        };
    }
    if io::written_version(info.version) == sumi_file::FILE_VERSION {
        // un guardado a la versión actual escribe los arreglos de los elementos como "data", como hace Gambas
        for key in ["Models", "Assets"] {
            for c in v
                .get_mut(key)
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                for e in c
                    .get_mut("entities")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    let mut ent: sumi_file::Entity = serde_json::from_value(e.clone()).unwrap();
                    ent.upgrade_data();
                    *e = serde_json::to_value(&ent).unwrap();
                }
            }
        }
    }
    v.remove("format");
    v.remove("version");
    let _ = p;
    normalize(&Value::Object(drop_empty_tables(v)))
}

fn saved_value(p: &Project) -> Value {
    let s = io::to_json(p).unwrap();
    let mut v: Map<String, Value> = serde_json::from_str(&s).unwrap();
    assert_eq!(v["format"], "designer-e");
    assert_eq!(v["version"], io::written_version(p.version));
    v.remove("format");
    v.remove("version");
    normalize(&Value::Object(drop_empty_tables(v)))
}

fn check_file(path: &Path) {
    let bytes = std::fs::read(path).unwrap();
    let (p, info) = load_bytes(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let before = file_value(&bytes);
    let after = saved_value(&p);
    if let Some(d) = first_difference(&before, &after, "", info.version < 46) {
        panic!("{}: {d}", path.display());
    }
    // y lo que se escribió se lee de vuelta como el mismo proyecto
    let (q, _) = load_bytes(io::to_json(&p).unwrap().as_bytes()).unwrap();
    assert_eq!(saved_value(&q), after, "{}", path.display());
}

const SMALL: &str = r#"{
"format": "designer-e", "version": 46,
"drawing": {"HandSeed": 100}, "headers": {"CLAYER": "0"},
"current": {"layer": "0", "linetype": "CONTINUOUS", "dimstyle": "standard", "level": "Level 0", "section": "R30x30", "beam_section": "V20x50", "wall_type": "Brick 18", "color": 0},
"layers": [{"id": "20", "Name": "0", "Colour": 0, "Visible": true, "Frozen": false, "Locked": false, "LineWt": -3}],
"levels": [{"id": "21", "Name": "Level 0", "Height": 1, "Elevation": 0}],
"materials": [{"id": "22", "Name": "H21", "Category": "concrete", "E": 26500, "G": 11000, "Strength": 21, "Density": 2400, "Texture": "Concrete", "Colour": 11053216, "Conductivity": 1.63}],
"sections": [{"id": "23", "Name": "R30x30", "Shape": "rect", "B": 0.3, "H": 0.3, "Tw": 0, "Tf": 0, "Material": "H21", "Area": 0.09}],
"rooms": [{"id": "24", "Name": "Kitchen", "Use": "kitchen", "Area": null, "Members": ["30"]}],
"Assets": [],
"Models": [{"id": "4001", "Name": "Model1", "IsAuxiliar": false, "PanX": 0, "entities": [
{"entity": "NODE", "id": "30", "layer": "Structure/Nodes", "linetype": "CONTINUOUS", "color": 0, "linewidth": 1, "pts": [0, 0, 0], "fparam": [], "iparam": [1, 1, 1, 1, 1, 1], "sparam": ["Level 0", ""]},
{"entity": "LINE", "id": "31", "layer": "0", "linetype": "CONTINUOUS", "color": 256, "linewidth": -2, "pts": [0, 0, 0, 1, 0, 6.12323399573677e-17], "fparam": [], "iparam": [], "sparam": [], "extrusion": [0, 1, 6.12323399573677e-17], "texture": "Concrete"},
{"entity": "PLUMBFIX", "id": "32", "layer": "Plumbing/Fixtures", "linetype": "CONTINUOUS", "color": 0, "linewidth": 1, "pts": [1, 0, 1], "data": {"Kind": "basin", "Along": 2.5}, "props": {"label": "B1"}}
]},
{"id": "4002", "Name": "Aux", "IsAuxiliar": true}],
"Scenes": [{"id": "5", "Name": "Scene1", "placements": []}]
}"#;

#[test]
fn small_project_round_trip() {
    check_file_bytes(SMALL.as_bytes());
    let (p, info) = load_bytes(SMALL.as_bytes()).unwrap();
    assert_eq!(info.version, 46);
    assert!(!info.is_newer());
    assert_eq!(io::written_version(46), sumi_file::FILE_VERSION);
    assert_eq!(io::written_version(13), sumi_file::FILE_VERSION); // every step done on load
    assert_eq!(io::written_version(60), 60);
    // versión 49: el material de la sección pasó a sus miembros, el de la sección actual a las columnas nuevas
    assert!(p.sections[0].extra.get("Material").is_none());
    assert_eq!(p.current.column_material, "H21");
    let m = p.model().unwrap();
    assert_eq!(m.entities.len(), 3);
    assert_eq!(m.entities[0].iparam, Some(vec![1; 6]));
    assert_eq!(m.entities[2].fparam, None);
    assert_eq!(m.entities[0].sparam(1), "");
    assert_eq!(m.entities[1].extra["texture"], "Concrete");
    assert_eq!(m.entities[2].data.as_ref().unwrap()["Kind"], "basin");
    assert_eq!(p.levels[0].height, 1.0);
    assert_eq!(p.rooms[0].area, "");
    assert_eq!(p.materials[0].extra["Conductivity"], 1.63);
    assert!(p.models[1].is_auxiliar && p.models[1].entities.is_empty());
}

fn check_file_bytes(bytes: &[u8]) {
    let path = scratch("small.designer-proj");
    std::fs::write(&path, bytes).unwrap();
    check_file(&path);
}

#[test]
fn every_kind_of_file() {
    let (p, _) = load_bytes(SMALL.as_bytes()).unwrap();
    let want = saved_value(&p);
    for (name, kind) in [
        ("a.designer-proj", Kind::Plain),
        ("a.designer-projz", Kind::Gzip),
        ("a.designer-projx", Kind::Pack),
    ] {
        let path = scratch(name);
        save(&path, &p).unwrap();
        assert!(!scratch(&format!("{name}.part")).exists());
        let (q, info) = load(&path).unwrap();
        assert_eq!(info.kind, kind, "{name}");
        assert_eq!(saved_value(&q), want, "{name}");
    }
    // un gzip se reconoce por sus primeros bytes, sea cual sea su nombre
    let renamed = scratch("gz-named-plain.designer-proj");
    std::fs::copy(scratch("a.designer-projz"), &renamed).unwrap();
    assert_eq!(load(&renamed).unwrap().1.kind, Kind::Gzip);
}

#[test]
fn package_with_files() {
    let (p, _) = load_bytes(SMALL.as_bytes()).unwrap();
    let map = scratch("color.png");
    std::fs::write(&map, b"not really a png").unwrap();
    let path = scratch("house.designer-projx");
    io::save_pack(&path, &p, &[("textures/Concrete/color.png".into(), map)]).unwrap();
    let dir = scratch("house-work");
    let proj = io::unpack(&path, &dir).unwrap();
    assert_eq!(proj.file_name().unwrap(), "house.designer-proj");
    assert_eq!(
        std::fs::read(dir.join("textures/Concrete/color.png")).unwrap(),
        b"not really a png"
    );
    let (q, _) = load(&proj).unwrap();
    assert_eq!(saved_value(&q), saved_value(&p));
}

#[test]
fn old_versions_upgrade() {
    let old = r#"{"format": "sumi-e", "version": 13,
      "render_materials": [{"name": "Oak"}],
      "materials": [{"Name": "S", "Kind": "Steel", "Fy": 235}, {"Name": "T", "Kind": "timber"}, {"Name": "X", "Kind": "weird"}],
      "Models": [{"id": "1", "Name": "M", "entities": [
        {"entity": "MESH", "id": "2", "material": "Oak", "face_materials": ["", "Oak"], "pts": [0,0,0]},
        {"entity": "LINE", "id": "3", "p": [1, 2, 3, 4]}]}],
      "Scenes": [{"Name": "S", "GroundEnabled": true}]}"#;
    let (p, info) = load_bytes(old.as_bytes()).unwrap();
    assert_eq!(info.version, 13);
    assert_eq!(p.textures[0]["name"], "Oak");
    assert_eq!(
        (p.materials[0].category.as_str(), p.materials[0].strength),
        ("metal", 235.0)
    );
    assert_eq!(p.materials[1].category, "wood");
    assert_eq!(p.materials[2].category, "other");
    assert_eq!(p.materials[0].colour, 0x808080); // Material.Colour's default
    let e = &p.models[0].entities;
    assert_eq!(e[0].extra["texture"], "Oak");
    assert_eq!(e[0].extra["face_textures"], json!(["", "Oak"]));
    assert!(!e[0].extra.contains_key("material"));
    assert_eq!(e[1].pts, vec![1.0, 2.0, 0.0, 3.0, 4.0, 0.0]);
    assert_eq!(p.scenes[0]["GroundEnabled"], false);

    let v2 = r#"{"version": 2, "Models": [{"Name": "M", "Asset": {"entities": [{"entity": "CIRCLE", "pts": [0,0,0], "fparam": [1]}]}}]}"#;
    let (p, _) = load_bytes(v2.as_bytes()).unwrap();
    assert_eq!(p.models[0].entities[0].extrusion, Some([0.0, 1.0, 0.0]));
    assert!(!p.models[0].extra.contains_key("Asset"));

    let v7 = r#"{"version": 7, "Models": [{"entities": [{"entity": "COLUMN", "pts": [0,0,0,0,3,0]}, {"entity": "MESH", "extrusion": [0,0,-1]}]}]}"#;
    let (p, _) = load_bytes(v7.as_bytes()).unwrap();
    // 10: la columna en los ejes de Estru3D (StructMember.UpgradeAxes), su marca ya no está
    let c = &p.models[0].entities[0];
    assert!(!c.extra.contains_key("_oldaxes"));
    let Some(sumi_file::ElementData::Member(d)) = c.element() else { panic!() };
    assert!((d.rotation + 90.0).abs() < 1e-9 && d.flip == 1, "{d:?}");
    // 8: la marca queda para el DeExtrude de Gambas
    assert_eq!(p.models[0].entities[1].extra["_deextrude"], true);

    // 33: las alturas bajan, el nivel de fundación se va y sus nodos lo pierden
    let v30 = r#"{"version": 30,
      "levels": [{"Name": "F", "Elevation": -1.5, "Height": 0}, {"Name": "L0", "Elevation": 0, "Height": 3},
                 {"Name": "L1", "Elevation": 3, "Height": 3}, {"Name": "T", "Elevation": 6, "Height": 0}],
      "floors": [{"Name": "F", "Kind": "foundation", "Levels": ["F"]}, {"Name": "L0", "Kind": "floor", "Levels": ["L0"]},
                 {"Name": "L1", "Kind": "floor", "Levels": ["L1"]}, {"Name": "T", "Kind": "top", "Levels": ["T"]}],
      "Models": [{"entities": [{"entity": "NODE", "id": "1", "pts": [0,-1.5,0], "sparam": ["F", ""], "iparam": [1,1,1,1,1,1]}]}]}"#;
    let (p, _) = load_bytes(v30.as_bytes()).unwrap();
    let h: Vec<(&str, f64)> = p.levels.iter().map(|l| (l.name.as_str(), l.height)).collect();
    assert_eq!(h, [("L0", 1.5), ("L1", 3.0), ("T", 3.0)]);
    assert_eq!(p.floors.iter().map(|f| f.kind.as_str()).collect::<Vec<_>>(), ["floor", "floor", "floor"]);
    let Some(sumi_file::ElementData::Node(n)) = p.models[0].entities[0].element() else { panic!() };
    assert_eq!(n.level, "");
}

#[test]
fn newer_and_foreign_files() {
    let (_, info) = load_bytes(br#"{"format": "designer-e", "version": 999}"#).unwrap();
    assert!(info.is_newer());
    assert!(load_bytes(br#"{"format": "something else"}"#).is_err());
    assert!(io::is_project_file(Path::new("x.GCD")));
    assert!(!io::is_own_file(Path::new("x.sumi-proj")));
}

/// Los proyectos del usuario, cuando están aquí.
#[test]
fn real_projects() {
    let mut files: Vec<PathBuf> = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("../testdata/base.designer-proj")];
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = std::env::var_os("SUMI_TEST_FILES")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    if let Some(h) = &home {
        dirs.push(h.join("hotel"));
        files.push(h.join("mesas.sumi-proj"));
        files.push(h.join("test 1.sumi-proj"));
    }
    for d in dirs {
        if let Ok(rd) = std::fs::read_dir(&d) {
            files.extend(
                rd.flatten()
                    .map(|e| e.path())
                    // un .gcd es un dibujo de GambasCAD (el de sumi-2d), no un proyecto de sumi-designer
                    .filter(|p| io::is_project_file(p) && !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gcd"))),
            );
        }
    }
    files.retain(|f| f.exists());
    files.sort();
    for f in &files {
        check_file(f);
    }
    eprintln!("{} real projects read and written back", files.len());
}

#[test]
fn element_data_from_params() {
    use sumi_file::data::*;
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    // una columna no tiene voladizo (MemberData.FromParams), una viga sí
    let col = MemberData::from_params(&[0.0], &[0, 0, 0], &s(&["R30x30", "1", "2"]));
    assert_eq!((col.hang, col.node_i.as_str()), (0, "1"));
    let beam = MemberData::from_params(&[15.0], &[0, 1, 0, 1], &s(&["V20x50", "1", "2"]));
    assert_eq!((beam.hang, beam.release_i, beam.rotation), (1, 1, 15.0));
    // un uso vacío es de plomería
    let d = DuctData::from_params(&[], &[], &s(&["", "", "", "", ""]));
    assert_eq!(d.usage, "plumbing");
    // la potencia es fparam 9 en una caja
    let b = ElecBoxData::from_params(
        &[0.0; 10]
            .iter()
            .enumerate()
            .map(|(i, _)| i as f64)
            .collect::<Vec<_>>(),
        &[3],
        &s(&["special"]),
    );
    assert_eq!(
        (b.power, b.phases, b.kind.as_str(), b.system.as_str()),
        (9.0, 3, "special", "power")
    );
    // to_json: alfabético, sin textos vacíos; from_json: un texto que falta es "", los demás campos conservan su valor por omisión
    let j = WallData {
        type_name: "Brick 18".into(),
        ..Default::default()
    }
    .to_json();
    assert_eq!(
        j.keys().cloned().collect::<Vec<_>>(),
        vec!["Exterior", "Height", "TypeName"]
    );
    let w = WallData::from_json(&serde_json::from_str(r#"{"Height": 2}"#).unwrap());
    assert_eq!((w.exterior.as_str(), w.height), ("", 2.0));
    let sl = SlabData::from_json(&serde_json::from_str(r#"{"Material": "H30"}"#).unwrap());
    assert_eq!((sl.thickness, sl.material.as_str()), (0.12, "H30"));
}
