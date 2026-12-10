//! Brings render materials from outside (`TextureImport`): a folder or .zip of maps (ambientCG, Poly Haven and the
//! like, recognised by each file's name), the materials of a .gltf or .glb, or an OBJ's .mtl. `import` saves them in a
//! library folder with their maps copied, and returns them.
//!
//! glTF keeps roughness (G) and metalness (B) in one image: when they come apart they are packed into a new one (with
//! occlusion in R if there is). A DirectX normal (green down) is flipped; opacity goes to the colour's alpha. New
//! images are made in a work folder and copied to the library.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use image::RgbaImage;
use serde_json::Value;

use crate::texture::{TexMap, Texture};

pub const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"];

fn map_at(p: &Path) -> TexMap {
    TexMap { file: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), path: Some(p.to_path_buf()), ..TexMap::default() }
}

fn is_resolution(s: &str) -> bool {
    let b = s.as_bytes();
    // "2k", "16k"
    (2..=3).contains(&b.len()) && s.ends_with('k') && s[..s.len() - 1].bytes().all(|c| c.is_ascii_digit())
}

/// Which map a file is, by the last word of its name (the resolution and the format sometimes come last; "nor_gl" and
/// "nor_dx" are one): color, normalgl, normaldx, arm, ao, rough, metal, opacity, emissive; "" if it isn't used
/// (heights, displacement, previews).
pub fn map_role(file: &str) -> &'static str {
    let stem = Path::new(file).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = stem.replace(['-', ' ', '.'], "_");
    let mut a: Vec<&str> = stem.split('_').filter(|w| !w.is_empty()).collect();
    while let Some(&last) = a.last() {
        if is_resolution(last) || ["jpg", "jpeg", "png", "webp", "exr", "tif"].contains(&last) {
            a.pop();
        } else {
            break;
        }
    }
    let Some(&last) = a.last() else { return "" };
    let joined;
    let last = if (last == "gl" || last == "dx") && a.len() > 1 {
        joined = format!("{}{}", a[a.len() - 2], last);
        joined.as_str()
    } else {
        last
    };
    match last {
        "color" | "colour" | "albedo" | "basecolor" | "diffuse" | "diff" | "col" => "color",
        "normalgl" | "norgl" | "normal" | "nor" | "nrm" | "normalmap" => "normalgl",
        "normaldx" | "nordx" => "normaldx",
        "arm" | "orm" => "arm",
        "ambientocclusion" | "occlusion" | "ao" => "ao",
        "roughness" | "rough" => "rough",
        "metalness" | "metallic" | "metal" => "metal",
        "opacity" | "alpha" | "mask" => "opacity",
        "emission" | "emissive" | "emit" => "emissive",
        _ => "",
    }
}

/// "Wood049_2K-JPG" -> "Wood049", "brick_wall_02_2k" -> "brick_wall_02".
pub fn clean_name(name: &str) -> String {
    let mut parts: Vec<String> = name.replace('-', "_").split('_').map(String::from).collect();
    while parts.len() > 1 {
        let s = parts.last().unwrap().to_lowercase();
        if is_resolution(&s) || ["jpg", "png", "jpeg", "webp"].contains(&s.as_str()) {
            parts.pop();
        } else {
            break;
        }
    }
    parts.join("_")
}

fn images_in(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| Path::new(n).extension().is_some_and(|x| IMAGE_EXTENSIONS.contains(&x.to_string_lossy().to_lowercase().as_str())))
        .collect();
    v.sort();
    v
}

/// A .zip sometimes has the maps in a subfolder: the first folder with images.
fn maps_folder(dir: &Path) -> Option<PathBuf> {
    if !images_in(dir).is_empty() {
        return Some(dir.to_path_buf());
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subs.sort();
    subs.iter().find_map(|s| maps_folder(s))
}

fn load(p: &Path) -> Option<RgbaImage> {
    image::open(p).ok().map(|i| i.to_rgba8())
}

fn fit(img: Option<RgbaImage>, w: u32, h: u32) -> Option<RgbaImage> {
    let img = img?;
    if img.dimensions() == (w, h) {
        return Some(img);
    }
    Some(image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle))
}

/// The colour with the opacity (its grey) in the alpha.
pub fn add_alpha(color: &Path, opacity: &Path, out: &Path) -> bool {
    let (Some(mut c), Some(o)) = (load(color), load(opacity)) else { return false };
    let Some(o) = fit(Some(o), c.width(), c.height()) else { return false };
    for (x, y, px) in c.enumerate_pixels_mut() {
        px.0[3] = o.get_pixel(x, y).0[1];
    }
    c.save(out).is_ok()
}

