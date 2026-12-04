//! Textures, Gambas sumi-e's `Texture` and `TextureMap`: how a surface looks, a glTF 2.0 PBR material (its core and
//! its KHR extensions) with the maps by file name and sumi-e's placement in `extras.sumi` (tile size, rotation,
//! offset; maps are projected from the three axes). Read and written as `ImportJson` / `ExportJson` do, so a design
//! saved here keeps Gambas' form; edited by the keys of `SCHEMA` (`GetValue` / `SetValue`), as the Textures tab
//! (`fTextures`) does.
//!
//! The design's table is `Project::textures` (in order; names are unique); entities name theirs in `texture` and
//! their faces in `face_textures`. The libraries are folders (`Config.TextureFolders`), one per texture with its
//! `texture.json` (or the old `material.json`) and its maps.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use sumi_cad::history::{Change, History};
use sumi_file::pack::{self, Places};

use crate::Design;

pub const TEXTURE_FILE: &str = "texture.json";
pub const OLD_TEXTURE_FILE: &str = "material.json";

/// One property: section, key, kind, default, help (`Texture.Schema`). Kinds: `color4`, `color3`, `unit` (0 to
/// 1), `float`, `meters`, `degrees`, `radians`, `meters2`, `bool`, `flag` (an extension that is there or not),
/// `texture` (a map), `enum:A|B|C`.
pub const SCHEMA: &[(&str, &str, &str, &str, &str)] = &[
    ("Base", "baseColorFactor", "color4", "1,1,1,1", "Base color and opacity (multiplies the base color map)"),
    ("Base", "baseColorTexture", "texture", "", "Base color map (sRGB)"),
    ("Base", "metallicFactor", "unit", "0", "0 = dielectric (plastic, wood, stone), 1 = metal"),
    ("Base", "roughnessFactor", "unit", "0.5", "0 = mirror, 1 = matte"),
    ("Base", "metallicRoughnessTexture", "texture", "", "Roughness in green, metalness in blue (multiply the factors)"),
    ("Base", "normalTexture", "texture", "", "Normal map, OpenGL convention (green up); its scale is the bump strength"),
    ("Base", "occlusionTexture", "texture", "", "Ambient occlusion in red; its scale is the strength"),
    ("Base", "emissiveFactor", "color3", "0,0,0", "Light the surface gives off (multiplies the emissive map)"),
    ("Base", "emissiveTexture", "texture", "", "Emissive map (sRGB)"),
    ("Base", "alphaMode", "enum:OPAQUE|MASK|BLEND", "OPAQUE", "OPAQUE ignores alpha, MASK cuts at the cutoff, BLEND is see-through"),
    ("Base", "alphaCutoff", "unit", "0.5", "MASK: alpha below this is cut away"),
    ("Base", "doubleSided", "bool", "0", "Both sides are drawn and lit"),
    ("Placement", "tileSize", "meters", "1", "Meters covered by one repeat of the maps (projected from the three axes)"),
    ("Placement", "tileRotation", "degrees", "0", "Rotation of the maps"),
    ("Placement", "tileOffset", "meters2", "0,0", "Shift of the maps, in meters"),
    ("Effect", "effect", "enum:NONE|WATER|FIRE", "NONE", "In a scene: WATER moves like a pool's surface, FIRE burns over what has it and lights around"),
    ("Effect", "flameHeight", "meters", "0", "Height of the flames of a FIRE; 0 = three times the radius of what burns"),
    ("Emissive strength", "KHR_materials_emissive_strength.emissiveStrength", "float", "1", "Multiplies the emissive color, for lights brighter than 1"),
    ("IOR", "KHR_materials_ior.ior", "float", "1.5", "Index of refraction: 1.33 water, 1.5 glass and plastic, 2.4 diamond"),
    ("Specular", "KHR_materials_specular.specularFactor", "unit", "1", "Strength of the reflection of dielectrics"),
    ("Specular", "KHR_materials_specular.specularTexture", "texture", "", "Specular strength in alpha"),
    ("Specular", "KHR_materials_specular.specularColorFactor", "color3", "1,1,1", "Color of the reflection of dielectrics"),
    ("Specular", "KHR_materials_specular.specularColorTexture", "texture", "", "Specular color map (sRGB)"),
    ("Clearcoat", "KHR_materials_clearcoat.clearcoatFactor", "unit", "0", "A clear varnish layer on top: lacquer, car paint"),
    ("Clearcoat", "KHR_materials_clearcoat.clearcoatTexture", "texture", "", "Clearcoat strength in red"),
    ("Clearcoat", "KHR_materials_clearcoat.clearcoatRoughnessFactor", "unit", "0", "Roughness of the varnish"),
    ("Clearcoat", "KHR_materials_clearcoat.clearcoatRoughnessTexture", "texture", "", "Varnish roughness in green"),
    ("Clearcoat", "KHR_materials_clearcoat.clearcoatNormalTexture", "texture", "", "Normal map of the varnish"),
    ("Sheen", "KHR_materials_sheen.sheenColorFactor", "color3", "0,0,0", "Soft shine of fabrics and velvet"),
    ("Sheen", "KHR_materials_sheen.sheenColorTexture", "texture", "", "Sheen color map (sRGB)"),
    ("Sheen", "KHR_materials_sheen.sheenRoughnessFactor", "unit", "0", "Roughness of the sheen"),
    ("Sheen", "KHR_materials_sheen.sheenRoughnessTexture", "texture", "", "Sheen roughness in alpha"),
    ("Transmission", "KHR_materials_transmission.transmissionFactor", "unit", "0", "Light that goes through: glass, water, thin plastic"),
    ("Transmission", "KHR_materials_transmission.transmissionTexture", "texture", "", "Transmission in red"),
    ("Volume", "KHR_materials_volume.thicknessFactor", "meters", "0", "Thickness of the volume behind the surface (refraction)"),
    ("Volume", "KHR_materials_volume.thicknessTexture", "texture", "", "Thickness in green"),
    ("Volume", "KHR_materials_volume.attenuationDistance", "meters", "0", "Distance light travels before taking the attenuation color (0 = never)"),
    ("Volume", "KHR_materials_volume.attenuationColor", "color3", "1,1,1", "Color light takes inside the volume"),
    ("Iridescence", "KHR_materials_iridescence.iridescenceFactor", "unit", "0", "Rainbow film: soap bubbles, oil, some insects"),
    ("Iridescence", "KHR_materials_iridescence.iridescenceTexture", "texture", "", "Iridescence in red"),
    ("Iridescence", "KHR_materials_iridescence.iridescenceIor", "float", "1.3", "Index of refraction of the film"),
    ("Iridescence", "KHR_materials_iridescence.iridescenceThicknessMinimum", "float", "100", "Thinnest film, nanometers"),
    ("Iridescence", "KHR_materials_iridescence.iridescenceThicknessMaximum", "float", "400", "Thickest film, nanometers"),
    ("Iridescence", "KHR_materials_iridescence.iridescenceThicknessTexture", "texture", "", "Film thickness in green"),
    ("Anisotropy", "KHR_materials_anisotropy.anisotropyStrength", "unit", "0", "Stretched highlights: brushed metal"),
    ("Anisotropy", "KHR_materials_anisotropy.anisotropyRotation", "radians", "0", "Direction of the stretch"),
    ("Anisotropy", "KHR_materials_anisotropy.anisotropyTexture", "texture", "", "Direction in red-green, strength in blue"),
    ("Dispersion", "KHR_materials_dispersion.dispersion", "float", "0", "Splitting of light into colors by a transparent volume (20/Abbe number)"),
    ("Unlit", "KHR_materials_unlit", "flag", "0", "No lighting: the base color as it is"),
];

