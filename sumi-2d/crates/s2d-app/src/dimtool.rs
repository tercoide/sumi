//! Dibujar cotas (la barra de cotas de Gambas: `cadDIMENSION_*.NewParameter` a través de `cadEntityBuilder`).
//!
//! Cada tipo toma puntos, que se muestran al mover el mouse, y entra en el dibujo con su bloque (un paso de deshacer):
//! - Lineal: los dos puntos medidos, luego dónde va la línea de cota; horizontal o vertical según ese lugar (Horizontal
//!   y Vertical lo fijan). Continuar y Línea base parten de la última cota lineal o alineada: un punto, el siguiente
//!   medido (continuar: desde su segundo punto, sobre su línea; línea base: desde su primer punto, DIMDLI más afuera).
//! - Alineada: como la lineal, con la línea paralela a los dos puntos.
//! - Radio: el centro, un punto en la curva, dónde va el texto. Diámetro: igual, con el punto opuesto también.
//! - Angular y Longitud de arco: el vértice, un punto en cada lado, por dónde va el arco.
//! - Ordenada: el origen, el punto medido, el extremo de la guía (más arriba o abajo que al costado: mide X).
//!
//! Enter termina sin una cota.

use glam::DVec2;
use s2d_core::dimension;
use s2d_core::entity::{Dimension, DimensionKind};
use s2d_core::{Entity, EntityKind, Handle};

use crate::doc::Doc;
use crate::tools::{Input, Job, Tool};
use crate::i18n::tr;

/// Cotas lineales: cómo se elige el ángulo (los modos de construcción de Gambas).
pub const MODE_AUTO: i32 = 0;
pub const MODE_HORIZONTAL: i32 = 1;
pub const MODE_VERTICAL: i32 = 2;
/// El ángulo ya está fijado (continuar, línea base)
const MODE_FIXED: i32 = 3;
pub const MODE_CONTINUE: i32 = 10;
pub const MODE_BASELINE: i32 = 20;

/// El tipo y el modo de construcción de cada herramienta de cotas.
pub fn kind_of(tool: Tool) -> Option<(DimensionKind, i32)> {
    Some(match tool {
        Tool::DimLinear => (DimensionKind::Linear, MODE_AUTO),
        Tool::DimHorizontal => (DimensionKind::Linear, MODE_HORIZONTAL),
        Tool::DimVertical => (DimensionKind::Linear, MODE_VERTICAL),
        Tool::DimContinue => (DimensionKind::Linear, MODE_CONTINUE),
        Tool::DimBaseline => (DimensionKind::Linear, MODE_BASELINE),
        Tool::DimAligned => (DimensionKind::Aligned, MODE_AUTO),
        Tool::DimAngular => (DimensionKind::Angular3Point, MODE_AUTO),
        Tool::DimArc => (DimensionKind::Arc, MODE_AUTO),
        Tool::DimRadius => (DimensionKind::Radius, MODE_AUTO),
        Tool::DimDiameter => (DimensionKind::Diameter, MODE_AUTO),
        Tool::DimOrdinate => (DimensionKind::Ordinate, MODE_AUTO),
        _ => return None,
    })
}

/// La cota que se dibuja.
#[derive(Debug, Clone)]
pub struct DimBuild {
    pub entity: Entity,
    pub mode: i32,
    /// Continuar o línea base, desde la última cota: su línea ya está fijada
    pub continued: bool,
}

impl DimBuild {
    // Una cota nueva con el estilo actual (o el primero del dibujo si el actual no existe).
    pub fn new(tool: Tool, doc: &Doc) -> Option<DimBuild> {
        let (kind, mode) = kind_of(tool)?;
        let st = &doc.drawing.settings.current_dim_style;
        let style = if st.is_empty() || !doc.drawing.dim_styles.contains_key(st) { doc.drawing.dim_styles.keys().next().cloned().unwrap_or("standard".into()) } else { st.clone() };
        let d = dimension::new_dimension(kind, &style);
        let entity = doc.new_entity(Handle(0), EntityKind::Dimension(d));
        Some(DimBuild { entity, mode, continued: false })
    }

