//! Lectura y escritura: `JsonFile.LoadFileNow`, `SaveFile`, `SavePlain` y `ProjectPack`.
//!
//! JSON plano, gzip (`.designer-projz`, reconocido por sus primeros bytes sea cual sea el nombre) y el paquete
//! (`.designer-projx`, un tar.gz con el proyecto en su nivel superior y los archivos que usa). Los archivos se escriben
//! en `<name>.part` y se renombran, así un lector nunca ve la mitad de uno.

use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::{Map, Value};

use crate::model::Project;
use crate::{
    upgrade, Error, Result, FILE_EXTENSION, FILE_FORMAT, FILE_VERSION, OLD_EXTENSION,
    PACK_EXTENSION, SUMI_EXTENSION, SUMI_FORMAT, ZIP_EXTENSION,
};

/// Cómo se guarda un archivo de proyecto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Gzip,
    Pack,
}

impl Kind {
    /// Por extensión, como lo elige `JsonFile.SaveFile`.
    pub fn of(path: &Path) -> Kind {
        match ext(path).as_str() {
            PACK_EXTENSION => Kind::Pack,
            ZIP_EXTENSION => Kind::Gzip,
            _ => Kind::Plain,
        }
    }
}

fn ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

/// `JsonFile.IsProjectFile`
pub fn is_project_file(path: &Path) -> bool {
    is_own_file(path) || matches!(ext(path).as_str(), SUMI_EXTENSION | OLD_EXTENSION)
}

/// `JsonFile.IsOwnFile`: se guarda tal cual (los otros piden un nombre nuevo).
pub fn is_own_file(path: &Path) -> bool {
    matches!(
        ext(path).as_str(),
        FILE_EXTENSION | ZIP_EXTENSION | PACK_EXTENSION
    )
}

/// Lo que encontró una carga además del proyecto.
#[derive(Debug, Clone)]
pub struct LoadInfo {
    /// El `"version"` del archivo (1 si falta).
    pub version: i64,
    pub kind: Kind,
}

impl LoadInfo {
    /// `JsonFile.LoadedIsNewer`: igual se abre, con una advertencia.
    pub fn is_newer(&self) -> bool {
        self.version > FILE_VERSION
    }
}

/// Lee un archivo de proyecto de cualquier tipo. Un paquete se lee en memoria; [`unpack`] pone sus archivos en una carpeta.
pub fn load(path: &Path) -> Result<(Project, LoadInfo)> {
    let bytes = fs::read(path)?;
    if Kind::of(path) == Kind::Pack {
        let json = pack_project(&bytes)?;
        let (p, mut info) = load_bytes(&json)?;
        info.kind = Kind::Pack;
        return Ok((p, info));
    }
    load_bytes(&bytes)
}

/// Lee un proyecto de JSON plano o comprimido con gzip.
pub fn load_bytes(bytes: &[u8]) -> Result<(Project, LoadInfo)> {
    let (text, kind) = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut s = Vec::new();
        GzDecoder::new(bytes).read_to_end(&mut s)?;
        (s, Kind::Gzip)
    } else {
        (bytes.to_vec(), Kind::Plain)
    };
    let mut data: Map<String, Value> = serde_json::from_slice(&text)?;
    let format = data.get("format").and_then(Value::as_str).unwrap_or("");
    if format != FILE_FORMAT && format != SUMI_FORMAT && format != "gambascad" && !format.is_empty()
    {
        return Err(Error::Format(format.into()));
    }
    let version = data.get("version").and_then(Value::as_i64).unwrap_or(1);
    upgrade::upgrade(&mut data, version);
    let mut project: Project = serde_json::from_value(Value::Object(data))?;
    upgrade::upgrade_classes(&mut project, version);
    project.version = version;
    Ok((project, LoadInfo { version, kind }))
}

/// Guarda por extensión: `.designer-projz` comprimido, `.designer-projx` rechazado (usar [`save_pack`], que necesita la
/// lista de archivos que usa el diseño), si no JSON plano. El archivo dice `FILE_FORMAT` y `FILE_VERSION`.
pub fn save(path: &Path, project: &Project) -> Result<()> {
    let json = to_json(project)?;
    let bytes = match Kind::of(path) {
        Kind::Plain => json.into_bytes(),
        Kind::Gzip => gzip(json.as_bytes())?,
        Kind::Pack => return save_pack(path, project, &[]),
    };
    write_atomic(path, &bytes)
}

