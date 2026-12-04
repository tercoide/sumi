//! Tools: drawing (line, polyline, circle, arc, rectangle, polygon, ellipse, point) and editing (erase, move, copy, rotate, scale, mirror), as Gambas'
//! `ToolsBase` and its tools. Each tool is in a named step (`step`, Gambas' `ExpectedParam`); a click gives a
//! point, the command line gives text (a point "x,y", a relative one "@dx,dy", a number, a letter), Enter and the
//! right click give empty text, which takes the default or ends. Editing tools ask for a selection first when
//! there is none ("select"): clicks and windows select, Enter goes on.

use glam::{DVec2, DVec3};
use std::f64::consts::TAU;

use s2d_core::entity::{Arc, Circle, Ellipse, Line, LwPolyline, LwVertex, Point};
use s2d_core::transform::Similarity;
use s2d_core::{lineweights, Entity, EntityKind, Handle};

use crate::doc::Doc;

/// Coordinates beyond this are refused (Gambas' `gcd.MaxCoordinate`).
pub const MAX_COORDINATE: f64 = 1e9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Select,
    Line,
    Polyline,
    Circle,
    Arc,
    Arc3,
    Rectangle,
    Polygon,
    Ellipse,
    Point,
    Erase,
    Move,
    Copy,
    Rotate,
    Scale,
    Mirror,
}

impl Tool {
    pub const ALL: [Tool; 16] = [
        Tool::Select,
        Tool::Line,
        Tool::Polyline,
        Tool::Circle,
        Tool::Arc,
        Tool::Arc3,
        Tool::Rectangle,
        Tool::Polygon,
        Tool::Ellipse,
        Tool::Point,
        Tool::Erase,
        Tool::Move,
        Tool::Copy,
        Tool::Rotate,
        Tool::Scale,
        Tool::Mirror,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Line => "Line",
            Tool::Polyline => "Polyline",
            Tool::Circle => "Circle",
            Tool::Arc => "Arc",
            Tool::Arc3 => "Arc 3P",
            Tool::Rectangle => "Rectangle",
            Tool::Polygon => "Polygon",
            Tool::Ellipse => "Ellipse",
            Tool::Point => "Point",
            Tool::Erase => "Erase",
            Tool::Move => "Move",
            Tool::Copy => "Copy",
            Tool::Rotate => "Rotate",
            Tool::Scale => "Scale",
            Tool::Mirror => "Mirror",
        }
    }

    /// The tool a typed command names (AutoCAD's names and short forms).
    pub fn from_command(s: &str) -> Option<Tool> {
        Some(match s.trim().to_uppercase().as_str() {
            "LINE" | "L" => Tool::Line,
            "PLINE" | "PL" | "POLYLINE" => Tool::Polyline,
            "CIRCLE" | "C" => Tool::Circle,
            "ARC" | "A" => Tool::Arc,
            "ARC3" | "3P" => Tool::Arc3,
            "RECTANG" | "RECTANGLE" | "REC" => Tool::Rectangle,
            "POLYGON" | "POL" => Tool::Polygon,
            "ELLIPSE" | "EL" => Tool::Ellipse,
            "POINT" | "PO" => Tool::Point,
            "ERASE" | "E" | "DELETE" => Tool::Erase,
            "MOVE" | "M" => Tool::Move,
            "COPY" | "CO" | "CP" => Tool::Copy,
            "ROTATE" | "RO" => Tool::Rotate,
            "SCALE" | "SC" => Tool::Scale,
            "MIRROR" | "MI" => Tool::Mirror,
            "SELECT" => Tool::Select,
            _ => return None,
        })
    }
}

/// A tool at work.
#[derive(Debug, Clone, Default)]
pub struct Job {
    pub tool: Tool,
    /// The named step: what the tool waits for
    pub step: &'static str,
    /// The points given
    pub points: Vec<DVec2>,
    /// Copy: several copies
    multiple: bool,
    /// Mirror: the angle of its line, once given; Arc: its start angle
    angle: f64,
    /// Arc: its radius; Ellipse: the ratio of its axes; Polygon: its sides
    value: f64,
}

/// What a tool was given.
pub enum Input {
    Point(DVec2),
    /// Typed text; "" is Enter (or a right click)
    Text(String),
}

impl Job {
    /// Starts a tool: editing tools ask for a selection when there is none.
    pub fn start(tool: Tool, doc: Option<&Doc>) -> Job {
        let step = match tool {
            Tool::Select => "",
            Tool::Line | Tool::Polyline => "first",
            Tool::Circle | Tool::Arc | Tool::Ellipse => "center",
            Tool::Arc3 | Tool::Rectangle => "first",
            Tool::Polygon => "sides",
            Tool::Point => "point",
            _ if doc.is_none_or(|d| d.selection.is_empty()) => "select",
            Tool::Erase => "select",
            Tool::Mirror => "first",
            _ => "base",
        };
        Job { tool, step, ..Default::default() }
    }

