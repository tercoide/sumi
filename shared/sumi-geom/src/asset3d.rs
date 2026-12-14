//! `3DAsset` entities, Gambas sumi-e's `cad3DBlock`: an Asset placed with a whole 4x4 matrix (rotation about any
//! axis, scale, translation), for models where the same geometry repeats. `sparam[0]` is the Asset's name,
//! `fparam[0..16]` the matrix in `Matrix4`'s order (by columns: index = column * 4 + row).
//!
//! The Asset is a mesh (its `Source` file, `asset_mesh`) or entities (drawn as they are, then moved by the
//! matrix); a 3DAsset inside an Asset places its own, down to `MAX_DEPTH`, so an Asset that holds itself stops.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{DMat4, DVec3};
use serde_json::Value;
use sumi_file::entity::Entity;
use sumi_file::model::{Asset, Project};

use crate::asset_mesh::{self, AssetMesh, MeshMaterial};
use crate::builder::{Geo, Vertex};
use crate::{Ctx, Item};

pub const GENDER: &str = "3DAsset";
/// A block of entities placed flat (`cadInsert`): its `"Asset"` at its point, scaled (`fparam` 0 and 1) and turned
/// (`fparam` 3, degrees) in the XY plane.
pub const INSERT: &str = "INSERT";

/// What places an Asset.
pub fn is_placed(gender: &str) -> bool {
    gender == GENDER || gender == INSERT
}
/// Nested Assets (`cad3DBlock.MaxDepth`).
pub const MAX_DEPTH: usize = 16;
/// Texture ids go up to this (the renderer's `MAX_TEXTURES`); past it a material shows its colour.
pub const MAX_TEXTURE_IDS: u32 = 128;

/// Where mesh Assets' files are looked for, and what was read of them (`Asset.Mesh`).
#[derive(Debug, Default)]
pub struct Assets {
    /// The project's folder (`Asset.FindSource`'s `sProjectDir`).
    pub project_dir: Option<PathBuf>,
    /// `Config.AssetFolders`.
    pub folders: Vec<PathBuf>,
    meshes: HashMap<String, Arc<AssetMesh>>,
    /// The mesh Assets whose file wasn't read, and why: drawn as a placeholder box.
    pub missing: Vec<(String, String)>,
    /// The design's textures (name -> id), for Assets of entities.
    pub textures: HashMap<String, u32>,
    /// The mesh Assets' own materials drawn, in the order of their ids (after the design's textures).
    pub own: Vec<MeshMaterial>,
    own_ids: HashMap<String, u32>,
}

fn text<'a>(a: &'a Asset, k: &str) -> &'a str {
    a.extra.get(k).and_then(Value::as_str).unwrap_or("")
}

/// A mesh Asset: it has a `Source` file (`Asset.IsMesh`).
pub fn is_mesh(a: &Asset) -> bool {
    !text(a, "Source").is_empty()
}

impl Assets {
    pub fn new(project_dir: Option<&Path>, folders: Vec<PathBuf>) -> Self {
        Assets { project_dir: project_dir.map(Path::to_path_buf), folders, ..Default::default() }
    }

    /// The mesh of a mesh Asset (`Asset.LoadMesh`): its file found and read, or a placeholder box.
    pub fn mesh(&mut self, a: &Asset) -> Arc<AssetMesh> {
        if let Some(m) = self.meshes.get(&a.name) {
            return m.clone();
        }
        let found = asset_mesh::find_source(text(a, "Source"), text(a, "SourceName"), self.project_dir.as_deref(), &self.folders);
        let read = match &found {
            Some(p) => asset_mesh::load_cached(p, text(a, "Unit"), text(a, "UpAxis"), text(a, "SourceObject")),
            None => Err(format!("{}: not found", text(a, "Source"))),
        };
        let m = read.unwrap_or_else(|e| {
            self.missing.push((a.name.clone(), e));
            Arc::new(AssetMesh::placeholder())
        });
        self.meshes.insert(a.name.clone(), m.clone());
        m
    }

    /// The id of the texture a mesh Asset's material is drawn with (0: past the limit).
    pub fn own_id(&mut self, m: &MeshMaterial) -> u32 {
        let key = m.key();
        if let Some(&k) = self.own_ids.get(&key) {
            return k;
        }
        let k = self.textures.values().max().copied().unwrap_or(0) + self.own.len() as u32 + 1;
        if k > MAX_TEXTURE_IDS {
            return 0;
        }
        self.own.push(m.clone());
        self.own_ids.insert(key, k);
        k
    }

    /// The id of each material of a mesh (after `own_id`).
    fn ids_of(&mut self, mesh: &AssetMesh) -> Vec<u32> {
        mesh.materials.iter().map(|m| self.own_id(m)).collect()
    }
}

