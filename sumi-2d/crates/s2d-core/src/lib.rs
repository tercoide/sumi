//! sumi-2d's drawing, ported from GambasCAD (`~/GambasCAD/.src/Drawing`).
//!
//! The drawing owns everything: entities, layers, styles and blocks refer to each other by handle or name,
//! never by reference (Gambas' `pLayer`, `Container`, `Children`).
//!
//! Units and conventions:
//! * points are `DVec3`: GambasCAD is 2D and its math stays in XY, but the files carry Z (elevation) and a
//!   round trip must keep it;
//! * angles are radians everywhere; the DXF reader and writer convert the ones the file has in degrees;
//! * colours are AutoCAD colour indexes as Gambas keeps them: 0 ByBlock, 1..255, 256 ByLayer;
//! * line widths as `Lineweights`: hundredths of a mm, -1 ByLayer, -2 ByBlock, -3 Default.

pub mod color;
pub mod corner;
pub mod curves;
pub mod drawing;
pub mod entity;
pub mod explode;
pub mod blocks;
pub mod chunks;
pub mod boundary;
pub mod dimension;
pub mod patterns;
pub mod pdf;
pub mod plot_pens;
pub mod print;
pub mod props;
pub mod sheets;
pub mod geometry;
pub mod grips;
pub mod lff;
pub mod library;
pub mod lineweights;
pub mod ocs;
pub mod tables;
pub mod text;
pub mod snap;
pub mod text_layout;
pub mod transform;
pub mod ttf;

pub use drawing::{Block, Drawing, Settings, Sheet};
pub use entity::{Entity, EntityKind};

/// A DXF handle: the id of an entity, table record or object, unique in the drawing (Gambas' `id`, hexadecimal
/// in the file). 0 = none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Handle(pub u64);

/// Group codes and values the program doesn't use, kept as they came so that writing the file gives them back
/// (Gambas' `View.sData`, `Viewport.sData`, the objects section).
pub type RawRecord = Vec<(i32, String)>;