    /// The last point given, for the perpendicular snap.
    pub fn last_point(&self) -> Option<DVec2> {
        self.points.last().copied()
    }

    /// Ended (it goes back to selecting).
    pub fn done(&self) -> bool {
        self.step == "done"
    }

    /// Clicks select (the Select tool, or a tool's selection step).
    pub fn selecting(&self) -> bool {
        self.tool == Tool::Select || self.step == "select"
    }

    /// Clicks are points for the tool.
    pub fn wants_points(&self) -> bool {
        !self.selecting() && self.step != "keep"
    }

    /// What the status bar asks.
    pub fn prompt(&self, mouse: Option<DVec2>, zoom: f64) -> String {
        let shown = |x: f64| format!("{x:.4}").trim_end_matches('0').trim_end_matches('.').to_string();
        match (self.tool, self.step) {
            (Tool::Select, _) => "Command, or click / drag a window to select".into(),
            (_, "select") => format!("{}: select entities, Enter when done", self.tool.name()),
            (Tool::Line, "first") => "Line: first point".into(),
            (Tool::Line, _) => "Line: next point, or a length (Enter ends)".into(),
            (Tool::Polyline, "first") => "Polyline: first point".into(),
            (Tool::Polyline, _) => "Polyline: next point, or a length (C closes, Enter ends)".into(),
            (Tool::Circle, "center") => "Circle: center".into(),
            (Tool::Circle, _) => "Circle: a point on it, or the radius".into(),
            (Tool::Arc, "center") => "Arc: center".into(),
            (Tool::Arc, "radius") => "Arc: radius, or a point at that distance".into(),
            (Tool::Arc, "start") => "Arc: start angle, or a point".into(),
            (Tool::Arc, _) => "Arc: end angle, or a point (counterclockwise)".into(),
            (Tool::Arc3, "first") => "Arc: first point".into(),
            (Tool::Arc3, "second") => "Arc: second point".into(),
            (Tool::Arc3, _) => "Arc: third point".into(),
            (Tool::Rectangle, "first") => "Rectangle: first corner".into(),
            (Tool::Rectangle, _) => "Rectangle: opposite corner, or @width,height".into(),
            (Tool::Polygon, "sides") => "Polygon: number of sides (3 to 1000)".into(),
            (Tool::Polygon, "center") => "Polygon: center".into(),
            (Tool::Polygon, _) => "Polygon: a vertex, or the radius".into(),
            (Tool::Ellipse, "center") => "Ellipse: center".into(),
            (Tool::Ellipse, "axis") => "Ellipse: end of the first axis".into(),
            (Tool::Ellipse, "ratio") => "Ellipse: ratio of the other axis, or a point [0.5]".into(),
            (Tool::Ellipse, "start") => "Ellipse: start angle [0]".into(),
            (Tool::Ellipse, _) => "Ellipse: end angle [360]".into(),
            (Tool::Point, _) => "Point: where (Enter ends)".into(),
            (Tool::Copy, "base") if self.multiple => "Copy: base point for the next copy (Enter ends)".into(),
            (Tool::Copy, "base") => "Copy: base point (M: multiple copies)".into(),
            (_, "base") => format!("{}: base point", self.tool.name()),
            (_, "final") => format!("{}: destination point, or @dx,dy", self.tool.name()),
            (Tool::Rotate, "angle") => format!("Rotate: angle, or click a point [{}]", shown(self.rotate_angle(mouse).to_degrees())),
            (Tool::Scale, "factor") => format!("Scale: factor, or move the mouse and click [{}]", shown(self.scale_factor(mouse, zoom))),
            (Tool::Mirror, "first") => "Mirror: first point of the mirror line".into(),
            (Tool::Mirror, "second") => "Mirror: second point of the mirror line, or its angle [90]".into(),
            (Tool::Mirror, "keep") => "Mirror: keep originals (Y/N) [Y]".into(),
            _ => self.tool.name().into(),
        }
    }

    fn base(&self) -> DVec2 {
        self.points.first().copied().unwrap_or_default()
    }

    fn rotate_angle(&self, mouse: Option<DVec2>) -> f64 {
        mouse.map_or(0.0, |m| {
            let d = m - self.base();
            if d.length() > 0.0 { d.y.atan2(d.x) } else { 0.0 }
        })
    }

