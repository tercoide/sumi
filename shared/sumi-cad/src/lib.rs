//! Edición compartida por sumi-designer y sumi-e (una sola copia, una corrección llega a ambos):
//! - [`history`]: los cambios a las entidades de un Modelo y su Deshacer / Rehacer;
//! - [`xform`]: mover, girar, escalar y reflejar entidades como lo hace cada clase de Gambas (`Transform`);
//! - [`select`]: qué entidades toma una ventana o una caja de cruce en la pantalla (`ScreenSelect`).

pub mod history;
pub mod select;
pub mod xform;

pub use history::{apply, Change, History, Target};
