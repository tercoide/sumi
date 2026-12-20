//! estru3D core: structural model, units, material library and `.ce5` I/O.
//!
//! Port of the Gambas3 program estru3D (Ing Martin P Cristia). The Gambas code
//! remains the reference implementation: both programs are run on the same
//! files and their outputs compared (see `docs/COMPARISON.md`).

pub mod ce5;
pub mod edit;
pub mod fem;
pub mod mesh;
pub mod loads;
pub mod materials;
pub mod model;
pub mod profiles;
pub mod project;
pub mod regions;
pub mod shapes;
pub mod staad;
pub mod units;

pub use materials::{Material, MaterialLibrary};
pub use model::*;