    /// Gambas' rule: the pixels from the base to the mouse, less 50, over 50.
    fn scale_factor(&self, mouse: Option<DVec2>, zoom: f64) -> f64 {
        mouse.map_or(1.0, |m| ((m.distance(self.base()) * zoom - 50.0) / 50.0).max(0.01))
    }

    /// The change the mouse would make now, to show it (moving, turning... the selection).
    pub fn preview(&self, mouse: Option<DVec2>, zoom: f64) -> Option<Similarity> {
        let m = mouse?;
        match (self.tool, self.step) {
            (Tool::Move | Tool::Copy, "final") => Some(Similarity::translation(m - self.base())),
            (Tool::Rotate, "angle") => Some(Similarity::rotation(self.base(), self.rotate_angle(mouse))),
            (Tool::Scale, "factor") => Some(Similarity::scaling(self.base(), self.scale_factor(mouse, zoom))),
            (Tool::Mirror, "second") => {
                let d = m - self.base();
                (d.length() > 0.0).then(|| Similarity::mirror(self.base(), d.y.atan2(d.x)))
            }
            _ => None,
        }
    }

    /// The entity a builder would make with the mouse where it is (shown while building).
    pub fn ghost(&self, mouse: Option<DVec2>) -> Option<EntityKind> {
        let m = mouse?;
        let base = self.base();
        match (self.tool, self.step) {
            (Tool::Arc, "radius") => circle(base, m),
            (Tool::Arc, "start") => circle(base, base + DVec2::X * self.value),
            (Tool::Arc, "end") => {
                let d = m - base;
                arc(base, self.value, self.angle, d.y.atan2(d.x))
            }
            (Tool::Arc3, "second") => line(base, m),
            (Tool::Arc3, "third") => arc3(self.points[0], self.points[1], m),
            (Tool::Rectangle, "second") => rectangle(base, m),
            (Tool::Polygon, "radius") => polygon(base, m, self.value as usize),
            (Tool::Ellipse, "axis") => line(base, m),
            (Tool::Ellipse, "ratio") => ellipse(base, self.points[1], ellipse_ratio(base, self.points[1], m), 0.0, TAU),
            (Tool::Ellipse, "start" | "end") => {
                let d = m - base;
                let t = d.y.atan2(d.x);
                let (a, b) = if self.step == "start" { (t, t + TAU) } else { (self.angle, t) };
                ellipse(base, self.points[1], self.value, a, b)
            }
            _ => None,
        }
    }

    /// Takes a point or text. `mouse` is where the (snapped) mouse is, for Enter and typed distances; `zoom` the
    /// view's pixels a unit. Errors are messages for the user (the step stays).
    pub fn input(&mut self, doc: &mut Doc, input: Input, mouse: Option<DVec2>, zoom: f64) -> Result<(), String> {
        let text = match &input {
            Input::Text(t) => Some(t.trim().to_string()),
            Input::Point(_) => None,
        };
        let enter = text.as_deref() == Some("");

        // selecting: Enter goes on, or ends when nothing is selected
        if self.step == "select" {
            if !enter {
                return Err("Select entities, then Enter".into());
            }
            if doc.selection.is_empty() {
                self.step = "done";
            } else if self.tool == Tool::Erase {
                doc.delete_selection();
                self.step = "done";
            } else {
                self.step = if self.tool == Tool::Mirror { "first" } else { "base" };
            }
            return Ok(());
        }

        // letters some steps take
        if let Some(t) = &text {
            let up = t.to_uppercase();
            if self.tool == Tool::Copy && self.step == "base" && up == "M" {
                self.multiple = true;
                return Ok(());
            }
            if self.tool == Tool::Polyline && self.step == "next" && up == "C" {
                self.finish_polyline(doc, true);
                return Ok(());
            }
            if self.step == "keep" {
                let keep = match up.chars().next() {
                    None | Some('Y') | Some('S') => true,
                    Some('N') => false,
                    _ => return Err("Bad input: Y or N".into()),
                };
                let a = self.base();
                doc.transform_selection("Mirror", &Similarity::mirror(a, self.angle), keep);
                self.step = "done";
                return Ok(());
            }
        }

        // a number where the step takes one
        let number = text.as_deref().filter(|t| !t.is_empty() && !t.contains(',')).map(|t| t.parse::<f64>());
        match (self.tool, self.step, &number) {
            (Tool::Rotate, "angle", _)
            | (Tool::Scale, "factor", _)
            | (Tool::Mirror, "second", _)
            | (Tool::Circle | Tool::Polygon, "radius", _)
            | (Tool::Arc, "radius" | "start" | "end", _)
            | (Tool::Polygon, "sides", _)
            | (Tool::Ellipse, "ratio" | "start" | "end", _) => {
                if let Some(n) = number {
                    let n = n.map_err(|_| "Bad input: a number".to_string())?;
                    return self.value(doc, n);
                }
            }
            _ => {}
        }

        // a point: clicked, typed, a length toward the mouse, or Enter (where the mouse is)
        let last = self.points.last().copied();
        let p = match input {
            Input::Point(p) => Some(p),
            Input::Text(t) if t.trim().is_empty() => None,
            Input::Text(t) => Some(parse_point(&t, last, mouse)?),
        };
        let Some(p) = p else {
            return self.enter(doc, mouse, zoom);
        };
        if p.x.abs() > MAX_COORDINATE || p.y.abs() > MAX_COORDINATE {
            return Err("Too far: coordinates up to 1e9".into());
        }
        self.point(doc, p, zoom)
    }

