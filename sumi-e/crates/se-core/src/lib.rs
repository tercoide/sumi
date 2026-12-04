//! sumi-e's design on top of the suite's shared project file (`sumi_file`, read and written with sumi-e's
//! version line by `sumi_file::sumie`). The Gambas reference is `~/sumi-e` (frozen); the port's plan is
//! `docs/port-notes/sumi-e.md`.

pub mod design;
pub mod draw;
pub mod edit;
pub mod json;
pub mod project;
pub mod scene;
pub mod texture;

pub use design::SceneData;
pub use project::Design;