    // La cota que lleva la entidad (siempre la lleva un DimBuild).
    fn dim(&mut self) -> &mut Dimension {
        match &mut self.entity.kind {
            EntityKind::Dimension(d) => d,
            _ => unreachable!("a DimBuild holds a DIMENSION"),
        }
    }

    fn get(&self) -> &Dimension {
        match &self.entity.kind {
            EntityKind::Dimension(d) => d,
            _ => unreachable!("a DimBuild holds a DIMENSION"),
        }
    }
}

impl Job {
    /// El aviso de una herramienta de cotas.
    pub fn dim_prompt(&self) -> String {
        let kind = self.dim.as_ref().map(|b| b.get().kind);
        let what = match (kind, self.step) {
            (Some(DimensionKind::Linear), "point1") if matches!(self.dim.as_ref().map(|b| b.mode), Some(MODE_CONTINUE | MODE_BASELINE)) => "next point",
            (Some(DimensionKind::Linear | DimensionKind::Aligned), "point1") => "first point",
            (Some(DimensionKind::Linear | DimensionKind::Aligned), "point2") => "second point",
            (Some(DimensionKind::Linear | DimensionKind::Aligned), _) => "dimension line location",
            (Some(DimensionKind::Radius | DimensionKind::Diameter), "point1") => "center",
            (Some(DimensionKind::Radius | DimensionKind::Diameter), "point2") => "point on the curve",
            (Some(DimensionKind::Radius | DimensionKind::Diameter), _) => "text location",
            (Some(DimensionKind::Angular3Point | DimensionKind::Arc), "point1") => "vertex of the angle",
            (Some(DimensionKind::Angular3Point | DimensionKind::Arc), "point2") => "point on first side",
            (Some(DimensionKind::Angular3Point | DimensionKind::Arc), "point3") => "point on second side",
            (Some(DimensionKind::Angular3Point | DimensionKind::Arc), _) => "arc location",
            (Some(DimensionKind::Ordinate), "point1") => "origin",
            (Some(DimensionKind::Ordinate), "point2") => "point to measure",
            (Some(DimensionKind::Ordinate), _) => "leader end",
            _ => "",
        };
        format!("{}: {what}", self.tool.name())
    }

    // Una entrada de la cota: un punto (clic o escrito) la avanza; Enter vacío la termina; al completarse se agrega con su bloque.
    pub(crate) fn dim_input(&mut self, doc: &mut Doc, input: Input, mouse: Option<DVec2>) -> Result<(), String> {
        let p = match input {
            Input::Point(p) => p,
            Input::Text(t) if t.trim().is_empty() => {
                self.step = "done";
                return Ok(());
            }
            Input::Text(t) => crate::tools::parse_point(&t, self.points.last().copied(), mouse)?,
            Input::Picked { .. } => return Ok(()),
        };
        self.points.push(p);
        if self.dim_point(doc, p, true)? {
            let Some(b) = self.dim.take() else { return Ok(()) };
            let mut e = b.entity;
            e.handle = doc.drawing.new_handle();
            let block = dimension::new_block(&mut doc.drawing, &mut e);
            doc.edit_with_blocks("Dimension", vec![], vec![], vec![e], block.into_iter().collect());
            self.step = "done";
        }
        Ok(())
    }

    /// Las partes que tendría la cota con el mouse en `m` (se muestran mientras se dibuja).
    pub fn dim_preview(&self, doc: &Doc, m: DVec2) -> Vec<Entity> {
        let mut j = self.clone();
        if j.dim.is_none() || j.step == "point1" {
            return vec![];
        }
        if j.dim_point(doc, m, false).is_err() {
            return vec![];
        }
        j.dim.as_ref().and_then(|b| dimension::build(&doc.drawing, &b.entity)).map_or(vec![], |(_, parts)| parts)
    }

