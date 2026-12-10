//! The open design: the project, its geometry and what the views need of its levels and floors.

use std::path::{Path, PathBuf};

use glam::DVec3;
use sumi_file::{Entity, Project};
use sumi_geom::{Ctx, Item};

#[derive(Clone)]
pub struct Level {
    pub name: String,
    pub elevation: f64,
}

pub struct Doc {
    pub project: Project,
    pub path: Option<PathBuf>,
    /// The main Model's index in `project.models`.
    pub model: usize,
    /// One per drawn entity of the main Model; `by_entity[i]` is the item of entity i.
    pub items: Vec<Item>,
    pub by_entity: Vec<Option<usize>>,
    /// Items by id without the storey of a repeated floor's copy (`id~k` -> id).
    pub by_base_id: std::collections::HashMap<String, Vec<usize>>,
    /// Sorted by elevation (the index `Item::level` uses).
    pub levels: Vec<Level>,
    /// The plans: one per floor, bottom up, by the floor's first level (index in `levels`).
    pub plans: Vec<(String, usize)>,
    pub dirty: bool,
    /// The file's version (for the newer-file warning).
    pub version: i64,
    /// A package's working folder, where it was opened with its files (`ProjectPack.WorkFolder`).
    pub work_dir: Option<PathBuf>,
    /// The textures it can draw: the design's, then the libraries' it doesn't have (`Materials.TextureNamed`);
    /// texture id k is `looks[k - 1]`.
    pub looks: Vec<sumi_file::pack::TextureLook>,
    pub texture_ids: std::collections::HashMap<String, u32>,
    /// The placed Assets' meshes read, and their files' materials (texture ids after `looks`)
    pub assets: sumi_geom::asset3d::Assets,
    /// The attached Assets were synced once since the file was read
    pub hosted: bool,
    /// What the structure's last sync saw (`Structure.Sync`)
    pub sync: crate::structure::SyncState,
    /// Goes up at every rebuild: what is computed from the design (the bill) is kept for one revision
    pub revision: u64,
    /// What each automatic pipe's path was found with (`Pipes.$cSign`, not saved)
    pub pipe_signs: std::collections::HashMap<String, String>,
    /// The same for the automatic conduits (`None` until the first sync, which takes the saved paths as they are)
    pub conduit_signs: Option<std::collections::HashMap<String, String>>,
}

impl Doc {
    /// Opens a project; a package is unpacked into `work_root/<name>` first (as Gambas does), so its maps and
    /// mesh files are there to be found and packed again.
    pub fn open(path: &Path, work_root: Option<&Path>) -> sumi_file::Result<Doc> {
        let mut work_dir = None;
        let (project, info) = match (sumi_file::Kind::of(path), work_root) {
            (sumi_file::Kind::Pack, Some(root)) => {
                let stem = path.file_stem().unwrap_or_default();
                let dir = root.join(stem);
                let inner = sumi_file::io::unpack(path, &dir)?;
                work_dir = Some(dir);
                sumi_file::load(&inner)?
            }
            _ => sumi_file::load(path)?,
        };
        let mut d = Doc::from_project(project);
        d.path = Some(path.to_path_buf());
        d.version = info.version;
        d.work_dir = work_dir;
        Ok(d)
    }