/// The DirectX normal (green down) as OpenGL's.
pub fn flip_green(input: &Path, out: &Path) -> bool {
    let Some(mut i) = load(input) else { return false };
    for px in i.pixels_mut() {
        px.0[1] = 255 - px.0[1];
    }
    i.save(out).is_ok()
}

/// A new image with occlusion in R (white if none), roughness in G (white if none) and metal in B, as big as the biggest.
pub fn pack_orm(ao: Option<&Path>, rough: Option<&Path>, metal: &Path, out: &Path) -> bool {
    let Some(m) = load(metal) else { return false };
    let r = rough.and_then(load);
    let (mut w, mut h) = m.dimensions();
    if let Some(r) = &r {
        w = w.max(r.width());
        h = h.max(r.height());
    }
    let a = ao.and_then(load);
    let (m, r, a) = (fit(Some(m), w, h).unwrap(), fit(r, w, h), fit(a, w, h));
    let mut o = RgbaImage::new(w, h);
    for (x, y, px) in o.enumerate_pixels_mut() {
        px.0 = [a.as_ref().map_or(255, |a| a.get_pixel(x, y).0[0]), r.as_ref().map_or(255, |r| r.get_pixel(x, y).0[1]), m.get_pixel(x, y).0[2], 255];
    }
    o.save(out).is_ok()
}

/// A material from a folder of maps; `work`: where the new images are made.
pub fn from_map_folder(dir: &Path, work: &Path, name: Option<&str>) -> Result<Texture, String> {
    let mut maps: HashMap<&'static str, PathBuf> = HashMap::new();
    for f in images_in(dir) {
        let role = map_role(&f);
        if !role.is_empty() {
            maps.entry(role).or_insert_with(|| dir.join(&f));
        }
    }
    if maps.is_empty() {
        return Err(format!("No recognizable maps in {}", dir.display()));
    }
    let base = name.map(String::from).or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    let mut m = Texture { name: clean_name(&base), metallic: 0.0, roughness: 1.0, ..Texture::default() };
    let folder = m.folder_name();
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    if let Some(c) = maps.get("color") {
        let mut file = c.clone();
        if let Some(o) = maps.get("opacity") {
            let out = work.join(format!("{folder}_color_alpha.png"));
            if add_alpha(c, o, &out) {
                file = out;
                m.alpha_mode = "MASK".into();
            }
        }
        m.base_color_texture = Some(map_at(&file));
    }
    if let Some(n) = maps.get("normalgl") {
        m.normal_texture = Some(map_at(n));
    } else if let Some(n) = maps.get("normaldx") {
        let out = work.join(format!("{folder}_normal_gl.png"));
        if flip_green(n, &out) {
            m.normal_texture = Some(map_at(&out));
        }
    }
    if let Some(a) = maps.get("arm") {
        m.metallic_roughness_texture = Some(map_at(a));
        m.occlusion_texture = Some(map_at(a));
        m.metallic = 1.0;
    } else if let Some(metal) = maps.get("metal") {
        let out = work.join(format!("{folder}_orm.png"));
        if pack_orm(maps.get("ao").map(|p| p.as_path()), maps.get("rough").map(|p| p.as_path()), metal, &out) {
            m.metallic_roughness_texture = Some(map_at(&out));
            if maps.contains_key("ao") {
                m.occlusion_texture = Some(map_at(&out));
            }
            m.metallic = 1.0;
            if !maps.contains_key("rough") {
                m.roughness = 0.5;
            }
        }
    } else {
        if let Some(r) = maps.get("rough") {
            m.metallic_roughness_texture = Some(map_at(r));
        } else {
            m.roughness = 0.5;
        }
        if let Some(a) = maps.get("ao") {
            m.occlusion_texture = Some(map_at(a));
        }
    }
    if let Some(e) = maps.get("emissive") {
        m.emissive_texture = Some(map_at(e));
        m.emissive = vec![1.0; 3];
    }
    Ok(m)
}

// ---------------------------------------------------------------------------------------------------- MTL

fn rgb_of(v: &[f64]) -> Vec<f64> {
    // `Texture.FromGambasColor`: sRGB bytes to linear
    v.iter().map(|c| if *c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }).collect()
}

