//! The Models tab's editing: the selection and the tools that transform it, as Gambas sumi-e's `cadSelection`,
//! `cadMove`, `cadCopy`, `cadErase` and `ToolsBase3D` (`cadRotate`, `cadScale`, `cadMirror`) do it. The window
//! decides nothing about the mouse: it gives points (`point`), Enter (`enter`), what was typed (`typed`) and
//! Esc (`cancel`); the commands run on the design through `se_core::edit` (one Undo step each).
//!
//! A tool started with nothing selected first asks for the selection (stage 0); Enter (or the right button) goes
//! on with it. When it ends, the selection is let go (`ToolsBase.Finish`).

use glam::{DMat4, DVec3};
use se_core::draw::Shape;
use se_core::edit::{self, Outcome};
use se_core::Design;
use sumi_cad::{xform, History};

use crate::draw::{Builder, Done};

/// What the right button starts again (`RepeatLastTool`, `cadEntityBuilder.LastEntity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Again {
    Edit(Kind),
    Draw(Shape),
}

/// The tools of this step (the 3D panel's transforms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Move,
    Copy,
    Rotate,
    Scale,
    Mirror,
    Erase,
}

impl Kind {
    #[allow(dead_code)]
    pub const ALL: [Kind; 6] = [Kind::Move, Kind::Copy, Kind::Rotate, Kind::Scale, Kind::Mirror, Kind::Erase];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Move => "Move",
            Kind::Copy => "Copy",
            Kind::Rotate => "Rotate",
            Kind::Scale => "Scale",
            Kind::Mirror => "Mirror",
            Kind::Erase => "Erase",
        }
    }
}

/// A tool at work.
#[derive(Debug, Clone)]
pub struct Tool {
    pub kind: Kind,
    /// The step, from 1; 0 = choosing the entities (`ToolsBase3D.Stage`).
    pub stage: u8,
    /// The first point: Move / Copy's base, Rotate / Scale's base, Mirror's first point.
    pub base: Option<DVec3>,
    p2: Option<DVec3>,
    axis: DVec3,
    angle: f64,
    factor: f64,
    normal: Option<DVec3>,
    /// Copy: places copies until Esc, each from a base point again (`M`, `cadCopy.Multiple`).
    multiple: bool,
    /// How the selection looks now (`ToolsBase3D.Preview`): the same matrix the command applies.
    pub preview: Option<DMat4>,
}

impl Tool {
    fn new(kind: Kind) -> Tool {
        Tool {
            kind,
            stage: 0,
            base: None,
            p2: None,
            axis: DVec3::Y,
            angle: 90.0,
            factor: 1.0,
            normal: None,
            multiple: false,
            preview: None,
        }
    }
}

/// The drawing plane's normal (`Model.Normal`: the plane XZ).
pub const PLANE_NORMAL: DVec3 = DVec3::Y;

pub struct Editor {
    /// Entities of the Model, by index, in the order they were picked.
    pub selection: Vec<usize>,
    pub history: History,
    /// Undo steps that can't be undone now (an isolated view's opening).
    pub floor: usize,
    pub tool: Option<Tool>,
    /// A shape being drawn (`cadEntityBuilder`).
    pub drawing: Option<Builder>,
    /// The last tool or shape, for the right button (`RepeatLastTool`).
    pub last: Option<Again>,
    /// What the tool asks now (`Prompt`).
    pub prompt: String,
    /// The last error or warning (`DrawingAids.ErrorMessage`).
    pub message: String,
    /// The last point given (`ToolsBase.LastP`): `@dx,dy,dz` is from it.
    pub last_point: DVec3,
    /// A curve drawn on a face divides it (`Config.AutoDivide`, on by default).
    pub auto_divide: bool,
}

impl Default for Editor {
    fn default() -> Editor {
        Editor {
            selection: Vec::new(),
            history: History::default(),
            floor: 0,
            tool: None,
            drawing: None,
            last: None,
            prompt: String::new(),
            message: String::new(),
            last_point: DVec3::ZERO,
            auto_divide: true,
        }
    }
}

