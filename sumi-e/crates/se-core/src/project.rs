//! A sumi-e design read and written as `JsonFile.LoadFile` and `SaveFile` do it: the file through
//! `sumi_file::sumie` (versions, the text), then what `LoadFile` makes of it, in its order, because each step
//! that makes something spends a handle (`sumi.NewId`) and the handle seed is saved:
//! 1. `LoadTables`: rows without a name or repeated dropped (`AddToTable`); a design without linetypes, layers or
//!    dimension styles gets CONTINUOUS, "0" and "standard"; a layer's linetype that doesn't exist becomes the
//!    first; without materials, H21 and F24 from the library (`Materials.EnsureDefaults`).
//! 2. `LoadCurrent`: the current layer, linetype and dimension style must exist (else the header's CLAYER, else
//!    the first).
//! 3. `sumi.LoadCommon`: the four arrow Assets of the dimensions, before the file's (one of the file's with their
//!    name is left out).
//! 4. The Models: each `New Model` spends a handle; its id is the file's unless empty, a repeated one gets a new
//!    one; "Model n" when it has no name; it is auxiliary only if a Model marked `IsModel` came before; the
//!    first one not auxiliary is the Model when none is marked; a design without Models gets one.
//! 5. The entities (the Assets', then the Models'): one without an id, or with one already in its container, gets
//!    a new one; a layer or linetype the design hasn't is the first.
//! 6. Environments, sounds, sprites and scenes (`SceneData`): an environment without an id or with a repeated
//!    one gets a new one; each `New Scene` spends a handle, as Models; a design without scenes gets
//!    `sumi.AddScene`'s (named SceneN, with a sun).
//!
//! Not yet: a mesh Asset's file (`Asset.LoadMesh`, `MissingFiles`), textures' maps (`Texture.Resolve`), the
//! texture library a default material brings its texture from (`Materials.EnsureTexture`), the linked Assets
//! (`Hosting.SyncAll`), the sounds' files, entity classes this port doesn't know yet being dropped, and the
//! dimension styles' markers (`DimStyle.NormalizeMarker`).

use std::path::Path;

use serde_json::{Map, Value};
use sumi_file::library::Library;
use sumi_file::sumie::{self, LoadInfo};
use sumi_file::{Model, Project};

use crate::design::SceneData;
use crate::scene::PlacedFigure;

/// `Design.HandSeed` of a new design (128 * 128).
pub const FIRST_SEED: i64 = 16384;

#[derive(Debug, Clone)]
pub struct Design {
    pub project: Project,
    pub scenes: SceneData,
    pub info: LoadInfo,
    /// Changed since it was read or saved (`RequiresSaving`).
    pub dirty: bool,
    /// The Model's entities changed: what is drawn of them is built again.
    pub rebuild: bool,
    /// The Model on the Models tab (`Design.Model`): an index of `project.models`; the first that isn't auxiliary if it is not one.
    pub current: usize,
}

impl Design {
    /// Reads a sumi-e project; `library` gives the default materials (H21, F24) to a design that has none.
    pub fn load(path: &Path, library: &Library) -> sumi_file::Result<Design> {
        let (p, info) = sumie::load(path)?;
        let mut d = Design::from_project(p, info, library);
        d.load_figures(path)?;
        Ok(d)
    }

    /// Where the people put in the scenes of the project at `path` are kept: a file of their own next to it.
    pub fn figures_path(path: &Path) -> std::path::PathBuf {
        path.with_extension("figures.json")
    }

    fn load_figures(&mut self, path: &Path) -> sumi_file::Result<()> {
        let file = Design::figures_path(path);
        if !file.is_file() {
            return Ok(());
        }
        let c: Value = serde_json::from_str(&std::fs::read_to_string(file)?)?;
        for sc in &mut self.scenes.scenes {
            let list = c["scenes"][&sc.id].as_array().into_iter().flatten();
            sc.figures = list.filter_map(Value::as_object).map(PlacedFigure::from_json).collect();
        }
        Ok(())
    }

    fn save_figures(&self, path: &Path) -> sumi_file::Result<()> {
        let file = Design::figures_path(path);
        let scenes: Map<String, Value> = self.scenes.scenes.iter().filter(|s| !s.figures.is_empty()).map(|s| (s.id.clone(), s.figures.iter().map(PlacedFigure::to_json).collect())).collect();
        if !scenes.is_empty() {
            std::fs::write(file, serde_json::to_string_pretty(&serde_json::json!({"scenes": scenes}))?)?;
        } else if file.is_file() {
            std::fs::remove_file(file)?;
        }
        Ok(())
    }