/// The materials of an OBJ's .mtl as PBR: Kd and map_Kd to the colour, Pr / Pm (or Ns) to roughness and metal, bump to
/// the normal, Ke to the emissive, d < 1 transparent.
pub fn from_mtl(path: &Path) -> Vec<Texture> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let dir = path.parent().unwrap_or(Path::new("."));
    struct M {
        name: String,
        kd: Vec<f64>,
        ke: Vec<f64>,
        d: f64,
        pm: f64,
        pr: f64,
        ns: f64,
        map_kd: Option<PathBuf>,
        bump: Option<PathBuf>,
        rough: Option<PathBuf>,
    }
    let mut all: Vec<M> = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(key) = it.next() else { continue };
        let rest: Vec<&str> = it.collect();
        let num = |i: usize| rest.get(i).and_then(|s| s.parse::<f64>().ok());
        if key.eq_ignore_ascii_case("newmtl") {
            all.push(M { name: rest.join(" "), kd: vec![0.8; 3], ke: vec![0.0; 3], d: 1.0, pm: 0.0, pr: 0.5, ns: 0.0, map_kd: None, bump: None, rough: None });
            continue;
        }
        let Some(m) = all.last_mut() else { continue };
        let file = || rest.last().map(|f| dir.join(f.replace('\\', "/"))).filter(|p| p.exists());
        match key.to_lowercase().as_str() {
            "kd" => m.kd = (0..3).map(|i| num(i).unwrap_or(0.8)).collect(),
            "ke" => m.ke = (0..3).map(|i| num(i).unwrap_or(0.0)).collect(),
            "d" => m.d = num(0).unwrap_or(1.0),
            "tr" => m.d = 1.0 - num(0).unwrap_or(0.0),
            "pm" => m.pm = num(0).unwrap_or(0.0),
            "pr" => m.pr = num(0).unwrap_or(0.5),
            "ns" => m.ns = num(0).unwrap_or(0.0),
            "map_kd" => m.map_kd = file(),
            "map_bump" | "bump" | "norm" => m.bump = file(),
            "map_pr" => m.rough = file(),
            _ => {}
        }
    }
    all.into_iter()
        .map(|o| {
            let alpha = o.d.clamp(0.0, 1.0);
            let mut t = Texture { name: o.name, ..Texture::default() };
            t.base_color = rgb_of(&o.kd);
            t.base_color.push(alpha);
            if alpha < 1.0 {
                t.alpha_mode = "BLEND".into();
            }
            t.base_color_texture = o.map_kd.as_deref().map(map_at);
            t.normal_texture = o.bump.as_deref().map(map_at);
            t.emissive = rgb_of(&o.ke);
            t.metallic = o.pm;
            // without Pr, from Ns: Blinn-Phong's shininess as roughness
            if (o.pr - 0.5).abs() > 1e-9 {
                t.roughness = o.pr;
            } else if o.ns > 0.0 {
                t.roughness = (2.0 / (o.ns + 2.0)).sqrt().clamp(0.05, 1.0);
            }
            t.metallic_roughness_texture = o.rough.as_deref().map(map_at);
            t
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------- glTF

fn glb_parts(bytes: &[u8]) -> Option<(Value, Vec<u8>)> {
    if bytes.len() < 20 || &bytes[..4] != b"glTF" {
        return None;
    }
    let (mut json, mut bin) = (None, Vec::new());
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().ok()?) as usize;
        let kind = &bytes[at + 4..at + 8];
        let data = bytes.get(at + 8..at + 8 + len)?;
        if kind == b"JSON" {
            json = serde_json::from_slice(data).ok();
        } else if kind == b"BIN\0" {
            bin = data.to_vec();
        }
        at += 8 + len;
    }
    Some((json?, bin))
}

