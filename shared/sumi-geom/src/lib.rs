//! What each element of a project looks like: triangles and edges built from its data, for the viewer and for
//! picking. The Gambas reference is each class's `BuildGeometry` (and `BIMEntityBase.ExtrudeProfile`,
//! `MemberAxes`); this first version builds the shapes from the data as saved, without the walls' cuts under
//! beams and at joins or the slabs' holes (they need the sync code), see the plan.

pub mod solids;
pub mod sweep;
pub mod imprint;
pub mod curvecut;
pub mod survey;
pub mod meshcut;
pub mod offset;
pub mod stretch;
pub mod fillet;
pub mod nurbs;
pub mod model3d;
pub mod asset_mesh;
pub mod asset3d;
pub mod builder;
pub mod clash;
pub mod elements;
pub mod floors;
pub mod fixtures;
pub mod holes;
pub mod stairs;
pub mod terrain;
pub mod walls;

use std::collections::HashMap;

pub use builder::{Geo, Vertex};
use glam::DVec3;
use serde_json::Value;
use sumi_file::model::{Finish, Level, Material, Section, WallType};
use sumi_file::{Entity, Project};

/// One drawable entity.
#[derive(Debug, Clone)]
pub struct Item {
    /// Its place in its Model's entities.
    pub entity: usize,
    pub gender: String,
    pub id: String,
    pub layer: String,
    /// The storey (index in [`Ctx::levels`], by elevation) whose plan shows it.
    pub level: Option<usize>,
    /// A reference for the plans (lines, circles...): hidden in 3D.
    pub is_2d: bool,
    pub geo: Geo,
    pub lo: DVec3,
    pub hi: DVec3,
}

/// A model reference: {"file", "scale"} or just the file
pub fn model_ref(v: &Value) -> Option<(String, f64)> {
    match v {
        Value::String(s) if !s.is_empty() && s != "none" => Some((s.clone(), 1.0)),
        Value::Object(o) => Some((o.get("file")?.as_str()?.to_string(), o.get("scale").and_then(Value::as_f64).unwrap_or(1.0))),
        _ => None,
    }
}

/// The tables the shapes need.
pub struct Ctx<'a> {
    /// Sorted by elevation.
    pub levels: Vec<&'a Level>,
    pub sections: HashMap<&'a str, &'a Section>,
    pub materials: HashMap<&'a str, &'a Material>,
    pub wall_types: Vec<&'a WallType>,
    pub finishes: HashMap<&'a str, &'a Finish>,
    /// Coat name -> (thickness, colour)
    pub coats: HashMap<String, (f64, [f32; 4])>,
    /// Opening type -> (width, height, sill)
    pub openings: HashMap<String, (f64, f64, f64)>,
    /// Opening type -> (kind: window or door, its frame's colour)
    pub opening_looks: HashMap<String, (String, [f32; 4])>,
    /// What limits the walls (empty: walls rise whole to the level above).
    pub supports: walls::Supports,
    /// What cuts the slabs (empty: slabs whole).
    pub holes: holes::Holes,
    /// Coat name -> its kind (screed, membrane...)
    pub coat_kinds: HashMap<String, String>,
    /// Floor type -> (top finish, bottom finish)
    pub floor_types: HashMap<String, (String, String)>,
    /// What cuts the floors on slabs (empty: floors whole).
    pub floor_rects: floors::FloorRects,
    /// Texture name -> its id in the renderer (1..); empty: nothing textured. The design's and the libraries'.
    pub texture_ids: HashMap<String, u32>,
    /// Coat name -> (its texture, its material)
    pub coat_looks: HashMap<String, (String, String)>,
    /// Fixture kind -> its real model (`"fixture_models"`: file relative to the project, scale)
    pub fixture_models: HashMap<String, (String, f64)>,
    /// The project's folder, where its model files are
    pub project_dir: Option<std::path::PathBuf>,
}

