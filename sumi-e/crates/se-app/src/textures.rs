//! The design's textures in the Models tab, as Gambas sumi-e draws them: each texture of the design's table
//! (`Design.Textures`) with its maps found where `Texture.Resolve` looks (next to the project, its `textures/` and
//! `materials/` folders, the texture libraries of `config.json`'s `TextureFolders`), placed on the faces from the
//! three axes by its tile size, rotation and offset (the shared renderer's triplanar mapping).
//!
//! Which texture a face shows is the geometry's (`sumi_geom`): its finish's top coat with a texture, else the face's
//! own, else the entity's own, else its material's (`Coats.FaceTexture`, `Materials.TextureOf`). Only the textures
//! the model uses are read and sent to the GPU, once each.
//!
//! After them, the mesh Assets' own materials (`AssetMesh.Materials`, given their ids by `sumi_geom::asset3d`): laid
//! on the file's UVs, their maps read from the file (an OBJ's map next to it, a glTF's image in it), cut out where a
//! `MASK` (or an OBJ's `map_d`) says.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use sumi_file::model::Project;
use sumi_geom::asset_mesh::MeshMaterial;
use sumi_file::pack::{self, Places, TextureLook};
use sumi_render::render::{Renderer, TexImage, TexParams, MAX_TEXTURES};

#[derive(Default)]
pub struct Textures {
    pub places: Places,
    looks: Vec<TextureLook>,
    /// Each one names a colour map (to tell a missing file from a texture of colour alone).
    has_map: Vec<bool>,
    /// Texture name -> its id in the renderer (1..).
    pub ids: HashMap<String, u32>,
    cache: HashMap<PathBuf, Option<image::RgbaImage>>,
    /// The mesh Assets' maps read, by material (`MeshMaterial::key`).
    own_cache: HashMap<String, Option<image::RgbaImage>>,
    /// What was sent: each id used and what it is.
    uploaded: Option<Vec<(u32, String)>>,
}

impl Textures {
    pub fn new(places: Places) -> Textures {
        Textures { places, ..Default::default() }
    }

    /// The design's textures, from its table (`project_dir`: where its maps may be).
    pub fn find(&mut self, p: &Project, project_dir: Option<&Path>) {
        self.looks.clear();
        self.has_map.clear();
        self.ids.clear();
        self.uploaded = None;
        for t in &p.textures {
            let look = pack::texture_look(t, None, project_dir, &self.places);
            if look.name.is_empty() || self.ids.contains_key(&look.name) || self.looks.len() >= MAX_TEXTURES {
                continue;
            }
            let named = t
                .pointer("/pbrMetallicRoughness/baseColorTexture/file")
                .and_then(|f| f.as_str())
                .is_some_and(|f| !f.is_empty());
            self.has_map.push(named);
            self.looks.push(look.clone());
            self.ids.insert(look.name, self.looks.len() as u32);
        }
    }

    /// The design's textures, with their maps found.
    pub fn looks(&self) -> &[TextureLook] {
        &self.looks
    }

    /// The textures whose colour map was named but not found (`Resolve`'s missing ones).
    pub fn missing(&self) -> Vec<String> {
        self.looks.iter().zip(&self.has_map).filter(|(l, named)| **named && l.base_color.is_none()).map(|(l, _)| l.name.clone()).collect()
    }