    /// Enter: the default, or the end.
    fn enter(&mut self, doc: &mut Doc, mouse: Option<DVec2>, zoom: f64) -> Result<(), String> {
        match (self.tool, self.step) {
            (Tool::Polyline, _) => {
                self.finish_polyline(doc, false);
                Ok(())
            }
            (Tool::Rotate, "angle") => self.value(doc, self.rotate_angle(mouse).to_degrees()),
            (Tool::Scale, "factor") => self.value(doc, self.scale_factor(mouse, zoom)),
            (Tool::Mirror, "second") => self.value(doc, 90.0),
            (Tool::Ellipse, "ratio") => self.value(doc, 0.5),
            (Tool::Ellipse, "start") => self.value(doc, 0.0),
            (Tool::Ellipse, "end") => self.value(doc, 360.0),
            (Tool::Move | Tool::Copy, "final") => match mouse {
                Some(m) => self.point(doc, m, zoom),
                None => Ok(()),
            },
            _ => {
                self.step = "done";
                Ok(())
            }
        }
    }

    /// A number for the step: an angle (degrees), a factor, a radius.
    fn value(&mut self, doc: &mut Doc, n: f64) -> Result<(), String> {
        let base = self.base();
        match (self.tool, self.step) {
            (Tool::Rotate, _) => {
                doc.transform_selection("Rotate", &Similarity::rotation(base, n.to_radians()), false);
                self.step = "done";
            }
            (Tool::Scale, _) => {
                if !(1e-6..=1e6).contains(&n) {
                    return Err("Bad input: a factor between 1e-6 and 1e6".into());
                }
                doc.transform_selection("Scale", &Similarity::scaling(base, n), false);
                self.step = "done";
            }
            (Tool::Mirror, _) => {
                self.angle = n.to_radians();
                self.step = "keep";
            }
            (Tool::Circle, _) => {
                if !(n > 0.0 && n < MAX_COORDINATE) {
                    return Err("The radius must be more than 0".into());
                }
                let kind = EntityKind::Circle(Circle { center: base.extend(0.0), radius: n });
                add(doc, "Circle", kind);
                self.step = "done";
            }
            (Tool::Arc, "radius") => {
                if !(n > 0.0 && n < MAX_COORDINATE) {
                    return Err("The radius must be more than 0".into());
                }
                self.value = n;
                self.step = "start";
            }
            (Tool::Arc, "start") => {
                self.angle = n.to_radians();
                self.step = "end";
            }
            (Tool::Arc, _) => {
                let kind = arc(base, self.value, self.angle, n.to_radians()).ok_or("The end angle must differ from the start angle")?;
                add(doc, "Arc", kind);
                self.step = "done";
            }
            (Tool::Polygon, "sides") => {
                if !(3.0..=1000.0).contains(&n) {
                    return Err("A polygon needs from 3 to 1000 sides".into());
                }
                self.value = n.round();
                self.step = "center";
            }
            (Tool::Polygon, _) => {
                if !(n > 0.0 && n < MAX_COORDINATE) {
                    return Err("The radius must be more than 0".into());
                }
                // a typed radius: the first vertex on +X of the center, as Gambas
                let kind = polygon(base, base + DVec2::X * n, self.value as usize).ok_or("The radius must be more than 0")?;
                add(doc, "Polygon", kind);
                self.step = "done";
            }
            (Tool::Ellipse, "ratio") => {
                if !(n > 0.0 && n <= 1e6) {
                    return Err("The axis ratio must be more than 0".into());
                }
                self.value = n;
                self.step = "start";
            }
            (Tool::Ellipse, "start") => {
                self.angle = n.to_radians();
                self.step = "end";
            }
            (Tool::Ellipse, _) => {
                let kind = ellipse(base, self.points[1], self.value, self.angle, n.to_radians()).ok_or("The axis point is on the center")?;
                add(doc, "Ellipse", kind);
                self.step = "done";
            }
            _ => {}
        }
        Ok(())
    }