    pub fn load_bytes(bytes: &[u8], library: &Library) -> sumi_file::Result<Design> {
        let (p, info) = sumie::load_bytes(bytes)?;
        Ok(Design::from_project(p, info, library))
    }

    /// `LoadFile` after the JSON: see the module.
    pub fn from_project(mut p: Project, info: LoadInfo, library: &Library) -> Design {
        let mut ids = Ids::of(&p);
        load_tables(&mut p, &mut ids, library);
        load_current(&mut p);
        load_common(&mut p, &mut ids);
        load_models(&mut p, &mut ids);
        load_entities(&mut p, &mut ids);
        let scenes = SceneData::load(&p, &mut || ids.new_id());
        ids.store(&mut p);
        Design { project: p, scenes, info, dirty: false, rebuild: true, current: 0 }
    }

    /// `sumi.NewId`: the next handle, in hexadecimal.
    pub fn new_id(&mut self) -> String {
        let mut ids = Ids::of(&self.project);
        let id = ids.new_id();
        ids.store(&mut self.project);
        id
    }

    /// The project as `SaveFile` writes it: the scenes' part written into it, the header's CLAYER and
    /// HANDSEED brought up to date.
    pub fn to_project(&self) -> Project {
        let mut p = self.project.clone();
        self.scenes.write_into(&mut p);
        let layer = p.current.layer.clone();
        if !layer.is_empty() {
            p.headers.insert("CLAYER".into(), layer.into());
        }
        let seed = Ids::of(&p).seed;
        p.headers.insert("HANDSEED".into(), format!("{seed:X}").into());
        p
    }

    pub fn to_json(&self) -> sumi_file::Result<String> {
        sumie::to_json(&self.to_project())
    }

    pub fn save(&self, path: &Path) -> sumi_file::Result<()> {
        sumie::save_as(path, &self.to_project(), self.info.kind)?;
        self.save_figures(path)
    }
}

/// The handle seed while loading.
struct Ids {
    seed: i64,
}

impl Ids {
    fn of(p: &Project) -> Ids {
        let seed = p.drawing.get("HandSeed").and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)));
        Ids { seed: seed.unwrap_or(FIRST_SEED) }
    }

    fn new_id(&mut self) -> String {
        self.seed += 1;
        format!("{:X}", self.seed)
    }

    fn store(&self, p: &mut Project) {
        p.drawing.insert("HandSeed".into(), self.seed.into());
        p.headers.insert("HANDSEED".into(), format!("{:X}", self.seed).into());
    }
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// A new row of a table: its template with these values.
pub(crate) fn new_row(kind: &str, values: &[(&str, Value)]) -> Map<String, Value> {
    let mut r = sumie::template(kind);
    for (k, v) in values {
        r.insert((*k).into(), v.clone());
    }
    r
}

/// `AddToTable` on rows that are JSON: those with a name, the first of each.
fn dedupe_values(rows: &mut Vec<Value>, key: &str) {
    let mut seen: Vec<String> = Vec::new();
    rows.retain(|r| {
        let n = text(r.get(key));
        if n.is_empty() || seen.contains(&n) {
            return false;
        }
        seen.push(n);
        true
    });
}

fn dedupe_by<T>(rows: &mut Vec<T>, name: impl Fn(&T) -> &str) {
    let mut seen: Vec<String> = Vec::new();
    rows.retain(|r| {
        let n = name(r).to_string();
        if n.is_empty() || seen.contains(&n) {
            return false;
        }
        seen.push(n);
        true
    });
}

