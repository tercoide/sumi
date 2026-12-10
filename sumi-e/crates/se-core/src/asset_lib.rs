//! The asset library (`AssetInfo`, `AssetLibrary`): the mesh files (.glb, .gltf, .obj, .stl) in the folders of
//! `Config.AssetFolders`, and what is known about each, kept next to the file in `<folder>/.sumi/<file>.json`. What can
//! be measured (size, triangles, textures) is filled by `measure`; the category (its folder), tags, licence, author and
//! place are the user's or the web's. `Design::place_asset` brings a file into the design as an Asset and puts it in
//! the Model.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use sumi_cad::{Change, History};
use sumi_file::model::Asset;
use sumi_file::Entity;
use sumi_geom::asset_mesh;

use crate::Design;

pub const EXTENSIONS: [&str; 4] = ["glb", "gltf", "obj", "stl"];
pub const PLACEMENTS: [&str; 4] = ["floor", "wall", "ceiling", "free"];
pub const LICENSES: [&str; 5] = ["CC0", "CC-BY", "CC-BY-SA", "own", "other"];

/// What is known about a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub name: String,
    /// The whole path (not saved).
    pub path: PathBuf,
    /// "Furniture/Seating": its folder in the library (not saved).
    pub category: String,
    pub tags: Vec<String>,
    pub description: String,
    pub unit: String,
    pub up_axis: String,
    /// [width X, height Y, depth Z] in metres, with the unit and axis applied; None = not measured.
    pub size: Option<[f64; 3]>,
    pub bbox: Option<[f64; 6]>,
    pub triangles: usize,
    pub textured: bool,
    /// 1 a closed solid, 0 open, -1 unknown.
    pub closed: i64,
    pub placement: String,
    pub anchor: String,
    pub license: String,
    pub author: String,
    pub stamp: String,
    pub measured: bool,
    /// What the sidecar has that this doesn't read (anchors, files, site, ...): kept as it came.
    pub rest: Map<String, Value>,
}

/// `SidecarPath`: <folder>/.sumi/<file>.json
pub fn sidecar_path(path: &Path) -> PathBuf {
    path.parent().unwrap_or(Path::new(".")).join(".sumi").join(format!("{}.json", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()))
}

/// Its thumbnail, kept next to the sidecar: <folder>/.sumi/<file>.png (128 x 128).
pub fn thumb_path(path: &Path) -> PathBuf {
    path.parent().unwrap_or(Path::new(".")).join(".sumi").join(format!("{}.png", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()))
}

/// `FileStamp`: the file's size and date.
pub fn file_stamp(path: &Path) -> String {
    let Ok(m) = std::fs::metadata(path) else { return String::new() };
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    format!("{}@{t}", m.len())
}

/// The axis that is up by default for the file's kind (`AssetMesh.DefaultUpAxis`): glTF is Y, the rest Z for STL.
pub fn default_up_axis(path: &Path) -> &'static str {
    match path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("stl") => "Z",
        _ => "Y",
    }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

impl Info {
    /// `ForFile`: the sidecar if there is one, else the basics (name, the axis and unit of the kind).
    pub fn for_file(path: &Path) -> Info {
        let mut i = Info {
            name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            path: path.to_path_buf(),
            category: String::new(),
            tags: Vec::new(),
            description: String::new(),
            // STL almost always comes from CAD, in millimetres
            unit: if default_up_axis(path) == "Z" { "mm".into() } else { "m".into() },
            up_axis: default_up_axis(path).into(),
            size: None,
            bbox: None,
            triangles: 0,
            textured: false,
            closed: -1,
            placement: "floor".into(),
            anchor: String::new(),
            license: String::new(),
            author: String::new(),
            stamp: String::new(),
            measured: false,
            rest: Map::new(),
        };
        if let Some(c) = std::fs::read_to_string(sidecar_path(path)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            i.from_json(&c);
        }
        i
    }