/// A map (`TextureMap`): its image by file name (relative to the texture's folder, or absolute), as a glTF
/// textureInfo with `file` for `index`, and its `KHR_texture_transform`.
#[derive(Debug, Clone, PartialEq)]
pub struct TexMap {
    pub file: String,
    pub tex_coord: i64,
    /// `normalTexture.scale`, `occlusionTexture.strength`.
    pub scale: f64,
    pub offset: [f64; 2],
    pub rotation: f64,
    pub tiling: [f64; 2],
    /// Where its image was found (`Resolve`); not saved.
    pub path: Option<PathBuf>,
}

impl Default for TexMap {
    fn default() -> Self {
        TexMap { file: String::new(), tex_coord: 0, scale: 1.0, offset: [0.0; 2], rotation: 0.0, tiling: [1.0; 2], path: None }
    }
}

fn f(v: &Value, d: f64) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(d),
        Value::Bool(b) => *b as u8 as f64,
        Value::String(s) => s.trim().parse().unwrap_or(d),
        _ => d,
    }
}

/// `JsonFile.ToFloats`: the numbers of an array (none if it isn't one).
fn floats(v: &Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().map(|x| f(x, 0.0)).collect()).unwrap_or_default()
}

/// A Float as Gambas keeps it (written by `gambas_json` as Gambas writes it).
fn num(x: f64) -> Value {
    json!(x)
}

fn nums(a: &[f64]) -> Value {
    Value::Array(a.iter().map(|&x| num(x)).collect())
}

impl TexMap {
    pub fn import_json(c: &Value) -> TexMap {
        let mut t = TexMap { file: c.get("file").and_then(Value::as_str).unwrap_or("").to_string(), ..Default::default() };
        if let Some(v) = c.get("texCoord") {
            t.tex_coord = f(v, 0.0) as i64;
        }
        if let Some(v) = c.get("scale") {
            t.scale = f(v, 1.0);
        }
        if let Some(v) = c.get("strength") {
            t.scale = f(v, 1.0);
        }
        if let Some(x) = c.get("extensions").and_then(|e| e.get("KHR_texture_transform")).filter(|x| x.is_object()) {
            let o = floats(&x["offset"]);
            if o.len() >= 2 {
                t.offset = [o[0], o[1]];
            }
            if let Some(r) = x.get("rotation") {
                t.rotation = f(r, 0.0);
            }
            let s = floats(&x["scale"]);
            if s.len() >= 2 {
                t.tiling = [s[0], s[1]];
            }
        }
        t
    }

    pub fn export_json(&self) -> Value {
        let mut j = Map::new();
        j.insert("file".into(), json!(self.file));
        if self.tex_coord != 0 {
            j.insert("texCoord".into(), json!(self.tex_coord));
        }
        if self.scale != 1.0 {
            j.insert("scale".into(), num(self.scale));
        }
        if self.offset != [0.0; 2] || self.rotation != 0.0 || self.tiling != [1.0; 2] {
            j.insert(
                "extensions".into(),
                json!({"KHR_texture_transform": {"offset": nums(&self.offset), "rotation": num(self.rotation), "scale": nums(&self.tiling)}}),
            );
        }
        Value::Object(j)
    }
}

/// A property of an extension: a map (its key ends in "Texture" and it is an object) or a value as it came.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtValue {
    Map(TexMap),
    Plain(Value),
}

/// A property's value, by its kind (`GetValue` / `SetValue`).
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Num(f64),
    /// Colours (3 or 4, linear) and pairs.
    Nums(Vec<f64>),
    Bool(bool),
    Text(String),
    Map(Option<TexMap>),
    /// An extension's value that is none of those.
    Other(Value),
}

impl Val {
    pub fn num(&self) -> f64 {
        match self {
            Val::Num(x) => *x,
            Val::Bool(b) => *b as u8 as f64,
            Val::Other(v) => f(v, 0.0),
            _ => 0.0,
        }
    }

    pub fn nums(&self) -> Vec<f64> {
        match self {
            Val::Nums(a) => a.clone(),
            Val::Other(v) => floats(v),
            _ => Vec::new(),
        }
    }

    pub fn flag(&self) -> bool {
        match self {
            Val::Bool(b) => *b,
            Val::Num(x) => *x != 0.0,
            Val::Other(Value::Bool(b)) => *b,
            _ => false,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Val::Text(s) => s.clone(),
            Val::Other(Value::String(s)) => s.clone(),
            _ => String::new(),
        }
    }

