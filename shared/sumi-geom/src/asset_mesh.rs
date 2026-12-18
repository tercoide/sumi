//! Los triángulos y líneas de un Asset de malla, el `AssetMesh` de sumi-e en Gambas: el archivo `Source` del Asset
//! (`.glb` / `.gltf`, `.obj`, `.stl`; con `SourceObject`, sólo ese objeto `o` del `.obj`) en metros y Y arriba, use lo que
//! use el archivo (`Unit`, `UpAxis`), cada vértice con su color. No se guarda con el diseño: se lee de nuevo cuando se
//! abre. `asset3d` los coloca donde dice cada `3DAsset`.
//!
//! Los colores como los da Gambas a la vista simple: una parte de OBJ, el `Kd` de su material, o el promedio de su
//! `map_Kd` cuando hay uno; una primitiva de glTF, su `baseColorFactor` por el promedio de su `baseColorTexture`; sin
//! material, `DEFAULT_COLOR`. Con ellos, los materiales propios del archivo (`Materials()`) y las UV sobre las que se
//! ponen, para la vista con texturas: una parte de OBJ cuyo `map_Kd` existe (con su `-s` / `-o` aplicado, `map_d`
//! recortándola), una primitiva de glTF con material (con su `KHR_texture_transform` aplicado). Todavía no: `.dwg` /
//! `.dxf` (`DxfMesh`), mapas de normales y rugosidad, las cachés binarias junto a los archivos grandes (`.sumi/*.mesh`:
//! Rust lee el archivo más rápido de lo que Gambas lee su caché).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use glam::{DMat4, DQuat, DVec3};
use serde_json::Value;

/// Partes sin material (`AssetMesh.DefaultColor`).
pub const DEFAULT_COLOR: u32 = 0xB4B4B4;
/// El marcador de un archivo que falta (`AssetMesh.MissingColor`).
pub const MISSING_COLOR: u32 = 0xFF00FF;

/// Una malla: x,y,z y r,g,b de cada vértice, tres por triángulo, dos por segmento.
#[derive(Debug, Clone, Default)]
pub struct AssetMesh {
    pub tris: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub lines: Vec<[f32; 3]>,
    pub line_colors: Vec<[f32; 3]>,
    /// La caja, None si no hay nada.
    pub bounds: Option<(DVec3, DVec3)>,
    /// El archivo no se encontró o no se leyó: los triángulos son una caja marcador.
    pub missing: bool,
    /// u, v de cada vértice de `tris` (v hacia abajo en la imagen, como lo tiene glTF), cuando alguna parte tiene material; si no, vacío.
    pub uvs: Vec<[f32; 2]>,
    /// Los vértices de cada parte dibujada con un material del archivo: primer vértice, cuántos, qué material
    /// (`MatStart`, `MatCount`, `MatIndex`).
    pub mapped: Vec<(usize, usize, usize)>,
    /// Los materiales del archivo (`Materials()`).
    pub materials: Vec<MeshMaterial>,
}

/// Dónde está el mapa de color de un material.
#[derive(Debug, Clone, PartialEq)]
pub enum MapImage {
    File(PathBuf),
    /// La textura de un glTF (su imagen dentro del archivo o a su lado).
    Gltf(PathBuf, u64),
}

impl MapImage {
    /// La nombra entre todos los mapas (para leer cada uno una vez).
    pub fn key(&self) -> String {
        match self {
            MapImage::File(p) => p.display().to_string(),
            MapImage::Gltf(p, k) => format!("{}#texture{k}", p.display()),
        }
    }

    pub fn read(&self) -> Option<image::RgbaImage> {
        match self {
            MapImage::File(p) => image::open(p).ok().map(|i| i.to_rgba8()),
            MapImage::Gltf(p, k) => Gltf::open(p).ok()?.texture_image(*k).map(|i| i.to_rgba8()),
        }
    }
}

/// Un material del archivo, como lo dibuja Gambas sobre las UV del archivo (`AssetMesh.Materials`).
#[derive(Debug, Clone, PartialEq)]
pub struct MeshMaterial {
    pub name: String,
    pub map: Option<MapImage>,
    /// El `map_d` de un OBJ: su brillo es la opacidad del mapa (`CutOut`).
    pub opacity: Option<PathBuf>,
    /// RGBA lineal (el de un OBJ es blanco y su `d`: el mapa solo).
    pub factor: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// `MASK`: el alfa por debajo de esto se corta; 0 = no se corta.
    pub cutoff: f32,
}

impl MeshMaterial {
    /// Su mapa de color con el alfa del recorte (`TextureImport.AddAlpha`: el verde del mapa de opacidad).
    pub fn image(&self) -> Option<image::RgbaImage> {
        let mut img = self.map.as_ref()?.read()?;
        if let Some(op) = self.opacity.as_ref().filter(|o| self.map.as_ref() != Some(&MapImage::File(o.to_path_buf()))) {
            let Some(o) = image::open(op).ok().map(|i| i.to_rgba8()) else { return Some(img) };
            let o = image::imageops::resize(&o, img.width(), img.height(), image::imageops::FilterType::Triangle);
            for (c, a) in img.pixels_mut().zip(o.pixels()) {
                c[3] = a[1];
            }
        }
        Some(img)
    }

    /// Dónde está entre todos los materiales (un mapa una vez aunque lo usen muchos archivos).
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{:?}|{:?}|{}|{}|{}",
            self.map.as_ref().map(MapImage::key).unwrap_or_default(),
            self.opacity.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            self.factor,
            self.name,
            self.metallic,
            self.roughness,
            self.cutoff
        )
    }
}

/// `glx.GetColorRGBA`: un color de Gambas (&HRRGGBB) como r, g, b de 0 a 1.
pub fn rgb(c: u32) -> [f32; 3] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

/// Los tipos de archivo que pueden ser Assets de malla (`IsMeshFile`).
pub fn is_mesh_file(path: &Path) -> bool {
    matches!(ext(path).as_str(), "glb" | "gltf" | "obj" | "stl" | "dwg" | "dxf" | "person")
}

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