impl Editor {
    /// Drops the selection and the tool (another design, or an Undo).
    pub fn reset(&mut self) {
        self.selection.clear();
        self.tool = None;
        self.drawing = None;
        self.prompt.clear();
    }

    /// Starts drawing a shape: the selection goes (`cadEntityBuilder.Start`).
    pub fn start_draw(&mut self, shape: Shape, d: &Design) {
        self.message.clear();
        self.selection.clear();
        self.tool = None;
        self.last = Some(Again::Draw(shape));
        let cur = &d.project.current;
        let linetype = if cur.linetype.is_empty() { "CONTINUOUS" } else { &cur.linetype };
        self.drawing = Some(Builder::new(shape, PLANE_NORMAL, &cur.layer, linetype));
        self.show_prompt();
    }

    /// The right button or the same again: the last tool or shape.
    pub fn again(&mut self, d: &mut Design) {
        match self.last {
            Some(Again::Edit(k)) => self.start(k, d),
            Some(Again::Draw(s)) => self.start_draw(s, d),
            None => {}
        }
    }

    /// What a drawing step did: a finished entity goes into the Model and is selected, and drawing ends
    /// (`cadEntityBuilder.Finish`).
    fn drawn(&mut self, done: Done, d: &mut Design) {
        match done {
            Done::Next => {}
            Done::Refused(why) => self.message = why,
            Done::Entity(e) => {
                self.drawing = None;
                match se_core::draw::add(d, &mut self.history, e, self.auto_divide) {
                    se_core::draw::Added::Entity(i) => self.selection = vec![i],
                    se_core::draw::Added::Divided(m) => {
                        self.selection.clear();
                        self.message = format!("Divided a face of {}", d.entities()[m].id);
                    }
                }
            }
        }
        self.show_prompt();
    }

    /// Starts a tool on the selection (`Start` / `Run`).
    pub fn start(&mut self, kind: Kind, d: &mut Design) {
        self.message.clear();
        self.drawing = None;
        self.last = Some(Again::Edit(kind));
        self.tool = Some(Tool::new(kind));
        self.run(d);
    }

    /// With entities selected the tool takes its first step; else it asks for them (`Run`).
    fn run(&mut self, d: &mut Design) {
        let Some(t) = &mut self.tool else { return };
        if self.selection.is_empty() {
            t.stage = 0;
            self.prompt = "Select entities, then Enter".into();
            return;
        }
        if t.kind == Kind::Erase {
            let n = edit::delete(d, &mut self.history, &self.selection);
            self.message = format!("{n} entities deleted");
            self.finish();
            return;
        }
        t.stage = 1;
        self.show_prompt();
    }

    pub fn show_prompt(&mut self) {
        let n = self.selection.len();
        if let Some(b) = &self.drawing {
            self.prompt = b.prompt();
            return;
        }
        let Some(t) = &self.tool else {
            self.prompt.clear();
            return;
        };
        let step = match (t.kind, t.stage) {
            (_, 0) => "Select entities, then Enter",
            (Kind::Move | Kind::Copy, 1) => "Base point",
            (Kind::Move | Kind::Copy, _) => "Final point",
            (Kind::Rotate, 1) => "Base point (on the axis)",
            (Kind::Rotate, 2) => "Second point of the axis [Enter: perpendicular to the drawing plane]",
            (Kind::Rotate, _) => "Angle",
            (Kind::Scale, 1) => "Base point (stays fixed)",
            (Kind::Scale, _) => "Scale factor, or a point at that distance",
            (Kind::Mirror, 1) => "First point of the mirror plane",
            (Kind::Mirror, 2) => "Second point of the mirror plane",
            (Kind::Mirror, 3) => "Third point of the plane [Enter: perpendicular to the drawing plane]",
            (Kind::Mirror, _) => "Keep originals (Y/N) [Y]",
            (Kind::Erase, _) => "Select entities to delete",
        };
        let extra = match (t.kind, t.stage) {
            (Kind::Rotate, 3) => format!(" [{}]", trim_num(t.angle, 2)),
            (Kind::Scale, 2) => format!(" [{}]", trim_num(t.factor, 4)),
            _ => String::new(),
        };
        self.prompt = if t.stage == 0 { step.into() } else { format!("{n} elements -> {step}{extra}") };
    }

