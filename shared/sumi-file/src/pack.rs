//! What a package (`.designer-projx`) carries besides the project (`ProjectPack.Files`): the maps of its textures
//! under `textures/<folder>/`, and its mesh Assets' files under their `SourceName` with what they read beside them
//! (an `.obj`'s `.mtl` and its images, a `.gltf`'s buffers and images). Each file is found where Gambas looks for
//! it (`Texture.Resolve`, `Asset.FindSource`): next to the project, in its `textures/` folder, or in the libraries.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::Project;

/// Where the libraries are: `TextureFolders` and `AssetFolders` of the settings.
#[derive(Debug, Clone, Default)]
pub struct Places {
    pub textures: Vec<PathBuf>,
    pub assets: Vec<PathBuf>,
}

impl Places {
    /// From a sumi-designer `config.json` (missing or unreadable: no libraries).
    pub fn from_config(path: &Path) -> Places {
        let Ok(text) = fs::read_to_string(path) else {
            return Places::default();
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            return Places::default();
        };
        let list = |k: &str| -> Vec<PathBuf> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from)
                        .collect()
                })
                .unwrap_or_default()
        };
        Places {
            textures: list("TextureFolders"),
            assets: list("AssetFolders"),
        }
    }
}

/// Path inside the package -> the file on disk.
pub fn files(p: &Project, project_dir: Option<&Path>, places: &Places) -> BTreeMap<String, PathBuf> {
    let mut c = BTreeMap::new();
    for t in &p.textures {
        let name = t.get("name").and_then(Value::as_str).unwrap_or("");
        let folder = folder_name(name);
        let mut where_: Vec<PathBuf> = Vec::new();
        if let Some(d) = project_dir {
            where_.push(d.to_path_buf());
            where_.push(d.join("textures").join(&folder));
            where_.push(d.join("materials").join(&folder));
        }
        where_.extend(places.textures.iter().map(|l| l.join(&folder)));
        let mut maps = Vec::new();
        map_files(t, &mut maps);
        for f in maps {
            let Some(path) = resolve(&f, &where_) else { continue };
            let rel = if f.starts_with('/') || !safe(&f) {
                file_name(&path)
            } else {
                f.clone()
            };
            put(&mut c, &format!("textures/{folder}/{rel}"), path);
        }
    }
    // the fixtures' real models (the kinds' and each fixture's own), kept under the project
    if let Some(d) = project_dir {
        let mut refs: Vec<String> = p.extra.get("fixture_models").and_then(Value::as_object).map(|m| m.values().filter_map(model_file).collect()).unwrap_or_default();
        for m in &p.models {
            refs.extend(m.entities.iter().filter_map(|e| e.extra.get("model")).filter_map(model_file));
        }
        refs.sort();
        refs.dedup();
        for f in refs {
            let path = if Path::new(&f).is_absolute() { PathBuf::from(&f) } else { d.join(&f) };
            if !path.is_file() || !safe(&f) {
                continue;
            }
            let rel_dir = f.rsplit_once('/').map(|x| x.0.to_string()).unwrap_or_default();
            for (k, v) in model_files(&path, &rel_dir) {
                put(&mut c, &k, v);
            }
        }
    }
    for a in &p.assets {
        let s = |k: &str| a.extra.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let (source, source_name) = (s("Source"), s("SourceName"));
        if source.is_empty() {
            continue;
        }
        let Some(path) = find_source(&source, &source_name, project_dir, places) else {
            continue;
        };
        let rel = if !source_name.is_empty() && safe(&source_name) {
            source_name
        } else {
            file_name(&path)
        };
        let rel_dir = rel.rsplit_once('/').map(|x| x.0.to_string()).unwrap_or_default();
        put(&mut c, &rel, path.clone());
        companions(&mut c, &path, &rel_dir);
    }
    c
}

fn model_file(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if s != "none" && !s.is_empty() => Some(s.clone()),
        Value::Object(o) => o.get("file").and_then(Value::as_str).map(String::from),
        _ => None,
    }
}

/// `Texture.FolderName`: the name with anything but letters, digits, - and _ as _.
pub fn folder_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() {
        "material".into()
    } else {
        s
    }
}

/// Every `"file"` of a map in a texture (`baseColorTexture`, `normalTexture`, the extensions' maps...).
fn map_files(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                if k.ends_with("Texture") {
                    if let Some(f) = x.get("file").and_then(Value::as_str) {
                        if !f.is_empty() {
                            out.push(f.to_string());
                        }
                        continue;
                    }
                }
                map_files(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| map_files(x, out)),
        _ => {}
    }
}