/// `LoadTables`
fn load_tables(p: &mut Project, ids: &mut Ids, library: &Library) {
    p.linetypes.retain(Value::is_object);
    dedupe_values(&mut p.linetypes, "Name");
    if p.linetypes.is_empty() {
        let id = ids.new_id();
        p.linetypes.push(Value::Object(new_row("linetype", &[("id", id.into()), ("Name", "CONTINUOUS".into())])));
    }
    let first_lt = text(p.linetypes[0].get("Name"));

    dedupe_by(&mut p.layers, |l| &l.name);
    let linetypes: Vec<String> = p.linetypes.iter().map(|l| text(l.get("Name"))).collect();
    for l in &mut p.layers {
        let lt = text(l.extra.get("LineType"));
        if !linetypes.contains(&lt) {
            l.extra.insert("LineType".into(), first_lt.clone().into());
        }
    }
    if p.layers.is_empty() {
        let id = ids.new_id();
        let row = new_row("layer", &[("id", id.into()), ("Name", "0".into()), ("LineType", first_lt.into())]);
        p.layers.push(serde_json::from_value(Value::Object(row)).expect("layer template"));
    }

    p.dimstyles.retain(Value::is_object);
    dedupe_values(&mut p.dimstyles, "name");
    if p.dimstyles.is_empty() {
        let id = ids.new_id();
        p.dimstyles.push(Value::Object(new_row("dimstyle", &[("id", id.into()), ("name", "standard".into())])));
    }

    dedupe_by(&mut p.materials, |m| &m.name);
    p.coats.retain(Value::is_object);
    dedupe_values(&mut p.coats, "Name");
    dedupe_by(&mut p.finishes, |f| &f.name);
    // Materials.EnsureDefaults: Find brings each from the library, else NewMaterial with typical values
    if p.materials.is_empty() {
        for (name, cat, e, g, strength, density) in
            [("H21", "concrete", 26500.0, 11000.0, 21.0, 2400.0), ("F24", "metal", 210000.0, 81000.0, 235.0, 7850.0)]
        {
            let mut m = match library.materials.iter().find(|m| m.name == name) {
                Some(m) => m.clone(),
                None => {
                    let row = new_row(
                        "material",
                        &[
                            ("Name", name.into()),
                            ("Category", cat.into()),
                            ("E", e.into()),
                            ("G", g.into()),
                            ("Strength", strength.into()),
                            ("Density", density.into()),
                        ],
                    );
                    serde_json::from_value(Value::Object(row)).expect("material template")
                }
            };
            m.id = ids.new_id();
            p.materials.push(m);
        }
    }

    p.textures.retain(Value::is_object);
    dedupe_values(&mut p.textures, "name");
}

/// `LoadCurrent`
fn load_current(p: &mut Project) {
    let layers: Vec<&str> = p.layers.iter().map(|l| l.name.as_str()).collect();
    let clayer = text(p.headers.get("CLAYER"));
    if !layers.contains(&p.current.layer.as_str()) {
        p.current.layer = if layers.contains(&clayer.as_str()) { clayer } else { layers[0].to_string() };
    }
    let linetypes: Vec<String> = p.linetypes.iter().map(|l| text(l.get("Name"))).collect();
    if !linetypes.contains(&p.current.linetype) {
        p.current.linetype = linetypes[0].clone();
    }
    let dimstyles: Vec<String> = p.dimstyles.iter().map(|d| text(d.get("name"))).collect();
    if !dimstyles.contains(&p.current.dimstyle) {
        p.current.dimstyle = dimstyles[0].clone();
    }
}

/// `sumi.LoadCommon`, then the file's Assets (those with a name, the first of each).
fn load_common(p: &mut Project, ids: &mut Ids) {
    let mut assets: Vec<sumi_file::Asset> = Vec::new();
    let layer = p.layers[0].name.clone();
    let linetype = text(p.linetypes[0].get("Name"));
    for a in sumie::common_assets() {
        ids.new_id();
        let mut a: sumi_file::Asset = serde_json::from_value(a).expect("common assets");
        // on the first layer, with the first linetype
        for e in &mut a.entities {
            e.layer = layer.clone();
            e.linetype = linetype.clone();
        }
        assets.push(a);
    }
    for a in std::mem::take(&mut p.assets) {
        if a.name.is_empty() || assets.iter().any(|b| b.name == a.name) {
            continue;
        }
        assets.push(a);
    }
    p.assets = assets;
}

fn is_model(m: &Model) -> bool {
    m.extra.get("IsModel").is_some_and(|v| v == &Value::Bool(true))
}