    /// Where the files the design names are looked for first.
    pub fn project_dir(&self) -> Option<PathBuf> {
        self.work_dir
            .clone()
            .or_else(|| self.path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)))
    }

    pub fn new_empty() -> Doc {
        let mut p = Project {
            format: sumi_file::FILE_FORMAT.into(),
            version: sumi_file::FILE_VERSION,
            ..Default::default()
        };
        p.levels.push(sumi_file::model::Level {
            id: "21".into(),
            name: "Level 0".into(),
            elevation: 0.0,
            height: 1.0,
            extra: Default::default(),
        });
        p.models.push(sumi_file::Model {
            id: "4001".into(),
            name: "Model1".into(),
            ..Default::default()
        });
        Doc::from_project(p)
    }

    pub fn from_project(mut project: Project) -> Doc {
        if project.models.is_empty() {
            project.models.push(sumi_file::Model {
                id: "4001".into(),
                name: "Model1".into(),
                ..Default::default()
            });
        }
        let model = project
            .models
            .iter()
            .position(|m| !m.is_auxiliar)
            .unwrap_or(0);
        let (levels, plans) = levels_and_plans(&project);
        let mut d = Doc {
            project,
            path: None,
            model,
            items: vec![],
            by_entity: vec![],
            by_base_id: Default::default(),
            levels,
            plans,
            dirty: false,
            version: sumi_file::FILE_VERSION,
            work_dir: None,
            looks: Vec::new(),
            texture_ids: Default::default(),
            assets: Default::default(),
            hosted: false,
            sync: Default::default(),
            revision: 0,
            pipe_signs: Default::default(),
            conduit_signs: None,
        };
        d.rebuild_all();
        d
    }

    pub fn entities(&self) -> &[Entity] {
        &self.project.models[self.model].entities
    }

    /// How many entities of the main Model meet a condition.
    pub fn entities_ro_count(&self, f: impl Fn(&Entity) -> bool) -> usize {
        self.entities().iter().filter(|e| f(e)).count()
    }

    pub fn entities_mut(&mut self) -> &mut Vec<Entity> {
        &mut self.project.models[self.model].entities
    }

    /// Finds the textures it can draw and builds its geometry again with them.
    pub fn set_textures(&mut self, places: &sumi_file::pack::Places) {
        let dir = self.project_dir();
        self.looks.clear();
        self.texture_ids.clear();
        let add = |look: sumi_file::pack::TextureLook, ids: &mut std::collections::HashMap<String, u32>, looks: &mut Vec<_>| {
            if look.name.is_empty() || ids.contains_key(&look.name) {
                return;
            }
            looks.push(look.clone());
            ids.insert(look.name, looks.len() as u32);
        };
        for t in &self.project.textures {
            let l = sumi_file::pack::texture_look(t, None, dir.as_deref(), places);
            add(l, &mut self.texture_ids, &mut self.looks);
        }
        for (t, folder) in sumi_file::pack::library_textures(places) {
            let l = sumi_file::pack::texture_look(&t, Some(&folder), dir.as_deref(), places);
            add(l, &mut self.texture_ids, &mut self.looks);
        }
        self.looks.truncate(crate::render::MAX_TEXTURES);
        self.texture_ids.retain(|_, k| (*k as usize) <= crate::render::MAX_TEXTURES);
        // Config.AssetFolders: the user's libraries, else the one in the config folder
        let mut folders = places.assets.clone();
        if folders.is_empty() {
            folders.extend(crate::app::config_dir().map(|c| c.join("assets")));
        }
        self.assets = sumi_geom::asset3d::Assets::new(dir.as_deref(), folders);
        self.assets.textures = self.texture_ids.clone();
        self.rebuild_all();
    }


    /// The Assets attached to walls, slabs... follow them (`Hosting.SyncAll`); which moved or were freed.
    fn sync_hosted(&mut self) -> Vec<usize> {
        let mut ents = std::mem::take(&mut self.project.models[self.model].entities);
        let changed = sumi_geom::hosting::sync(&self.project, &mut ents, !self.hosted);
        self.project.models[self.model].entities = ents;
        self.hosted = true;
        changed
    }

    /// The texture ids its geometry uses.
    pub fn used_textures(&self) -> std::collections::BTreeSet<u32> {
        self.items.iter().flat_map(|i| i.geo.tris.iter().map(|v| v.tex)).filter(|t| *t > 0).collect()
    }

    pub fn rebuild_all(&mut self) {
        self.revision += 1;
        crate::copies::sync(self);
        crate::structure::sync(self);
        crate::elements_sync::sync(self);
        crate::installs::sync(self);
        crate::pipes::sync(self);
        self.sync_hosted();
        let ctx = make_ctx(&self.project, self.model, &self.texture_ids, self.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()));
        let ents = &self.project.models[self.model].entities;
        self.items = ents
            .iter()
            .enumerate()
            .filter_map(|(i, e)| build_item(&self.project, &ctx, &mut self.assets, i, e))
            .collect();
        self.by_entity = vec![None; ents.len()];
        for (k, it) in self.items.iter().enumerate() {
            self.by_entity[it.entity] = Some(k);
        }
        self.index_ids();
    }

    /// Rebuilds the items of some entities (changed in place or appended).
    /// Walls are rebuilt too when a beam, slab, column or wall changed: their steps and cuts follow them.
    pub fn rebuild_some(&mut self, which: &[usize]) {
        // the copies of repeated floors follow their originals; if any came or went, everything is built again
        if crate::copies::sync(self) {
            self.rebuild_all();
            return;
        }
        self.revision += 1;
        // the members and nodes that followed what changed
        let followed = crate::structure::sync(self);
        // shear walls, strip footings, stairs and lifts follow their levels; a lift's core may come or go
        let (fitted, grew) = crate::elements_sync::sync(self);
        if grew {
            self.rebuild_all();
            return;
        }
        let followed: Vec<usize> = followed.into_iter().chain(fitted).collect();
        // the installations follow their hosts: only when a host or an installation changed
        let hosts = |g: &str| matches!(g, "WALL" | "SLAB" | "BEAM" | "COLUMN" | "ELECBOX" | "PLUMBFIX" | "CONDUIT" | "DUCT" | "AIRDUCT");
        let ents = &self.project.models[self.model].entities;
        let touched = which.iter().chain(&followed).any(|&i| ents.get(i).is_none_or(|e| hosts(&e.entity)));
        let installed = if touched { crate::installs::sync(self) } else { Vec::new() };
        let piped = crate::pipes::sync(self);
        let hung = self.sync_hosted();
        let which: Vec<usize> = which.iter().copied().chain(followed).chain(installed).chain(piped).chain(hung).collect();
        let which = &which[..];
        let ctx = make_ctx(&self.project, self.model, &self.texture_ids, self.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()));
        let ents = &self.project.models[self.model].entities;
        self.by_entity.resize(ents.len(), None);
        let structural = |g: &str| matches!(g, "BEAM" | "SLAB" | "COLUMN" | "WALL");
        let touched_structure = which.iter().any(|&i| {
            ents.get(i).is_none_or(|e| structural(&e.entity))
                || self.by_entity.get(i).copied().flatten().is_some_and(|k| structural(&self.items[k].gender))
        });
        let mut which = which.to_vec();
        // what cuts walls and slabs (ducts, air ducts, stairs, lifts): their holes follow
        let cutter = |g: &str| matches!(g, "DUCT" | "AIRDUCT" | "STAIR" | "LIFT");
        let touched_holes = which.iter().any(|&i| {
            ents.get(i).is_some_and(|e| cutter(&e.entity)) || self.by_entity.get(i).copied().flatten().is_some_and(|k| cutter(&self.items[k].gender))
        });
        // the walls cut the floors on the slabs (their finishes go around them): the slabs follow a wall
        let touched_walls = which.iter().any(|&i| {
            ents.get(i).is_some_and(|e| e.entity == "WALL") || self.by_entity.get(i).copied().flatten().is_some_and(|k| self.items[k].gender == "WALL")
        });
        if touched_holes || touched_walls {
            which.extend(ents.iter().enumerate().filter(|(_, e)| e.entity == "SLAB").map(|(i, _)| i));
        }
        if touched_structure || touched_holes {
            which.extend(
                ents.iter()
                    .enumerate()
                    .filter(|(_, e)| e.entity == "WALL")
                    .map(|(i, _)| i),
            );
            which.sort_unstable();
            which.dedup();
        }
        for i in which {
            let Some(e) = ents.get(i) else { continue };
            let item = build_item(&self.project, &ctx, &mut self.assets, i, e);
            match (self.by_entity[i], item) {
                (Some(k), Some(it)) => self.items[k] = it,
                (None, Some(it)) => {
                    self.by_entity[i] = Some(self.items.len());
                    self.items.push(it);
                }
                (Some(k), None) => {
                    // keep the slot, empty: indices of the others stay
                    self.items[k].geo = Default::default();
                }
                (None, None) => {}
            }
        }
        self.index_ids();
    }

    fn index_ids(&mut self) {
        self.by_base_id.clear();
        for (k, it) in self.items.iter().enumerate() {
            let base = it.id.split('~').next().unwrap_or("").to_string();
            self.by_base_id.entry(base).or_default().push(k);
        }
    }

    /// Each room's name and the middle of what it holds on a storey (`Rooms.Center`, `OnLevel`), with its copies
    /// on repeated floors.
    pub fn room_labels(&self, level: usize) -> Vec<(String, DVec3)> {
        let mut out = Vec::new();
        for r in &self.project.rooms {
            let mut lo = DVec3::splat(f64::MAX);
            let mut hi = DVec3::splat(f64::MIN);
            for m in &r.members {
                for &k in self.by_base_id.get(m.as_str()).into_iter().flatten() {
                    let it = &self.items[k];
                    if it.level == Some(level) {
                        lo = lo.min(it.lo);
                        hi = hi.max(it.hi);
                    }
                }
            }
            if lo.x <= hi.x {
                // its own place when it has one (an imported space's middle), at the height of its walls here
                let own = r.extra.get("Label").and_then(|v| v.as_array()).and_then(|a| {
                    let v: Vec<f64> = a.iter().filter_map(|x| x.as_f64()).collect();
                    (v.len() == 3).then(|| DVec3::new(v[0], (lo.y + hi.y) / 2.0, v[2]))
                });
                out.push((r.name.clone(), own.unwrap_or((lo + hi) / 2.0)));
            }
        }
        out
    }

    pub fn bounds(&self, which: impl Fn(&Item) -> bool) -> Option<(DVec3, DVec3)> {
        let mut it = self.items.iter().filter(|i| which(i));
        let first = it.next()?;
        let (mut lo, mut hi) = (first.lo, first.hi);
        for i in it {
            lo = lo.min(i.lo);
            hi = hi.max(i.hi);
        }
        Some((lo, hi))
    }

    pub fn title(&self) -> String {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "—".into());
        format!(
            "{}{} — sumi-designer",
            if self.dirty { "*" } else { "" },
            name
        )
    }

    /// A new handle, as `Design.HandSeed`: one more than every id in the file.
    pub fn new_id(&mut self) -> String {
        let seed = self
            .project
            .drawing
            .get("HandSeed")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let max = self
            .project
            .models
            .iter()
            .flat_map(|m| m.entities.iter())
            .filter_map(|e| {
                i64::from_str_radix(e.id.split(['~', ':']).next().unwrap_or(""), 16).ok()
            })
            .max()
            .unwrap_or(0x4000);
        let id = seed.max(max + 1);
        self.project
            .drawing
            .insert("HandSeed".into(), (id + 1).into());
        format!("{id:X}")
    }

    /// The cut of a plan (`cadWall.PlanCut`: 1 m over the level).
    pub fn plan_cut(&self, level: usize) -> f64 {
        self.levels
            .get(level)
            .map(|l| l.elevation + 1.0)
            .unwrap_or(1.0)
    }
}