impl<'a> Ctx<'a> {
    pub fn new(p: &'a Project) -> Self {
        let mut levels: Vec<&Level> = p.levels.iter().collect();
        levels.sort_by(|a, b| a.elevation.total_cmp(&b.elevation));
        let materials: HashMap<&str, &Material> =
            p.materials.iter().map(|m| (m.name.as_str(), m)).collect();
        let mut coats = HashMap::new();
        let mut coat_kinds = HashMap::new();
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let floor_types = p
            .floor_types
            .iter()
            .map(|f| (text(f, "Name"), (text(f, "FinishTop"), text(f, "FinishBottom"))))
            .collect();
        let mut coat_looks = HashMap::new();
        for c in &p.coats {
            coat_kinds.insert(text(c, "Name"), text(c, "Kind"));
            coat_looks.insert(text(c, "Name"), (text(c, "Texture"), text(c, "Material")));
            let name = c
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let t = c.get("Thickness").and_then(Value::as_f64).unwrap_or(0.0);
            let mut col = c.get("Colour").and_then(Value::as_i64).map(builder::rgb);
            if col.is_none() {
                col = c
                    .get("Material")
                    .and_then(Value::as_str)
                    .and_then(|m| materials.get(m))
                    .map(|m| builder::rgb(m.colour));
            }
            coats.insert(name, (t, col.unwrap_or([0.85, 0.85, 0.82, 1.0])));
        }
        let mut openings = HashMap::new();
        let mut opening_looks = HashMap::new();
        for o in &p.opening_types {
            let f = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            let name = o
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            openings.insert(name.clone(), (f("Width"), f("Height"), f("Sill")));
            let kind = o.get("Kind").and_then(Value::as_str).unwrap_or("window").to_string();
            let frame = o
                .get("Material")
                .and_then(Value::as_str)
                .and_then(|m| materials.get(m))
                .map(|m| builder::rgb(m.colour))
                .unwrap_or([0.78, 0.79, 0.8, 1.0]);
            opening_looks.insert(name, (kind, frame));
        }
        Ctx {
            levels,
            sections: p.sections.iter().map(|s| (s.name.as_str(), s)).collect(),
            materials,
            wall_types: p.wall_types.iter().collect(),
            finishes: p.finishes.iter().map(|f| (f.name.as_str(), f)).collect(),
            coats,
            openings,
            opening_looks,
            supports: walls::Supports::default(),
            holes: holes::Holes::default(),
            coat_kinds,
            floor_types,
            floor_rects: floors::FloorRects::default(),
            texture_ids: HashMap::new(),
            coat_looks,
            fixture_models: p
                .extra
                .get("fixture_models")
                .and_then(Value::as_object)
                .map(|m| m.iter().filter_map(|(k, v)| model_ref(v).map(|r| (k.clone(), r))).collect())
                .unwrap_or_default(),
            project_dir: None,
        }
    }

    /// The real model a fixture shows, if any: its own (`"model"`; "none" = the standard shape) or its kind's
    pub fn fixture_model(&self, e: &Entity, kind: &str) -> Option<(std::sync::Arc<model3d::Model3d>, f64)> {
        let (file, scale) = match e.extra.get("model") {
            Some(Value::String(s)) if s == "none" => return None,
            Some(v) => model_ref(v)?,
            None => self.fixture_models.get(kind)?.clone(),
        };
        let path = match &self.project_dir {
            Some(d) if !std::path::Path::new(&file).is_absolute() => d.join(&file),
            _ => std::path::PathBuf::from(&file),
        };
        model3d::load(&path).ok().map(|m| (m, scale))
    }

    /// With the Model's beams, slabs, columns and walls, so walls get their steps and cuts.
    pub fn with_entities(p: &'a Project, entities: &[Entity]) -> Self {
        let mut c = Ctx::new(p);
        c.supports = walls::Supports::new(&c, entities);
        c.holes = holes::Holes::new(entities);
        c.floor_rects = floors::FloorRects::new(&c, entities);
        c
    }

    /// The level whose elevation is y (within 5 mm).
    pub fn level_at(&self, y: f64) -> Option<usize> {
        self.levels
            .iter()
            .position(|l| (l.elevation - y).abs() < 0.005)
    }