    pub fn map(&self) -> Option<&TexMap> {
        match self {
            Val::Map(m) => m.as_ref(),
            _ => None,
        }
    }

    fn to_json(&self) -> Value {
        match self {
            Val::Num(x) => num(*x),
            Val::Nums(a) => nums(a),
            Val::Bool(b) => json!(b),
            Val::Text(s) => json!(s),
            Val::Map(Some(m)) => m.export_json(),
            Val::Map(None) => Value::Null,
            Val::Other(v) => v.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    pub name: String,
    /// Its folder in a library (none: made in the design).
    pub folder: Option<PathBuf>,
    /// Linear RGBA.
    pub base_color: Vec<f64>,
    pub base_color_texture: Option<TexMap>,
    pub metallic: f64,
    pub roughness: f64,
    pub metallic_roughness_texture: Option<TexMap>,
    pub normal_texture: Option<TexMap>,
    pub occlusion_texture: Option<TexMap>,
    /// Linear RGB.
    pub emissive: Vec<f64>,
    pub emissive_texture: Option<TexMap>,
    pub alpha_mode: String,
    pub alpha_cutoff: f64,
    pub double_sided: bool,
    /// Extension -> its properties, in order.
    pub extensions: Vec<(String, Vec<(String, ExtValue)>)>,
    pub tile_size: f64,
    /// Degrees.
    pub tile_rotation: f64,
    /// Meters.
    pub tile_offset: [f64; 2],
    pub effect: String,
    pub flame_height: f64,
}

impl Default for Texture {
    fn default() -> Self {
        Texture {
            name: "Texture".into(),
            folder: None,
            base_color: vec![1.0; 4],
            base_color_texture: None,
            metallic: 0.0,
            roughness: 0.5,
            metallic_roughness_texture: None,
            normal_texture: None,
            occlusion_texture: None,
            emissive: vec![0.0; 3],
            emissive_texture: None,
            alpha_mode: "OPAQUE".into(),
            alpha_cutoff: 0.5,
            double_sided: false,
            extensions: Vec::new(),
            tile_size: 1.0,
            tile_rotation: 0.0,
            tile_offset: [0.0; 2],
            effect: "NONE".into(),
            flame_height: 0.0,
        }
    }
}

/// `Floats`: n numbers (any count if 0) from an array, else none.
fn floats_n(v: &Value, n: usize) -> Option<Vec<f64>> {
    let a = v.as_array()?;
    let out: Option<Vec<f64>> = a
        .iter()
        .map(|x| match x {
            Value::Number(k) => k.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            Value::Bool(b) => Some(*b as u8 as f64),
            _ => None,
        })
        .collect();
    out.filter(|o| n == 0 || o.len() == n)
}

fn split_key(key: &str) -> (&str, &str) {
    key.split_once('.').unwrap_or((key, ""))
}

/// A kind's value from the schema's default text (`DefaultOf`).
pub fn default_of(key: &str) -> Val {
    let Some(&(_, _, kind, d, _)) = SCHEMA.iter().find(|s| s.1 == key) else { return Val::Other(Value::Null) };
    match kind {
        "color4" | "color3" | "meters2" => Val::Nums(d.split(',').map(|x| x.parse().unwrap_or(0.0)).collect()),
        "texture" => Val::Map(None),
        "bool" | "flag" => Val::Bool(d == "1"),
        k if k.starts_with("enum:") => Val::Text(d.into()),
        _ => Val::Num(d.parse().unwrap_or(0.0)),
    }
}

/// An extension's value as its kind reads it (the file keeps them as glTF has them).
fn ext_val(key: &str, v: &ExtValue) -> Val {
    let kind = SCHEMA.iter().find(|s| s.1 == key).map(|s| s.2).unwrap_or("");
    match v {
        ExtValue::Map(m) => Val::Map(Some(m.clone())),
        ExtValue::Plain(p) => match kind {
            "color4" | "color3" | "meters2" => floats_n(p, 0).map(Val::Nums).unwrap_or(Val::Other(p.clone())),
            "bool" => Val::Bool(Val::Other(p.clone()).flag()),
            "texture" => Val::Map(None),
            k if k.starts_with("enum:") => Val::Text(Val::Other(p.clone()).text()),
            "" => Val::Other(p.clone()),
            _ => Val::Num(f(p, 0.0)),
        },
    }
}

/// `ToLinear` / `ToSRGB`: a channel from 0 to 1.
pub fn to_linear(x: f64) -> f64 {
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}

pub fn to_srgb(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
}

/// `ToGambasColor`: a linear colour as sRGB bytes (grey if it has fewer than 3).
pub fn to_rgb8(c: &[f64]) -> [u8; 3] {
    if c.len() < 3 {
        return [128; 3];
    }
    let b = |x: f64| (to_srgb(x) * 255.0 + 0.5) as u8;
    [b(c[0]), b(c[1]), b(c[2])]
}

/// `FromGambasColor`: sRGB bytes as linear RGB.
pub fn from_rgb8(c: [u8; 3]) -> Vec<f64> {
    c.iter().map(|&x| to_linear(x as f64 / 255.0)).collect()
}

impl Texture {
    /// `ImportJson`: a glTF material (what it lacks takes glTF's defaults: metallic and roughness 1).
    pub fn import_json(c: &Value) -> Texture {
        let mut t = Texture::default();
        if let Some(n) = c.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) {
            t.name = n.to_string();
        }
        t.metallic = 1.0;
        t.roughness = 1.0;
        let map = |v: Option<&Value>| v.filter(|x| x.is_object()).map(TexMap::import_json);
        if let Some(p) = c.get("pbrMetallicRoughness").filter(|p| p.is_object()) {
            if let Some(v) = p.get("baseColorFactor") {
                t.set("baseColorFactor", Val::Other(v.clone()));
            }
            t.base_color_texture = map(p.get("baseColorTexture"));
            if let Some(v) = p.get("metallicFactor") {
                t.metallic = f(v, 0.0);
            }
            if let Some(v) = p.get("roughnessFactor") {
                t.roughness = f(v, 0.0);
            }
            t.metallic_roughness_texture = map(p.get("metallicRoughnessTexture"));
        }
        t.normal_texture = map(c.get("normalTexture"));
        t.occlusion_texture = map(c.get("occlusionTexture"));
        t.emissive_texture = map(c.get("emissiveTexture"));
        if let Some(v) = c.get("emissiveFactor") {
            t.set("emissiveFactor", Val::Other(v.clone()));
        }
        if let Some(m) = c.get("alphaMode").and_then(Value::as_str).filter(|m| !m.is_empty()) {
            t.alpha_mode = m.to_uppercase();
        }
        if let Some(v) = c.get("alphaCutoff") {
            t.alpha_cutoff = f(v, 0.5);
        }
        if let Some(v) = c.get("doubleSided") {
            t.double_sided = Val::Other(v.clone()).flag();
        }
        if let Some(exts) = c.get("extensions").and_then(Value::as_object) {
            for (name, e) in exts {
                let props = e
                    .as_object()
                    .map(|o| {
                        o.iter()
                            .map(|(k, v)| {
                                let x = if k.ends_with("Texture") && v.is_object() { ExtValue::Map(TexMap::import_json(v)) } else { ExtValue::Plain(v.clone()) };
                                (k.clone(), x)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                t.extensions.push((name.clone(), props));
            }
        }
        if let Some(s) = c.get("extras").and_then(|x| x.get("sumi")).filter(|s| s.is_object()) {
            for k in ["tileSize", "tileRotation", "effect", "flameHeight", "tileOffset"] {
                if let Some(v) = s.get(k) {
                    if k == "tileRotation" {
                        t.tile_rotation = f(v, 0.0);
                    } else {
                        t.set(k, Val::Other(v.clone()));
                    }
                }
            }
        }
        t
    }

    /// `ExportJson`: as a glTF material, maps by file, sumi-e's own in `extras`.
    pub fn export_json(&self) -> Value {
        let mut j = Map::new();
        j.insert("name".into(), json!(self.name));
        let mut pbr = Map::new();
        pbr.insert("baseColorFactor".into(), nums(&self.base_color));
        if let Some(m) = &self.base_color_texture {
            pbr.insert("baseColorTexture".into(), m.export_json());
        }
        pbr.insert("metallicFactor".into(), num(self.metallic));
        pbr.insert("roughnessFactor".into(), num(self.roughness));
        if let Some(m) = &self.metallic_roughness_texture {
            pbr.insert("metallicRoughnessTexture".into(), m.export_json());
        }
        j.insert("pbrMetallicRoughness".into(), Value::Object(pbr));
        for (k, m) in [("normalTexture", &self.normal_texture), ("occlusionTexture", &self.occlusion_texture), ("emissiveTexture", &self.emissive_texture)] {
            if let Some(m) = m {
                j.insert(k.into(), m.export_json());
            }
        }
        j.insert("emissiveFactor".into(), nums(&self.emissive));
        j.insert("alphaMode".into(), json!(self.alpha_mode));
        if self.alpha_mode == "MASK" {
            j.insert("alphaCutoff".into(), num(self.alpha_cutoff));
        }
        if self.double_sided {
            j.insert("doubleSided".into(), json!(true));
        }
        if !self.extensions.is_empty() {
            let mut exts = Map::new();
            for (name, props) in &self.extensions {
                let mut o = Map::new();
                for (k, v) in props {
                    o.insert(
                        k.clone(),
                        match v {
                            ExtValue::Map(m) => m.export_json(),
                            ExtValue::Plain(p) => p.clone(),
                        },
                    );
                }
                exts.insert(name.clone(), Value::Object(o));
            }
            j.insert("extensions".into(), Value::Object(exts));
        }
        let mut s = Map::new();
        s.insert("tileSize".into(), num(self.tile_size));
        s.insert("tileRotation".into(), num(self.tile_rotation));
        s.insert("tileOffset".into(), nums(&self.tile_offset));
        if self.effect != "NONE" {
            s.insert("effect".into(), json!(self.effect));
            s.insert("flameHeight".into(), num(self.flame_height));
        }
        j.insert("extras".into(), json!({"sumi": Value::Object(s)}));
        Value::Object(j)
    }

    /// `GetValue`: a property by its key; its default if it isn't there.
    pub fn get(&self, key: &str) -> Val {
        let m = |x: &Option<TexMap>| Val::Map(x.clone());
        match key {
            "baseColorFactor" => Val::Nums(self.base_color.clone()),
            "baseColorTexture" => m(&self.base_color_texture),
            "metallicFactor" => Val::Num(self.metallic),
            "roughnessFactor" => Val::Num(self.roughness),
            "metallicRoughnessTexture" => m(&self.metallic_roughness_texture),
            "normalTexture" => m(&self.normal_texture),
            "occlusionTexture" => m(&self.occlusion_texture),
            "emissiveFactor" => Val::Nums(self.emissive.clone()),
            "emissiveTexture" => m(&self.emissive_texture),
            "alphaMode" => Val::Text(self.alpha_mode.clone()),
            "alphaCutoff" => Val::Num(self.alpha_cutoff),
            "doubleSided" => Val::Bool(self.double_sided),
            "tileSize" => Val::Num(self.tile_size),
            "tileRotation" => Val::Num(self.tile_rotation),
            "effect" => Val::Text(self.effect.clone()),
            "flameHeight" => Val::Num(self.flame_height),
            "tileOffset" => Val::Nums(self.tile_offset.to_vec()),
            _ => {
                let (ext, prop) = split_key(key);
                let found = self.extensions.iter().find(|e| e.0 == ext);
                if prop.is_empty() {
                    return Val::Bool(found.is_some());
                }
                match found.and_then(|e| e.1.iter().find(|p| p.0 == prop)) {
                    Some((_, v)) => ext_val(key, v),
                    None => default_of(key),
                }
            }
        }
    }

    /// `SetValue`: one of an extension adds it; a flag set false takes it away.
    pub fn set(&mut self, key: &str, v: Val) {
        let fl = |v: &Val, n: usize, d: Vec<f64>| match v {
            Val::Nums(a) if n == 0 || a.len() == n => a.clone(),
            Val::Other(x) => floats_n(x, n).unwrap_or(d),
            _ => d,
        };
        match key {
            "baseColorFactor" => self.base_color = fl(&v, 4, vec![1.0; 4]),
            "baseColorTexture" => self.base_color_texture = v.map().cloned(),
            "metallicFactor" => self.metallic = v.num(),
            "roughnessFactor" => self.roughness = v.num(),
            "metallicRoughnessTexture" => self.metallic_roughness_texture = v.map().cloned(),
            "normalTexture" => self.normal_texture = v.map().cloned(),
            "occlusionTexture" => self.occlusion_texture = v.map().cloned(),
            "emissiveFactor" => self.emissive = fl(&v, 3, vec![0.0; 3]),
            "emissiveTexture" => self.emissive_texture = v.map().cloned(),
            "alphaMode" => self.alpha_mode = v.text().to_uppercase(),
            "alphaCutoff" => self.alpha_cutoff = v.num(),
            "doubleSided" => self.double_sided = v.flag(),
            "tileSize" => {
                if v.num() > 0.0 {
                    self.tile_size = v.num();
                }
            }
            "tileRotation" => self.tile_rotation = v.num(),
            "effect" => {
                let e = v.text().to_uppercase();
                self.effect = if e == "WATER" || e == "FIRE" { e } else { "NONE".into() };
            }
            "flameHeight" => self.flame_height = v.num().max(0.0),
            "tileOffset" => {
                let a = fl(&v, 2, vec![0.0; 2]);
                self.tile_offset = [a[0], a[1]];
            }
            _ => {
                let (ext, prop) = split_key(key);
                let at = self.extensions.iter().position(|e| e.0 == ext);
                if prop.is_empty() {
                    match (v.flag(), at) {
                        (true, None) => self.extensions.push((ext.to_string(), Vec::new())),
                        (false, Some(i)) => {
                            self.extensions.remove(i);
                        }
                        _ => {}
                    }
                    return;
                }
                let i = at.unwrap_or_else(|| {
                    self.extensions.push((ext.to_string(), Vec::new()));
                    self.extensions.len() - 1
                });
                let props = &mut self.extensions[i].1;
                let new = match &v {
                    Val::Map(None) | Val::Other(Value::Null) => None,
                    Val::Map(Some(m)) => Some(ExtValue::Map(m.clone())),
                    other => Some(ExtValue::Plain(other.to_json())),
                };
                match (props.iter().position(|p| p.0 == prop), new) {
                    (Some(k), Some(n)) => props[k].1 = n,
                    (None, Some(n)) => props.push((prop.to_string(), n)),
                    (Some(k), None) => {
                        props.remove(k);
                    }
                    (None, None) => {}
                }
            }
        }
    }

    /// Every map, with its key (`Textures()`).
    pub fn maps(&self) -> Vec<(String, &TexMap)> {
        let mut out: Vec<(String, &TexMap)> = Vec::new();
        for (k, m) in [
            ("baseColorTexture", &self.base_color_texture),
            ("metallicRoughnessTexture", &self.metallic_roughness_texture),
            ("normalTexture", &self.normal_texture),
            ("occlusionTexture", &self.occlusion_texture),
            ("emissiveTexture", &self.emissive_texture),
        ] {
            if let Some(m) = m {
                out.push((k.to_string(), m));
            }
        }
        for (e, props) in &self.extensions {
            for (k, v) in props {
                if let ExtValue::Map(m) = v {
                    out.push((format!("{e}.{k}"), m));
                }
            }
        }
        out
    }

    fn maps_mut(&mut self) -> Vec<&mut TexMap> {
        let mut out: Vec<&mut TexMap> = Vec::new();
        for m in [
            &mut self.base_color_texture,
            &mut self.metallic_roughness_texture,
            &mut self.normal_texture,
            &mut self.occlusion_texture,
            &mut self.emissive_texture,
        ]
        .into_iter()
        .flatten()
        {
            out.push(m);
        }
        for (_, props) in &mut self.extensions {
            for (_, v) in props {
                if let ExtValue::Map(m) = v {
                    out.push(m);
                }
            }
        }
        out
    }

    /// `FolderName`: its library folder's name, or its name without odd characters.
    pub fn folder_name(&self) -> String {
        match &self.folder {
            Some(f) => f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            None => pack::folder_name(&self.name),
        }
    }

    /// `Resolve`: finds the maps' files (in its folder; next to the project, in `textures/` and `materials/` of
    /// its folder name; in each library's folder of that name). Returns the ones not found.
    pub fn resolve(&mut self, project_dir: Option<&Path>, places: &Places) -> Vec<String> {
        let sub = self.folder_name();
        let mut at: Vec<PathBuf> = self.folder.iter().cloned().collect();
        if let Some(d) = project_dir {
            at.push(d.to_path_buf());
            at.push(d.join("textures").join(&sub));
            at.push(d.join("materials").join(&sub));
        }
        at.extend(places.textures.iter().map(|l| l.join(&sub)));
        let name = self.name.clone();
        let mut missing = Vec::new();
        for m in self.maps_mut() {
            m.path = None;
            if m.file.is_empty() {
                continue;
            }
            let p = Path::new(&m.file);
            m.path = if m.file.starts_with('/') {
                if p.is_file() {
                    Some(p.to_path_buf())
                } else {
                    p.file_name().and_then(|n| at.iter().map(|d| d.join(n)).find(|q| q.is_file()))
                }
            } else {
                at.iter().map(|d| d.join(&m.file)).find(|q| q.is_file())
            };
            let s = format!("{name}: {}", m.file);
            if m.path.is_none() && !missing.contains(&s) {
                missing.push(s);
            }
        }
        missing
    }

    /// Its maps named but not found (after `resolve`).
    pub fn missing_maps(&self) -> Vec<String> {
        self.maps().into_iter().filter(|(_, m)| m.path.is_none()).map(|(_, m)| m.file.clone()).collect()
    }

    /// `Copy`: the same, with the maps already found.
    pub fn copy(&self) -> Texture {
        let mut t = Texture::import_json(&self.export_json());
        t.folder = self.folder.clone();
        let paths: Vec<(String, Option<PathBuf>)> = self.maps().into_iter().map(|(k, m)| (k, m.path.clone())).collect();
        let keys: Vec<String> = t.maps().into_iter().map(|(k, _)| k).collect();
        for (m, k) in t.maps_mut().into_iter().zip(keys) {
            if let Some((_, p)) = paths.iter().find(|(pk, _)| *pk == k) {
                m.path = p.clone();
            }
        }
        t
    }

    /// The colour it shows without maps (`DisplayColor`), sRGB.
    pub fn display_color(&self) -> [u8; 3] {
        to_rgb8(&self.base_color)
    }

    /// `SaveToLibrary`: a folder with its name in `library`, its `texture.json` and its maps copied there (their
    /// files become relative). The folder, or why not.
    pub fn save_to_library(&mut self, library: &Path) -> Result<PathBuf, String> {
        self.folder = None;
        let dir = library.join(self.folder_name());
        std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create the folder {}: {e}", dir.display()))?;
        for m in self.maps_mut() {
            let Some(p) = m.path.clone() else { continue };
            let Some(name) = p.file_name() else { continue };
            let target = dir.join(name);
            if target != p && std::fs::copy(&p, &target).is_err() && !target.exists() {
                return Err(format!("Could not copy {}", p.display()));
            }
            m.file = name.to_string_lossy().into_owned();
            m.path = Some(target);
        }
        let text = sumi_file::gambas_json::encode(&self.export_json());
        std::fs::write(dir.join(TEXTURE_FILE), text).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(dir.join(OLD_TEXTURE_FILE));
        self.folder = Some(dir.clone());
        Ok(dir)
    }

    /// `DeleteFromLibrary`: its `texture.json` (or `material.json`) and the maps in its folder go, and the
    /// folder if nothing else is left. The files left, if any.
    pub fn delete_from_library(&self) -> Vec<String> {
        let Some(dir) = self.folder.as_ref().filter(|d| file_in(d).is_some()) else { return Vec::new() };
        for (_, m) in self.maps() {
            if let Some(p) = m.path.as_ref().filter(|p| p.parent() == Some(dir.as_path())) {
                let _ = std::fs::remove_file(p);
            }
        }
        for f in [TEXTURE_FILE, OLD_TEXTURE_FILE] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        let mut left: Vec<String> =
            std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        left.sort();
        if left.is_empty() {
            let _ = std::fs::remove_dir(dir);
        }
        left
    }
}

/// `FileIn`: the texture's file in a folder, if it is one.
pub fn file_in(dir: &Path) -> Option<PathBuf> {
    [TEXTURE_FILE, OLD_TEXTURE_FILE].iter().map(|f| dir.join(f)).find(|p| p.is_file())
}

/// `FromFolder`
pub fn from_folder(dir: &Path, places: &Places) -> Option<Texture> {
    let text = std::fs::read_to_string(file_in(dir)?).ok()?;
    let c: Value = serde_json::from_str(&text).ok()?;
    let mut t = Texture::import_json(&c);
    t.folder = Some(dir.to_path_buf());
    t.resolve(None, places);
    Some(t)
}

/// `Library`: the textures of every library, by name (the first one found), each library's folders sorted.
pub fn library(places: &Places) -> Vec<Texture> {
    let mut out: Vec<Texture> = Vec::new();
    for lib in &places.textures {
        let Ok(rd) = std::fs::read_dir(lib) else { continue };
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            if let Some(t) = from_folder(&d, places) {
                if !out.iter().any(|o| o.name == t.name) {
                    out.push(t);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The design's table (`sumi.Design.Textures`) and who uses each (`fTextures`)

fn table_name(v: &Value) -> &str {
    v.get("name").and_then(Value::as_str).unwrap_or("")
}

impl Design {
    /// The design's textures' names, in order.
    pub fn texture_names(&self) -> Vec<String> {
        self.project.textures.iter().map(|t| table_name(t).to_string()).collect()
    }

    /// A texture of the design, its maps found next to the project and in the libraries.
    pub fn texture(&self, name: &str, project_dir: Option<&Path>, places: &Places) -> Option<Texture> {
        let v = self.project.textures.iter().find(|t| table_name(t) == name)?;
        let mut t = Texture::import_json(v);
        t.resolve(project_dir, places);
        Some(t)
    }

    /// Writes an edited texture back in its place (by its name).
    pub fn put_texture(&mut self, t: &Texture) {
        if let Some(v) = self.project.textures.iter_mut().find(|v| table_name(v) == t.name) {
            *v = t.export_json();
            self.dirty = true;
            self.rebuild = true;
        }
    }

    fn has_texture(&self, name: &str) -> bool {
        self.project.textures.iter().any(|t| table_name(t) == name)
    }

    /// `FreeName`: "Texture", "Texture 2"...
    pub fn free_texture_name(&self, base: &str) -> String {
        let mut s = base.to_string();
        let mut i = 1;
        while self.has_texture(&s) {
            i += 1;
            s = format!("{base} {i}");
        }
        s
    }

    /// Adds a texture at the end of the table (`Textures.Add`).
    fn add_texture(&mut self, t: &Texture) {
        self.project.textures.push(t.export_json());
        self.dirty = true;
    }

    /// `btnNew`: a new texture with a free name.
    pub fn new_texture(&mut self) -> String {
        let t = Texture { name: self.free_texture_name("Texture"), ..Default::default() };
        self.add_texture(&t);
        t.name
    }

    /// `btnDuplicate`: a copy of `t` in the design, "<name> copy".
    pub fn duplicate_texture(&mut self, t: &Texture) -> String {
        let mut m = t.copy();
        m.name = self.free_texture_name(&format!("{} copy", t.name));
        self.add_texture(&m);
        m.name
    }

    /// `Rename`: entities and faces follow it (they hold the texture itself in Gambas); it goes to the end of the
    /// table, as `Remove` and `Add` leave it. Materials and coats keep the old name (they hold a name). False if
    /// the new name is taken or empty.
    pub fn rename_texture(&mut self, old: &str, new: &str) -> bool {
        let new = new.trim();
        if new.is_empty() || new == old || self.has_texture(new) {
            return false;
        }
        let Some(i) = self.project.textures.iter().position(|t| table_name(t) == old) else { return false };
        let mut v = self.project.textures.remove(i);
        v["name"] = json!(new);
        self.project.textures.push(v);
        self.for_each_use(old, &mut |slot| *slot = new.to_string());
        self.dirty = true;
        self.rebuild = true;
        true
    }

    /// Every place an entity of any Model, or one of its faces, names texture `name`.
    fn for_each_use(&mut self, name: &str, act: &mut dyn FnMut(&mut String)) -> usize {
        let mut n = 0;
        for m in &mut self.project.models {
            for e in &mut m.entities {
                if e.extra.get("texture").and_then(Value::as_str) == Some(name) {
                    let mut s = name.to_string();
                    act(&mut s);
                    if s.is_empty() {
                        e.extra.shift_remove("texture");
                    } else {
                        e.extra.insert("texture".into(), json!(s));
                    }
                    n += 1;
                }
                let Some(Value::Array(a)) = e.extra.get_mut("face_textures") else { continue };
                for v in a.iter_mut() {
                    if v.as_str() == Some(name) {
                        let mut s = name.to_string();
                        act(&mut s);
                        *v = json!(s);
                        n += 1;
                    }
                }
                // written only while some face has one
                if a.iter().all(|v| v.as_str().is_none_or(str::is_empty)) {
                    e.extra.shift_remove("face_textures");
                }
            }
        }
        n
    }

    /// `Users`: how many entities and faces, in every Model, use it.
    pub fn texture_users(&self, name: &str) -> usize {
        let mut n = 0;
        for m in &self.project.models {
            for e in &m.entities {
                n += (e.extra.get("texture").and_then(Value::as_str) == Some(name)) as usize;
                if let Some(a) = e.extra.get("face_textures").and_then(Value::as_array) {
                    n += a.iter().filter(|v| v.as_str() == Some(name)).count();
                }
            }
        }
        n
    }

    /// `btnDelete` of one of the design: those that used it go back to their colour (`Unuse`).
    pub fn delete_texture(&mut self, name: &str) {
        self.for_each_use(name, &mut |s| s.clear());
        self.project.textures.retain(|t| table_name(t) != name);
        self.dirty = true;
        self.rebuild = true;
    }

    /// `UseInDesign`: a library's texture into the design; one of the same name is updated with it (its users keep
    /// it). True if it was updated.
    pub fn use_texture(&mut self, t: &Texture) -> bool {
        let updated = self.has_texture(&t.name);
        if updated {
            self.put_texture(t);
        } else {
            self.add_texture(&t.copy());
        }
        self.rebuild = true;
        updated
    }

    /// `SetOnSelection`: the selected entities with surfaces take texture `name` (none: back to their colour), in
    /// one Undo step; those with a material don't (they show their material's). How many changed.
    pub fn set_texture_on(&mut self, hist: &mut History, which: &[usize], name: Option<&str>) -> usize {
        let Some(mi) = self.model_index() else { return 0 };
        let mut step = Vec::new();
        for &i in which {
            let Some(e) = self.project.models[mi].entities.get(i) else { continue };
            if !e.extra.get("faces").is_some_and(Value::is_array) {
                continue;
            }
            let material = matches!(e.entity.as_str(), "MESH" | "PARALLELEPIPED" | "CILINDER")
                && e.props.as_ref().and_then(|p| p.get("material")).is_some_and(|m| !m.is_null() && m.as_str() != Some(""));
            if material || e.extra.get("texture").and_then(Value::as_str) == name {
                continue;
            }
            let mut n = e.clone();
            match name {
                Some(t) => {
                    n.extra.insert("texture".into(), json!(t));
                }
                None => {
                    n.extra.shift_remove("texture");
                }
            }
            step.push(Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(n.clone()) });
            self.project.models[mi].entities[i] = n;
        }
        let count = step.len();
        if count > 0 {
            hist.push(step);
            self.dirty = true;
            self.rebuild = true;
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("se-texture-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The design's textures as Gambas saves them: read and written again, each is the same (`ImportJson`, then
    /// `ExportJson`); the user's projects through Gambas' own save (the oracle), when they are there.
    #[test]
    fn as_gambas_writes_them() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/gambas-check/sumie-rt");
        let mut seen = 0;
        for n in 1..=9 {
            let Ok(text) = std::fs::read_to_string(dir.join(format!("{n}-gambas.sumi-proj"))) else { continue };
            let p: Value = serde_json::from_str(&text[text.find('{').unwrap()..]).unwrap();
            for t in p["textures"].as_array().into_iter().flatten() {
                let out = Texture::import_json(t).export_json();
                assert_eq!(sumi_file::gambas_json::encode(&out), sumi_file::gambas_json::encode(t), "{n}: {}", t["name"]);
                seen += 1;
            }
        }
        eprintln!("{seen} textures of Gambas' saves");
        // what Gambas changes: glTF's defaults, strength as scale, MASK's cutoff only with MASK, extras made
        let t = Texture::import_json(&json!({"name": "A", "occlusionTexture": {"file": "ao.png", "strength": 0.5},
            "alphaCutoff": 0.2, "extensions": {"KHR_materials_clearcoat": {"clearcoatFactor": 1, "clearcoatTexture": {"file": "c.png", "texCoord": 0}}}}));
        assert_eq!(
            t.export_json(),
            json!({"name": "A", "pbrMetallicRoughness": {"baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 1.0, "roughnessFactor": 1.0},
                "occlusionTexture": {"file": "ao.png", "scale": 0.5}, "emissiveFactor": [0.0, 0.0, 0.0], "alphaMode": "OPAQUE",
                "extensions": {"KHR_materials_clearcoat": {"clearcoatFactor": 1, "clearcoatTexture": {"file": "c.png"}}},
                "extras": {"sumi": {"tileSize": 1.0, "tileRotation": 0.0, "tileOffset": [0.0, 0.0]}}})
        );
    }

    #[test]
    fn values_by_key() {
        let mut t = Texture::default();
        assert_eq!(t.get("KHR_materials_ior.ior"), Val::Num(1.5), "the schema's default");
        assert_eq!(t.get("KHR_materials_unlit"), Val::Bool(false));
        t.set("KHR_materials_ior.ior", Val::Num(1.33));
        t.set("KHR_materials_unlit", Val::Bool(true));
        t.set("KHR_materials_sheen.sheenColorFactor", Val::Nums(vec![0.5, 0.5, 0.5]));
        assert_eq!(t.get("KHR_materials_sheen.sheenColorFactor"), Val::Nums(vec![0.5, 0.5, 0.5]));
        assert_eq!(t.export_json()["extensions"], json!({"KHR_materials_ior": {"ior": 1.33}, "KHR_materials_unlit": {}, "KHR_materials_sheen": {"sheenColorFactor": [0.5, 0.5, 0.5]}}));
        t.set("KHR_materials_unlit", Val::Bool(false));
        assert_eq!(t.get("KHR_materials_unlit"), Val::Bool(false));
        // checked as Gambas does
        t.set("tileSize", Val::Num(0.0));
        assert_eq!(t.tile_size, 1.0);
        t.set("effect", Val::Text("smoke".into()));
        assert_eq!(t.effect, "NONE");
        t.set("baseColorFactor", Val::Nums(vec![0.5, 0.5]));
        assert_eq!(t.base_color, [1.0; 4], "not 4: the default");
        t.set("alphaMode", Val::Text("mask".into()));
        assert_eq!(t.alpha_mode, "MASK");
        t.set("baseColorTexture", Val::Map(Some(TexMap { file: "a.png".into(), ..Default::default() })));
        assert_eq!(t.maps().len(), 1);
        t.set("baseColorTexture", Val::Map(None));
        assert!(t.maps().is_empty());
        assert_eq!(to_rgb8(&from_rgb8([200, 100, 3])), [200, 100, 3]);
    }

    fn design(mut v: Value) -> Design {
        v["format"] = json!("sumi-e");
        v["version"] = json!(30);
        Design::load_bytes(v.to_string().as_bytes(), &sumi_file::library::defaults()).unwrap()
    }

    /// The table's buttons: new, duplicate, rename (users follow, the texture goes last), delete (users back to
    /// their colour), apply and clear on the selection with their Undo.
    #[test]
    fn the_design_table() {
        let mut d = design(json!({
            "textures": [{"name": "Brick"}, {"name": "Wood"}],
            "Models": [{"name": "Model", "entities": [
                {"entity": "MESH", "id": "1", "faces": [[0, 0, 0, 1, 0, 0, 0, 1, 0]], "texture": "Brick", "face_textures": ["Wood"]},
                {"entity": "MESH", "id": "2", "faces": [[0, 0, 0, 1, 0, 0, 0, 1, 0]], "props": {"material": "H21"}},
                {"entity": "LINE", "id": "3", "pts": [0, 0, 0, 1, 0, 0]},
                {"entity": "MESH", "id": "4", "faces": [[0, 0, 0, 1, 0, 0, 0, 1, 0]]}
            ]}]
        }));
        assert_eq!(d.new_texture(), "Texture");
        assert_eq!(d.new_texture(), "Texture 2");
        let brick = d.texture("Brick", None, &Places::default()).unwrap();
        assert_eq!(d.duplicate_texture(&brick), "Brick copy");
        assert_eq!(d.texture_users("Wood"), 1);
        assert!(!d.rename_texture("Wood", "Brick"), "taken");
        assert!(d.rename_texture("Wood", "Oak"));
        assert_eq!(d.texture_names(), ["Brick", "Texture", "Texture 2", "Brick copy", "Oak"]);
        assert_eq!(d.entities()[0].extra["face_textures"], json!(["Oak"]));
        d.delete_texture("Oak");
        assert!(!d.entities()[0].extra.contains_key("face_textures"), "no face has one");
        assert_eq!(d.texture_users("Brick"), 1);
        // apply: the line has no surfaces, the one with a material shows its material's, the first has it
        let mut h = History::default();
        assert_eq!(d.set_texture_on(&mut h, &[0, 1, 2, 3], Some("Brick")), 1);
        assert_eq!(d.entities()[3].extra["texture"], json!("Brick"));
        assert_eq!(d.set_texture_on(&mut h, &[0, 3], None), 2);
        assert!(d.entities().iter().all(|e| !e.extra.contains_key("texture")));
        h.undo(&mut d);
        assert_eq!(d.texture_users("Brick"), 2);
        h.undo(&mut d);
        assert_eq!(d.texture_users("Brick"), 1);
    }

    /// The library: saved in a folder of its name with its maps copied, read back first by name, deleted with
    /// its maps (other files stay, and so does the folder).
    #[test]
    fn the_library() {
        let lib = tmp("lib");
        let src = tmp("src");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255])).save(src.join("brick.png")).unwrap();
        let mut t = Texture::import_json(&json!({"name": "Old brick", "pbrMetallicRoughness": {"baseColorTexture": {"file": "brick.png"}}}));
        assert_eq!(t.resolve(Some(&src), &Places::default()), Vec::<String>::new());
        let places = Places { textures: vec![lib.clone()], assets: vec![] };
        let dir = t.save_to_library(&lib).unwrap();
        assert_eq!(dir, lib.join("Old_brick"));
        assert!(dir.join("brick.png").is_file() && dir.join(TEXTURE_FILE).is_file());
        let all = library(&places);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].folder.as_deref(), Some(dir.as_path()));
        assert_eq!(all[0].base_color_texture.as_ref().unwrap().path.as_deref(), Some(dir.join("brick.png").as_path()));
        // into a design, then a second time: it updates the design's
        let mut d = design(json!({}));
        assert!(!d.use_texture(&all[0]));
        assert!(d.use_texture(&all[0]));
        assert_eq!(d.texture_names(), ["Old brick"]);
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        assert_eq!(all[0].delete_from_library(), ["notes.txt"]);
        assert!(library(&places).is_empty());
        std::fs::remove_dir_all(&lib).ok();
        std::fs::remove_dir_all(&src).ok();
    }
}