/// A map's file: absolute and there, else by its name (absolute: only the file's name) in each place.
fn resolve(f: &str, places: &[PathBuf]) -> Option<PathBuf> {
    let abs = Path::new(f);
    if f.starts_with('/') || abs.is_absolute() {
        if abs.is_file() {
            return Some(abs.to_path_buf());
        }
        let name = abs.file_name()?;
        return places.iter().map(|d| d.join(name)).find(|p| p.is_file());
    }
    places.iter().map(|d| d.join(f)).find(|p| p.is_file())
}

/// `Asset.FindSource`
fn find_source(source: &str, source_name: &str, project_dir: Option<&Path>, places: &Places) -> Option<PathBuf> {
    let mut tries = vec![PathBuf::from(source)];
    let base = Path::new(source).file_name().map(PathBuf::from).unwrap_or_default();
    let mut add = |dir: &Path| {
        if !source_name.is_empty() {
            tries.push(dir.join(source_name));
        }
        tries.push(dir.join(&base));
    };
    if let Some(d) = project_dir {
        add(d);
    }
    for d in &places.assets {
        add(d);
    }
    tries.into_iter().find(|p| p.is_file())
}

/// A model file and what it reads beside it: package path (under `rel_dir`) -> the file
pub fn model_files(path: &Path, rel_dir: &str) -> BTreeMap<String, PathBuf> {
    let mut c = BTreeMap::new();
    let join = if rel_dir.is_empty() { file_name(path) } else { format!("{rel_dir}/{}", file_name(path)) };
    put(&mut c, &join, path.to_path_buf());
    companions(&mut c, path, rel_dir);
    c
}

/// What an `.obj` (its `.mtl` and the images that names) or a `.gltf` (buffers, images) reads beside it.
fn companions(c: &mut BTreeMap<String, PathBuf>, path: &Path, rel_dir: &str) {
    let dir = path.parent().unwrap_or(Path::new(""));
    let join = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { format!("{a}/{b}") };
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    match ext.as_str() {
        "obj" => {
            let Ok(text) = fs::read_to_string(path) else { return };
            for line in text.lines().map(str::trim) {
                let Some(name) = line.strip_prefix("mtllib ") else { continue };
                let name = name.trim();
                let mtl = dir.join(name);
                if !safe(name) || !mtl.is_file() {
                    continue;
                }
                put(c, &join(rel_dir, name), mtl.clone());
                let Ok(mt) = fs::read_to_string(&mtl) else { continue };
                let mdir = mtl.parent().unwrap_or(Path::new(""));
                for l in mt.lines().map(str::trim) {
                    let low = l.to_lowercase();
                    if !(low.starts_with("map_") || low.starts_with("bump") || low.starts_with("disp")) {
                        continue;
                    }
                    let words: Vec<&str> = l.split([' ', '\t']).filter(|w| !w.is_empty()).collect();
                    if words.len() < 2 {
                        continue;
                    }
                    // the image is the last word (-s, -o... go before)
                    let img = words[words.len() - 1].replace('\\', "/");
                    if safe(&img) && mdir.join(&img).is_file() {
                        put(c, &join(rel_dir, &img), mdir.join(&img));
                    }
                }
            }
        }
        "gltf" => {
            let Ok(text) = fs::read_to_string(path) else { return };
            let Ok(j) = serde_json::from_str::<Value>(&text) else { return };
            for k in ["buffers", "images"] {
                for v in j.get(k).and_then(Value::as_array).into_iter().flatten() {
                    let Some(uri) = v.get("uri").and_then(Value::as_str) else { continue };
                    if uri.starts_with("data:") {
                        continue;
                    }
                    let f = from_url(uri);
                    if safe(&f) && dir.join(&f).is_file() {
                        put(c, &join(rel_dir, &f), dir.join(&f));
                    }
                }
            }
        }
        _ => {}
    }
}

/// %XX in a glTF uri.
fn from_url(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(x) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn put(c: &mut BTreeMap<String, PathBuf>, rel: &str, path: PathBuf) {
    let rel = rel.trim_start_matches('/').to_string();
    c.entry(rel).or_insert(path);
}

/// A relative path that stays inside its folder.
fn safe(rel: &str) -> bool {
    !rel.is_empty() && !rel.starts_with('/') && !rel.contains(':') && rel.split(['/', '\\']).all(|s| s != "..")
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(folder_name("Dark wood 2"), "Dark_wood_2");
        assert_eq!(folder_name(""), "material");
        assert!(!safe("../x.png") && !safe("/x.png") && safe("maps/x.png"));
        assert_eq!(from_url("my%20file.bin"), "my file.bin");
        let t: Value = serde_json::json!({"pbrMetallicRoughness": {"baseColorTexture": {"file": "color.png"}},
            "normalTexture": {"file": "normal.png"},
            "extensions": {"KHR_materials_clearcoat": {"clearcoatTexture": {"file": "cc.png"}}}});
        let mut v = vec![];
        map_files(&t, &mut v);
        v.sort();
        assert_eq!(v, ["cc.png", "color.png", "normal.png"]);
    }
}