/// One entity's geometry: an Asset placed, or the element itself.
fn build_item(p: &Project, ctx: &Ctx, assets: &mut sumi_geom::asset3d::Assets, i: usize, e: &sumi_file::Entity) -> Option<Item> {
    if sumi_geom::asset3d::is_placed(&e.entity) {
        return sumi_geom::asset3d::item(p, i, e, assets);
    }
    sumi_geom::build_entity(ctx, i, e)
}

/// The geometry's context: the Model's tables and elements, and the texture ids.
fn make_ctx<'a>(p: &'a Project, model: usize, ids: &std::collections::HashMap<String, u32>, dir: Option<std::path::PathBuf>) -> Ctx<'a> {
    let mut c = Ctx::with_entities(p, &p.models[model].entities);
    c.texture_ids = ids.clone();
    c.project_dir = dir;
    c
}

impl Doc {
    /// The installations crossing concrete with no void (`sumi_geom::clash`).
    pub fn crossings(&self) -> Vec<sumi_geom::clash::Crossing> {
        let Some(m) = self.project.models.get(self.model) else { return vec![] };
        let ctx = sumi_geom::Ctx::with_entities(&self.project, &m.entities);
        sumi_geom::clash::check(&ctx, &m.entities, &self.items, &self.by_entity)
    }
}