    /// Ends the tool and lets the selection go (`ToolsBase.Finish`).
    fn finish(&mut self) {
        self.tool = None;
        self.selection.clear();
        self.prompt.clear();
    }

    /// Esc: the tool stops (`Cancel`); with no tool, the selection goes.
    pub fn cancel(&mut self) {
        if self.drawing.is_some() {
            self.drawing = None;
        } else if self.tool.is_some() {
            self.tool = None;
        } else {
            self.selection.clear();
        }
        self.prompt.clear();
    }

    /// A point from the mouse (`definitive` = clicked) or typed (`Point` / `NewParameter`).
    pub fn point(&mut self, p: DVec3, definitive: bool, d: &mut Design) {
        if definitive {
            self.last_point = p;
        }
        if let Some(b) = &mut self.drawing {
            let done = b.point(p, definitive);
            self.drawn(done, d);
            return;
        }
        let Some(t) = &mut self.tool else { return };
        if t.stage == 0 {
            return;
        }
        let mut apply: Option<(DMat4, bool)> = None;
        match t.kind {
            Kind::Move | Kind::Copy => match (t.stage, t.base) {
                (1, _) if definitive => {
                    t.base = Some(p);
                    t.stage = 2;
                }
                (2, Some(b)) => {
                    t.preview = Some(DMat4::from_translation(p - b));
                    if definitive {
                        apply = Some((DMat4::from_translation(p - b), t.kind == Kind::Copy));
                    }
                }
                _ => {}
            },
            Kind::Rotate => match (t.stage, t.base) {
                (1, _) if definitive => {
                    t.base = Some(p);
                    t.stage = 2;
                }
                (2, Some(b)) if definitive => {
                    // the same point: another is needed
                    if let Some(a) = (p - b).try_normalize() {
                        t.axis = a;
                        t.preview = Some(xform::rotation(b, a, t.angle));
                        t.stage = 3;
                    }
                }
                (3, Some(b)) => {
                    // the angle of the mouse around the axis, in the axis' plane (`MouseAngle`)
                    let v = p - b;
                    if let Some(v) = (v - t.axis * v.dot(t.axis)).try_normalize() {
                        t.angle = angle_in_plane(v, t.axis);
                        t.preview = Some(xform::rotation(b, t.axis, t.angle));
                    }
                    if definitive {
                        apply = Some((xform::rotation(b, t.axis, t.angle), false));
                    }
                }
                _ => {}
            },
            Kind::Scale => match (t.stage, t.base) {
                (1, _) if definitive => {
                    t.base = Some(p);
                    t.stage = 2;
                }
                (2, Some(b)) => {
                    let f = b.distance(p);
                    if f >= 1e-9 {
                        t.factor = f;
                        t.preview = Some(xform::scaling(b, f));
                        if definitive {
                            apply = Some((xform::scaling(b, f), false));
                        }
                    }
                }
                _ => {}
            },
            Kind::Mirror => match (t.stage, t.base) {
                (1, _) if definitive => {
                    t.base = Some(p);
                    t.stage = 2;
                }
                (2, Some(b)) => {
                    if let Some(n) = perpendicular(b, p) {
                        t.normal = Some(n);
                        t.preview = xform::mirror(b, n);
                        if definitive {
                            t.p2 = Some(p);
                            t.stage = 3;
                        }
                    }
                }
                (3, Some(b)) => {
                    let p2 = t.p2.unwrap_or(p);
                    // the plane through the three, or square to the drawing plane when they are in a line
                    if let Some(n) = (p2 - b).cross(p - b).try_normalize().or_else(|| perpendicular(b, p2)) {
                        t.normal = Some(n);
                        t.preview = xform::mirror(b, n);
                        if definitive {
                            t.stage = 4;
                        }
                    }
                }
                _ => {}
            },
            Kind::Erase => {}
        }
        if let Some((m, keep)) = apply {
            self.apply(m, keep, d);
        } else {
            self.show_prompt();
        }
    }