/// Metros por unidad del archivo (`UnitFactor`).
pub fn unit_factor(unit: &str) -> f64 {
    match unit.to_lowercase().as_str() {
        "mm" => 0.001,
        "cm" => 0.01,
        "in" => 0.0254,
        "ft" => 0.3048,
        _ => 1.0,
    }
}

/// Dónde está el archivo (`Asset.FindSource`): `source`, o junto al proyecto, o en una carpeta de assets, por
/// `source_name` y por el nombre del archivo.
pub fn find_source(source: &str, source_name: &str, project_dir: Option<&Path>, folders: &[PathBuf]) -> Option<PathBuf> {
    let file_name = Path::new(source).file_name().map(PathBuf::from).unwrap_or_default();
    let mut tries = vec![PathBuf::from(source)];
    let mut near = |dir: &Path| {
        if !source_name.is_empty() {
            tries.push(dir.join(source_name));
        }
        tries.push(dir.join(&file_name));
    };
    if let Some(d) = project_dir {
        near(d);
    }
    for f in folders {
        if !f.as_os_str().is_empty() {
            near(f);
        }
    }
    tries.into_iter().find(|p| !p.as_os_str().is_empty() && p.is_file())
}

impl AssetMesh {
    /// Lee el archivo (sólo el objeto `object` de un `.obj`, si se da) (`AssetMesh.Load`). Un error si no se puede leer, o
    /// está vacío, o el objeto no está en él.
    pub fn load(path: &Path, unit: &str, up_axis: &str, object: &str) -> Result<AssetMesh, String> {
        let mut m = AssetMesh::default();
        match ext(path).as_str() {
            "glb" | "gltf" => read_gltf(path, &mut m)?,
            "obj" => {
                let obj = obj_file(path)?;
                obj.fill(object, &mut m);
            }
            "stl" => read_stl(path, &mut m)?,
            "person" => return read_person(path),
            "dwg" | "dxf" => return Err(format!("{}: .dwg and .dxf Assets are not read yet", path.display())),
            _ => return Err(format!("{}: not a mesh file", path.display())),
        }
        if m.tris.is_empty() && m.lines.is_empty() {
            return Err(if object.is_empty() {
                format!("{}: nothing in it", path.display())
            } else {
                format!("{}: no object {object}", path.display())
            });
        }
        // `If MatIndex.Count = 0 Then UVs.Clear`
        if m.mapped.is_empty() {
            m.uvs.clear();
        }
        m.to_meters_y_up(unit_factor(unit), up_axis.eq_ignore_ascii_case("Z"));
        m.make_box();
        Ok(m)
    }

    /// Una caja de un metro apoyada en el origen, en `MISSING_COLOR`, en lugar de un archivo que no se encuentra
    /// (`MakePlaceholder`).
    pub fn placeholder() -> AssetMesh {
        const CORNER: [f32; 24] = [0., 0., 0., 1., 0., 0., 1., 1., 0., 0., 1., 0., 0., 0., 1., 1., 0., 1., 1., 1., 1., 0., 1., 1.];
        const FACES: [usize; 36] = [
            0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
        ];
        let c = rgb(MISSING_COLOR);
        let mut m = AssetMesh { missing: true, ..Default::default() };
        for i in FACES {
            // centrada en X y Z, sobre el piso
            m.tris.push([CORNER[i * 3] - 0.5, CORNER[i * 3 + 1], CORNER[i * 3 + 2] - 0.5]);
            m.colors.push(c);
        }
        m.make_box();
        m
    }

    /// A metros, y de Z arriba a Y arriba: (x, y, z) -> (x, z, -y), un giro de -90 grados alrededor de X.
    fn to_meters_y_up(&mut self, scale: f64, z_up: bool) {
        if scale == 1.0 && !z_up {
            return;
        }
        let s = scale as f32;
        for p in self.tris.iter_mut().chain(self.lines.iter_mut()) {
            *p = if z_up { [p[0] * s, p[2] * s, -p[1] * s] } else { [p[0] * s, p[1] * s, p[2] * s] };
        }
    }

    fn make_box(&mut self) {
        let mut it = self.tris.iter().chain(&self.lines).map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
        self.bounds = it.next().map(|first| it.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p))));
    }
}