impl Doc {
    /// The terrain's earthworks (`Terrain.Report`), None without a terrain.
    pub fn earthworks(&self) -> Option<sumi_geom::terrain::Report> {
        let m = self.project.models.get(self.model)?;
        let ctx = sumi_geom::Ctx::with_entities(&self.project, &m.entities);
        sumi_geom::terrain::report(&ctx, &m.entities, &self.items)
    }
}

#[cfg(test)]
mod earth_tests {
    /// The base project's earthworks as Gambas saved them in its quantities.
    #[test]
    fn earthworks_as_gambas() {
        let f = crate::app::test_base_project();
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let saved: std::collections::HashMap<String, f64> = p.quantities.as_ref().unwrap()["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["group"] == "Earthworks")
            .map(|r| (r["item"].as_str().unwrap().to_string(), r["qty"].as_f64().unwrap()))
            .collect();
        let d = super::Doc::from_project(p);
        let r = d.earthworks().unwrap();
        let got = [
            ("Clearing of the site", r.work_area),
            ("Levelling and setting out", r.footprint),
            ("Cut to the platform", r.cut),
            ("Fill to the platform", r.fill),
            ("Footing pits", r.pits),
            ("Backfill around footings", r.backfill),
            ("Surplus earth to carry away", r.surplus),
        ];
        for (k, v) in got {
            let g = saved.get(k).copied().unwrap_or(0.0);
            println!("{k}: rust {v:.4} gambas {g:.4}");
            assert!((v - g).abs() <= 0.02 * g.abs().max(1.0), "{k}: {v} vs {g}");
        }
    }
}

/// The levels by elevation and the plans (one per floor, by its first level).
fn levels_and_plans(project: &Project) -> (Vec<Level>, Vec<(String, usize)>) {
    let mut levels: Vec<Level> = project.levels.iter().map(|l| Level { name: l.name.clone(), elevation: l.elevation }).collect();
    levels.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
    let mut plans: Vec<(String, usize)> = Vec::new();
    for f in &project.floors {
        if let Some(first) = f.levels.first() {
            if let Some(i) = levels.iter().position(|l| &l.name == first) {
                plans.push((f.name.clone(), i));
            }
        }
    }
    if plans.is_empty() {
        plans = levels.iter().enumerate().map(|(i, l)| (l.name.clone(), i)).collect();
    }
    plans.sort_by_key(|p| p.1);
    (levels, plans)
}

impl Doc {
    /// After the levels or floors changed: the sorted levels and the plans again.
    pub fn refresh_levels(&mut self) {
        (self.levels, self.plans) = levels_and_plans(&self.project);
    }
}

#[cfg(test)]
mod hosted_tests {
    use crate::app::App;
    use serde_json::json;