    fn point(&mut self, doc: &mut Doc, p: DVec2, zoom: f64) -> Result<(), String> {
        match (self.tool, self.step) {
            (Tool::Line, "first") | (Tool::Polyline, "first") => {
                self.points = vec![p];
                self.step = "next";
            }
            (Tool::Line, _) => {
                let a = self.points.last().copied().unwrap_or(p);
                let kind = line(a, p).ok_or("The same point twice")?;
                add(doc, "Line", kind);
                self.points = vec![p];
            }
            (Tool::Polyline, _) => {
                if self.points.last() == Some(&p) {
                    return Err("The same point twice".into());
                }
                self.points.push(p);
            }
            (Tool::Circle, "center") => {
                self.points = vec![p];
                self.step = "radius";
            }
            (Tool::Circle, _) => {
                let kind = circle(self.base(), p).ok_or("The circle needs a radius")?;
                add(doc, "Circle", kind);
                self.step = "done";
            }
            (Tool::Arc | Tool::Polygon | Tool::Ellipse, "center") => {
                self.points = vec![p];
                self.step = match self.tool {
                    Tool::Arc | Tool::Polygon => "radius",
                    _ => "axis",
                };
            }
            (Tool::Arc, "radius") => return self.value(doc, p.distance(self.base())),
            (Tool::Arc, "start" | "end") => {
                let d = p - self.base();
                if d.length() == 0.0 {
                    return Err("Click away from the center".into());
                }
                return self.value(doc, d.y.atan2(d.x).to_degrees());
            }
            (Tool::Arc3 | Tool::Rectangle, "first") => {
                self.points = vec![p];
                self.step = "second";
            }
            (Tool::Arc3, "second") => {
                if self.points.last() == Some(&p) {
                    return Err("The same point twice".into());
                }
                self.points.push(p);
                self.step = "third";
            }
            (Tool::Arc3, _) => {
                let kind = arc3(self.points[0], self.points[1], p).ok_or("The three points are aligned")?;
                add(doc, "Arc", kind);
                self.step = "done";
            }
            (Tool::Rectangle, _) => {
                let kind = rectangle(self.base(), p).ok_or("The rectangle needs a width and a height")?;
                add(doc, "Rectangle", kind);
                self.step = "done";
            }
            (Tool::Polygon, "radius") => {
                let kind = polygon(self.base(), p, self.value as usize).ok_or("The radius must be more than 0")?;
                add(doc, "Polygon", kind);
                self.step = "done";
            }
            (Tool::Ellipse, "axis") => {
                if p == self.base() {
                    return Err("The axis point is on the center".into());
                }
                self.points.truncate(1);
                self.points.push(p);
                self.step = "ratio";
            }
            (Tool::Ellipse, "ratio") => return self.value(doc, ellipse_ratio(self.base(), self.points[1], p)),
            (Tool::Point, _) => {
                add(doc, "Point", EntityKind::Point(Point { at: p.extend(0.0), thickness: 0.0 }));
                self.points = vec![p];
            }
            (_, "base") | (Tool::Mirror, "first") => {
                self.points = vec![p];
                self.step = match self.tool {
                    Tool::Rotate => "angle",
                    Tool::Scale => "factor",
                    Tool::Mirror => "second",
                    _ => "final",
                };
            }
            (Tool::Move, "final") => {
                doc.transform_selection("Move", &Similarity::translation(p - self.base()), false);
                self.step = "done";
            }
            (Tool::Copy, "final") => {
                doc.transform_selection("Copy", &Similarity::translation(p - self.base()), true);
                if self.multiple {
                    // Gambas: the next copy asks its base point again
                    self.step = "base";
                    self.points.clear();
                } else {
                    self.step = "done";
                }
            }
            (Tool::Rotate, "angle") => {
                let d = p - self.base();
                if d.length() == 0.0 {
                    return Err("Click away from the base point".into());
                }
                return self.value(doc, d.y.atan2(d.x).to_degrees());
            }
            (Tool::Scale, "factor") => return self.value(doc, self.scale_factor(Some(p), zoom)),
            (Tool::Mirror, "second") => {
                let d = p - self.base();
                if d.length() == 0.0 {
                    return Err("The mirror line needs two points".into());
                }
                return self.value(doc, d.y.atan2(d.x).to_degrees());
            }
            _ => {}
        }
        Ok(())
    }

    fn finish_polyline(&mut self, doc: &mut Doc, closed: bool) {
        if let Some(EntityKind::LwPolyline(mut p)) = polyline(&self.points) {
            p.closed = closed && p.vertices.len() > 2;
            add(doc, "Polyline", EntityKind::LwPolyline(p));
        }
        self.step = "done";
    }
}