    pub fn from_json(&mut self, c: &Value) {
        let s = |k: &str| c.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
        if let Some(n) = s("name") {
            self.name = n;
        }
        self.tags = strings(c.get("tags"));
        self.description = s("description").unwrap_or_default();
        if let Some(u) = s("unit") {
            self.unit = u;
        }
        if let Some(u) = s("up") {
            self.up_axis = u;
        }
        let nums = |k: &str| c.get(k).and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect::<Vec<_>>());
        self.size = nums("size").filter(|v| v.len() == 3).map(|v| [v[0], v[1], v[2]]);
        self.bbox = nums("box").filter(|v| v.len() == 6).map(|v| [v[0], v[1], v[2], v[3], v[4], v[5]]);
        self.triangles = c.get("triangles").and_then(Value::as_u64).unwrap_or(0) as usize;
        self.textured = c.get("textured").and_then(Value::as_bool).unwrap_or(false);
        self.closed = c.get("closed").and_then(Value::as_i64).unwrap_or(-1);
        if let Some(p) = s("placement") {
            self.placement = p;
        }
        self.anchor = s("anchor").unwrap_or_default();
        self.license = s("license").unwrap_or_default();
        self.author = s("author").unwrap_or_default();
        self.stamp = s("stamp").unwrap_or_default();
        self.measured = c.get("measured").and_then(Value::as_bool).unwrap_or(false);
        const KNOWN: [&str; 19] = ["name", "tags", "description", "unit", "up", "size", "box", "triangles", "textured", "closed", "placement", "anchor", "license", "author", "stamp", "measured", "parts", "native", "light"];
        self.rest = c.as_object().map(|o| o.iter().filter(|(k, _)| !KNOWN.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        // the flags Gambas keeps next to them
        for k in ["parts", "native", "light"] {
            if let Some(v) = c.get(k) {
                self.rest.insert(k.into(), v.clone());
            }
        }
    }

    /// `ToJson`
    pub fn to_json(&self) -> Value {
        let mut c = Map::new();
        c.insert("name".into(), json!(self.name));
        c.insert("tags".into(), json!(self.tags));
        if !self.description.is_empty() {
            c.insert("description".into(), json!(self.description));
        }
        c.insert("unit".into(), json!(self.unit));
        c.insert("up".into(), json!(self.up_axis));
        if let Some(s) = self.size {
            c.insert("size".into(), json!(s));
        }
        if let Some(b) = self.bbox {
            c.insert("box".into(), json!(b));
        }
        c.insert("triangles".into(), json!(self.triangles));
        c.insert("textured".into(), json!(self.textured));
        c.insert("closed".into(), json!(self.closed));
        c.insert("placement".into(), json!(self.placement));
        c.insert("anchor".into(), json!(self.anchor));
        c.insert("license".into(), json!(self.license));
        if !self.author.is_empty() {
            c.insert("author".into(), json!(self.author));
        }
        c.insert("stamp".into(), json!(self.stamp));
        c.insert("measured".into(), json!(self.measured));
        for (k, v) in &self.rest {
            c.insert(k.clone(), v.clone());
        }
        Value::Object(c)
    }

    /// `Save`: next to the file.
    pub fn save(&self) -> Result<(), String> {
        let p = sidecar_path(&self.path);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&p, serde_json::to_string_pretty(&self.to_json()).unwrap_or_default()).map_err(|e| format!("{}: {e}", p.display()))
    }

    /// `Measure`: reads the file and fills what can be known; false (with why) if it can't be read.
    pub fn measure(&mut self) -> Result<(), String> {
        let m = asset_mesh::AssetMesh::load(&self.path, &self.unit, &self.up_axis, "")?;
        let (lo, hi) = m.bounds.ok_or("nothing in it")?;
        let d = hi - lo;
        self.size = Some([d.x, d.y, d.z]);
        self.bbox = Some([lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]);
        self.triangles = m.tris.len() / 3;
        self.textured = !m.mapped.is_empty();
        self.measured = true;
        self.stamp = file_stamp(&self.path);
        Ok(())
    }

    /// Whether the file changed since it was measured.
    pub fn stale(&self) -> bool {
        // the Gambas program's stamp is size@date in its own form: only the size is compared
        let size = |s: &str| s.split('@').next().unwrap_or("").to_string();
        self.measured && size(&self.stamp) != size(&file_stamp(&self.path))
    }

    /// A capability flag the sidecar keeps (`parts`, `native`, `light`).
    pub fn flag(&self, k: &str) -> bool {
        self.rest.get(k).and_then(Value::as_bool).unwrap_or(false)
    }

    /// "0.85 x 1.07 x 0.77 m", or "".
    pub fn size_text(&self) -> String {
        self.size.map(|s| format!("{} x {} x {} m", trim(s[0]), trim(s[1]), trim(s[2]))).unwrap_or_default()
    }
}

fn trim(x: f64) -> String {
    let s = format!("{:.2}", x);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// "12.3k" triangles.
pub fn count_text(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{}M", trim(n as f64 / 1e6))
    } else if n >= 1000 {
        format!("{}k", trim(n as f64 / 1e3))
    } else {
        n.to_string()
    }
}

/// The library: every mesh file under the folders (not in the hidden `.sumi`), by category and name. Each with what is
/// saved next to it.
pub fn scan(folders: &[PathBuf]) -> Vec<Info> {
    let mut out = Vec::new();
    for root in folders {
        walk(root, root, &mut out);
    }
    out.sort_by(|a, b| (a.category.to_lowercase(), a.name.to_lowercase()).cmp(&(b.category.to_lowercase(), b.name.to_lowercase())));
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<Info>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            walk(root, &p, out);
        } else if p.extension().is_some_and(|x| EXTENSIONS.contains(&x.to_string_lossy().to_lowercase().as_str())) {
            let mut i = Info::for_file(&p);
            i.category = p.parent().and_then(|d| d.strip_prefix(root).ok()).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            out.push(i);
        }
    }
}

