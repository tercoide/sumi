//! The command box of the status bar (`Config.oAlias`, the words of `Cmd`): a word and Enter starts that tool or
//! shape, as it does in Gambas sumi-e's command line. The long forms and the short aliases both work (`L` or `line`,
//! `ff` or `offset`). The words that only the assistant's bridge used (JSON arguments) are not here.

use se_core::draw::Shape;
use sumi_geom::meshbool::Op;

use crate::edit::Kind;

/// What a word asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    Draw(Shape),
    Tool(Kind),
    Boolean(Op),
    Weld,
    Undo,
    Redo,
    /// SELECT ALL
    SelectAll,
    Layers,
    Properties,
    Grid,
}

/// The command for a word; None when it is none.
pub fn resolve(text: &str) -> Option<Cmd> {
    let w = text.trim().to_lowercase();
    let w = w.trim_start_matches('_');
    Some(match w {
        "line" | "l" => Cmd::Draw(Shape::Line),
        "circle" | "cc" => Cmd::Draw(Shape::Circle),
        "arc" | "a" => Cmd::Draw(Shape::Arc),
        "rectang" | "rectangle" | "re" => Cmd::Draw(Shape::Rectangle),
        "pline" | "polyline" | "pp" => Cmd::Draw(Shape::Polyline),
        "polygon" | "pol" => Cmd::Draw(Shape::Polygon),
        "ellipse" | "el" => Cmd::Draw(Shape::Ellipse),
        "spline" | "spl" => Cmd::Draw(Shape::Spline),
        "point" | "po" => Cmd::Draw(Shape::Point),
        "text" | "3dtext" | "dt" => Cmd::Draw(Shape::Text),
        "mesh" => Cmd::Draw(Shape::Mesh),
        "nurbs" | "nurbssurface" => Cmd::Draw(Shape::Nurbs),
        "nurbsfit" => Cmd::Tool(Kind::NurbsFit),
        "shell" => Cmd::Tool(Kind::Shell),
        "ray" => Cmd::Draw(Shape::Ray),
        "3dface" | "3f" => Cmd::Draw(Shape::Face3d),
        "dimlinear" | "dimlin" => Cmd::Draw(Shape::DimLinear),
        "dimaligned" | "dimali" => Cmd::Draw(Shape::DimAligned),
        "parallelepiped" | "ppp" => Cmd::Draw(Shape::Parallelepiped),
        "sphere" | "sph" => Cmd::Draw(Shape::Sphere),
        "torus" | "tor" => Cmd::Draw(Shape::Torus),
        "capsule" => Cmd::Draw(Shape::Capsule),
        "move" | "m" => Cmd::Tool(Kind::Move),
        "copy" | "c" | "co" => Cmd::Tool(Kind::Copy),
        "rotate" | "rr" => Cmd::Tool(Kind::Rotate),
        "scale" | "sc" => Cmd::Tool(Kind::Scale),
        "mirror" | "mn" => Cmd::Tool(Kind::Mirror),
        "erase" | "e" | "delete" => Cmd::Tool(Kind::Erase),
        "fillet" | "f" => Cmd::Tool(Kind::Fillet),
        "chamfer" | "cha" => Cmd::Tool(Kind::Chamfer),
        "offset" | "ff" => Cmd::Tool(Kind::Offset),
        "explode" | "x" => Cmd::Tool(Kind::Explode),
        "array" | "ar" => Cmd::Tool(Kind::Array),
        "divide" | "div" => Cmd::Tool(Kind::Divide),
        "break" | "bg" => Cmd::Tool(Kind::Break),
        "trim" | "cut" | "tr" => Cmd::Tool(Kind::Trim),
        "stretch" | "s" => Cmd::Tool(Kind::Stretch),
        "revolve" | "rev" => Cmd::Tool(Kind::Revolve),
        "sweep" => Cmd::Tool(Kind::Sweep),
        "pushpull" | "pp3" => Cmd::Tool(Kind::PushPull),
        "area" => Cmd::Tool(Kind::Area),
        "paint" => Cmd::Tool(Kind::Paint),
        "distance" | "dist" | "di" => Cmd::Tool(Kind::Ruler),
        "angle" | "ang" => Cmd::Tool(Kind::Protractor),
        "selectbox" | "volume" => Cmd::Tool(Kind::SelectBox),
        "union" => Cmd::Boolean(Op::Union),
        "subtract" => Cmd::Boolean(Op::Subtract),
        "intersect" => Cmd::Boolean(Op::Intersect),
        "weld" => Cmd::Weld,
        "undo" | "u" => Cmd::Undo,
        "redo" => Cmd::Redo,
        "select all" | "selectall" | "all" => Cmd::SelectAll,
        "layer" | "layers" | "lk" => Cmd::Layers,
        "props" | "properties" | "ch" | "matchprop" | "sd" => Cmd::Properties,
        "grid" => Cmd::Grid,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_and_short_words_mean_the_same() {
        for (a, b) in [("L", "line"), ("ff", "OFFSET"), ("_undo", "u"), ("bg", "break"), ("x", "explode")] {
            assert_eq!(resolve(a), resolve(b), "{a} {b}");
            assert!(resolve(a).is_some());
        }
        assert_eq!(resolve("union"), Some(Cmd::Boolean(Op::Union)));
        assert_eq!(resolve("nonsense"), None);
    }
}