/// What drawing a texture needs (`Texture`, the triplanar placement in `extras.sumi`), its maps found as
/// `Texture.Resolve` finds them.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureLook {
    pub name: String,
    pub base_color: Option<PathBuf>,
    pub normal: Option<PathBuf>,
    /// Linear RGBA
    pub factor: [f32; 4],
    /// Meters per repeat
    pub tile: f64,
    /// Degrees
    pub rotation: f64,
    pub offset: [f64; 2],
    pub metallic: f64,
    pub roughness: f64,
    /// The normal map's strength
    pub normal_scale: f64,
    /// In a scene: 1 = WATER (its level surface moves), 2 = FIRE (it burns and lights around), 0 = none
    pub effect: u8,
    /// Meters, of a fire; 0 = three times the radius of what burns
    pub flame_height: f64,
}

/// A texture's look: `own` is its library folder (none for a design's), looked in first.
pub fn texture_look(t: &Value, own: Option<&Path>, project_dir: Option<&Path>, places: &Places) -> TextureLook {
    let name = t.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let folder = own
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder_name(&name));
    let mut where_: Vec<PathBuf> = own.map(Path::to_path_buf).into_iter().collect();
    if let Some(d) = project_dir {
        where_.push(d.to_path_buf());
        where_.push(d.join("textures").join(&folder));
        where_.push(d.join("materials").join(&folder));
    }
    where_.extend(places.textures.iter().map(|l| l.join(&folder)));
    let file = |v: Option<&Value>| {
        v.and_then(|m| m.get("file"))
            .and_then(Value::as_str)
            .filter(|f| !f.is_empty())
            .and_then(|f| resolve(f, &where_))
    };
    let pbr = t.get("pbrMetallicRoughness");
    let num = |v: Option<&Value>, d: f64| v.and_then(Value::as_f64).unwrap_or(d);
    let factor = pbr
        .and_then(|p| p.get("baseColorFactor"))
        .and_then(Value::as_array)
        .map(|a| {
            let c = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(1.0) as f32;
            [c(0), c(1), c(2), c(3)]
        })
        .unwrap_or([1.0; 4]);
    let sumi = t.get("extras").and_then(|e| e.get("sumi"));
    let offset = sumi
        .and_then(|s| s.get("tileOffset"))
        .and_then(Value::as_array)
        .map(|a| [num(a.first(), 0.0), num(a.get(1), 0.0)])
        .unwrap_or([0.0; 2]);
    TextureLook {
        name,
        base_color: file(pbr.and_then(|p| p.get("baseColorTexture"))),
        normal: file(t.get("normalTexture")),
        factor,
        tile: num(sumi.and_then(|s| s.get("tileSize")), 1.0).max(1e-3),
        rotation: num(sumi.and_then(|s| s.get("tileRotation")), 0.0),
        offset,
        // glTF's defaults when not given
        metallic: num(pbr.and_then(|p| p.get("metallicFactor")), 1.0),
        roughness: num(pbr.and_then(|p| p.get("roughnessFactor")), 1.0),
        normal_scale: num(t.get("normalTexture").and_then(|n| n.get("scale")), 1.0),
        effect: match sumi.and_then(|s| s.get("effect")).and_then(Value::as_str) {
            Some("WATER") => 1,
            Some("FIRE") => 2,
            _ => 0,
        },
        flame_height: num(sumi.and_then(|s| s.get("flameHeight")), 0.0).max(0.0),
    }
}

/// The textures of the libraries (`Texture.Library`): each folder with a `texture.json` (or the old
/// `material.json`), and the folder.
pub fn library_textures(places: &Places) -> Vec<(Value, PathBuf)> {
    let mut out = Vec::new();
    for lib in &places.textures {
        let Ok(rd) = fs::read_dir(lib) else { continue };
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let j = ["texture.json", "material.json"]
                .iter()
                .find_map(|f| fs::read_to_string(d.join(f)).ok())
                .and_then(|s| serde_json::from_str::<Value>(&s).ok());
            if let Some(j) = j {
                out.push((j, d));
            }
        }
    }
    out
}