    /// Enter alone, or the right button: the step's default (`Enter`); in stage 0, go on with the selection.
    pub fn enter(&mut self, d: &mut Design) {
        if let Some(b) = &mut self.drawing {
            let done = b.enter();
            self.drawn(done, d);
            return;
        }
        let Some(t) = &mut self.tool else { return };
        let mut apply = None;
        match (t.kind, t.stage) {
            (_, 0) => {
                self.run(d);
                return;
            }
            (Kind::Rotate, 2) => {
                if let Some(b) = t.base {
                    t.axis = PLANE_NORMAL;
                    t.preview = Some(xform::rotation(b, t.axis, t.angle));
                    t.stage = 3;
                }
            }
            (Kind::Rotate, 3) => apply = t.base.map(|b| (xform::rotation(b, t.axis, t.angle), false)),
            (Kind::Scale, 2) => apply = t.base.map(|b| (xform::scaling(b, t.factor), false)),
            (Kind::Mirror, 3) => {
                if let (Some(b), Some(p2)) = (t.base, t.p2) {
                    if let Some(n) = perpendicular(b, p2) {
                        t.normal = Some(n);
                        t.preview = xform::mirror(b, n);
                    }
                    t.stage = 4;
                }
            }
            (Kind::Mirror, 4) => apply = mirror_of(t).map(|m| (m, true)),
            _ => {}
        }
        match apply {
            Some((m, keep)) => self.apply(m, keep, d),
            None => self.show_prompt(),
        }
    }

    /// What was typed and sent with Enter (`ToolsBase3D.KeyText`): "" is Enter, `x,y[,z]` or `@dx,dy[,dz]` a
    /// point, a number the step's value, else a word (`M` multiple copies, `Y` / `N` keeping mirrored originals).
    pub fn typed(&mut self, text: &str, d: &mut Design) {
        let text = text.trim();
        self.message.clear();
        if let Some(b) = &mut self.drawing {
            let done = b.typed(text, self.last_point);
            if let Some(p) = crate::edit::parse_point(text, self.last_point) {
                self.last_point = p;
            }
            self.drawn(done, d);
            return;
        }
        if text.is_empty() {
            self.enter(d);
            return;
        }
        if text.contains(',') {
            match parse_point(text, self.last_point) {
                Some(p) => self.point(p, true, d),
                None => self.message = "Bad input, expected a point like 12.4,9.5,0 or @12.34,10.5,0".into(),
            }
            return;
        }
        if let Ok(f) = text.parse::<f64>() {
            self.value(f, d);
            return;
        }
        self.word(text, d);
    }

    /// A number (`Value`): the angle, the factor.
    fn value(&mut self, f: f64, d: &mut Design) {
        let Some(t) = &mut self.tool else { return };
        let apply = match (t.kind, t.stage, t.base) {
            (Kind::Rotate, 3, Some(b)) => {
                t.angle = f;
                Some(xform::rotation(b, t.axis, f))
            }
            (Kind::Scale, 2, Some(b)) if f > 0.0 => {
                t.factor = f;
                Some(xform::scaling(b, f))
            }
            _ => None,
        };
        match apply {
            Some(m) => self.apply(m, false, d),
            None => self.message = format!("Bad input: {f}"),
        }
    }

    fn word(&mut self, w: &str, d: &mut Design) {
        let Some(t) = &mut self.tool else { return };
        match (t.kind, t.stage, w.to_lowercase().chars().next()) {
            (Kind::Copy, _, Some('m')) => {
                t.multiple = true;
                self.message = "Multiple copies: Esc ends".into();
            }
            (Kind::Mirror, 4, Some('y' | 's')) => {
                if let Some(m) = mirror_of(t) {
                    self.apply(m, true, d);
                }
            }
            (Kind::Mirror, 4, Some('n')) => {
                if let Some(m) = mirror_of(t) {
                    self.apply(m, false, d);
                }
            }
            _ => self.message = format!("Bad input: {w}"),
        }
    }

