//! Cada herramienta manejada como la manejan el mouse y el teclado: clics (`Input::Point`), texto escrito, Enter y los
//! picks de un paso de selección. Cada guion es el flujo de la herramienta como lo vive el usuario; la prueba verifica
//! que termina, qué agrega y que nada se rechaza. `docs/port-notes/sumi-2d-flows.md` es la tabla hecha con ellos.

use glam::DVec2;
use s2d_core::Drawing;

use crate::doc::Doc;
use crate::tools::{self, Input, Job, Tool};

// Un paso del guion de un flujo.
#[derive(Clone, Copy, Debug)]
enum A {
    /// Un clic
    P(f64, f64),
    /// Texto escrito
    T(&'static str),
    /// Enter / clic derecho
    E,
    /// Seleccionar todo, y luego Enter (el paso de selección)
    All,
    /// Clic en la entidad i en un punto (un paso que toma el primer pick)
    Pk(usize, f64, f64),
    /// Una ventana para la selección de Stretch, y luego Enter
    Win(f64, f64, f64, f64),
}
use A::*;

/// El dibujo base: una línea 0 (0,0)-(10,0), una línea 1 (5,-5)-(5,5), un círculo 2 en (20,0) r 3, una polilínea 3
fn base() -> Doc {
    let mut doc = Doc::new(Drawing::blank(), None);
    let mut add = |name: &str, k| tools::add(&mut doc, name, k);
    add("Line", tools::line(DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0)).unwrap());
    add("Line", tools::line(DVec2::new(5.0, -5.0), DVec2::new(5.0, 5.0)).unwrap());
    add("Circle", tools::circle(DVec2::new(20.0, 0.0), DVec2::new(23.0, 0.0)).unwrap());
    add("Polyline", tools::polyline(&[DVec2::new(0.0, 10.0), DVec2::new(5.0, 12.0), DVec2::new(10.0, 10.0)]).unwrap());
    doc
}

// Cuántas entidades hay en la hoja actual.
fn count(doc: &Doc) -> i64 {
    doc.drawing.blocks[&doc.sheet_block()].entities.len() as i64
}

/// Corre un guion; Ok((entidades agregadas, último paso)) o el primer rechazo.
fn run(tool: Tool, script: &[A]) -> Result<(i64, bool), String> {
    let mut doc = base();
    let handles: Vec<_> = doc.drawing.blocks[&doc.sheet_block()].entities.keys().cloned().collect();
    let before = count(&doc);
    tools::prepare(tool, &mut doc);
    let mut job = Job::start(tool, Some(&doc));
    for (i, a) in script.iter().enumerate() {
        let mouse = Some(DVec2::new(1.0, 1.0));
        let r = match *a {
            P(x, y) => job.input(&mut doc, Input::Point(DVec2::new(x, y)), mouse, 1.0),
            T(s) => job.input(&mut doc, Input::Text(s.into()), mouse, 1.0),
            E => job.input(&mut doc, Input::Text(String::new()), mouse, 1.0),
            All => {
                doc.select_all();
                job.input(&mut doc, Input::Text(String::new()), mouse, 1.0)
            }
            Pk(n, x, y) => {
                doc.selection = [handles[n]].into_iter().collect();
                let at = DVec2::new(x, y);
                job.input(&mut doc, Input::Picked { at, center: at }, Some(at), 1.0)
            }
            Win(a, b, c, d) => {
                job.note_window(DVec2::new(a, b), DVec2::new(c, d));
                job.input(&mut doc, Input::Text(String::new()), mouse, 1.0)
            }
        };
        r.map_err(|e| format!("step {i} {a:?} (asking {:?}): {e}", job.step))?;
    }
    Ok((count(&doc) - before, job.done()))
}