/// Las mallas leídas, por Asset (ruta, unidad, eje vertical, objeto): cada archivo una vez mientras no cambia.
type MeshCache = Mutex<HashMap<(PathBuf, String, String, String), (Stamp, Arc<AssetMesh>)>>;
type Stamp = Option<(u64, std::time::SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    std::fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

/// `AssetMesh::load`, conservado mientras el archivo no cambia (muchos 3DAssets colocan el mismo Asset).
pub fn load_cached(path: &Path, unit: &str, up_axis: &str, object: &str) -> Result<Arc<AssetMesh>, String> {
    static C: OnceLock<MeshCache> = OnceLock::new();
    let cache = C.get_or_init(Default::default);
    let key = (path.to_path_buf(), unit.to_string(), up_axis.to_uppercase(), object.to_string());
    let st = stamp(path);
    if let Some((s, m)) = cache.lock().unwrap().get(&key) {
        if *s == st {
            return Ok(m.clone());
        }
    }
    let m = Arc::new(AssetMesh::load(path, unit, up_axis, object)?);
    cache.lock().unwrap().insert(key, (st, m.clone()));
    Ok(m)
}

// ---------------------------------------------------------------------------------------------------------------
// OBJ (`ObjLoader.LoadEBOs`, `MtlMaterial.LoadMTL`, `AssetMesh.LoadObj`)

#[derive(Debug, Clone)]
struct Mtl {
    /// `Kd` (por omisión RGB(200, 200, 200)), como lo guarda Gambas: un color de canales 0..255
    diffuse: u32,
    /// `map_Kd`, resuelto (`MtlMap`)
    map: Option<PathBuf>,
    /// `-s u v` y `-o u v` de `map_Kd`
    map_scale: [f32; 2],
    map_offset: [f32; 2],
    /// `map_d`
    opacity_map: Option<PathBuf>,
    /// `d` (or 1 - `Tr`)
    opacity: f32,
    /// `Ns`, `Pr`, `Pm`
    shininess: f32,
    roughness: f32,
    metallic: f32,
}

impl Default for Mtl {
    fn default() -> Self {
        Mtl {
            diffuse: 0xC8C8C8,
            map: None,
            map_scale: [1.0; 2],
            map_offset: [0.0; 2],
            opacity_map: None,
            opacity: 1.0,
            shininess: 0.0,
            roughness: 0.5,
            metallic: 0.0,
        }
    }
}

impl Mtl {
    /// Como lo dibuja `AssetMesh.Materials` (`TextureImport.FromMtlMaterial`, luego el mapa solo en blanco, `Ns` como lo
    /// escribe Blender, `map_d` recortándolo).
    fn material(&self, name: &str) -> MeshMaterial {
        let alpha = self.opacity.clamp(0.0, 1.0);
        let roughness = if self.roughness != 0.5 {
            self.roughness
        } else if self.shininess > 0.0 {
            1.0 - (self.shininess.min(1000.0) / 1000.0).sqrt()
        } else {
            0.5
        };
        let cut = self.opacity_map.as_ref().is_some_and(|p| p.is_file());
        MeshMaterial {
            name: name.to_string(),
            map: self.map.clone().map(MapImage::File),
            opacity: self.opacity_map.clone().filter(|_| cut),
            factor: [1.0, 1.0, 1.0, alpha],
            metallic: self.metallic,
            roughness,
            cutoff: if cut { 0.5 } else { 0.0 },
        }
    }
}

/// Caras de una parte EBO: el nombre del objeto y el material, y las esquinas de sus triángulos.
#[derive(Debug, Default)]
struct ObjPart {
    name: String,
    material: Option<usize>,
    tris: Vec<[f32; 3]>,
    /// u, v de cada esquina como las tiene el `.obj` (v hacia arriba en la imagen)
    uvs: Vec<[f32; 2]>,
}

#[derive(Debug, Default)]
struct ObjFile {
    parts: Vec<ObjPart>,
    materials: Vec<Mtl>,
    names: Vec<String>,
    /// El color que toma la parte de cada material (`Kd`, o el promedio de su mapa)
    colours: Vec<[f32; 3]>,
    /// Tiene objetos `o` (si no, sus partes son grupos `g`, o una sola)
    has_objects: bool,
}

impl ObjFile {
    /// El objeto `object` (todos si ""), parte por parte con su color (`LoadObj`).
    /// Una parte cuyo mapa de material existe es un rango de ese material, sobre sus UV (`$aMtl`: en el orden en que se
    /// usó primero).
    fn fill(&self, object: &str, m: &mut AssetMesh) {
        let mut used: Vec<usize> = Vec::new();
        for p in self.parts.iter().filter(|p| object.is_empty() || p.name == object) {
            let c = match p.material {
                Some(k) => self.colours[k],
                None => rgb(DEFAULT_COLOR),
            };
            let mapped = p.material.filter(|&k| self.materials[k].map.as_ref().is_some_and(|f| f.is_file()));
            let first = m.tris.len();
            m.tris.extend_from_slice(&p.tris);
            m.colors.extend(std::iter::repeat_n(c, p.tris.len()));
            match mapped {
                Some(k) => {
                    let mtl = &self.materials[k];
                    let (s, o) = (mtl.map_scale, mtl.map_offset);
                    // `-s` y `-o` actúan sobre las coordenadas del .obj; v girada para correr hacia abajo en la imagen
                    m.uvs.extend(p.uvs.iter().map(|t| [t[0] * s[0] + o[0], 1.0 - (t[1] * s[1] + o[1])]));
                    let i = used.iter().position(|&u| u == k).unwrap_or_else(|| {
                        used.push(k);
                        m.materials.push(mtl.material(&self.names[k]));
                        used.len() - 1
                    });
                    m.mapped.push((first, p.tris.len(), i));
                }
                None => m.uvs.extend(p.uvs.iter().map(|t| [t[0], 1.0 - t[1]])),
            }
        }
    }
}

/// Los objetos `o` de un `.obj`, en orden y sin repetir; vacío si no tiene (`ObjObjects`).
pub fn obj_objects(path: &Path) -> Result<Vec<String>, String> {
    let f = obj_file(path)?;
    let mut names: Vec<String> = Vec::new();
    if f.has_objects {
        for p in &f.parts {
            if !names.contains(&p.name) {
                names.push(p.name.clone());
            }
        }
    }
    Ok(names)
}

type ObjCache = Mutex<HashMap<PathBuf, (Stamp, Arc<ObjFile>)>>;

/// Un `.obj` leído una vez mientras no cambia: un archivo con muchos objetos son muchos Assets (`ObjEBOs`).
fn obj_file(path: &Path) -> Result<Arc<ObjFile>, String> {
    static C: OnceLock<ObjCache> = OnceLock::new();
    let cache = C.get_or_init(Default::default);
    let st = stamp(path);
    if let Some((s, f)) = cache.lock().unwrap().get(path) {
        if *s == st {
            return Ok(f.clone());
        }
    }
    let f = Arc::new(read_obj(path)?);
    cache.lock().unwrap().insert(path.to_path_buf(), (st, f.clone()));
    Ok(f)
}

fn read_obj(path: &Path) -> Result<ObjFile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut f = ObjFile::default();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    let mut v: Vec<[f32; 3]> = Vec::new();
    let mut vt: Vec<[f32; 2]> = Vec::new();
    let mut name = String::new();
    let mut material: Option<usize> = None;
    // la parte adonde van las caras; None: empieza una nueva con la próxima cara (tras "o", "g" o "usemtl")
    let mut part: Option<usize> = None;
    let num = |t: Option<&str>| t.and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) as f32;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut w = line.split_whitespace();
        let Some(key) = w.next() else { continue };
        let rest = line[key.len()..].trim();
        match key {
            "v" => v.push([num(w.next()), num(w.next()), num(w.next())]),
            "vt" => vt.push([num(w.next()), num(w.next())]),
            "mtllib" => {
                for m in read_mtl(&dir.join(rest)) {
                    by_name.insert(m.0.clone(), f.materials.len());
                    f.names.push(m.0);
                    f.materials.push(m.1);
                }
            }
            "usemtl" => {
                // Null si no está en el .mtl
                material = by_name.get(rest).copied();
                part = None;
            }
            "o" | "g" => {
                if key == "o" {
                    f.has_objects = true;
                } else if f.has_objects {
                    // con objetos, los grupos no dividen
                    continue;
                }
                name = rest.to_string();
                part = None;
            }
            "f" => {
                let k = *part.get_or_insert_with(|| {
                    f.parts.push(ObjPart { name: name.clone(), material, tris: Vec::new(), uvs: Vec::new() });
                    f.parts.len() - 1
                });
                let at = |i: i64, n: usize| if i > 0 { Some(i as usize - 1) } else { usize::try_from(n as i64 + i).ok() };
                // cada esquina: su vértice, y su coordenada de textura (0, 0 sin una)
                let ix: Vec<(usize, Option<usize>)> = w
                    .filter_map(|t| {
                        let mut q = t.split('/');
                        let i = at(q.next()?.parse::<i64>().ok()?, v.len())?;
                        Some((i, q.next().and_then(|x| x.parse::<i64>().ok()).and_then(|x| at(x, vt.len()))))
                    })
                    .collect();
                let part = &mut f.parts[k];
                let uv = |c: Option<usize>| c.and_then(|c| vt.get(c)).copied().unwrap_or([0.0; 2]);
                for j in 1..ix.len().saturating_sub(1) {
                    let corners = [ix[0], ix[j], ix[j + 1]];
                    if corners.iter().all(|c| c.0 < v.len()) {
                        part.tris.extend(corners.map(|c| v[c.0]));
                        part.uvs.extend(corners.map(|c| uv(c.1)));
                    }
                }
            }
            _ => {}
        }
    }
    let mut tints: HashMap<PathBuf, Option<[f32; 3]>> = HashMap::new();
    f.colours = f
        .materials
        .iter()
        .map(|m| {
            let kd = rgb(m.diffuse);
            match &m.map {
                Some(p) if p.is_file() => tints.entry(p.clone()).or_insert_with(|| map_tint(p)).unwrap_or(kd),
                _ => kd,
            }
        })
        .collect();
    Ok(f)
}