    /// Un punto para la cota (`NewParameter`); `definitive`: dado, si no sólo donde está el mouse. Verdadero cuando la
    /// cota está completa.
    fn dim_point(&mut self, doc: &Doc, p: DVec2, definitive: bool) -> Result<bool, String> {
        let step = self.step;
        let Some(b) = self.dim.as_mut() else { return Ok(true) };
        let kind = b.get().kind;
        let same = |a: DVec2, c: DVec2| (a - c).abs().max_element() <= 1e-9;
        let z = 0.0;
        let set = |b: &mut DimBuild, k: usize, q: DVec2| b.dim().points[k] = q.extend(z);
        let pt = |b: &DimBuild, k: usize| b.get().points[k].truncate();
        match kind {
            DimensionKind::Linear | DimensionKind::Aligned => {
                let mut step = step;
                // continuar o línea base: desde la última cota lineal o alineada
                if kind == DimensionKind::Linear && step == "point1" && matches!(b.mode, MODE_CONTINUE | MODE_BASELINE) {
                    match last_linear(doc) {
                        Some(last) => {
                            let EntityKind::Dimension(l) = &last.kind else { unreachable!() };
                            let angle = line_angle(l);
                            let st = dimension::style_of(&doc.drawing, l);
                            let scale = if st.dimscale <= 0.0 { 1.0 } else { st.dimscale };
                            let continue_mode = b.mode == MODE_CONTINUE;
                            let d = b.dim();
                            d.rotation = angle;
                            d.style = l.style.clone();
                            d.overrides = l.overrides.clone();
                            if continue_mode {
                                d.points[3] = l.points[4];
                                d.points[0] = l.points[0];
                            } else {
                                d.points[3] = l.points[3];
                                // la nueva línea de cota, más afuera
                                let mut n = DVec2::from_angle(angle).perp();
                                if (l.points[0] - l.points[3]).truncate().dot(n) < 0.0 {
                                    n = -n;
                                }
                                d.points[0] = l.points[0] + (n * st.dimdli * scale).extend(0.0);
                            }
                            b.mode = MODE_FIXED;
                            b.continued = true;
                            step = "point2";
                        }
                        None => {
                            b.mode = MODE_AUTO;
                            b.continued = false;
                        }
                    }
                }
                match step {
                    "point1" => {
                        for k in [3, 4, 0] {
                            set(b, k, p);
                        }
                        if definitive {
                            self.step = "point2";
                        }
                    }
                    "point2" => {
                        set(b, 4, p);
                        if !b.continued {
                            set(b, 0, p);
                        }
                        set_angle(b);
                        if definitive {
                            self.step = "point2";
                            if same(pt(b, 3), pt(b, 4)) {
                                return Err(tr("The two points are the same"));
                            }
                            if b.continued {
                                return Ok(true);
                            }
                            self.step = "point3";
                        }
                    }
                    _ => {
                        set(b, 0, p);
                        set_angle(b);
                        return Ok(definitive);
                    }
                }
            }
            DimensionKind::Radius | DimensionKind::Diameter => {
                let diameter = kind == DimensionKind::Diameter;
                // el centro: 10 para un radio; para un diámetro sólo mientras se dibuja (12)
                let ck = if diameter { 2 } else { 0 };
                match step {
                    "point1" => {
                        set(b, ck, p);
                        set(b, 5, p);
                        set(b, 0, p);
                        if definitive {
                            self.step = "point2";
                        }
                    }
                    "point2" => {
                        set(b, 5, p);
                        if diameter {
                            let c = pt(b, 2);
                            set(b, 0, 2.0 * c - p);
                        }
                        b.dim().user_text_position = false;
                        if definitive {
                            if same(pt(b, ck), p) {
                                return Err(tr("The point is on the center"));
                            }
                            self.step = "point3";
                        }
                    }
                    _ => {
                        set(b, 1, p);
                        b.dim().user_text_position = true;
                        return Ok(definitive);
                    }
                }
            }
            DimensionKind::Angular3Point | DimensionKind::Arc => match step {
                "point1" => {
                    for k in [5, 3, 4, 0] {
                        set(b, k, p);
                    }
                    if definitive {
                        self.step = "point2";
                    }
                }
                "point2" => {
                    set(b, 3, p);
                    set(b, 4, p);
                    if definitive {
                        if same(p, pt(b, 5)) {
                            return Err(tr("The point is on the vertex"));
                        }
                        self.step = "point3";
                    }
                }
                "point3" => {
                    set(b, 4, p);
                    // el arco por ahora, a medio camino
                    let mid = (pt(b, 3) + p) / 2.0;
                    set(b, 0, mid);
                    if definitive {
                        let (v1, v2) = (pt(b, 3) - pt(b, 5), p - pt(b, 5));
                        if same(p, pt(b, 5)) || (v1.perp_dot(v2).abs() <= 1e-12 && v1.dot(v2) > 0.0) {
                            return Err(tr("The two sides are the same line"));
                        }
                        self.step = "point4";
                    }
                }
                _ => {
                    set(b, 0, p);
                    return Ok(definitive);
                }
            },
            DimensionKind::Ordinate => match step {
                "point1" => {
                    for k in [0, 3, 4] {
                        set(b, k, p);
                    }
                    if definitive {
                        self.step = "point2";
                    }
                }
                "point2" => {
                    set(b, 3, p);
                    set(b, 4, p);
                    if definitive {
                        self.step = "point3";
                    }
                }
                _ => {
                    set(b, 4, p);
                    // más arriba o abajo que al costado: una guía vertical, mide X
                    let v = p - pt(b, 3);
                    b.dim().ordinate_x = v.y.abs() >= v.x.abs();
                    return Ok(definitive);
                }
            },
            DimensionKind::LargeRadial => return Ok(true),
        }
        Ok(false)
    }
}

