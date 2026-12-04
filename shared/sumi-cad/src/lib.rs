//! Editing shared by sumi-designer and sumi-e (one copy, a fix reaches both):
//! - [`history`]: the changes to a Model's entities and their Undo / Redo;
//! - [`xform`]: moving, turning, scaling and mirroring entities as each Gambas class does it (`Transform`);
//! - [`select`]: which entities a window or a crossing box on the screen takes (`ScreenSelect`).

pub mod history;
pub mod select;
pub mod xform;

pub use history::{apply, Change, History, Target};