    /// A mesh Asset attached to a wall goes with the wall, once, and a block placed with INSERT is drawn.
    #[test]
    fn placed_assets_are_drawn_and_follow_their_wall() {
        let (mut p, _) = sumi_file::load(&crate::app::test_base_project()).unwrap();
        p.assets.push(serde_json::from_value(json!({"name": "Lamp", "Source": "no-such.obj"})).unwrap());
        p.assets.push(serde_json::from_value(json!({"name": "Mark", "entities": [{"entity": "LINE", "pts": [0, 0, 0, 1, 0, 0]}]})).unwrap());
        let mut app = App::test_with(super::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entity": {"entity": "WALL", "pts": [50, 0, 0, 54, 0, 0], "props": {"type": "Brick 18"}}}));
        assert_eq!(r["ok"], json!(true), "{r}");
        let wall = r["created"][0].as_str().unwrap().to_string();
        let m = glam::DMat4::from_translation(glam::DVec3::new(52.0, 1.0, 0.1)).to_cols_array();
        let r = app.cmd("ADD", &json!({"entities": [
            {"entity": "3DAsset", "pts": [52, 1, 0.1], "sparam": ["Lamp"], "fparam": m, "props": {"host": wall, "hostFace": 0}},
            {"entity": "INSERT", "pts": [60, 0, 0], "Asset": "Mark", "props": {"scaleX": 2, "scaleY": 1, "rotation": 90}}]}));
        assert_eq!(r["ok"], json!(true), "{r}");
        let (lamp, mark) = (r["created"][0].as_str().unwrap().to_string(), r["created"][1].as_str().unwrap().to_string());
        let at = |app: &App| app.doc_ref().entities().iter().find(|e| e.id == lamp).unwrap().pts.clone();
        let drawn = |app: &App, id: &str| app.doc_ref().items.iter().find(|i| i.id == id).map(|i| (i.lo, i.hi));
        assert!(drawn(&app, &lamp).is_some());
        // the block's line, twice as long and turned upwards
        let (lo, hi) = drawn(&app, &mark).unwrap();
        assert!((hi.y - lo.y - 2.0).abs() < 1e-4 && hi.x - lo.x < 1e-4, "{lo} {hi}");
        assert_eq!(app.cmd("MOVE", &json!({"ids": [wall], "delta": [0.0, 0.0, 3.0]}))["ok"], json!(true));
        assert!((at(&app)[2] - 3.1).abs() < 1e-4, "{:?}", at(&app));
        app.cmd("UNDO", &json!({}));
        assert!((at(&app)[2] - 0.1).abs() < 1e-4, "{:?}", at(&app));
        app.cmd("MOVE", &json!({"ids": [wall, lamp], "delta": [0.0, 0.0, 2.0]}));
        assert!((at(&app)[2] - 2.1).abs() < 1e-4, "{:?}", at(&app));
    }
}