/// El ángulo de una cota lineal según su modo (`SetAngle`); una alineada toma el de sus puntos.
fn set_angle(b: &mut DimBuild) {
    if b.get().kind != DimensionKind::Linear {
        return;
    }
    let mode = b.mode;
    let d = b.dim();
    let (p0, p3, p4) = (d.points[0].truncate(), d.points[3].truncate(), d.points[4].truncate());
    d.rotation = match mode {
        MODE_HORIZONTAL => 0.0,
        MODE_VERTICAL => std::f64::consts::FRAC_PI_2,
        MODE_AUTO => {
            // según dónde está la línea respecto de los puntos
            let (lo, hi) = (p3.min(p4), p3.max(p4));
            let out_x = p0.x < lo.x || p0.x > hi.x;
            let out_y = p0.y < lo.y || p0.y > hi.y;
            if out_x && !out_y {
                std::f64::consts::FRAC_PI_2
            } else if out_y && !out_x {
                0.0
            } else if (p3.x - p4.x).abs() >= (p3.y - p4.y).abs() {
                0.0
            } else {
                std::f64::consts::FRAC_PI_2
            }
        }
        _ => d.rotation,
    };
}

/// El ángulo de la línea de una cota lineal o alineada.
fn line_angle(d: &Dimension) -> f64 {
    if d.kind == DimensionKind::Aligned {
        let v = (d.points[4] - d.points[3]).truncate();
        return v.y.atan2(v.x);
    }
    d.rotation
}