/// The Models, without their entities yet (`ModelFromJson`)
fn load_models(p: &mut Project, ids: &mut Ids) {
    let mut models: Vec<Model> = Vec::new();
    let mut have_model = false;
    for mut m in std::mem::take(&mut p.models) {
        let made = ids.new_id(); // New Model
        if m.name.is_empty() {
            m.name = format!("Model {}", models.len());
        }
        if m.id.is_empty() {
            m.id = made;
        }
        if models.iter().any(|x| x.id == m.id) {
            m.id = ids.new_id();
        }
        m.is_auxiliar = m.is_auxiliar && have_model;
        if m.is_auxiliar {
            m.entities.clear();
            auxiliar(&mut m);
        }
        if is_model(&m) {
            have_model = true;
        }
        models.push(m);
    }
    if !have_model {
        if let Some(m) = models.iter_mut().find(|m| !m.is_auxiliar) {
            m.extra.insert("IsModel".into(), true.into());
            have_model = true;
        }
    }
    if !have_model {
        let id = ids.new_id();
        let row = new_row("model", &[("id", id.into()), ("Name", "Model".into()), ("IsModel", true.into())]);
        models.push(serde_json::from_value(Value::Object(row)).expect("model template"));
    }
    p.models = models;
}

/// `Model.IsAuxiliar_Write`: it uses the Model's entities and is seen on the plane of the configuration
/// (`Config.Plane2D`; taken as its default, 1 = XZ: `Plane2D_Write` turns it to look down, the level added
/// to its pan) at zoom 10.
fn auxiliar(m: &mut Model) {
    let tpl = sumie::template("model");
    let f = |k: &str| {
        let v = m.extra.get(k).or(tpl.get(k));
        v.and_then(Value::as_f64).unwrap_or(0.0)
    };
    let (level, pan_y) = (f("level"), f("PanY"));
    for (k, v) in [("Plane2D", 1.0), ("RotX", 90.0), ("RotY", 0.0), ("RotZ", 0.0), ("PanY", pan_y + level), ("ScaleZoom", 10.0)] {
        m.extra.insert(k.into(), v.into());
    }
}

/// `LoadEntities`: the Assets' (the common ones are made, not read), then the Models'. `JsonToEntity`: a layer
/// or linetype that isn't in the design is the first, a dimension style that isn't is none.
fn load_entities(p: &mut Project, ids: &mut Ids) {
    let layers: Vec<String> = p.layers.iter().map(|l| l.name.clone()).collect();
    let linetypes: Vec<String> = p.linetypes.iter().map(|l| text(l.get("Name"))).collect();
    let dimstyles: Vec<String> = p.dimstyles.iter().map(|d| text(d.get("name"))).collect();
    let common = sumie::common_assets().len();
    let lists = p.assets.iter_mut().skip(common).map(|a| &mut a.entities).chain(p.models.iter_mut().map(|m| &mut m.entities));
    for list in lists {
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for e in list.iter_mut() {
            if !layers.contains(&e.layer) {
                e.layer = layers[0].clone();
            }
            if !linetypes.contains(&e.linetype) {
                e.linetype = linetypes[0].clone();
            }
            if !e.dimstyle.is_empty() && !dimstyles.contains(&e.dimstyle) {
                e.dimstyle.clear();
            }
            if e.id.is_empty() || seen.contains(&e.id) {
                e.id = ids.new_id();
            }
            seen.insert(e.id.clone());
        }
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;

    #[test]
    fn people_in_a_scene_are_kept_in_a_file_next_to_the_project() {
        let dir = std::env::temp_dir().join(format!("se-figures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("house.sumi-proj");
        let empty = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/empty.sumi-proj");
        let library = sumi_file::library::defaults();
        let mut d = Design::load(&empty, &library).unwrap();
        if d.scenes.scenes.is_empty() {
            let id = d.new_id();
            d.scenes.scenes.push(crate::scene::Scene { id, ..Default::default() });
        }
        let walker = PlacedFigure { name: "Ana 1".into(), person: "/library/People/Ana.person".into(), path: vec![[0.0; 3], [4.0, 0.0, 0.0]], ..Default::default() };
        d.scenes.scenes[0].figures.push(walker.clone());
        d.save(&file).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("figures"), "the project has no new keys");
        let mut back = Design::load(&file, &library).unwrap();
        assert_eq!(back.scenes.scenes[0].figures, [walker]);
        back.scenes.scenes[0].figures.clear();
        back.save(&file).unwrap();
        assert!(!Design::figures_path(&file).exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