/// A typed point: "x,y", "@dx,dy" from the last point, "d<angle" / "@d<angle" polar from it, or a length from
/// it toward the mouse (Gambas' `gcd.IsPoint` and the builders' guarded parse).
pub fn parse_point(t: &str, last: Option<DVec2>, mouse: Option<DVec2>) -> Result<DVec2, String> {
    let bad = || format!("Bad input: {t}");
    let t = t.trim();
    let (relative, body) = match t.strip_prefix('@') {
        Some(b) => (true, b),
        None => (false, t),
    };
    let num = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() <= MAX_COORDINATE);
    if let Some((d, a)) = body.split_once('<') {
        let (d, a) = (num(d).ok_or_else(bad)?, num(a).ok_or_else(bad)?);
        let from = last.ok_or("No point to measure from")?;
        return Ok(from + DVec2::new(a.to_radians().cos(), a.to_radians().sin()) * d);
    }
    let parts: Vec<&str> = body.split(',').collect();
    match parts.as_slice() {
        [x, y] | [x, y, _] => {
            let p = DVec2::new(num(x).ok_or_else(bad)?, num(y).ok_or_else(bad)?);
            if relative {
                Ok(last.ok_or("No point to measure from")? + p)
            } else {
                Ok(p)
            }
        }
        [d] if !relative => {
            let d = num(d).ok_or_else(bad)?;
            let from = last.ok_or("Give a point (x,y)")?;
            let dir = mouse.map(|m| m - from).filter(|v| v.length() > 0.0).map_or(DVec2::X, |v| v.normalize());
            Ok(from + dir * d)
        }
        _ => Err(bad()),
    }
}

fn add(doc: &mut Doc, name: &str, kind: EntityKind) {
    let e = new_entity(doc.drawing.new_handle(), &doc.current_layer(), doc.is_paper(), kind);
    doc.add_entity(name, e);
}

/// A new entity with the drawing's current layer, colour and width.
pub fn new_entity(handle: Handle, layer: &str, paper: bool, kind: EntityKind) -> Entity {
    Entity {
        handle,
        layer: layer.to_string(),
        color: 256,
        line_width: lineweights::BY_LAYER,
        line_type: "BYLAYER".into(),
        line_type_scale: 1.0,
        paper_space: paper,
        visible: true,
        extrusion: DVec3::Z,
        kind,
    }
}

pub fn line(a: DVec2, b: DVec2) -> Option<EntityKind> {
    (a.distance(b) > 0.0).then(|| EntityKind::Line(Line { start: a.extend(0.0), end: b.extend(0.0) }))
}

pub fn circle(center: DVec2, on: DVec2) -> Option<EntityKind> {
    let radius = center.distance(on);
    (radius > 0.0).then(|| EntityKind::Circle(Circle { center: center.extend(0.0), radius }))
}

/// An arc, counterclockwise from `start` to `end` (radians); None when they are the same angle.
pub fn arc(center: DVec2, radius: f64, start: f64, end: f64) -> Option<EntityKind> {
    let (start, end) = (start.rem_euclid(TAU), end.rem_euclid(TAU));
    let differ = (start - end).abs() > 1e-12 && (start - end).abs() < TAU - 1e-12;
    (radius > 0.0 && differ).then(|| EntityKind::Arc(Arc { center: center.extend(0.0), radius, start_angle: start, end_angle: end }))
}

/// The arc through three points, from the first to the third through the second; None when they are aligned.
pub fn arc3(a: DVec2, b: DVec2, c: DVec2) -> Option<EntityKind> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    let scale = a.distance(b).max(b.distance(c)).max(a.distance(c));
    if scale == 0.0 || d.abs() < 1e-12 * scale * scale {
        return None;
    }
    let (a2, b2, c2) = (a.length_squared(), b.length_squared(), c.length_squared());
    let o = DVec2::new(a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y), a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d;
    let ang = |p: DVec2| (p - o).y.atan2((p - o).x);
    // counterclockwise when the three turn to the left; else it goes from the third to the first
    let (s, e) = if (b - a).perp_dot(c - b) > 0.0 { (ang(a), ang(c)) } else { (ang(c), ang(a)) };
    arc(o, o.distance(a), s, e)
}

/// A closed rectangle with two opposite corners; None without width or height.
pub fn rectangle(a: DVec2, b: DVec2) -> Option<EntityKind> {
    if a.x == b.x || a.y == b.y {
        return None;
    }
    let mut kind = polyline(&[a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)])?;
    if let EntityKind::LwPolyline(l) = &mut kind {
        l.closed = true;
    }
    Some(kind)
}