/// Los materiales de un `.mtl`: nombre, `Kd` y `map_Kd` (`MtlMaterial.LoadMTL`).
fn read_mtl(path: &Path) -> Vec<(String, Mtl)> {
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    let text = String::from_utf8_lossy(&bytes);
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut out: Vec<(String, Mtl)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok[0] == "newmtl" {
            out.push((line[6..].trim().to_string(), Mtl::default()));
            continue;
        }
        let Some((_, m)) = out.last_mut() else { continue };
        match tok[0] {
            "Kd" => {
                let f = |i: usize, d: f64| tok.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(d);
                let r = f(1, 0.0);
                // "Kd 0.5" son los tres
                let (g, b) = (f(2, r), f(3, r));
                let c = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
                m.diffuse = (c(r) << 16) | (c(g) << 8) | c(b);
            }
            "map_Kd" => {
                m.map = Some(mtl_map(&tok, dir));
                m.map_scale = map_option(&tok, "-s", 1.0);
                m.map_offset = map_option(&tok, "-o", 0.0);
            }
            "map_d" => m.opacity_map = Some(mtl_map(&tok, dir)),
            "d" => m.opacity = num(&tok, 1, 1.0),
            "Tr" => m.opacity = 1.0 - num(&tok, 1, 0.0),
            "Ns" => m.shininess = num(&tok, 1, m.shininess),
            "Pr" => m.roughness = num(&tok, 1, m.roughness),
            "Pm" => m.metallic = num(&tok, 1, m.metallic),
            _ => {}
        }
    }
    out
}

fn num(tok: &[&str], i: usize, d: f32) -> f32 {
    tok.get(i).and_then(|x| x.parse::<f32>().ok()).unwrap_or(d)
}

/// La opción de un mapa y sus dos números (`MtlMapOption`), el archivo todavía después de ellos.
fn map_option(tok: &[&str], name: &str, d: f32) -> [f32; 2] {
    match tok.iter().position(|t| *t == name) {
        Some(i) if i + 2 < tok.len() - 1 => [num(tok, i + 1, d), num(tok, i + 2, d)],
        _ => [d, d],
    }
}

/// El archivo del mapa: el último token (las opciones pueden venir antes), las barras de Windows cambiadas; relativo al
/// `.mtl`, y si no está allí, su nombre junto al `.mtl` (rutas de otra máquina) (`MtlMap`).
fn mtl_map(tok: &[&str], dir: &Path) -> PathBuf {
    let s = tok[tok.len() - 1].replace('\\', "/");
    let p = if s.starts_with('/') { PathBuf::from(&s) } else { dir.join(&s) };
    if p.exists() {
        return p;
    }
    dir.join(Path::new(&s).file_name().unwrap_or_default())
}

/// El color promedio de una imagen, 16 x 16 puntos de ella (`AssetMesh.MapTint`); None si no se puede leer.
fn map_tint(path: &Path) -> Option<[f32; 3]> {
    let img = image::open(path).ok()?.to_rgb8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let mut s = [0f32; 3];
    for y in 0..16 {
        for x in 0..16 {
            let p = img.get_pixel(x * w / 16, y * h / 16);
            for k in 0..3 {
                s[k] += p[k] as f32 / 255.0;
            }
        }
    }
    Some(s.map(|x| x / 256.0))
}

// ---------------------------------------------------------------------------------------------------------------
// glTF (`glTF.Read`)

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

fn uri_bytes(uri: &str, dir: &Path) -> Vec<u8> {
    if uri.starts_with("data:") {
        return base64(uri.split_once(',').map(|x| x.1).unwrap_or(""));
    }
    std::fs::read(dir.join(uri.replace("%20", " "))).unwrap_or_default()
}

