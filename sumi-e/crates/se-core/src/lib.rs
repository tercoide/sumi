//! sumi-e's design on top of the suite's shared project file (`sumi_file`, read and written with sumi-e's
//! version line by `sumi_file::sumie`). The Gambas reference is `~/sumi-e` (frozen); the port's plan is
//! `docs/port-notes/sumi-e.md`.

pub mod asset_lib;
pub mod boolean;
pub mod design;
pub mod draw;
pub mod edit;
pub use sumi_geom::figure;
pub mod isolation;
pub mod json;
pub mod models;
pub mod material;
pub mod measure;
pub mod own;
pub mod meshedit;
pub mod procedural;
pub mod project;
pub mod scene;
pub mod scene_rows;
pub mod stl;
pub mod nurbs;
pub mod sound;
pub mod text3d;
pub mod texture;
pub mod texture_import;

pub use design::SceneData;
pub use project::Design;
