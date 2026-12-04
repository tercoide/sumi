//! sumi-designer project files.
//!
//! The Gambas reference is `.src/Json/JsonFile.module` and `ProjectPack.module` in sumi-designer.
//! A project is one JSON object; the tables and entities are typed where the port already uses them and
//! everything else is kept as it came (`extra` maps, `serde_json::Value`), so reading and writing a file
//! loses nothing even before every class is ported.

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

/// `JsonFile.FileFormat`: the old name is kept so that nothing existing moves.
pub const FILE_FORMAT: &str = "designer-e";
/// `JsonFile.SumiFormat`: a sumi-e project opens too.
pub const SUMI_FORMAT: &str = "sumi-e";
/// `JsonFile.FileVersion`: the newest version this port understands.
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