struct Gltf {
    json: Value,
    buffers: Vec<Vec<u8>>,
    dir: PathBuf,
}

impl Gltf {
    fn open(path: &Path) -> Result<Gltf, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let bad = || format!("{}: not a glTF file", path.display());
        let (json, bin): (Value, Option<Vec<u8>>) = if bytes.starts_with(b"glTF") {
            let jl = u32::from_le_bytes(bytes.get(12..16).ok_or_else(bad)?.try_into().unwrap()) as usize;
            let j = serde_json::from_slice(bytes.get(20..20 + jl).ok_or_else(bad)?).map_err(|e| e.to_string())?;
            let at = 20 + jl;
            let bin = (bytes.len() >= at + 8).then(|| {
                let bl = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
                bytes[at + 8..(at + 8 + bl).min(bytes.len())].to_vec()
            });
            (j, bin)
        } else {
            (serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?, None)
        };
        let dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let buffers = json["buffers"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|b| match b["uri"].as_str() {
                        Some(u) => uri_bytes(u, &dir),
                        None => bin.clone().unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Gltf { json, buffers, dir })
    }

    fn view_bytes(&self, k: usize) -> Option<&[u8]> {
        let v = &self.json["bufferViews"][k];
        let buf = self.buffers.get(v["buffer"].as_u64().unwrap_or(0) as usize)?;
        let start = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        buf.get(start..start + v["byteLength"].as_u64()? as usize)
    }

    /// Los valores de un accessor, y cuántos hacen un elemento.
    fn accessor(&self, k: usize) -> Option<(Vec<f64>, usize)> {
        let a = &self.json["accessors"][k];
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
        let v = &self.json["bufferViews"][a["bufferView"].as_u64()? as usize];
        let buf = self.buffers.get(v["buffer"].as_u64().unwrap_or(0) as usize)?;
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
    }

    /// La imagen de la textura `k`, decodificada.
    fn texture_image(&self, k: u64) -> Option<image::DynamicImage> {
        let src = self.json["textures"][k as usize]["source"].as_u64()?;
        let img = &self.json["images"][src as usize];
        let bytes = match (img["bufferView"].as_u64(), img["uri"].as_str()) {
            (Some(v), _) => self.view_bytes(v as usize)?.to_vec(),
            (None, Some(u)) => uri_bytes(u, &self.dir),
            _ => return None,
        };
        image::load_from_memory(&bytes).ok()
    }

    /// El color promedio de la imagen de la textura `k`, reducida a 8 x 8 (`glTF.TextureTint`).
    fn texture_tint(&self, k: u64) -> Option<[f32; 3]> {
        let img = self.texture_image(k)?.to_rgb8();
        let small = image::imageops::resize(&img, 8, 8, image::imageops::FilterType::Triangle);
        let mut s = [0f32; 3];
        for p in small.pixels() {
            for i in 0..3 {
                s[i] += p[i] as f32 / 255.0;
            }
        }
        Some(s.map(|x| x / 64.0))
    }

    /// El material `k` como lo dibuja Gambas sobre las UV (`glTF.ReadMaterials`, `Texture.ImportJson`, `Materials()`: una
    /// transmisión hace transparente a uno opaco).
    fn material(&self, path: &Path, k: usize) -> MeshMaterial {
        let c = &self.json["materials"][k];
        let pbr = &c["pbrMetallicRoughness"];
        let f = |v: &Value, d: f64| v.as_f64().unwrap_or(d) as f32;
        let mut factor = [1.0f32; 4];
        if let Some(a) = pbr["baseColorFactor"].as_array() {
            for (i, x) in a.iter().take(4).enumerate() {
                factor[i] = f(x, 1.0);
            }
        }
        let mode = c["alphaMode"].as_str().unwrap_or("OPAQUE");
        let light = f(&c["extensions"]["KHR_materials_transmission"]["transmissionFactor"], 0.0);
        if mode == "OPAQUE" {
            factor[3] = if light > 0.0 { 1.0 - 0.8 * light } else { 1.0 };
        }
        let name = match c["name"].as_str().filter(|n| !n.is_empty()) {
            Some(n) => n.to_string(),
            None => format!("{} {}", path.file_stem().unwrap_or_default().to_string_lossy(), k + 1),
        };
        MeshMaterial {
            name,
            map: pbr["baseColorTexture"]["index"].as_u64().map(|t| MapImage::Gltf(path.to_path_buf(), t)),
            opacity: None,
            factor,
            // los valores por omisión de glTF cuando no se dan
            metallic: f(&pbr["metallicFactor"], 1.0),
            roughness: f(&pbr["roughnessFactor"], 1.0),
            cutoff: if mode == "MASK" { f(&c["alphaCutoff"], 0.5) } else { 0.0 },
        }
    }

    /// El `KHR_texture_transform` del mapa de color del material `k`, como lo aplica `glx.MapTransform`: u, v a
    /// (c sx u + s sy v + ox, -s sx u + c sy v + oy).
    fn uv_transform(&self, k: Option<u64>) -> Option<[f32; 6]> {
        let t = &self.json["materials"][k? as usize]["pbrMetallicRoughness"]["baseColorTexture"]["extensions"]["KHR_texture_transform"];
        if !t.is_object() {
            return None;
        }
        let g = |a: &Value, i: usize, d: f64| a.get(i).and_then(Value::as_f64).unwrap_or(d);
        let r = t["rotation"].as_f64().unwrap_or(0.0);
        let (sx, sy) = (g(&t["scale"], 0, 1.0), g(&t["scale"], 1, 1.0));
        let (ox, oy) = (g(&t["offset"], 0, 0.0), g(&t["offset"], 1, 0.0));
        let (c, s) = (r.cos(), r.sin());
        Some([c * sx, s * sy, ox, -s * sx, c * sy, oy].map(|x| x as f32))
    }