/// The materials of a .gltf or .glb; the images that live inside the file are written to `work`.
pub fn read_gltf(path: &Path, work: &Path) -> Option<Vec<Texture>> {
    let bytes = std::fs::read(path).ok()?;
    let (doc, bin): (Value, Vec<u8>) = match glb_parts(&bytes) {
        Some(p) => p,
        None => {
            let doc: Value = serde_json::from_slice(&bytes).ok()?;
            let bin = doc["buffers"][0]["uri"].as_str().filter(|u| !u.starts_with("data:")).and_then(|u| std::fs::read(path.parent()?.join(u)).ok()).unwrap_or_default();
            (doc, bin)
        }
    };
    std::fs::create_dir_all(work).ok()?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut cache: HashMap<usize, Option<PathBuf>> = HashMap::new();
    let mut image_of = |tex: usize| -> Option<PathBuf> {
        let src = doc["textures"][tex]["source"].as_u64()? as usize;
        cache
            .entry(src)
            .or_insert_with(|| {
                let im = &doc["images"][src];
                if let Some(uri) = im["uri"].as_str() {
                    let p = dir.join(uri.replace("%20", " "));
                    return p.exists().then_some(p);
                }
                let bv = &doc["bufferViews"][im["bufferView"].as_u64()? as usize];
                let (off, len) = (bv["byteOffset"].as_u64().unwrap_or(0) as usize, bv["byteLength"].as_u64()? as usize);
                let data = bin.get(off..off + len)?;
                let ext = if im["mimeType"].as_str() == Some("image/jpeg") { "jpg" } else { "png" };
                let out = work.join(format!("image{src}.{ext}"));
                std::fs::write(&out, data).ok()?;
                Some(out)
            })
            .clone()
    };
    let mut out = Vec::new();
    for (i, mat) in doc["materials"].as_array()?.iter().enumerate() {
        let mut t = Texture { name: mat["name"].as_str().map(String::from).unwrap_or_else(|| format!("Material {}", i + 1)), ..Texture::default() };
        let pbr = &mat["pbrMetallicRoughness"];
        if let Some(c) = pbr["baseColorFactor"].as_array() {
            t.base_color = c.iter().map(|x| x.as_f64().unwrap_or(1.0)).collect();
        }
        t.metallic = pbr["metallicFactor"].as_f64().unwrap_or(1.0);
        t.roughness = pbr["roughnessFactor"].as_f64().unwrap_or(1.0);
        let mut tex = |v: &Value| v["index"].as_u64().and_then(|k| image_of(k as usize)).map(|p| map_at(&p));
        t.base_color_texture = tex(&pbr["baseColorTexture"]);
        t.metallic_roughness_texture = tex(&pbr["metallicRoughnessTexture"]);
        t.normal_texture = tex(&mat["normalTexture"]).map(|mut m| {
            m.scale = mat["normalTexture"]["scale"].as_f64().unwrap_or(1.0);
            m
        });
        t.occlusion_texture = tex(&mat["occlusionTexture"]).map(|mut m| {
            m.scale = mat["occlusionTexture"]["strength"].as_f64().unwrap_or(1.0);
            m
        });
        t.emissive_texture = tex(&mat["emissiveTexture"]);
        if let Some(e) = mat["emissiveFactor"].as_array() {
            t.emissive = e.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
        }
        if let Some(m) = mat["alphaMode"].as_str() {
            t.alpha_mode = m.into();
        }
        t.alpha_cutoff = mat["alphaCutoff"].as_f64().unwrap_or(0.5);
        t.double_sided = mat["doubleSided"].as_bool().unwrap_or(false);
        out.push(t);
    }
    Some(out)
}

// ---------------------------------------------------------------------------------------------------- import

/// A name that has no folder yet in the library: "Wood", "Wood 2", ...
fn unique_name(name: &str, library: &Path) -> String {
    let mut s = name.to_string();
    let mut i = 1;
    loop {
        let t = Texture { name: s.clone(), ..Texture::default() };
        if !library.join(t.folder_name()).exists() {
            return s;
        }
        i += 1;
        s = format!("{name} {i}");
    }
}