    /// Runs the command on the selection and ends the tool (`ToolsBase3D.Apply`); multiple copies go on.
    fn apply(&mut self, m: DMat4, keep: bool, d: &mut Design) {
        let out: Outcome = edit::transform(d, &mut self.history, &self.selection, m, keep);
        if !out.skipped.is_empty() {
            self.message = format!("{} entities were not changed (inserts are 2D)", out.skipped.len());
        }
        if let Some(t) = &mut self.tool {
            if t.kind == Kind::Copy && t.multiple {
                // again from the base point (`cadCopy.Run`)
                t.preview = None;
                t.base = None;
                t.stage = 1;
                self.show_prompt();
                return;
            }
        }
        self.finish();
    }

    /// A click on an entity while selecting (`cadSelection.MouseDown`): `combine` says how it meets the
    /// selection there was.
    pub fn pick(&mut self, entity: usize, combine: sumi_cad::select::Combine) {
        combine.apply(&mut self.selection, &[entity]);
        self.show_prompt();
    }

    /// The entities a window took.
    pub fn pick_window(&mut self, entities: &[usize], combine: sumi_cad::select::Combine) {
        combine.apply(&mut self.selection, entities);
        self.show_prompt();
        if self.tool.is_none() {
            self.prompt = format!("Selected {} elements  New/Add(Ctrl)/Remove(Shift)", self.selection.len());
        }
    }

    /// Selecting: no tool, or a tool asking for its entities.
    pub fn selecting(&self) -> bool {
        self.drawing.is_none() && self.tool.as_ref().is_none_or(|t| t.stage == 0)
    }

    pub fn undo(&mut self, d: &mut Design) -> bool {
        self.reset();
        // an isolated view can't undo past where it was opened
        if self.floor >= self.history.len() && self.floor > 0 {
            return false;
        }
        self.history.undo(d)
    }

    pub fn redo(&mut self, d: &mut Design) -> bool {
        self.reset();
        self.history.redo(d)
    }
}

fn mirror_of(t: &Tool) -> Option<DMat4> {
    xform::mirror(t.base?, t.normal?)
}

/// The normal of the plane through `a` and `p` that holds the drawing plane's normal (`cadMirror.Perpendicular`).
fn perpendicular(a: DVec3, p: DVec3) -> Option<DVec3> {
    (p - a).cross(PLANE_NORMAL).try_normalize()
}

/// `Xform.AngleInPlane`: degrees from the plane's local X.
fn angle_in_plane(v: DVec3, normal: DVec3) -> f64 {
    match xform::local_axes(normal) {
        Some(ax) => v.dot(ax[1]).atan2(v.dot(ax[0])).to_degrees(),
        None => 0.0,
    }
}

/// `x,y[,z]`, or `@dx,dy[,dz]` from `last` (`ToolsBase.KeyText`); z is 0 when it isn't given.
pub fn parse_point(s: &str, last: DVec3) -> Option<DVec3> {
    let (rel, s) = match s.trim().strip_prefix('@') {
        Some(r) => (true, r),
        None => (false, s.trim()),
    };
    let v: Vec<f64> = s.split(',').map(|x| x.trim().parse::<f64>()).collect::<Result<_, _>>().ok()?;
    if v.len() < 2 || v.len() > 3 {
        return None;
    }
    let p = DVec3::new(v[0], v[1], v.get(2).copied().unwrap_or(0.0));
    Some(if rel { last + p } else { p })
}