    /// The storey whose plan shows an element at heights lo..hi (`PlanView.InRange`, simplified): what hangs
    /// from a level (beams, slabs, column heads) belongs to the level at its top; what rises from one (walls,
    /// fixtures, boxes) to the highest level at or below its bottom; footings to the lowest level.
    pub fn storey_of(&self, gender: &str, lo: f64, hi: f64) -> Option<usize> {
        if self.levels.is_empty() {
            return None;
        }
        let eps = 0.01;
        match gender {
            "FOOTING" | "STRIPFOOTING" => Some(0),
            "BEAM" | "SLAB" | "COLUMN" | "SHEARWALL" | "NODE" => self
                .levels
                .iter()
                .position(|l| l.elevation >= hi - eps)
                .or(Some(self.levels.len() - 1)),
            _ => {
                let mut best = Some(0);
                for (i, l) in self.levels.iter().enumerate() {
                    if l.elevation <= lo + eps {
                        best = Some(i);
                    }
                }
                best
            }
        }
    }

    /// A material's texture (`Materials.MaterialTexture`): the one it names, else its category's usual one.
    pub fn material_tex(&self, name: &str) -> u32 {
        let Some(m) = self.materials.get(name) else {
            return 0;
        };
        if !m.texture.is_empty() {
            return self.texture_ids.get(&m.texture).copied().unwrap_or(0);
        }
        let usual = match m.category.as_str() {
            "concrete" => "Concrete",
            "masonry" => "Brick",
            "wood" => "Wood",
            "metal" => "Steel",
            "plaster" => "Plaster",
            "glass" => "Glass",
            "stone" => "Granite",
            "soil" => "Soil",
            _ => return 0,
        };
        self.texture_ids.get(usual).copied().unwrap_or(0)
    }

    /// A coat's texture (`Materials.CoatTexture`): its own, else its material's.
    pub fn coat_tex(&self, name: &str) -> u32 {
        let Some((t, m)) = self.coat_looks.get(name) else {
            return 0;
        };
        if !t.is_empty() {
            return self.texture_ids.get(t).copied().unwrap_or(0);
        }
        self.material_tex(m)
    }

    /// An entity's texture (`Materials.TextureOf`): its own, else its material's (a wall's core, a member's
    /// section's).
    pub fn entity_tex(&self, e: &Entity) -> u32 {
        if self.texture_ids.is_empty() {
            return 0;
        }
        if let Some(t) = e.extra.get("texture").and_then(Value::as_str).filter(|t| !t.is_empty()) {
            return self.texture_ids.get(t).copied().unwrap_or(0);
        }
        use sumi_file::ElementData as D;
        let material = match e.element() {
            Some(D::Wall(d)) => self.wall_types.iter().find(|t| t.name == d.type_name).map(|t| t.material.clone()),
            Some(D::Member(d)) => Some(d.material),
            Some(D::Slab(d)) => Some(d.material),
            Some(D::Footing(d)) => Some(d.material),
            Some(D::ShearWall(d)) => Some(d.material),
            Some(D::StripFooting(d)) => Some(d.material),
            Some(D::Stair(d)) => Some(d.material),
            Some(D::Lift(d)) => Some(d.material),
            _ => e.props.as_ref().and_then(|p| p.get("material")).and_then(Value::as_str).map(String::from),
        };
        material.map(|m| self.material_tex(&m)).unwrap_or(0)
    }

    pub fn material_colour(&self, name: &str) -> [f32; 4] {
        match self.materials.get(name) {
            Some(m) => builder::rgb(m.colour),
            None => [0.7, 0.7, 0.7, 1.0],
        }
    }

    /// The first level above y.
    pub fn next_level_above(&self, y: f64) -> Option<&Level> {
        self.levels.iter().copied().find(|l| l.elevation > y + 0.01)
    }

    /// Where a level's storey starts (`Floors.LevelBase`): the level below, or the lowest one's foundation.
    pub fn level_base(&self, i: usize) -> f64 {
        if i > 0 {
            self.levels[i - 1].elevation
        } else {
            self.levels[0].elevation - self.levels[0].height
        }
    }

    pub fn level_named(&self, name: &str) -> Option<&Level> {
        self.levels.iter().copied().find(|l| l.name == name)
    }
}