/// A regular polygon with its first vertex at `vertex`, as a closed polyline (Gambas' polygon becomes one).
pub fn polygon(center: DVec2, vertex: DVec2, sides: usize) -> Option<EntityKind> {
    let v = vertex - center;
    if v.length() == 0.0 || !(3..=1000).contains(&sides) {
        return None;
    }
    let pts: Vec<DVec2> = (0..sides).map(|i| center + DVec2::from_angle(TAU * i as f64 / sides as f64).rotate(v)).collect();
    let mut kind = polyline(&pts)?;
    if let EntityKind::LwPolyline(l) = &mut kind {
        l.closed = true;
    }
    Some(kind)
}

/// The ratio of an ellipse's axes given a point of the other axis: its distance to the first axis' line.
fn ellipse_ratio(center: DVec2, axis: DVec2, p: DVec2) -> f64 {
    let a = axis - center;
    if a.length() == 0.0 {
        return 0.0;
    }
    (p - center).perp_dot(a).abs() / a.length_squared()
}

/// An ellipse (`start`, `end` parameters in radians); a ratio over 1 swaps the axes, as Gambas.
pub fn ellipse(center: DVec2, axis: DVec2, ratio: f64, start: f64, end: f64) -> Option<EntityKind> {
    let mut major = axis - center;
    let (mut ratio, mut start, mut end) = (ratio, start, end);
    if major.length() == 0.0 || ratio.is_nan() || ratio <= 0.0 {
        return None;
    }
    if ratio > 1.0 {
        // the other axis is the major one: turn a quarter and take the parameters back as much
        major = major.perp() * ratio;
        ratio = 1.0 / ratio;
        start -= std::f64::consts::FRAC_PI_2;
        end -= std::f64::consts::FRAC_PI_2;
    }
    let (mut s, mut e) = (start.rem_euclid(TAU), end.rem_euclid(TAU));
    if (s - e).abs() < 1e-12 || (s - e).abs() > TAU - 1e-12 {
        (s, e) = (0.0, TAU);
    }
    Some(EntityKind::Ellipse(Ellipse { center: center.extend(0.0), major_axis: major.extend(0.0), ratio, start_param: s, end_param: e }))
}

