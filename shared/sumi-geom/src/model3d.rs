//! Modelos reales de productos (un inodoro, una pileta, una unidad split de polígonos medios...) leídos de glTF 2.0 (`.gltf`,
//! `.glb`) u OBJ de Wavefront (`.obj` con su `.mtl`): sus triángulos con el color de cada material, en las unidades del
//! archivo (glTF: metros, Y arriba, frente +Z). Se leen una vez por archivo y se conservan mientras el archivo no cambia.

use glam::{DMat4, DQuat, DVec3};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Un modelo: triángulos (tres esquinas y un color RGBA lineal) y su caja
#[derive(Debug, Default)]
pub struct Model3d {
    pub tris: Vec<([DVec3; 3], [f32; 4])>,
    pub lo: DVec3,
    pub hi: DVec3,
}

impl Model3d {
    pub fn size(&self) -> DVec3 {
        self.hi - self.lo
    }

    fn finish(mut self) -> Result<Model3d, String> {
        if self.tris.is_empty() {
            return Err("The model has no triangles".into());
        }
        let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
        for (t, _) in &self.tris {
            for p in t {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
        }
        self.lo = lo;
        self.hi = hi;
        Ok(self)
    }
}

type Cache = Mutex<HashMap<PathBuf, (std::time::SystemTime, Arc<Model3d>)>>;

fn cache() -> &'static Cache {
    static C: OnceLock<Cache> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// El modelo de un archivo, leído una vez (otra vez si el archivo cambió)
pub fn load(path: &Path) -> Result<Arc<Model3d>, String> {
    let time = std::fs::metadata(path).and_then(|m| m.modified()).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some((t, m)) = cache().lock().unwrap().get(path) {
        if *t == time {
            return Ok(m.clone());
        }
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let m = match ext.as_str() {
        "glb" | "gltf" => read_gltf(path),
        "obj" => read_obj(path),
        _ => Err(format!("{}: use a .glb, .gltf or .obj model", path.display())),
    }?;
    let m = Arc::new(m);
    cache().lock().unwrap().insert(path.to_path_buf(), (time, m.clone()));
    Ok(m)
}

fn base64(s: &str) -> Vec<u8> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter_map(val) {
        acc = (acc << 6) | c;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

fn linear_to_srgb(c: [f32; 4]) -> [f32; 4] {
    // los factores de glTF son lineales; los colores de la vista son sRGB
    let s = |x: f32| if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    [s(c[0]), s(c[1]), s(c[2]), c[3]]
}

fn read_gltf(path: &Path) -> Result<Model3d, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (json, bin): (Value, Option<Vec<u8>>) = if bytes.starts_with(b"glTF") {
        let jl = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let j = serde_json::from_slice(&bytes[20..20 + jl]).map_err(|e| e.to_string())?;
        let mut bin = None;
        let at = 20 + jl;
        if bytes.len() >= at + 8 {
            let bl = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            bin = Some(bytes[at + 8..(at + 8 + bl).min(bytes.len())].to_vec());
        }
        (j, bin)
    } else {
        (serde_json::from_slice(&bytes).map_err(|e| e.to_string())?, None)
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    let buffers: Vec<Vec<u8>> = json["buffers"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|b| match b["uri"].as_str() {
                    Some(u) if u.starts_with("data:") => base64(u.split_once(',').map(|x| x.1).unwrap_or("")),
                    Some(u) => std::fs::read(dir.join(u.replace("%20", " "))).unwrap_or_default(),
                    None => bin.clone().unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    let accessor = |k: usize| -> Option<(Vec<f64>, usize)> {
        let a = &json["accessors"][k];
        let comps = match a["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => return None,
        };
        let count = a["count"].as_u64()? as usize;
        let ct = a["componentType"].as_u64()?;
        let size = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let v = &json["bufferViews"][a["bufferView"].as_u64()? as usize];
        let buf = buffers.get(v["buffer"].as_u64().unwrap_or(0) as usize)?;
        let start = v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = v["byteStride"].as_u64().map(|s| s as usize).unwrap_or(comps * size);
        let mut out = Vec::with_capacity(count * comps);
        for i in 0..count {
            for c in 0..comps {
                let o = start + i * stride + c * size;
                let b = buf.get(o..o + size)?;
                out.push(match ct {
                    5126 => f32::from_le_bytes(b.try_into().ok()?) as f64,
                    5125 => u32::from_le_bytes(b.try_into().ok()?) as f64,
                    5123 => u16::from_le_bytes(b.try_into().ok()?) as f64,
                    5122 => i16::from_le_bytes(b.try_into().ok()?) as f64,
                    5121 => b[0] as f64,
                    _ => b[0] as i8 as f64,
                });
            }
        }
        Some((out, comps))
    };
    let colour = |m: Option<u64>| -> [f32; 4] {
        let Some(m) = m else { return [0.8, 0.8, 0.8, 1.0] };
        let f = &json["materials"][m as usize]["pbrMetallicRoughness"]["baseColorFactor"];
        match f.as_array() {
            Some(a) if a.len() == 4 => linear_to_srgb([0, 1, 2, 3].map(|i| a[i].as_f64().unwrap_or(1.0) as f32)),
            _ => [0.85, 0.85, 0.85, 1.0],
        }
    };
    let mut model = Model3d::default();
    // los nodos de la escena, cada uno con su transformación hacia abajo del árbol
    let local = |n: &Value| -> DMat4 {
        if let Some(m) = n["matrix"].as_array().filter(|m| m.len() == 16) {
            let f: Vec<f64> = m.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
            return DMat4::from_cols_slice(&f);
        }
        let v3 = |k: &str, d: DVec3| n[k].as_array().map(|a| DVec3::new(a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0))).unwrap_or(d);
        let r = n["rotation"].as_array().map(|a| DQuat::from_xyzw(a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0), a[3].as_f64().unwrap_or(1.0))).unwrap_or(DQuat::IDENTITY);
        DMat4::from_scale_rotation_translation(v3("scale", DVec3::ONE), r, v3("translation", DVec3::ZERO))
    };
    let roots: Vec<u64> = json["scenes"][json["scene"].as_u64().unwrap_or(0) as usize]["nodes"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_else(|| (0..json["nodes"].as_array().map_or(0, |a| a.len() as u64)).collect());
    let mut stack: Vec<(u64, DMat4)> = roots.into_iter().map(|k| (k, DMat4::IDENTITY)).collect();
    let mut seen = 0;
    while let Some((k, parent)) = stack.pop() {
        seen += 1;
        if seen > 100_000 {
            break;
        }
        let n = &json["nodes"][k as usize];
        let m = parent * local(n);
        for c in n["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            stack.push((c, m));
        }
        let Some(mi) = n["mesh"].as_u64() else { continue };
        for p in json["meshes"][mi as usize]["primitives"].as_array().into_iter().flatten() {
            if p["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let Some((pos, 3)) = p["attributes"]["POSITION"].as_u64().and_then(|a| accessor(a as usize)) else { continue };
            let verts: Vec<DVec3> = pos.chunks_exact(3).map(|q| m.transform_point3(DVec3::new(q[0], q[1], q[2]))).collect();
            let idx: Vec<usize> = match p["indices"].as_u64().and_then(|a| accessor(a as usize)) {
                Some((i, _)) => i.into_iter().map(|x| x as usize).collect(),
                None => (0..verts.len()).collect(),
            };
            let c = colour(p["material"].as_u64());
            for t in idx.chunks_exact(3) {
                if t.iter().all(|&i| i < verts.len()) {
                    model.tris.push(([verts[t[0]], verts[t[1]], verts[t[2]]], c));
                }
            }
        }
    }
    model.finish()
}

fn read_obj(path: &Path) -> Result<Model3d, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let dir = path.parent().unwrap_or(Path::new(""));
    // los colores difusos de los materiales (Kd, ya parecidos a sRGB)
    let mut colours: HashMap<String, [f32; 4]> = HashMap::new();
    for line in text.lines() {
        if let Some(lib) = line.trim().strip_prefix("mtllib ") {
            let Ok(mt) = std::fs::read_to_string(dir.join(lib.trim())) else { continue };
            let mut name = String::new();
            for l in mt.lines().map(str::trim) {
                if let Some(n) = l.strip_prefix("newmtl ") {
                    name = n.trim().to_string();
                } else if let Some(kd) = l.strip_prefix("Kd ") {
                    let v: Vec<f32> = kd.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                    if v.len() >= 3 {
                        colours.insert(name.clone(), [v[0], v[1], v[2], 1.0]);
                    }
                }
            }
        }
    }
    let mut model = Model3d::default();
    let mut v: Vec<DVec3> = Vec::new();
    let mut c = [0.85, 0.85, 0.85, 1.0];
    for line in text.lines().map(str::trim) {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let q: Vec<f64> = w.take(3).filter_map(|x| x.parse().ok()).collect();
                if q.len() == 3 {
                    v.push(DVec3::new(q[0], q[1], q[2]));
                }
            }
            Some("usemtl") => c = colours.get(w.next().unwrap_or("")).copied().unwrap_or([0.85, 0.85, 0.85, 1.0]),
            Some("f") => {
                let ix: Vec<usize> = w
                    .filter_map(|t| t.split('/').next()?.parse::<i64>().ok())
                    .filter_map(|i| if i > 0 { Some(i as usize - 1) } else { (v.len() as i64 + i).try_into().ok() })
                    .collect();
                for k in 1..ix.len().saturating_sub(1) {
                    if [ix[0], ix[k], ix[k + 1]].iter().all(|&i| i < v.len()) {
                        model.tris.push(([v[ix[0]], v[ix[k]], v[ix[k + 1]]], c));
                    }
                }
            }
            _ => {}
        }
    }
    model.finish()
}