/// The geometry of one entity.
pub fn build_entity(ctx: &Ctx, i: usize, e: &Entity) -> Option<Item> {
    if !e.visible {
        return None;
    }
    let geo = elements::build(ctx, e);
    let (lo, hi) = geo.bounds()?;
    let is_2d = elements::is_reference(&e.entity);
    // the storey by the element's own points for what sits at a level (a slab's floor layers rise above it)
    let (ylo, yhi) = match e.entity.as_str() {
        "BEAM" | "SLAB" | "COLUMN" | "SHEARWALL" | "NODE" => e
            .points()
            .map(|p| p[1])
            .fold(None, |a: Option<(f64, f64)>, y| Some(a.map_or((y, y), |(l, h)| (l.min(y), h.max(y)))))
            .unwrap_or((lo.y, hi.y)),
        _ => (lo.y, hi.y),
    };
    let level = ctx.storey_of(if is_2d { "" } else { &e.entity }, ylo, yhi);
    Some(Item {
        entity: i,
        gender: e.entity.clone(),
        id: e.id.clone(),
        layer: e.layer.clone(),
        level,
        is_2d,
        geo,
        lo,
        hi,
    })
}

/// The geometry of every entity of a Model.
pub fn build_model(p: &Project, entities: &[Entity]) -> Vec<Item> {
    build_model_textured(p, entities, &HashMap::new())
}

/// The same, the faces textured with these textures (name -> the renderer's id, 1..)
pub fn build_model_textured(p: &Project, entities: &[Entity], textures: &HashMap<String, u32>) -> Vec<Item> {
    let mut ctx = Ctx::with_entities(p, entities);
    ctx.texture_ids = textures.clone();
    entities
        .iter()
        .enumerate()
        .filter_map(|(i, e)| build_entity(&ctx, i, e))
        .collect()
}

/// A ray against an item's triangles: the distance along the ray to the nearest hit at a height inside `clip`.
pub fn ray_hit(item: &Item, o: DVec3, d: DVec3, clip: Option<(f64, f64)>) -> Option<f64> {
    let inv = DVec3::ONE / d;
    let t0 = (item.lo - DVec3::splat(0.02) - o) * inv;
    let t1 = (item.hi + DVec3::splat(0.02) - o) * inv;
    let tmin = t0.min(t1).max_element();
    let tmax = t0.max(t1).min_element();
    if tmax < tmin.max(0.0) {
        return None;
    }
    let mut best: Option<f64> = None;
    for t in item.geo.tris.chunks_exact(3) {
        let a = builder::to_d(t[0].pos);
        let b = builder::to_d(t[1].pos);
        let c = builder::to_d(t[2].pos);
        if let Some(s) = ray_triangle(o, d, a, b, c) {
            if let Some((ylo, yhi)) = clip {
                let y = o.y + d.y * s;
                if y < ylo || y > yhi {
                    continue;
                }
            }
            if best.is_none_or(|b| s < b) {
                best = Some(s);
            }
        }
    }
    // lines (2D references, ducts): within a few cm of the ray
    if best.is_none() {
        for l in item.geo.lines.chunks_exact(2) {
            let a = builder::to_d(l[0].pos);
            let b = builder::to_d(l[1].pos);
            if let Some((s, dist)) = ray_segment(o, d, a, b) {
                if dist < 0.05 + s * 0.004 && best.is_none_or(|b| s < b) {
                    best = Some(s);
                }
            }
        }
    }
    best
}

pub(crate) fn ray_triangle(o: DVec3, d: DVec3, a: DVec3, b: DVec3, c: DVec3) -> Option<f64> {
    let e1 = b - a;
    let e2 = c - a;
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 1e-6).then_some(t)
}

/// The closest approach of a ray (unit d) and a segment: (distance along the ray, gap).
fn ray_segment(o: DVec3, d: DVec3, a: DVec3, b: DVec3) -> Option<(f64, f64)> {
    let u = b - a;
    let w = o - a;
    let (aa, bb, cc, dd, ee) = (d.dot(d), d.dot(u), u.dot(u), d.dot(w), u.dot(w));
    let den = aa * cc - bb * bb;
    if den.abs() < 1e-12 || cc < 1e-12 {
        return None;
    }
    let s = ((bb * ee - cc * dd) / den).max(0.0);
    let t = ((aa * ee - bb * dd) / den).clamp(0.0, 1.0);
    let gap = (o + d * s - (a + u * t)).length();
    Some((s, gap))
}

