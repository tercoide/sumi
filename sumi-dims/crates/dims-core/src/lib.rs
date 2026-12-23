//! sumi-dims: takes what sumi-struct3d calculated and produces the reinforcement and the joints under the rules of
//! a country.
//!
//! * [`code`]: a *code set* is data (JSON-serialisable): the country's concrete, steel and bolting parameters. The
//!   formulas live in [`rebar`] and [`joints`] and read their constants from the code set, so a new country is a new
//!   data set (and, where its formulas differ, a new function chosen by the set's `family`).
//! * [`rebar`]: development, laps, hooks, bar selection and the detail of a beam span.
//! * [`joints`]: bolts, fillet welds and a single-plate shear connection.
//! * [`steel`]: from the solver's end forces and reactions to a shear tab at each beam end and a base plate at each column.
//! * [`dxf`], [`draw`]: a plain DXF writer and the drawings of the beams, tabs, end plates and base plates (1:1, mm).
//! * [`bridge`]: from `e3d-design`'s results to the detail of every beam span.
//!
//! Units: N, mm, MPa, unless a function says otherwise.

pub mod analysis;
pub mod bending;
pub mod bridge;
pub mod check;
pub mod code;
pub mod columns;
pub mod draw;
pub mod dxf;
pub mod joints;
pub mod project;
pub mod revision;
pub mod rebar;
pub mod report;
pub mod rules;
pub mod schedule;
pub mod section;
pub mod steel;

pub use code::{CodeSet, Family};