/// El paquete: el proyecto como `<name>.designer-proj` más `files` (ruta dentro del paquete, archivo en el disco): los
/// mapas de las texturas bajo `textures/<folder>/`, los archivos de los Assets de malla bajo su `SourceName`.
pub fn save_pack(path: &Path, project: &Project, files: &[(String, PathBuf)]) -> Result<()> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("project");
    let json = to_json(project)?;
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::new(6)));
    let mut header = tar::Header::new_gnu();
    header.set_size(json.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(
        &mut header,
        format!("{stem}.{FILE_EXTENSION}"),
        json.as_bytes(),
    )?;
    for (inner, src) in files {
        // dentro del paquete siempre con '/', sea cual sea el sistema
        tar.append_path_with_name(src, inner.replace('\\', "/"))?;
    }
    let bytes = tar.into_inner()?.finish()?;
    write_atomic(path, &bytes)
}

/// Abre un paquete en `dir` y devuelve la ruta del proyecto allí (`ProjectPack.Unpack`).
pub fn unpack(path: &Path, dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let mut ar = tar::Archive::new(GzDecoder::new(File::open(path)?));
    let mut found = None;
    for entry in ar.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.to_string_lossy().replace('\\', "/");
        // unpack_in rechaza los nombres que escapan de dir
        if !entry.unpack_in(dir)? {
            continue;
        }
        if !name.contains('/') && is_project_file(Path::new(&name)) && found.is_none() {
            found = Some(dir.join(&name));
        }
    }
    found.ok_or(Error::EmptyPack)
}

fn pack_project(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut ar = tar::Archive::new(GzDecoder::new(bytes));
    for entry in ar.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.to_string_lossy().replace('\\', "/");
        if !name.contains('/') && is_project_file(Path::new(&name)) {
            let mut v = Vec::new();
            entry.read_to_end(&mut v)?;
            return Ok(v);
        }
    }
    Err(Error::EmptyPack)
}

fn gzip(b: &[u8]) -> Result<Vec<u8>> {
    let mut z = GzEncoder::new(Vec::new(), Compression::new(6));
    z.write_all(b)?;
    Ok(z.finish()?)
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    {
        let mut f = BufWriter::new(File::create(&part)?);
        f.write_all(bytes)?;
        f.flush()?;
    }
    // en Windows rename no reemplaza un archivo existente
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(&part, path)?;
    Ok(())
}

/// La versión que escribe un guardado: la actual, ya que cada paso de `Upgrade` se hace al cargar (ver
/// [`upgrade`](crate::upgrade)); lo que queda a las clases de Gambas no va por versión (la marca `_deextrude`, las
/// partes desde las capas, `"data"`). Un archivo más nuevo conserva la suya.
pub fn written_version(loaded: i64) -> i64 {
    loaded.max(FILE_VERSION)
}

/// El JSON como lo dispone `SavePlain`: una clave de nivel superior por línea y cada entidad en su propia línea, así dos
/// versiones de un proyecto se comparan línea a línea.
pub fn to_json(project: &Project) -> Result<String> {
    let mut p = project.clone();
    p.format = FILE_FORMAT.into();
    p.version = written_version(project.version);
    if p.version == FILE_VERSION {
        // lo que hace Gambas al cargar y escribe al guardar: los arreglos de los elementos pasan a "data"
        for m in p.models.iter_mut() {
            m.entities.iter_mut().for_each(crate::Entity::upgrade_data);
        }
        for a in p.assets.iter_mut() {
            a.entities.iter_mut().for_each(crate::Entity::upgrade_data);
        }
    }
    let Value::Object(top) = serde_json::to_value(&p)? else {
        unreachable!()
    };
    write_top(&top)
}

/// Escribe el objeto de nivel superior de un proyecto: una clave por línea, las entidades de cada Modelo y Asset una por línea.
pub(crate) fn write_top(top: &Map<String, Value>) -> Result<String> {
    let mut out = String::from("{\n");
    let n = top.len();
    for (i, (k, v)) in top.iter().enumerate() {
        out.push_str(&serde_json::to_string(k)?);
        out.push_str(": ");
        match (k.as_str(), v) {
            ("Models" | "Assets", Value::Array(list)) => {
                out.push_str("[\n");
                for (j, c) in list.iter().enumerate() {
                    write_container(&mut out, c)?;
                    if j + 1 < list.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push(']');
            }
            _ => out.push_str(&serde_json::to_string(v)?),
        }
        if i + 1 < n {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("}\n");
    Ok(out)
}

fn write_container(out: &mut String, c: &Value) -> Result<()> {
    let Some(obj) = c.as_object() else {
        out.push_str(&serde_json::to_string(c)?);
        return Ok(());
    };
    let mut head = obj.clone();
    let Some(Value::Array(entities)) = head.shift_remove("entities") else {
        out.push_str(&serde_json::to_string(c)?);
        return Ok(());
    };
    let h = serde_json::to_string(&head)?;
    out.push_str(&h[..h.len() - 1]);
    if !head.is_empty() {
        out.push(',');
    }
    out.push_str("\"entities\": [\n");
    for (i, e) in entities.iter().enumerate() {
        out.push_str(&serde_json::to_string(e)?);
        if i + 1 < entities.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]}");
    Ok(())
}