/// An INSERT's placement (`GetPartsFromAsset`: scale, turn about Z, move).
fn insert_matrix(e: &Entity) -> DMat4 {
    let scale = |i: usize| e.fparam.as_ref().and_then(|f| f.get(i)).copied().unwrap_or(1.0);
    let at = e.points().next().map_or(DVec3::ZERO, DVec3::from);
    DMat4::from_translation(at) * DMat4::from_rotation_z(e.fparam(3).to_radians()) * DMat4::from_scale(DVec3::new(scale(0), scale(1), 1.0))
}

/// The 3DAsset's matrix (`GetMatrix`); identity where the entity has no numbers.
pub fn matrix(e: &Entity) -> DMat4 {
    let f = e.fparam.as_deref().unwrap_or(&[]);
    let mut m = DMat4::IDENTITY.to_cols_array();
    for (i, x) in f.iter().take(16).enumerate() {
        m[i] = *x;
    }
    DMat4::from_cols_array(&m)
}

/// The name of the Asset it places.
pub fn asset_name(e: &Entity) -> &str {
    e.sparam.as_ref().and_then(|s| s.first()).map(String::as_str).unwrap_or("")
}

fn flat(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let (a, b, c) = (crate::builder::to_d(a), crate::builder::to_d(b), crate::builder::to_d(c));
    let n = (b - a).cross(c - a).normalize_or_zero();
    [n.x as f32, n.y as f32, n.z as f32]
}

/// The geometry a 3DAsset draws (`cad3DBlock.DrawAsset`), already placed; empty if its Asset isn't there.
pub fn build(p: &Project, e: &Entity, assets: &mut Assets) -> Geo {
    let mut g = Geo::default();
    add(p, e, assets, DMat4::IDENTITY, 0, &mut g);
    g
}

fn add(p: &Project, e: &Entity, assets: &mut Assets, outer: DMat4, depth: usize, g: &mut Geo) {
    if depth >= MAX_DEPTH {
        return;
    }
    let insert = e.entity == INSERT;
    let name = if insert { e.extra.get("Asset").and_then(Value::as_str).unwrap_or("") } else { asset_name(e) };
    let Some(a) = p.assets.iter().find(|a| a.name == name) else { return };
    let m = outer * if insert { insert_matrix(e) } else { matrix(e) };
    let place = |q: [f32; 3]| {
        let v = m.transform_point3(DVec3::new(q[0] as f64, q[1] as f64, q[2] as f64));
        [v.x as f32, v.y as f32, v.z as f32]
    };
    if is_mesh(a) {
        let mesh = assets.mesh(a);
        let ids = assets.ids_of(&mesh);
        let base = g.tris.len();
        g.tris.reserve(mesh.tris.len());
        for (t, c) in mesh.tris.chunks_exact(3).zip(mesh.colors.chunks_exact(3)) {
            let q = [place(t[0]), place(t[1]), place(t[2])];
            let normal = flat(q[0], q[1], q[2]);
            for k in 0..3 {
                g.tris.push(Vertex { pos: q[k], normal, color: [c[k][0], c[k][1], c[k][2], 1.0], tex: 0, uv: [0.0; 2] });
            }
        }
        // the parts with the file's materials, on its UVs (`DrawMesh`: `AddTextureRange`); a see-through one goes
        // with the glass
        for &(first, count, k) in &mesh.mapped {
            let (Some(&id), Some(mat)) = (ids.get(k), mesh.materials.get(k)) else { continue };
            if id == 0 {
                continue;
            }
            let end = (first + count).min(mesh.tris.len());
            for i in first..end {
                let v = &mut g.tris[base + i];
                v.tex = id;
                v.uv = mesh.uvs.get(i).copied().unwrap_or([0.0; 2]);
                v.color[3] = mat.factor[3];
            }
        }
        for (q, c) in mesh.lines.iter().zip(&mesh.line_colors) {
            g.lines.push(Vertex { pos: place(*q), normal: [0.0; 3], color: [c[0], c[1], c[2], 1.0], tex: 0, uv: [0.0; 2] });
        }
        return;
    }
    // an Asset of entities: each one as it draws itself, then moved by the matrix
    let mut ctx = Ctx::with_entities(p, &a.entities);
    ctx.texture_ids = assets.textures.clone();
    let normal_m = m.inverse().transpose();
    for et in a.entities.iter().filter(|et| et.visible && et.entity != "ATTDEF") {
        if is_placed(&et.entity) {
            add(p, et, assets, m, depth + 1, g);
            continue;
        }
        let own = crate::elements::build(&ctx, et);
        for v in own.tris {
            let n = normal_m.transform_vector3(crate::builder::to_d(v.normal)).normalize_or_zero();
            g.tris.push(Vertex { pos: place(v.pos), normal: [n.x as f32, n.y as f32, n.z as f32], ..v });
        }
        for v in own.lines {
            g.lines.push(Vertex { pos: place(v.pos), ..v });
        }
    }
}