pub fn polyline(points: &[DVec2]) -> Option<EntityKind> {
    let mut pts: Vec<DVec2> = Vec::new();
    for p in points {
        if pts.last() != Some(p) {
            pts.push(*p);
        }
    }
    (pts.len() > 1).then(|| {
        EntityKind::LwPolyline(LwPolyline {
            vertices: pts.into_iter().map(|at| LwVertex { at, ..Default::default() }).collect(),
            closed: false,
            elevation: 0.0,
            constant_width: 0.0,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2d_core::Drawing;

    #[test]
    fn degenerate_geometry_is_refused() {
        assert!(line(DVec2::ONE, DVec2::ONE).is_none());
        assert!(circle(DVec2::ONE, DVec2::ONE).is_none());
        assert!(polyline(&[DVec2::ONE, DVec2::ONE]).is_none());
        assert!(polyline(&[DVec2::ZERO, DVec2::ONE]).is_some());
    }

    #[test]
    fn builders() {
        // three points turning right: the arc goes from the third to the first, counterclockwise
        let Some(EntityKind::Arc(a)) = arc3(DVec2::new(-1.0, 0.0), DVec2::new(0.0, 1.0), DVec2::new(1.0, 0.0)) else { panic!() };
        assert!(a.center.length() < 1e-12 && (a.radius - 1.0).abs() < 1e-12);
        assert!(a.start_angle.abs() < 1e-12 && (a.end_angle - std::f64::consts::PI).abs() < 1e-12, "{a:?}");
        assert!(arc3(DVec2::ZERO, DVec2::ONE, DVec2::splat(2.0)).is_none());
        assert!(rectangle(DVec2::ZERO, DVec2::new(1.0, 0.0)).is_none());
        let Some(EntityKind::LwPolyline(p)) = polygon(DVec2::ZERO, DVec2::new(0.0, 2.0), 4) else { panic!() };
        assert!(p.closed && p.vertices.len() == 4 && p.vertices[1].at.distance(DVec2::new(-2.0, 0.0)) < 1e-12);
        // a ratio over 1 swaps the axes and keeps the same points
        let Some(EntityKind::Ellipse(e)) = ellipse(DVec2::ZERO, DVec2::new(1.0, 0.0), 2.0, 0.0, TAU) else { panic!() };
        assert!(e.major_axis.distance(DVec3::new(0.0, 2.0, 0.0)) < 1e-12 && (e.ratio - 0.5).abs() < 1e-12);
    }

    #[test]
    fn typed_ellipse_and_arc() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let mut job = Job::start(Tool::Ellipse, Some(&doc));
        for t in ["0,0", "4,0", "", "", ""] {
            job.input(&mut doc, Input::Text(t.into()), None, 1.0).unwrap();
        }
        assert!(job.done());
        let mut job = Job::start(Tool::Arc, Some(&doc));
        for t in ["0,0", "2", "0"] {
            job.input(&mut doc, Input::Text(t.into()), None, 1.0).unwrap();
        }
        assert!(job.input(&mut doc, Input::Text("360".into()), None, 1.0).is_err());
        job.input(&mut doc, Input::Text("90".into()), None, 1.0).unwrap();
        assert!(job.done());
        assert_eq!(doc.drawing.blocks[&doc.sheet_block()].entities.len(), 2);
    }

    #[test]
    fn typed_points() {
        let last = Some(DVec2::new(1.0, 1.0));
        assert_eq!(parse_point("3,4", last, None).unwrap(), DVec2::new(3.0, 4.0));
        assert_eq!(parse_point("@3,4", last, None).unwrap(), DVec2::new(4.0, 5.0));
        let polar = parse_point("@2<90", last, None).unwrap();
        assert!(polar.distance(DVec2::new(1.0, 3.0)) < 1e-12);
        // a length toward the mouse
        assert_eq!(parse_point("5", last, Some(DVec2::new(1.0, 10.0))).unwrap(), DVec2::new(1.0, 6.0));
        assert!(parse_point("1e20,0", last, None).is_err());
        assert!(parse_point("abc", last, None).is_err());
    }

    fn doc_with_line() -> Doc {
        let mut doc = Doc::new(Drawing::blank(), None);
        let mut job = Job::start(Tool::Line, Some(&doc));
        job.input(&mut doc, Input::Text("0,0".into()), None, 1.0).unwrap();
        job.input(&mut doc, Input::Text("@10,0".into()), None, 1.0).unwrap();
        job.input(&mut doc, Input::Text(String::new()), None, 1.0).unwrap();
        assert!(job.done());
        doc
    }

    fn the_line(doc: &Doc) -> Vec<Line> {
        let b = &doc.drawing.blocks[&doc.sheet_block()];
        b.entities.values().filter_map(|e| if let EntityKind::Line(l) = &e.kind { Some(l.clone()) } else { None }).collect()
    }

    #[test]
    fn typed_line_then_rotate_copy_and_undo() {
        let mut doc = doc_with_line();
        doc.select_all();
        // rotate 90° about the origin, typed
        let mut job = Job::start(Tool::Rotate, Some(&doc));
        assert_eq!(job.step, "base");
        job.input(&mut doc, Input::Text("0,0".into()), None, 1.0).unwrap();
        job.input(&mut doc, Input::Text("90".into()), None, 1.0).unwrap();
        assert!(job.done());
        let l = &the_line(&doc)[0];
        assert!(l.end.distance(DVec3::new(0.0, 10.0, 0.0)) < 1e-9, "{l:?}");
        // a copy 5 to the right: two lines, the copy selected
        let mut job = Job::start(Tool::Copy, Some(&doc));
        job.input(&mut doc, Input::Point(DVec2::ZERO), None, 1.0).unwrap();
        job.input(&mut doc, Input::Text("@5,0".into()), None, 1.0).unwrap();
        assert_eq!(the_line(&doc).len(), 2);
        assert_eq!(doc.selection.len(), 1);
        // undo the copy, then the rotation
        doc.undo();
        doc.undo();
        let lines = the_line(&doc);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].end.distance(DVec3::new(10.0, 0.0, 0.0)) < 1e-9);
    }

    #[test]
    fn mirror_keeps_or_drops_the_originals() {
        let mut doc = doc_with_line();
        doc.select_all();
        let mut job = Job::start(Tool::Mirror, Some(&doc));
        job.input(&mut doc, Input::Point(DVec2::ZERO), None, 1.0).unwrap();
        // Enter: the default angle, 90° (about the Y axis)
        job.input(&mut doc, Input::Text(String::new()), None, 1.0).unwrap();
        assert_eq!(job.step, "keep");
        job.input(&mut doc, Input::Text("n".into()), None, 1.0).unwrap();
        let lines = the_line(&doc);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].end.distance(DVec3::new(-10.0, 0.0, 0.0)) < 1e-9);
    }

    #[test]
    fn erase_without_selection_asks_for_one() {
        let mut doc = doc_with_line();
        let mut job = Job::start(Tool::Erase, Some(&doc));
        assert_eq!(job.step, "select");
        doc.select_all();
        job.input(&mut doc, Input::Text(String::new()), None, 1.0).unwrap();
        assert!(job.done() && the_line(&doc).is_empty());
    }
}