#[cfg(test)]
mod tests {
    /// A mesh's faces as Gambas textures them (`Coats.FaceTexture`, `Materials.TextureOf`): the finish's top coat
    /// with a texture, else the face's own, else the entity's (its own, else its material's).
    #[test]
    fn mesh_face_textures() {
        let p: Project = serde_json::from_value(serde_json::json!({
            "materials": [{"Name": "H21", "Texture": "Concrete", "Colour": 0}],
            "coats": [{"Name": "Paint", "Texture": "White"}, {"Name": "Primer"}],
            "finishes": [{"Name": "Painted", "Layers": ["Paint", "Primer"]}],
            "Models": [{"name": "Model", "entities": [{"entity": "MESH", "id": "1", "layer": "0", "props": {"material": "H21"},
                "faces": [[0, 0, 0, 1, 0, 0, 0, 0, -1], [0, 1, 0, 1, 1, 0, 0, 1, -1], [0, 2, 0, 1, 2, 0, 0, 2, -1]],
                "face_textures": ["", "Wood", ""], "face_finishes": ["", "", "Painted"]}]}]
        }))
        .unwrap();
        use super::*;
        let ids: HashMap<String, u32> = [("Concrete", 1), ("White", 2), ("Wood", 3)].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let items = build_model_textured(&p, &p.models[0].entities, &ids);
        let tex_at = |y: f32| items[0].geo.tris.iter().find(|v| (v.pos[1] - y).abs() < 1e-6).map(|v| v.tex);
        assert_eq!((tex_at(0.0), tex_at(1.0), tex_at(2.0)), (Some(1), Some(3), Some(2)));
        // without textures (sumi-designer's plans, a missing table): none
        let plain = build_model(&p, &p.models[0].entities);
        assert!(plain[0].geo.tris.iter().all(|v| v.tex == 0));
    }

    use super::*;
    use crate::elements::member_axes;

    #[test]
    fn estru3d_axes() {
        // a vertical member going up: y = -X, z = +Z
        let [x, y, z] = member_axes(DVec3::ZERO, DVec3::Y * 3.0, 0.0).unwrap();
        assert!(
            x.abs_diff_eq(DVec3::Y, 1e-12)
                && y.abs_diff_eq(DVec3::NEG_X, 1e-12)
                && z.abs_diff_eq(DVec3::Z, 1e-12)
        );
        // a beam along +X: y up, z = x × y
        let [x, y, z] = member_axes(DVec3::ZERO, DVec3::X * 5.0, 0.0).unwrap();
        assert!(y.abs_diff_eq(DVec3::Y, 1e-12) && z.abs_diff_eq(x.cross(y), 1e-12));
    }

    #[test]
    fn wall_cut_under_its_head() {
        use sumi_file::data::{ElementData, WallData};
        // a 10 m wall 4 m high (no levels above to stop it), its head a gable: 1 m at its ends, 4 m at its middle
        let mut p = Project::default();
        p.levels.push(Level { name: "L0".into(), elevation: 0.0, height: 1.0, ..Default::default() });
        let mut e = sumi_file::Entity { entity: "WALL".into(), id: "1".into(), visible: true, pts: vec![0.0, 0.0, 0.0, 10.0, 0.0, 0.0], ..Default::default() };
        e.set_element(&ElementData::Wall(WallData { height: 4.0, ..Default::default() }));
        let whole = elements::build(&Ctx::new(&p), &e);
        e.extra.insert("head".into(), serde_json::json!([[0.0, 1.0], [5.0, 4.0], [10.0, 1.0]]));
        let cut = elements::build(&Ctx::new(&p), &e);
        let top = |g: &Geo, x: f64| {
            g.tris.iter().map(|v| v.pos).filter(|q| (q[0] as f64 - x).abs() < 0.01).map(|q| q[1] as f64).fold(f64::MIN, f64::max)
        };
        assert!((top(&whole, 0.0) - 4.0).abs() < 1e-4);
        assert!((top(&cut, 0.0) - 1.0).abs() < 1e-4, "{}", top(&cut, 0.0));
        assert!((top(&cut, 5.0) - 4.0).abs() < 1e-4);
        assert!(cut.tris.iter().all(|v| {
            let (x, y) = (v.pos[0] as f64, v.pos[1] as f64);
            y <= 1.0 + 3.0 * (1.0 - (x - 5.0).abs() / 5.0) + 1e-4
        }));
    }