/// herramienta, su flujo, lo que agrega, y si termina sola al final del guion
const FLOWS: &[(Tool, &[A], i64, bool)] = &[
    (Tool::Line, &[P(0.0, 20.0), P(10.0, 20.0), P(10.0, 30.0), E], 2, true),
    (Tool::Polyline, &[P(0.0, 20.0), P(10.0, 20.0), P(10.0, 30.0), E], 1, true),
    (Tool::Circle, &[P(0.0, 20.0), P(3.0, 20.0)], 1, true),
    (Tool::Arc, &[P(0.0, 20.0), P(2.0, 20.0), P(2.0, 20.0), P(0.0, 22.0)], 1, true),
    (Tool::Arc3, &[P(0.0, 20.0), P(1.0, 21.0), P(2.0, 20.0)], 1, true),
    (Tool::Rectangle, &[P(0.0, 20.0), P(4.0, 23.0)], 1, true),
    (Tool::Polygon, &[T("5"), P(0.0, 20.0), P(3.0, 20.0)], 1, true),
    (Tool::Ellipse, &[P(0.0, 20.0), P(4.0, 20.0), E, E, E], 1, true),
    (Tool::Point, &[P(1.0, 1.0), P(2.0, 2.0), E], 2, true),
    (Tool::Erase, &[All], -4, true),
    (Tool::Move, &[All, P(0.0, 0.0), P(1.0, 1.0)], 0, true),
    (Tool::Copy, &[All, P(0.0, 0.0), P(0.0, 40.0), E], 4, true),
    (Tool::Rotate, &[All, P(0.0, 0.0), T("90")], 0, true),
    (Tool::Scale, &[All, P(0.0, 0.0), T("2")], 0, true),
    (Tool::Mirror, &[All, P(0.0, 0.0), P(0.0, 1.0), T("N")], 0, true),
    (Tool::Offset, &[T("1"), Pk(0, 2.0, 0.0), P(2.0, 3.0), E], 1, true),
    (Tool::Trim, &[E, Pk(0, 2.0, 0.0), E], 0, true),
    (Tool::Break, &[Pk(0, 3.0, 0.0), P(3.0, 0.0)], 1, true),
    (Tool::Divide, &[Pk(0, 3.0, 0.0), P(2.0, 0.0), P(4.0, 0.0)], 1, true),
    (Tool::Fillet, &[T("1"), Pk(0, 2.0, 0.0), Pk(1, 5.0, 3.0)], 1, true),
    (Tool::Chamfer, &[T("1"), Pk(0, 2.0, 0.0), Pk(1, 5.0, 3.0)], 1, true),
    (Tool::Explode, &[Pk(3, 2.0, 11.0)], 1, true),
    (Tool::Array, &[All, T("O"), T("2"), T("5"), T("2"), T("5")], 12, true),
    (Tool::Stretch, &[Win(-1.0, -1.0, 11.0, 1.0), P(0.0, 0.0), P(0.0, 2.0)], 0, true),
    (Tool::Ruler, &[P(0.0, 0.0), P(3.0, 4.0), E], 0, true),
    (Tool::Protractor, &[P(1.0, 0.0), P(0.0, 0.0), P(0.0, 1.0), E], 0, true),
    (Tool::Area, &[P(0.0, 0.0), P(4.0, 0.0), P(4.0, 3.0), E], 0, true),
    (Tool::DimLinear, &[P(0.0, 0.0), P(10.0, 0.0), P(5.0, -3.0)], 1, true),
    (Tool::DimAligned, &[P(0.0, 0.0), P(10.0, 5.0), P(5.0, -3.0)], 1, true),
    (Tool::DimHorizontal, &[P(0.0, 0.0), P(10.0, 5.0), P(5.0, -3.0)], 1, true),
    (Tool::DimVertical, &[P(0.0, 0.0), P(10.0, 5.0), P(15.0, 3.0)], 1, true),
    (Tool::DimAngular, &[P(0.0, 0.0), P(5.0, 0.0), P(0.0, 5.0), P(3.0, 3.0)], 1, true),
    (Tool::DimRadius, &[P(20.0, 0.0), P(23.0, 0.0), P(26.0, 2.0)], 1, true),
    (Tool::DimDiameter, &[P(20.0, 0.0), P(23.0, 0.0), P(26.0, 2.0)], 1, true),
    (Tool::DimOrdinate, &[P(0.0, 0.0), P(4.0, 6.0), P(4.0, 9.0)], 1, true),
    (Tool::DimArc, &[P(0.0, 0.0), P(5.0, 0.0), P(0.0, 5.0), P(3.0, 3.0)], 1, true),
    (Tool::Ray, &[P(0.0, 20.0), P(1.0, 21.0), E], 1, true),
    (Tool::Spline, &[P(0.0, 20.0), P(3.0, 23.0), P(6.0, 20.0), E], 1, true),
    (Tool::Solid, &[P(0.0, 20.0), P(4.0, 20.0), P(0.0, 23.0), P(4.0, 23.0)], 1, true),
    (Tool::Face3d, &[P(0.0, 20.0), P(4.0, 20.0), P(4.0, 23.0), P(0.0, 23.0), E], 1, true),
    (Tool::MLine, &[P(0.0, 20.0), P(10.0, 20.0), E], 1, true),
    (Tool::Leader, &[P(0.0, 20.0), P(5.0, 25.0), E, T("note")], 2, true),
    (Tool::MultiLeader, &[P(0.0, 20.0), P(5.0, 25.0), E, T("note")], 1, true),
    (Tool::Attdef, &[P(0.0, 20.0), E, T("TAG"), E, T("val")], 1, true),
    (Tool::Text3d, &[P(0.0, 20.0), T("2"), E, T("hi")], 1, true),
    (Tool::SelectPoly, &[P(-1.0, -6.0), P(11.0, -6.0), P(11.0, 6.0), E], 0, true),
];

#[test]
fn every_tool_ends_with_the_mouse_and_the_keyboard() {
    let mut bad = Vec::new();
    for (tool, script, added, ends) in FLOWS {
        match run(*tool, script) {
            Ok((n, done)) if n == *added && done == *ends => {}
            Ok((n, done)) => bad.push(format!("{}: added {n} (expected {added}), done {done}", tool.name())),
            Err(e) => bad.push(format!("{}: {e}", tool.name())),
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}