    /// El color base de un material, o `DEFAULT_COLOR` (`glTF.MaterialColor`): el factor tal cual (la vista lo muestra así)
    /// por el promedio de su mapa.
    fn material_colour(&self, m: Option<u64>, tints: &mut HashMap<u64, Option<[f32; 3]>>) -> [f32; 3] {
        let Some(m) = m else { return rgb(DEFAULT_COLOR) };
        let pbr = &self.json["materials"][m as usize]["pbrMetallicRoughness"];
        if !pbr.is_object() {
            return rgb(DEFAULT_COLOR);
        }
        let mut f = [1.0f32; 3];
        if let Some(a) = pbr["baseColorFactor"].as_array() {
            for (i, x) in a.iter().take(3).enumerate() {
                f[i] = x.as_f64().unwrap_or(1.0) as f32;
            }
        }
        if let Some(t) = pbr["baseColorTexture"]["index"].as_u64() {
            if let Some(c) = *tints.entry(t).or_insert_with(|| self.texture_tint(t)) {
                for i in 0..3 {
                    f[i] *= c[i];
                }
            }
        } else if pbr.get("baseColorFactor").is_none() {
            return rgb(DEFAULT_COLOR);
        }
        f
    }
}

fn node_matrix(n: &Value) -> DMat4 {
    if let Some(m) = n["matrix"].as_array().filter(|m| m.len() == 16) {
        let f: Vec<f64> = m.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
        return DMat4::from_cols_slice(&f);
    }
    let g = |a: &Value, i: usize, d: f64| a.get(i).and_then(Value::as_f64).unwrap_or(d);
    let v3 = |k: &str, d: f64| {
        let a = &n[k];
        if a.is_array() { DVec3::new(g(a, 0, d), g(a, 1, d), g(a, 2, d)) } else { DVec3::splat(d) }
    };
    let r = &n["rotation"];
    let q = if r.is_array() { DQuat::from_xyzw(g(r, 0, 0.0), g(r, 1, 0.0), g(r, 2, 0.0), g(r, 3, 1.0)) } else { DQuat::IDENTITY };
    DMat4::from_scale_rotation_translation(v3("scale", 1.0), q, v3("translation", 0.0))
}