impl Design {
    /// The design's Asset for a file (a row of its table with `Source`), made if there isn't one; its name.
    fn ensure_asset(&mut self, info: &Info) -> String {
        let src = info.path.to_string_lossy().into_owned();
        if let Some(a) = self.project.assets.iter().find(|a| a.extra.get("Source").and_then(Value::as_str) == Some(src.as_str())) {
            return a.name.clone();
        }
        let mut name = info.name.clone();
        let mut k = 1;
        while self.project.assets.iter().any(|a| a.name.eq_ignore_ascii_case(&name)) {
            k += 1;
            name = format!("{} {k}", info.name);
        }
        let mut extra = Map::new();
        extra.insert("Source".into(), json!(src));
        extra.insert("SourceName".into(), json!(info.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        extra.insert("Unit".into(), json!(info.unit));
        extra.insert("UpAxis".into(), json!(info.up_axis));
        self.project.assets.push(Asset { name: name.clone(), entities: Vec::new(), extra });
        name
    }

    /// Puts the file's Asset in the Model at `at`, standing on its base (`Hosting` links aren't made here): one Undo
    /// step. The new entity's index.
    pub fn place_asset(&mut self, hist: &mut History, info: &Info, at: [f64; 3]) -> Result<usize, String> {
        let mi = self.model_index().ok_or("No model")?;
        let name = self.ensure_asset(info);
        let m = glam::DMat4::from_translation(glam::DVec3::from_array(at));
        let mut e: Entity = serde_json::from_value(json!({
            "entity": sumi_geom::asset3d::GENDER, "layer": self.project.current.layer.clone(),
            "pts": at, "sparam": [name], "fparam": m.to_cols_array(), "props": {}
        }))
        .map_err(|e| e.to_string())?;
        e.id = self.new_id();
        let i = self.project.models[mi].entities.len();
        self.project.models[mi].entities.push(e.clone());
        hist.push(vec![Change::Insert { at: i, e: Box::new(e) }]);
        self.dirty = true;
        self.rebuild = true;
        Ok(i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> PathBuf {
        let b = std::env::temp_dir().join(format!("se-assets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(b.join("Furniture")).unwrap();
        b
    }

    const TRI: &str = "v 0 0 0\nv 2 0 0\nv 0 3 0\nf 1 2 3\n";

    #[test]
    fn a_library_is_scanned_measured_saved_and_placed() {
        let b = base();
        std::fs::write(b.join("Furniture").join("chair.obj"), TRI).unwrap();
        std::fs::write(b.join("note.txt"), "x").unwrap();
        let lib = scan(&[b.clone()]);
        assert_eq!(lib.len(), 1);
        assert_eq!((lib[0].name.as_str(), lib[0].category.as_str()), ("chair", "Furniture"));
        let mut i = lib[0].clone();
        i.measure().unwrap();
        assert_eq!((i.triangles, i.size_text().as_str()), (1, "2 x 3 x 0 m"));
        i.license = "CC0".into();
        i.tags = vec!["seat".into()];
        i.rest.insert("site".into(), json!("polyhaven"));
        i.save().unwrap();
        // what is saved comes back, with what we don't read
        let back = Info::for_file(&i.path);
        assert_eq!((back.license.as_str(), back.tags.clone(), back.triangles), ("CC0", vec!["seat".to_string()], 1));
        assert_eq!(back.rest.get("site"), Some(&json!("polyhaven")));
        assert!(!back.stale());
        assert_eq!(count_text(12_300), "12.3k");
        // placed in a design: its Asset is made once and the entity stands where asked
        let text = json!({"format": "sumi-e", "version": 30, "Models": [{"name": "Model", "entities": []}]});
        let mut d = Design::load_bytes(text.to_string().as_bytes(), &sumi_file::library::defaults()).unwrap();
        let mut h = History::default();
        let n0 = d.project.assets.len();
        let k = d.place_asset(&mut h, &back, [1.0, 0.0, 2.0]).unwrap();
        d.place_asset(&mut h, &back, [0.0, 0.0, 0.0]).unwrap();
        assert_eq!(d.project.assets.len(), n0 + 1);
        assert_eq!(d.entities()[k].pts, vec![1.0, 0.0, 2.0]);
        assert!(h.undo(&mut d) && h.undo(&mut d));
        assert!(d.entities().is_empty());
        let _ = std::fs::remove_dir_all(&b);
    }
}
