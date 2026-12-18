//! Los archivos de sumi-2d, portados del `Dxf/dxf.module` y el `Json/JsonFile.module` de GambasCAD.
//!
//! El `.gcd` de GambasCAD es su propio JSON (`"format": "GambasCAD"`), no el viejo `.gcd` de sumi-designer que lee
//! `sumi-file`: la clave `format` los distingue.

// Los módulos: lectura y escritura de DXF (tags, header, tables, entities, objects, hatch, reader, writer), .gcd
// (gcd, gcd_write), SVG (svg) y DWG (dwg).
pub mod dwg;
mod entities;
pub mod gcd;
pub mod gcd_write;
mod hatch;
mod header;
mod objects;
mod reader;
pub mod svg;
mod tables;
mod writer;
pub mod tags;

use std::path::Path;

use s2d_core::Drawing;

/// Los errores al leer o escribir archivos.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("binary DXF files are not supported")]
    Binary,
    #[error("not a DXF file: group code {0:?} at tag {1}")]
    BadCode(String, usize),
    #[error(".gcd: {0}")]
    Gcd(String),
}

/// Escribe el dibujo como archivo DXF (AutoCAD 2010).
pub fn write_dxf(path: &Path, drawing: &Drawing) -> Result<(), Error> {
    std::fs::write(path, writer::write(drawing))?;
    Ok(())
}

/// El dibujo como texto DXF.
pub fn dxf_string(drawing: &Drawing) -> String {
    writer::write(drawing)
}

/// Lee un archivo `.gcd` de GambasCAD a un dibujo nuevo.
pub fn read_gcd(path: &Path) -> Result<Loaded, Error> {
    gcd::read(&std::fs::read(path)?)
}

/// Un dibujo leído de un archivo, y lo que el usuario debe saber de él (capas creadas, entidades omitidas...).
pub struct Loaded {
    pub drawing: Drawing,
    pub warnings: Vec<String>,
}

/// Lee un archivo DXF a un dibujo nuevo (primero los tags, luego el lector arma el dibujo).
pub fn read_dxf(path: &Path) -> Result<Loaded, Error> {
    let tags = tags::read(&std::fs::read(path)?)?;
    Ok(reader::read(&tags, path.parent()))
}

/// Lee un DXF desde memoria; las imágenes se buscan sólo donde dice el archivo.
pub fn read_dxf_bytes(bytes: &[u8]) -> Result<Loaded, Error> {
    let tags = tags::read(bytes)?;
    Ok(reader::read(&tags, None))
}