/// La última cota lineal o alineada de la hoja (el `Drawing.LastDimension` de Gambas).
fn last_linear(doc: &Doc) -> Option<Entity> {
    let b = doc.drawing.blocks.get(&doc.sheet_block())?;
    b.entities.values().rev().find(|e| matches!(&e.kind, EntityKind::Dimension(d) if matches!(d.kind, DimensionKind::Linear | DimensionKind::Aligned))).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2d_core::Drawing;

    fn click(job: &mut Job, doc: &mut Doc, x: f64, y: f64) -> Result<(), String> {
        job.input(doc, Input::Point(DVec2::new(x, y)), None, 1.0)
    }

    fn dims(doc: &Doc) -> Vec<Dimension> {
        let b = &doc.drawing.blocks[&doc.sheet_block()];
        b.entities.values().filter_map(|e| if let EntityKind::Dimension(d) = &e.kind { Some(d.clone()) } else { None }).collect()
    }

    #[test]
    fn linear_then_continued_and_baseline() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let mut job = Job::start(Tool::DimLinear, Some(&doc));
        assert_eq!(job.step, "point1");
        click(&mut job, &mut doc, 0.0, 0.0).unwrap();
        assert!(click(&mut job, &mut doc, 0.0, 0.0).is_err(), "the same point");
        click(&mut job, &mut doc, 20.0, 3.0).unwrap();
        assert!(!job.dim_preview(&doc, DVec2::new(10.0, 10.0)).is_empty());
        click(&mut job, &mut doc, 10.0, 10.0).unwrap();
        assert!(job.done());
        let d = &dims(&doc)[0];
        assert_eq!((d.rotation, d.measure), (0.0, 20.0));
        assert!(doc.drawing.blocks.contains_key(&d.block));
        // continuar: un punto, desde el segundo de la última, sobre su línea
        let mut job = Job::start(Tool::DimContinue, Some(&doc));
        click(&mut job, &mut doc, 35.0, 0.0).unwrap();
        assert!(job.done());
        let d = &dims(&doc)[1];
        assert_eq!((d.points[3].x, d.measure, d.points[0].y), (20.0, 15.0, 10.0));
        // línea base: desde el primer punto de la última (la continuada), más afuera
        let mut job = Job::start(Tool::DimBaseline, Some(&doc));
        click(&mut job, &mut doc, 50.0, 0.0).unwrap();
        let d = &dims(&doc)[2];
        assert_eq!((d.points[3].x, d.measure), (20.0, 30.0));
        assert!(d.points[0].y > 10.0);
        // vertical: sea cual sea el lugar
        let mut job = Job::start(Tool::DimVertical, Some(&doc));
        for (x, y) in [(0.0, 0.0), (20.0, 3.0), (10.0, 30.0)] {
            click(&mut job, &mut doc, x, y).unwrap();
        }
        assert_eq!(dims(&doc)[3].measure, 3.0);
        doc.undo();
        assert_eq!(dims(&doc).len(), 3);
    }

    #[test]
    fn radius_angle_and_ordinate_tools() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let run = |tool: Tool, doc: &mut Doc, pts: &[(f64, f64)]| {
            let mut job = Job::start(tool, Some(doc));
            for (x, y) in pts {
                click(&mut job, doc, *x, *y).unwrap();
            }
            assert!(job.done(), "{tool:?}");
        };
        run(Tool::DimRadius, &mut doc, &[(0.0, 0.0), (5.0, 0.0), (20.0, 5.0)]);
        run(Tool::DimDiameter, &mut doc, &[(0.0, 0.0), (5.0, 0.0), (20.0, 5.0)]);
        run(Tool::DimAngular, &mut doc, &[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (5.0, 5.0)]);
        run(Tool::DimArc, &mut doc, &[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (5.0, 5.0)]);
        run(Tool::DimOrdinate, &mut doc, &[(0.0, 0.0), (12.0, 3.0), (12.0, 20.0)]);
        let m: Vec<f64> = dims(&doc).iter().map(|d| (d.measure * 1000.0).round() / 1000.0).collect();
        assert_eq!(m, [5.0, 10.0, 90.0, 15.708, 12.0]);
        assert!(dims(&doc)[4].ordinate_x);
    }
}