    #[test]
    fn shear_wall_with_openings() {
        // 4 m long, 0 to 3 high, on Level 0 (base 0): a door 0.9 x 2.1 at 0.5 (a notch), a window 1 x 1 at 2.5, sill 1
        let mut p = Project::default();
        p.levels.push(Level { name: "L0".into(), elevation: 0.0, height: 0.0, ..Default::default() });
        p.levels.push(Level { name: "L1".into(), elevation: 3.0, height: 3.0, ..Default::default() });
        let e: Entity = serde_json::from_value(serde_json::json!({
            "entity": "SHEARWALL", "id": "1",
            "pts": [0, 0, 0, 4, 0, 0, 4, 3, 0, 0, 3, 0],
            "data": {"Thickness": 0.2, "Level": "L1", "Openings": "0.5;0;0.9;2.1|2.5;1;1;1"}
        }))
        .unwrap();
        let items = build_model(&p, &[e]);
        let g = &items[0].geo;
        // the face on the plane z = -0.1 (side B): its area
        let area: f64 = g
            .tris
            .chunks_exact(3)
            .filter(|t| t.iter().all(|v| (v.pos[2] + 0.1).abs() < 1e-6))
            .map(|t| {
                let (a, b, c) = (builder::to_d(t[0].pos), builder::to_d(t[1].pos), builder::to_d(t[2].pos));
                (b - a).cross(c - a).length() / 2.0
            })
            .sum();
        assert!((area - (12.0 - 0.9 * 2.1 - 1.0)).abs() < 1e-5, "{area}");
        assert!((items[0].lo.z + 0.1).abs() < 1e-6 && (items[0].hi.z - 0.1).abs() < 1e-6);
    }

    /// Each slab and beam on the storey Gambas' plans put it in (by its nodes, not its floor layers).
    #[test]
    fn storeys_of_slabs() {
        let Some(home) = std::env::var_os("HOME") else { return };
        let path = std::path::Path::new(&home).join(".config/sumi-designer/base/base.designer-proj");
        if !path.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&path).unwrap();
        let m = p.model().unwrap();
        let items = build_model(&p, &m.entities);
        let ctx = Ctx::new(&p);
        let name = |id: &str| {
            let it = items.iter().find(|i| i.id == id).unwrap();
            ctx.levels[it.level.unwrap()].name.clone()
        };
        assert_eq!((name("40A1"), name("40AF"), name("40B8")), ("Level 0".into(), "Level 1".into(), "Roof".into()));
    }

    #[test]
    fn ear_clip_concave() {
        use glam::DVec2;
        // an L: 6 points, 4 triangles, the whole area
        let l = [
            (0.0, 0.0),
            (2.0, 0.0),
            (2.0, 1.0),
            (1.0, 1.0),
            (1.0, 2.0),
            (0.0, 2.0),
        ]
        .map(|(x, y)| DVec2::new(x, y));
        let t = builder::ear_clip(&l);
        assert_eq!(t.len(), 4);
        let area: f64 = t
            .iter()
            .map(|[a, b, c]| (l[*b] - l[*a]).perp_dot(l[*c] - l[*a]) / 2.0)
            .sum();
        assert!((area - 3.0).abs() < 1e-12);
    }

    #[test]
    fn base_project_builds() {
        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        let path =
            std::path::Path::new(&home).join(".config/sumi-designer/base/base.designer-proj");
        if !path.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&path).unwrap();
        let m = p.model().unwrap();
        let items = build_model(&p, &m.entities);
        let walls = items.iter().filter(|i| i.gender == "WALL").count();
        assert_eq!(
            walls,
            m.entities.iter().filter(|e| e.entity == "WALL").count()
        );
        assert!(items.iter().all(|i| i.lo.is_finite() && i.hi.is_finite()));
        // every BIM element got some geometry
        for g in [
            "COLUMN", "BEAM", "SLAB", "FOOTING", "STAIR", "PLUMBFIX", "ELECBOX", "PIPE", "CONDUIT",
            "TERRAIN",
        ] {
            assert!(
                items
                    .iter()
                    .any(|i| i.gender == g && !i.geo.tris.is_empty()),
                "{g}"
            );
        }
    }
}
