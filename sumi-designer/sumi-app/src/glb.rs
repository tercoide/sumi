//! The design as a `.glb` for sumi-e (`BimExport`, `glTF.Export`): what is seen, every element on a visible
//! layer but the nodes and the 2D references, one node per element named "<TYPE> <id>" with its type, id, layer and
//! named properties in `extras` (sumi-e reads them: a fixture's kind, where it is), its triangles one primitive per
//! colour and its edges as lines. Meters, Y up, generator "designer-e". Written to `.glb.part` and renamed, so a
//! reader never gets half a file. Textures go as their colour for now.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use serde_json::{json, Value};

use crate::doc::Doc;

fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

struct Out {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    materials: Vec<Value>,
    by_colour: HashMap<[u8; 4], usize>,
}

impl Out {
    fn push_f32(&mut self, data: &[f32], target: u32) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let offset = self.bin.len();
        for f in data {
            self.bin.extend_from_slice(&f.to_le_bytes());
        }
        self.views.push(json!({"buffer": 0, "byteOffset": offset, "byteLength": data.len() * 4, "target": target}));
        self.views.len() - 1
    }

    fn accessor(&mut self, data: &[f32], with_bounds: bool) -> usize {
        let view = self.push_f32(data, 34962);
        let mut a = json!({"bufferView": view, "componentType": 5126, "count": data.len() / 3, "type": "VEC3"});
        if with_bounds {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in data.chunks(3) {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn material(&mut self, c: [f32; 4]) -> usize {
        let key = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
        if let Some(&m) = self.by_colour.get(&key) {
            return m;
        }
        let mut m = json!({"name": format!("rgb {} {} {}", key[0], key[1], key[2]),
            "pbrMetallicRoughness": {"baseColorFactor": [linear(c[0]), linear(c[1]), linear(c[2]), c[3]], "metallicFactor": 0.0, "roughnessFactor": 0.8},
            "doubleSided": true});
        if c[3] < 0.999 {
            m["alphaMode"] = json!("BLEND");
        }
        self.materials.push(m);
        self.by_colour.insert(key, self.materials.len() - 1);
        self.materials.len() - 1
    }
}

/// Writes the design's `.glb` next to `path` (or at it, if it ends in .glb); the number of elements written
pub fn export(d: &Doc, path: &Path) -> std::io::Result<usize> {
    let shown: std::collections::HashSet<&str> = d.project.layers.iter().filter(|l| l.visible && !l.frozen).map(|l| l.name.as_str()).collect();
    let ents = d.entities();
    let mut out = Out { bin: Vec::new(), views: Vec::new(), accessors: Vec::new(), materials: Vec::new(), by_colour: HashMap::new() };
    let (mut nodes, mut meshes): (Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new());
    let mut children = Vec::new();
    for it in &d.items {
        if it.is_2d || it.gender == "NODE" || it.geo.is_empty() || (!shown.is_empty() && !shown.contains(it.layer.as_str()) && d.project.layers.iter().any(|l| l.name == it.layer)) {
            continue;
        }
        let Some(e) = ents.get(it.entity) else { continue };
        // triangles grouped by colour, lines by colour
        let mut tri: Vec<([f32; 4], Vec<f32>, Vec<f32>)> = Vec::new();
        for v in &it.geo.tris {
            let k = match tri.iter().position(|g| g.0 == v.color) {
                Some(k) => k,
                None => {
                    tri.push((v.color, Vec::new(), Vec::new()));
                    tri.len() - 1
                }
            };
            tri[k].1.extend_from_slice(&v.pos);
            tri[k].2.extend_from_slice(&v.normal);
        }
        let mut lin: Vec<([f32; 4], Vec<f32>)> = Vec::new();
        for v in &it.geo.lines {
            let k = match lin.iter().position(|g| g.0 == v.color) {
                Some(k) => k,
                None => {
                    lin.push((v.color, Vec::new()));
                    lin.len() - 1
                }
            };
            lin[k].1.extend_from_slice(&v.pos);
        }
        let mut prims = Vec::new();
        for (c, pos, nor) in tri {
            let (p, n) = (out.accessor(&pos, true), out.accessor(&nor, false));
            let m = out.material(c);
            prims.push(json!({"attributes": {"POSITION": p, "NORMAL": n}, "material": m, "mode": 4}));
        }
        for (c, pos) in lin {
            let p = out.accessor(&pos, true);
            let m = out.material(c);
            prims.push(json!({"attributes": {"POSITION": p}, "material": m, "mode": 1}));
        }
        let name = format!("{} {}", e.entity, e.id);
        let mut node = json!({"name": name, "extras": {"entity": e.entity, "id": e.id, "layer": e.layer, "props": crate::props::all(e)}});
        if !prims.is_empty() {
            meshes.push(json!({"name": name, "primitives": prims}));
            node["mesh"] = json!(meshes.len() - 1);
        }
        nodes.push(node);
        children.push(nodes.len() - 1);
    }
    let count = children.len();
    let title = d.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "design".into());
    nodes.push(json!({"name": title, "children": children, "extras": {"sumi-e": {"name": title, "unit": "m", "up": "Y"}}}));
    while out.bin.len() % 4 != 0 {
        out.bin.push(0);
    }
    let mut j = json!({"asset": {"version": "2.0", "generator": "designer-e"}, "scene": 0, "scenes": [{"nodes": [nodes.len() - 1]}], "nodes": nodes});
    if !meshes.is_empty() {
        j["meshes"] = json!(meshes);
        j["materials"] = json!(out.materials);
        j["accessors"] = json!(out.accessors);
        j["bufferViews"] = json!(out.views);
        j["buffers"] = json!([{"byteLength": out.bin.len()}]);
    }
    let mut text = serde_json::to_vec(&j)?;
    while text.len() % 4 != 0 {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + if out.bin.is_empty() { 0 } else { 8 + out.bin.len() };
    let target = if path.extension().is_some_and(|x| x == "glb") { path.to_path_buf() } else { path.with_extension("glb") };
    let part = target.with_extension("glb.part");
    {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&part)?);
        f.write_all(b"glTF")?;
        f.write_all(&2u32.to_le_bytes())?;
        f.write_all(&(total as u32).to_le_bytes())?;
        f.write_all(&(text.len() as u32).to_le_bytes())?;
        f.write_all(b"JSON")?;
        f.write_all(&text)?;
        if !out.bin.is_empty() {
            f.write_all(&(out.bin.len() as u32).to_le_bytes())?;
            f.write_all(b"BIN\0")?;
            f.write_all(&out.bin)?;
        }
    }
    std::fs::rename(&part, &target)?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The base project's .glb: a valid file whose nodes are its elements with their properties
    #[test]
    fn base_glb() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        let Ok((p, _)) = sumi_file::load(&f) else { return };
        let d = Doc::from_project(p);
        let out = std::env::temp_dir().join(format!("sumi-test-{}.glb", std::process::id()));
        let n = export(&d, &out).unwrap();
        let b = std::fs::read(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(&b[0..4], b"glTF");
        assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize, b.len());
        let jl = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
        let j: Value = serde_json::from_slice(&b[20..20 + jl]).unwrap();
        assert!(n > 100, "{n}");
        assert_eq!(j["asset"]["generator"], json!("designer-e"));
        let nodes = j["nodes"].as_array().unwrap();
        assert!(nodes.iter().any(|x| x["extras"]["entity"] == json!("PLUMBFIX") && x["extras"]["props"]["kind"].is_string()));
        assert!(!nodes.iter().any(|x| x["extras"]["entity"] == json!("NODE")));
        // every accessor's view fits in the buffer
        let bl = j["buffers"][0]["byteLength"].as_u64().unwrap();
        for v in j["bufferViews"].as_array().unwrap() {
            assert!(v["byteOffset"].as_u64().unwrap() + v["byteLength"].as_u64().unwrap() <= bl);
        }
    }
}