/// Imports `path` (a folder, a .zip, a .gltf/.glb, a .mtl, or an image: the folder of maps that has it) into `library`.
/// The materials, saved, or why not.
pub fn import(path: &Path, library: &Path) -> Result<Vec<Texture>, String> {
    let work = std::env::temp_dir().join(format!("sumi-e-import-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut list: Vec<Texture> = Vec::new();
    if path.is_dir() {
        list.push(from_map_folder(path, &work, None)?);
    } else if ext == "zip" {
        let target = work.join("zip");
        let ok = std::process::Command::new("unzip").args(["-o", "-q"]).arg(path).arg("-d").arg(&target).status().is_ok_and(|s| s.success());
        if !ok {
            return Err(format!("Could not read {}", path.display()));
        }
        let dir = maps_folder(&target).ok_or("No images found")?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        list.push(from_map_folder(&dir, &work, name.as_deref())?);
    } else if ext == "gltf" || ext == "glb" {
        list = read_gltf(path, &work).ok_or_else(|| format!("Could not read {}", path.display()))?;
    } else if ext == "mtl" {
        list = from_mtl(path);
    } else if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        list.push(from_map_folder(path.parent().unwrap_or(Path::new(".")), &work, None)?);
    } else {
        return Err(format!("Not a texture file: {}", path.display()));
    }
    if list.is_empty() {
        return Err(format!("No texture found in {}", path.display()));
    }
    let mut saved = Vec::new();
    let mut last_error = String::new();
    for mut m in list {
        m.name = unique_name(&m.name, library);
        match m.save_to_library(library) {
            Ok(_) => saved.push(m),
            Err(e) => last_error = e,
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    if saved.is_empty() {
        return Err(last_error);
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(p: &Path, px: [u8; 4], w: u32, h: u32) {
        RgbaImage::from_pixel(w, h, image::Rgba(px)).save(p).unwrap();
    }

    #[test]
    fn files_are_recognised_by_their_last_word() {
        assert_eq!(map_role("Wood049_2K-JPG_Color.jpg"), "color");
        assert_eq!(map_role("Wood049_2K_NormalGL.png"), "normalgl");
        assert_eq!(map_role("brick_wall_02_nor_dx_2k.png"), "normaldx");
        assert_eq!(map_role("Metal012_Color.png"), "color");
        assert_eq!(map_role("x_Displacement.png"), "");
        assert_eq!(map_role("x_arm_4k.jpg"), "arm");
        assert_eq!(clean_name("Wood049_2K-JPG"), "Wood049");
        assert_eq!(clean_name("brick_wall_02_2k"), "brick_wall_02");
    }

    #[test]
    fn a_folder_of_maps_becomes_a_saved_material() {
        let base = std::env::temp_dir().join(format!("se-import-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("Tile007_2K-PNG");
        std::fs::create_dir_all(&src).unwrap();
        png(&src.join("Tile007_2K-PNG_Color.png"), [200, 100, 50, 255], 4, 4);
        png(&src.join("Tile007_2K-PNG_NormalDX.png"), [128, 40, 255, 255], 4, 4);
        png(&src.join("Tile007_2K-PNG_Roughness.png"), [0, 90, 0, 255], 4, 4);
        png(&src.join("Tile007_2K-PNG_Metalness.png"), [0, 0, 255, 255], 2, 2);
        png(&src.join("Tile007_2K-PNG_Displacement.png"), [9, 9, 9, 255], 4, 4);
        let lib = base.join("library");
        let saved = import(&src, &lib).unwrap();
        assert_eq!(saved.len(), 1);
        let m = &saved[0];
        assert_eq!(m.name, "Tile007");
        assert_eq!((m.metallic, m.roughness), (1.0, 1.0));
        // the library has the folder with the maps copied, and the made ones (a flipped normal, the packed ORM)
        let dir = lib.join(m.folder_name());
        let files: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(files.iter().any(|f| f.ends_with("_normal_gl.png")) && files.iter().any(|f| f.ends_with("_orm.png")), "{files:?}");
        let normal = image::open(dir.join(files.iter().find(|f| f.ends_with("_normal_gl.png")).unwrap())).unwrap().to_rgba8();
        assert_eq!(normal.get_pixel(0, 0).0, [128, 215, 255, 255]);
        let orm = image::open(dir.join(files.iter().find(|f| f.ends_with("_orm.png")).unwrap())).unwrap().to_rgba8();
        assert_eq!(orm.dimensions(), (4, 4));
        assert_eq!(orm.get_pixel(1, 1).0, [255, 90, 255, 255]);
        // importing it again makes "Tile007 2"
        assert_eq!(import(&src, &lib).unwrap()[0].name, "Tile007 2");
        assert!(import(&base.join("nothing.txt"), &lib).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_mtl_becomes_pbr() {
        let base = std::env::temp_dir().join(format!("se-mtl-test-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("a.mtl"), "newmtl Glass\nKd 1 1 1\nd 0.5\nNs 98\n").unwrap();
        let v = from_mtl(&base.join("a.mtl"));
        assert_eq!(v[0].alpha_mode, "BLEND");
        assert_eq!(v[0].base_color[3], 0.5);
        assert!((v[0].roughness - 0.1414).abs() < 1e-3, "{}", v[0].roughness);
        let _ = std::fs::remove_dir_all(&base);
    }
}