    /// Reads the maps of the textures `used` (ids) and sends them to the GPU, when they changed. `own`: the mesh
    /// Assets' materials, ids after the design's textures.
    /// The maps for the ray tracer, one per texture id (id 1 is the first): the colour map (cut down to `max_side`
    /// pixels), how it is placed, its factor, and for a mesh Asset's own whether it goes by the vertices' UVs and
    /// the alpha under which it is cut out. A texture of colour alone has no map. Those not read are None.
    pub fn trace_maps(&self, own: &[MeshMaterial], max_side: u32) -> Vec<Option<crate::tracer::TexMap>> {
        let fit = |img: &image::RgbaImage| {
            if img.width().max(img.height()) > max_side {
                let k = max_side as f32 / img.width().max(img.height()) as f32;
                image::imageops::resize(img, ((img.width() as f32 * k) as u32).max(1), ((img.height() as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle)
            } else {
                img.clone()
            }
        };
        let mut out: Vec<Option<crate::tracer::TexMap>> = self
            .looks
            .iter()
            .map(|l| {
                let img = l.base_color.as_ref().and_then(|p| self.cache.get(p)).and_then(|i| i.as_ref()).map(&fit)?;
                Some(crate::tracer::TexMap {
                    w: img.width() as usize,
                    h: img.height() as usize,
                    px: img.into_raw(),
                    place: [(1.0 / l.tile) as f32, l.rotation.to_radians() as f32, l.offset[0] as f32, l.offset[1] as f32],
                    factor: l.factor,
                    by_uv: false,
                    cutoff: 0.0,
                })
            })
            .collect();
        for m in own {
            out.push(self.own_cache.get(&m.key()).and_then(|i| i.as_ref()).map(&fit).map(|img| crate::tracer::TexMap {
                w: img.width() as usize,
                h: img.height() as usize,
                px: img.into_raw(),
                place: [1.0, 0.0, 0.0, 0.0],
                factor: m.factor,
                by_uv: true,
                cutoff: m.cutoff,
            }));
        }
        out
    }

    pub fn upload(&mut self, r: &mut Renderer, rs: &egui_wgpu::RenderState, used: BTreeSet<u32>, own: &[MeshMaterial]) {
        let n = self.looks.len();
        let what: Vec<(u32, String)> = used
            .iter()
            .map(|&k| {
                let i = k as usize - 1;
                let key = if i < n { self.looks[i].name.clone() } else { own.get(i - n).map(MeshMaterial::key).unwrap_or_default() };
                (k, key)
            })
            .collect();
        if self.uploaded.as_ref() == Some(&what) {
            return;
        }
        let used: BTreeSet<u32> = used.into_iter().filter(|&k| (k as usize) <= n + own.len()).collect();
        let own_want: Vec<&MeshMaterial> = used
            .iter()
            .filter_map(|&k| (k as usize).checked_sub(n + 1).and_then(|i| own.get(i)))
            .filter(|m| m.map.is_some() && !self.own_cache.contains_key(&m.key()))
            .collect();
        let want: Vec<PathBuf> = used
            .iter()
            .filter_map(|&k| self.looks.get(k as usize - 1))
            .flat_map(|l| [l.base_color.clone(), l.normal.clone()])
            .flatten()
            .filter(|p| !self.cache.contains_key(p))
            .collect();
        // read in parallel: a project's maps are a few MB each
        let decoded: Vec<(PathBuf, Option<image::RgbaImage>)> = std::thread::scope(|s| {
            let hs: Vec<_> = want.iter().map(|p| s.spawn(move || (p.clone(), image::open(p).ok().map(|i| i.to_rgba8())))).collect();
            hs.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        self.cache.extend(decoded);
        let read: Vec<(String, Option<image::RgbaImage>)> = std::thread::scope(|s| {
            let hs: Vec<_> = own_want.iter().map(|m| s.spawn(move || (m.key(), m.image()))).collect();
            hs.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        self.own_cache.extend(read);
        let get = |p: &Option<PathBuf>| p.as_ref().and_then(|p| self.cache.get(p).cloned().flatten());
        let mut images: Vec<TexImage> = self
            .looks
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let on = used.contains(&(i as u32 + 1));
                let normal = if on { get(&l.normal) } else { None };
                TexImage {
                    rgba: if on { get(&l.base_color) } else { None },
                    params: TexParams {
                        place: [(1.0 / l.tile) as f32, l.rotation.to_radians() as f32, l.offset[0] as f32, l.offset[1] as f32],
                        factor: l.factor,
                        pbr: [l.metallic as f32, l.roughness as f32, l.normal_scale as f32, normal.is_some() as u8 as f32],
                        uv: [0.0, 0.0, l.effect as f32, 0.0],
                    },
                    normal,
                }
            })
            .collect();
        // the Assets' own, on their UVs, up to the last one used
        let last = used.iter().next_back().map_or(0, |&k| k as usize);
        for (i, m) in own.iter().enumerate().take(last.saturating_sub(n)) {
            let on = used.contains(&((n + i) as u32 + 1));
            images.push(TexImage {
                rgba: if on { self.own_cache.get(&m.key()).cloned().flatten() } else { None },
                normal: None,
                params: TexParams {
                    place: [1.0, 0.0, 0.0, 0.0],
                    factor: m.factor,
                    pbr: [m.metallic, m.roughness, 1.0, 0.0],
                    uv: [1.0, m.cutoff, 0.0, 0.0],
                },
            });
        }
        r.set_textures(&rs.device, &rs.queue, &images);
        self.uploaded = Some(what);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_design_table_with_maps_found_in_the_library() {
        let dir = std::env::temp_dir().join(format!("se-tex-{}", std::process::id()));
        let lib = dir.join("lib");
        std::fs::create_dir_all(lib.join("Rough_concrete")).unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 100, 50, 255])).save(lib.join("Rough_concrete/color.png")).unwrap();
        let p: Project = serde_json::from_value(serde_json::json!({"textures": [
            {"name": "Rough concrete", "pbrMetallicRoughness": {"baseColorTexture": {"file": "color.png"}}, "extras": {"sumi": {"tileSize": 2}}},
            {"name": "Lost", "pbrMetallicRoughness": {"baseColorTexture": {"file": "nowhere.png"}}},
            {"name": "White paint", "pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 1]}}
        ]}))
        .unwrap();
        let mut t = Textures::new(Places { textures: vec![lib], assets: vec![] });
        t.find(&p, Some(&dir));
        assert_eq!(t.ids.get("Rough concrete"), Some(&1));
        assert_eq!(t.ids.get("Lost"), Some(&2));
        assert!(t.looks[0].base_color.as_ref().is_some_and(|f| f.ends_with("Rough_concrete/color.png")));
        assert_eq!(t.looks[0].tile, 2.0);
        assert_eq!(t.missing(), ["Lost"], "a texture of colour alone isn't missing anything");
        std::fs::remove_dir_all(&dir).ok();
    }
}