fn read_gltf(path: &Path, m: &mut AssetMesh) -> Result<(), String> {
    let g = Gltf::open(path)?;
    let j = &g.json;
    let mut tints = HashMap::new();
    let count = j["materials"].as_array().map_or(0, Vec::len);
    m.materials = (0..count).map(|k| g.material(path, k)).collect();
    let roots: Vec<u64> = j["scenes"][j["scene"].as_u64().unwrap_or(0) as usize]["nodes"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_else(|| (0..j["nodes"].as_array().map_or(0, |a| a.len() as u64)).collect());
    let mut stack: Vec<(u64, DMat4, usize)> = roots.into_iter().rev().map(|k| (k, DMat4::IDENTITY, 0)).collect();
    while let Some((k, parent, depth)) = stack.pop() {
        if depth > 64 {
            continue;
        }
        let n = &j["nodes"][k as usize];
        let mat = parent * node_matrix(n);
        for c in n["children"].as_array().into_iter().flatten().filter_map(Value::as_u64).rev() {
            stack.push((c, mat, depth + 1));
        }
        let Some(mi) = n["mesh"].as_u64() else { continue };
        for p in j["meshes"][mi as usize]["primitives"].as_array().into_iter().flatten() {
            primitive(&g, p, mat, &mut tints, m);
        }
    }
    Ok(())
}

/// Triángulos (también tiras y abanicos) y líneas (también tiras y lazos); los puntos se omiten (`ReadPrimitive`).
fn primitive(g: &Gltf, p: &Value, mat: DMat4, tints: &mut HashMap<u64, Option<[f32; 3]>>, m: &mut AssetMesh) {
    let mode = p["mode"].as_u64().unwrap_or(4);
    let Some((pos, 3)) = p["attributes"]["POSITION"].as_u64().and_then(|a| g.accessor(a as usize)) else { return };
    let n = pos.len() / 3;
    let idx: Vec<usize> = match p["indices"].as_u64().and_then(|a| g.accessor(a as usize)) {
        Some((i, _)) => i.into_iter().map(|x| x as usize).collect(),
        None => (0..n).collect(),
    };
    let mut order: Vec<usize> = Vec::new();
    let tri = match mode {
        4 => {
            order = idx;
            true
        }
        1 => {
            order = idx;
            false
        }
        5 => {
            for i in 0..idx.len().saturating_sub(2) {
                order.extend(if i % 2 == 0 { [idx[i], idx[i + 1], idx[i + 2]] } else { [idx[i + 1], idx[i], idx[i + 2]] });
            }
            true
        }
        6 => {
            for i in 1..idx.len().saturating_sub(1) {
                order.extend([idx[0], idx[i], idx[i + 1]]);
            }
            true
        }
        2 | 3 => {
            for i in 0..idx.len().saturating_sub(1) {
                order.extend([idx[i], idx[i + 1]]);
            }
            if mode == 2 && idx.len() > 2 {
                order.extend([idx[idx.len() - 1], idx[0]]);
            }
            false
        }
        _ => return,
    };
    let c = g.material_colour(p["material"].as_u64(), tints);
    // TEXCOORD_0 cuando está en decimales (0, 0 sin él)
    let uv = p["attributes"]["TEXCOORD_0"]
        .as_u64()
        .filter(|&a| g.json["accessors"][a as usize]["componentType"].as_u64() == Some(5126))
        .and_then(|a| g.accessor(a as usize))
        .filter(|(_, k)| *k == 2)
        .map(|x| x.0);
    let transform = g.uv_transform(p["material"].as_u64());
    let first = m.tris.len();
    let group = if tri { 3 } else { 2 };
    for chunk in order.chunks_exact(group) {
        // una esquina fuera de rango descarta su triángulo (Gambas omite el vértice, lo que correría el resto)
        if chunk.iter().any(|&i| i >= n) {
            continue;
        }
        for &i in chunk {
            let q = mat.transform_point3(DVec3::new(pos[i * 3], pos[i * 3 + 1], pos[i * 3 + 2]));
            let q = [q.x as f32, q.y as f32, q.z as f32];
            if tri {
                m.tris.push(q);
                m.colors.push(c);
                let t = uv.as_ref().and_then(|a| Some([*a.get(i * 2)? as f32, *a.get(i * 2 + 1)? as f32])).unwrap_or([0.0; 2]);
                m.uvs.push(match transform {
                    Some(x) => [x[0] * t[0] + x[1] * t[1] + x[2], x[3] * t[0] + x[4] * t[1] + x[5]],
                    None => t,
                });
            } else {
                m.lines.push(q);
                m.line_colors.push(c);
            }
        }
    }
    if let Some(k) = p["material"].as_u64().filter(|&k| (k as usize) < m.materials.len()) {
        if m.tris.len() > first {
            m.mapped.push((first, m.tris.len() - first, k as usize));
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// STL (`stl.LoadSTL`): binario o ASCII, en `DEFAULT_COLOR`

/// Una persona de pie, en metros y Y arriba sea lo que sea que digan la unidad y el eje.
fn read_person(path: &Path) -> Result<AssetMesh, String> {
    use crate::figure as fg;
    let p = fg::Person::load(path)?;
    let sk = fg::Skeleton::person();
    let colours = p.part_colours();
    let mut m = AssetMesh::default();
    for c in fg::mesh(&sk, &fg::Pose::rest(&sk), [0.0; 3], 0.0, p.height) {
        m.tris.push(c.pos);
        m.colors.push(colours[c.part.min(3)]);
    }
    m.make_box();
    Ok(m)
}

fn read_stl(path: &Path, m: &mut AssetMesh) -> Result<(), String> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let binary = b.len() >= 84 && {
        let n = u32::from_le_bytes(b[80..84].try_into().unwrap()) as usize;
        84 + n * 50 == b.len()
    };
    let c = rgb(DEFAULT_COLOR);
    if binary {
        let n = u32::from_le_bytes(b[80..84].try_into().unwrap()) as usize;
        for t in 0..n {
            let at = 84 + t * 50 + 12;
            for k in 0..3 {
                let f = |i: usize| f32::from_le_bytes(b[at + k * 12 + i * 4..at + k * 12 + i * 4 + 4].try_into().unwrap());
                m.tris.push([f(0), f(1), f(2)]);
                m.colors.push(c);
            }
        }
    } else {
        let text = String::from_utf8_lossy(&b);
        let mut corners = Vec::new();
        for line in text.lines() {
            let mut w = line.split_whitespace();
            if w.next() == Some("vertex") {
                let q: Vec<f32> = w.take(3).filter_map(|x| x.parse().ok()).collect();
                if q.len() == 3 {
                    corners.push([q[0], q[1], q[2]]);
                }
            }
        }
        for t in corners.chunks_exact(3) {
            m.tris.extend_from_slice(t);
            m.colors.extend([c; 3]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sumi-asset-mesh-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    #[test]
    fn obj_objects_materials_and_units() {
        let mtl = tmp("a.mtl");
        std::fs::write(&mtl, "newmtl red\nKd 1 0 0\nnewmtl grey\nKd 0.5\n").unwrap();
        let obj = tmp("a.obj");
        std::fs::write(
            &obj,
            "mtllib a.mtl\nv 0 0 0\nv 100 0 0\nv 100 100 0\nv 0 100 0\n\
             o First\ng ignored\nusemtl red\nf 1 2 3 4\n\
             o Second\nusemtl none\nf -4 -3 -2\nusemtl grey\nf 1 3 4\n",
        )
        .unwrap();
        assert_eq!(obj_objects(&obj).unwrap(), ["First", "Second"]);
        // cm, Z arriba: (100, 100, 0) cm -> (1, 0, -1) m
        let a = AssetMesh::load(&obj, "cm", "Z", "First").unwrap();
        assert_eq!(a.tris.len(), 6);
        assert_eq!(a.tris[2], [1.0, 0.0, -1.0]);
        assert_eq!(a.colors[0], [1.0, 0.0, 0.0]);
        let b = AssetMesh::load(&obj, "m", "Y", "Second").unwrap();
        // un material que no está en el .mtl es el color por omisión; "Kd 0.5" son los tres canales
        assert_eq!(b.colors[0], rgb(DEFAULT_COLOR));
        assert_eq!(b.colors[3], rgb(0x808080));
        assert_eq!(b.bounds, Some((DVec3::ZERO, DVec3::new(100.0, 100.0, 0.0))));
        assert!(AssetMesh::load(&obj, "m", "Y", "Third").is_err());
        assert_eq!(AssetMesh::load(&obj, "m", "Y", "").unwrap().tris.len(), 12);
    }

    #[test]
    fn gltf_triangles_lines_and_nodes() {
        // dos triángulos como una tira, un lazo de línea, el nodo movido 1 m arriba y escalado 2
        let mut bin: Vec<u8> = Vec::new();
        for p in [[0f32, 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]] {
            for x in p {
                bin.extend(x.to_le_bytes());
            }
        }
        let uri = format!("data:application/octet-stream;base64,{}", b64(&bin));
        let json = serde_json::json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0, "translation": [0, 1, 0], "scale": [2, 2, 2]}],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0}, "mode": 5, "material": 0},
                {"attributes": {"POSITION": 0}, "mode": 2}
            ]}],
            "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [0.5, 0.25, 1, 1]}}],
            "buffers": [{"byteLength": 48, "uri": uri}],
            "bufferViews": [{"buffer": 0, "byteLength": 48}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"}]
        });
        let f = tmp("a.gltf");
        std::fs::write(&f, json.to_string()).unwrap();
        let m = AssetMesh::load(&f, "m", "Y", "").unwrap();
        assert_eq!(m.tris.len(), 6);
        // el segundo triángulo de la tira girado, [i + 1, i, i + 2] = esquinas 2, 1, 3
        assert_eq!(&m.tris[3..6], &[[0., 3., 0.], [2., 1., 0.], [2., 3., 0.]]);
        assert_eq!(m.colors[0], [0.5, 0.25, 1.0]);
        assert_eq!(m.lines.len(), 8, "a loop of 4 is 4 segments");
        assert_eq!(m.line_colors[0], rgb(DEFAULT_COLOR));
        assert_eq!(m.bounds, Some((DVec3::new(0.0, 1.0, 0.0), DVec3::new(2.0, 3.0, 0.0))));
    }

    /// `LoadObj` y `Materials()`: una parte cuyo mapa existe es un rango de su material sobre las UV (v girada hacia abajo
    /// en la imagen, tras `-s` / `-o`), blanco con su `d`, su `Ns` como rugosidad, recortado por el verde de `map_d`.
    #[test]
    fn obj_maps_on_their_uvs() {
        image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255])).save(tmp("bark.png")).unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255])).save(tmp("cut.png")).unwrap();
        std::fs::write(
            tmp("t.mtl"),
            "newmtl Bark\nKd 0.8 0.8 0.8\nNs 250\nd 0.5\nmap_Kd -s 1 -1 1 -o 0 1 0 C:\\maps\\bark.png\nmap_d cut.png\n\
             newmtl Plain\nKd 1 0 0\nnewmtl Lost\nmap_Kd nowhere.png\n",
        )
        .unwrap();
        let obj = tmp("t.obj");
        std::fs::write(
            &obj,
            "mtllib t.mtl\nv 0 0 0\nv 1 0 0\nv 1 1 0\nvt 0.25 0.75\nvt 1 0\nvt 0 1\n\
             usemtl Plain\nf 1/1 2/2 3/3\nusemtl Bark\nf 1/1 2/2 3/3\nusemtl Lost\nf 1/1 2/2 3/3\nusemtl Bark\nf 1 2 3\n",
        )
        .unwrap();
        let m = AssetMesh::load(&obj, "m", "Y", "").unwrap();
        assert_eq!(m.uvs.len(), 12);
        // sin mapa: v girada; -s 1 -1 -o 0 1: 1 - (-v + 1) = v
        assert_eq!((m.uvs[0], m.uvs[3]), ([0.25, 0.25], [0.25, 0.75]));
        assert_eq!(m.uvs[9], [0.0, 0.0], "a corner without vt is at 0, 1 of the .obj, -s / -o making it 0, 0");
        // las dos partes Bark son un material; Plain, y Lost cuyo mapa no está, son colores
        assert_eq!(m.mapped, [(3, 3, 0), (9, 3, 0)]);
        assert_eq!(m.materials.len(), 1);
        let b = &m.materials[0];
        assert_eq!(b.name, "Bark");
        assert_eq!(b.factor, [1.0, 1.0, 1.0, 0.5], "the map alone, with its d");
        assert!((b.roughness - (1.0 - 0.25f32.sqrt())).abs() < 1e-6, "{}", b.roughness);
        assert_eq!(b.cutoff, 0.5);
        let img = b.image().unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [200, 100, 50, 255], "map_d's green is the alpha");
        let avg = [200.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0];
        assert!(m.colors[3].iter().zip(avg).all(|(a, b)| (a - b).abs() < 1e-5), "the plain view: the map's average");
    }

    /// glTF: TEXCOORD_0 con el KHR_texture_transform del material, MASK, los valores por omisión de glTF.
    #[test]
    fn gltf_materials_on_their_uvs() {
        let mut bin: Vec<u8> = Vec::new();
        for x in [0f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1.] {
            bin.extend(x.to_le_bytes());
        }
        let uri = format!("data:application/octet-stream;base64,{}", b64(&bin));
        let png = {
            let mut c = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 0])).write_to(&mut c, image::ImageFormat::Png).unwrap();
            format!("data:image/png;base64,{}", b64(c.get_ref()))
        };
        let json = serde_json::json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "material": 0},
                {"attributes": {"POSITION": 0}}
            ]}],
            "materials": [{"name": "Leaf", "alphaMode": "MASK", "alphaCutoff": 0.3,
                "pbrMetallicRoughness": {"baseColorFactor": [1, 0.5, 1, 1], "baseColorTexture": {"index": 0,
                    "extensions": {"KHR_texture_transform": {"offset": [0.5, 0], "scale": [2, 2]}}}}}],
            "textures": [{"source": 0}], "images": [{"uri": png}],
            "buffers": [{"byteLength": 60, "uri": uri}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 24}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                          {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2"}]
        });
        let f = tmp("m.gltf");
        std::fs::write(&f, json.to_string()).unwrap();
        let m = AssetMesh::load(&f, "m", "Y", "").unwrap();
        assert_eq!(m.mapped, [(0, 3, 0)], "the primitive without a material isn't");
        // (u, v) * 2 + (0,5, 0)
        assert_eq!(&m.uvs[..3], &[[0.5, 0.0], [2.5, 0.0], [0.5, 2.0]]);
        assert_eq!(m.uvs[3], [0.0, 0.0]);
        let l = &m.materials[0];
        assert_eq!((l.name.as_str(), l.factor, l.metallic, l.roughness, l.cutoff), ("Leaf", [1.0, 0.5, 1.0, 1.0], 1.0, 1.0, 0.3));
        assert_eq!(l.image().unwrap().get_pixel(1, 1).0, [10, 20, 30, 0]);
        assert_eq!(l.map, Some(MapImage::Gltf(f.clone(), 0)));
    }

    fn b64(b: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in b.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..=c.len() {
                s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        while s.len() % 4 != 0 {
            s.push('=');
        }
        s
    }

    #[test]
    fn stl_and_the_placeholder() {
        let f = tmp("a.stl");
        std::fs::write(&f, "solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1000 0 0\nvertex 0 1000 0\nendloop\nendfacet\nendsolid\n").unwrap();
        let m = AssetMesh::load(&f, "mm", "Z", "").unwrap();
        assert_eq!(m.tris, [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]]);
        let p = AssetMesh::placeholder();
        assert!(p.missing);
        assert_eq!(p.tris.len(), 36);
        assert_eq!(p.bounds, Some((DVec3::new(-0.5, 0.0, -0.5), DVec3::new(0.5, 1.0, 0.5))));
        assert_eq!(p.colors[0], [1.0, 0.0, 1.0]);
    }
}
