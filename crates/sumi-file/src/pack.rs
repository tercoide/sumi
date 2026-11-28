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