/// The geometry of every entity of a Model, its 3DAssets placed (`build_model` and `cad3DBlock`).
/// `textures`: texture name -> the renderer's id (1..), for the entities' and faces' textures (none: plain colours).
pub fn build_model(p: &Project, entities: &[Entity], assets: &mut Assets, textures: &std::collections::HashMap<String, u32>) -> Vec<Item> {
    let mut items = crate::build_model_textured(p, entities, textures);
    assets.textures = textures.clone();
    items.retain(|it| !is_placed(&it.gender));
    items.extend(entities.iter().enumerate().filter_map(|(i, e)| item(p, i, e, assets)));
    items
}

/// The item of entity `i` when it places an Asset and there is something to see.
pub fn item(p: &Project, i: usize, e: &Entity, assets: &mut Assets) -> Option<Item> {
    if !e.visible || !is_placed(&e.entity) {
        return None;
    }
    let geo = build(p, e, assets);
    let (lo, hi) = geo.bounds()?;
    Some(Item { entity: i, gender: e.entity.clone(), id: e.id.clone(), layer: e.layer.clone(), level: None, is_2d: false, geo, lo, hi })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project(v: Value) -> Project {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn placed_by_the_matrix_nested_and_missing() {
        let dir = std::env::temp_dir().join(format!("sumi-asset3d-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tri.obj"), "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        // the matrix by columns: scale 2, moved to (10, 0, 5)
        let m = [2., 0., 0., 0., 0., 2., 0., 0., 0., 0., 2., 0., 10., 0., 5., 1.];
        let p = project(json!({
            "Assets": [
                {"name": "Tri", "Source": "/nowhere/tri.obj", "Unit": "m", "UpAxis": "Y", "entities": []},
                {"name": "Lost", "Source": "/nowhere/lost.obj", "entities": []},
                {"name": "Group", "entities": [{"entity": "3DAsset", "sparam": ["Tri"], "fparam": m, "visible": true}]},
                {"name": "Loop", "entities": [{"entity": "3DAsset", "sparam": ["Loop"], "visible": true}]}
            ]
        }));
        let e = |name: &str| -> Entity { serde_json::from_value(json!({"entity": "3DAsset", "sparam": [name], "fparam": m, "visible": true})).unwrap() };
        // found next to the project, by its file's name
        let mut assets = Assets::new(Some(&dir), vec![]);
        let g = build(&p, &e("Tri"), &mut assets);
        assert_eq!(g.tris.iter().map(|v| v.pos).collect::<Vec<_>>(), [[10., 0., 5.], [12., 0., 5.], [10., 2., 5.]]);
        assert_eq!(g.tris[0].normal, [0., 0., 1.]);
        // inside another: both matrices
        let g = build(&p, &e("Group"), &mut assets);
        assert_eq!(g.tris[1].pos, [10. + 2. * 12., 0., 5. + 2. * 5.]);
        // a missing file: the placeholder box, and why
        let g = build(&p, &e("Lost"), &mut assets);
        assert_eq!(g.tris.len(), 36);
        assert_eq!(assets.missing.len(), 1);
        // an Asset that holds itself stops; an unknown one draws nothing
        assert!(build(&p, &e("Loop"), &mut assets).tris.is_empty());
        assert!(build(&p, &e("Nothing"), &mut assets).tris.is_empty());
    }

    /// `DrawMesh`: the file's materials on its UVs, their ids after the design's textures, each material once
    /// however many 3DAssets place it.
    #[test]
    fn own_materials_after_the_design_textures() {
        let dir = std::env::temp_dir().join(format!("sumi-asset3d-uv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 128, 0, 255])).save(dir.join("leaf.png")).unwrap();
        std::fs::write(dir.join("leaf.mtl"), "newmtl Leaf\nmap_Kd leaf.png\nnewmtl Trunk\nKd 0.4 0.2 0\n").unwrap();
        std::fs::write(
            dir.join("leaf.obj"),
            "mtllib leaf.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl Trunk\nf 1 2 3\nusemtl Leaf\nf 1/1 2/2 3/3\n",
        )
        .unwrap();
        let p = project(json!({"Assets": [{"name": "Leaf", "Source": "leaf.obj", "Unit": "m", "UpAxis": "Y", "entities": []}]}));
        let es: Vec<Entity> = (0..2)
            .map(|i| serde_json::from_value(json!({"entity": "3DAsset", "id": format!("{i}"), "sparam": ["Leaf"], "fparam": [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., i as f64, 0., 0., 1.], "visible": true})).unwrap())
            .collect();
        let design: HashMap<String, u32> = [("Concrete".to_string(), 1), ("Wood".to_string(), 2)].into();
        let mut assets = Assets::new(Some(&dir), vec![]);
        let items = build_model(&p, &es, &mut assets, &design);
        assert_eq!(assets.own.len(), 1);
        assert_eq!(assets.own[0].name, "Leaf");
        for it in &items {
            let t: Vec<(u32, [f32; 2])> = it.geo.tris.iter().map(|v| (v.tex, v.uv)).collect();
            assert_eq!(t, [(0, [0.0; 2]), (0, [0.0; 2]), (0, [0.0; 2]), (3, [0.0, 1.0]), (3, [1.0, 1.0]), (3, [0.0, 0.0])]);
        }
    }
}
