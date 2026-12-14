//! sumi-2d's files, ported from GambasCAD's `Dxf/dxf.module` and `Json/JsonFile.module`.
//!
//! GambasCAD's `.gcd` is its own JSON (`"format": "GambasCAD"`), not the old sumi-designer `.gcd`
//! that `sumi-file` reads: the `format` key tells them apart.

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

/// Writes the drawing as a DXF file (AutoCAD 2010).
pub fn write_dxf(path: &Path, drawing: &Drawing) -> Result<(), Error> {
    std::fs::write(path, writer::write(drawing))?;
    Ok(())
}

/// The drawing as DXF text.
pub fn dxf_string(drawing: &Drawing) -> String {
    writer::write(drawing)
}

/// Reads a GambasCAD `.gcd` file into a new drawing.
pub fn read_gcd(path: &Path) -> Result<Loaded, Error> {
    gcd::read(&std::fs::read(path)?)
}

/// A drawing read from a file, and what the user should hear about it (layers created, entities left out...).
pub struct Loaded {
    pub drawing: Drawing,
    pub warnings: Vec<String>,
}

/// Reads a DXF file into a new drawing.
pub fn read_dxf(path: &Path) -> Result<Loaded, Error> {
    let tags = tags::read(&std::fs::read(path)?)?;
    Ok(reader::read(&tags, path.parent()))
}

/// Reads a DXF from memory; image files are looked for only where the file says.
pub fn read_dxf_bytes(bytes: &[u8]) -> Result<Loaded, Error> {
    let tags = tags::read(bytes)?;
    Ok(reader::read(&tags, None))
}
