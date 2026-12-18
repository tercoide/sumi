//! El dibujo de sumi-2d, portado de GambasCAD (`~/GambasCAD/.src/Drawing`).
//!
//! El dibujo es dueño de todo: las entidades, las capas, los estilos y los bloques se refieren entre sí por
//! handle o por nombre, nunca por referencia (los `pLayer`, `Container` y `Children` de Gambas).
//!
//! Unidades y convenciones:
//! * los puntos son `DVec3`: GambasCAD es 2D y su matemática queda en XY, pero los archivos traen Z (elevación)
//!   y una ida y vuelta debe conservarla;
//! * los ángulos son radianes en todas partes; el lector y el escritor de DXF convierten los que el archivo
//!   trae en grados;
//! * los colores son índices de color de AutoCAD como los guarda Gambas: 0 PorBloque, 1..255, 256 PorCapa;
//! * los anchos de línea como `Lineweights`: centésimas de mm, -1 PorCapa, -2 PorBloque, -3 Por defecto.

// Un módulo por tema del dibujo: las entidades y sus tablas, la geometría que se dibuja, las herramientas que
// cortan y copian (curves, corner, transform), el texto, la impresión y la biblioteca de bloques.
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

// Lo que casi todos los demás crates necesitan a mano.
pub use drawing::{Block, Drawing, Settings, Sheet};
pub use entity::{Entity, EntityKind};

/// Un handle de DXF: el id de una entidad, registro de tabla u objeto, único en el dibujo (el `id` de Gambas,
/// en hexadecimal en el archivo). 0 = ninguno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Handle(pub u64);

/// Códigos de grupo y valores que el programa no usa, guardados como llegaron para que al escribir el archivo
/// se devuelvan (el `View.sData`, `Viewport.sData` y la sección de objetos de Gambas).
pub type RawRecord = Vec<(i32, String)>;