/// A number as Gambas' `Format(x, "0.##")`.
fn trim_num(x: f64, decimals: usize) -> String {
    let s = format!("{x:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sumi_cad::select::Combine;
    use sumi_file::library;

    fn design() -> Design {
        let text = r#"{"format":"sumi-e","version":30,"Models":[{"name":"Model","entities":[
            {"entity":"LINE","id":"A1","layer":"0","pts":[0,0,0,1,0,0]},
            {"entity":"LINE","id":"A2","layer":"0","pts":[0,0,0,0,0,1]}]}]}"#;
        Design::load_bytes(text.as_bytes(), &library::defaults()).unwrap()
    }

    fn pts(d: &Design, i: usize) -> Vec<f64> {
        d.entities()[i].pts.iter().map(|x| (x * 1e9).round() / 1e9).collect()
    }

    #[test]
    fn move_asks_for_the_selection_first_then_two_points() {
        let mut d = design();
        let mut e = Editor::default();
        e.start(Kind::Move, &mut d);
        assert_eq!(e.tool.as_ref().unwrap().stage, 0);
        assert!(e.selecting());
        e.pick(0, Combine::New);
        e.enter(&mut d);
        assert_eq!(e.prompt, "1 elements -> Base point");
        e.point(DVec3::ZERO, true, &mut d);
        // the mouse moving: only the preview
        e.point(DVec3::new(5.0, 0.0, 0.0), false, &mut d);
        assert_eq!(pts(&d, 0), [0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        assert!(e.tool.as_ref().unwrap().preview.is_some());
        // typed relative to the base point
        e.typed("@0,2", &mut d);
        assert_eq!(pts(&d, 0), [0.0, 2.0, 0.0, 1.0, 2.0, 0.0]);
        assert!(e.tool.is_none() && e.selection.is_empty(), "done, and the selection let go");
        assert!(e.undo(&mut d));
        assert_eq!(pts(&d, 0), [0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn rotate_scale_mirror_and_erase() {
        let mut d = design();
        let mut e = Editor::default();
        // rotate: base, Enter (the vertical axis), a typed angle
        e.pick(0, Combine::New);
        e.start(Kind::Rotate, &mut d);
        e.point(DVec3::ZERO, true, &mut d);
        e.enter(&mut d);
        assert!(e.prompt.ends_with("Angle [90]"), "{}", e.prompt);
        e.typed("90", &mut d);
        assert_eq!(pts(&d, 0), [0.0, 0.0, 0.0, 0.0, 0.0, -1.0], "counterclockwise seen from above: +X to -Z");
        // scale by a point at distance 3
        e.pick(1, Combine::New);
        e.start(Kind::Scale, &mut d);
        e.point(DVec3::ZERO, true, &mut d);
        e.point(DVec3::new(0.0, 3.0, 0.0), true, &mut d);
        assert_eq!(pts(&d, 1), [0.0, 0.0, 0.0, 0.0, 0.0, 3.0]);
        // mirror across x = 2 (two points along Z and Enter: the vertical plane), keeping the original
        e.pick(1, Combine::New);
        e.start(Kind::Mirror, &mut d);
        e.point(DVec3::new(2.0, 0.0, 0.0), true, &mut d);
        e.point(DVec3::new(2.0, 0.0, 5.0), true, &mut d);
        e.enter(&mut d);
        e.typed("y", &mut d);
        assert_eq!(d.entities().len(), 3);
        assert_eq!(pts(&d, 2), [4.0, 0.0, 0.0, 4.0, 0.0, 3.0]);
        // erase with a selection: at once
        e.pick_window(&[0, 2], Combine::New);
        e.start(Kind::Erase, &mut d);
        assert_eq!(d.entities().len(), 1);
        assert_eq!(e.history.len(), 4);
    }

    #[test]
    fn copies_and_points() {
        let mut d = design();
        let mut e = Editor::default();
        e.pick(0, Combine::New);
        e.start(Kind::Copy, &mut d);
        e.typed("M", &mut d);
        for k in 1..=2 {
            e.point(DVec3::ZERO, true, &mut d);
            e.point(DVec3::new(0.0, k as f64, 0.0), true, &mut d);
        }
        assert_eq!(d.entities().len(), 4, "multiple copies until Esc, each from its base point");
        assert_eq!(pts(&d, 3), [0.0, 2.0, 0.0, 1.0, 2.0, 0.0]);
        e.cancel();
        assert!(e.tool.is_none());
        assert_eq!(parse_point("1, 2", DVec3::ZERO), Some(DVec3::new(1.0, 2.0, 0.0)));
        assert_eq!(parse_point("@1,1,1", DVec3::ONE), Some(DVec3::splat(2.0)));
        assert_eq!(parse_point("1,a", DVec3::ZERO), None);
        assert_eq!(trim_num(90.0, 2), "90");
        assert_eq!(trim_num(1.23456, 4), "1.2346");
    }
}
