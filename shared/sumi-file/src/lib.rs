//! Archivos de proyecto de sumi-designer.
//!
//! La referencia de Gambas es `.src/Json/JsonFile.module` y `ProjectPack.module` en sumi-designer.
//! Un proyecto es un objeto JSON; las tablas y entidades están tipadas donde el port ya las usa y todo lo demás se
//! conserva como vino (mapas `extra`, `serde_json::Value`), así que leer y escribir un archivo no pierde nada ni
//! siquiera antes de portar todas las clases.

pub mod data;
pub mod drawing;
pub mod entity;
pub mod gambas_json;
pub mod io;
pub mod library;
pub mod pack;
pub mod sumie;
pub mod model;
mod serde_util;
pub mod upgrade;

pub use data::ElementData;
pub use entity::Entity;
pub use io::{load, load_bytes, save, Kind};
pub use model::{Asset, Model, Project};

/// `JsonFile.FileFormat`: se conserva el nombre viejo para que nada de lo existente se mueva.
pub const FILE_FORMAT: &str = "designer-e";
/// `JsonFile.SumiFormat`: también se abre un proyecto de sumi-e.
pub const SUMI_FORMAT: &str = "sumi-e";
/// `JsonFile.FileVersion`: la versión más nueva que entiende este port.
pub const FILE_VERSION: i64 = 49;

pub const FILE_EXTENSION: &str = "designer-proj";
pub const ZIP_EXTENSION: &str = "designer-projz";
pub const PACK_EXTENSION: &str = "designer-projx";
pub const SUMI_EXTENSION: &str = "sumi-proj";
pub const OLD_EXTENSION: &str = "gcd";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not a sumi-designer project: format {0:?}")]
    Format(String),
    #[error("the package has no project in it")]
    EmptyPack,
}

pub type Result<T> = std::result::Result<T, Error>;
