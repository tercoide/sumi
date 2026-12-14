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
    /// The ruler (`cadRuler`): marks points and says the distance, a chain's total.
    Ruler,
    /// The protractor (`cadProtractor`): a point, the vertex and another give the angle.
    Protractor,
    /// Copies of the selection in a rectangle or round a centre (`cadArray`).
    Array,
    /// A bigger or smaller copy of the selected meshes, or a hollow shell of them (`cadOffset`).
    Offset,
    /// A mesh into its faces, a polyline into its lines (`cadExplode`).
    Explode,
    /// Rounds an edge or a corner of a mesh (`cadFillet`), or cuts it flat (`cadChamfer`).
    Fillet,
    Chamfer,
    /// Cuts a loose curve at a point (`cadDivide`), or removes what is between two points (`cadBreak`).
    Divide,
    Break,
    /// Moves a face of a mesh along its normal (`cadExtrude`, Cmd PUSHPULL).
    PushPull,
    /// A profile turned about an axis (`cadRevolve`), carried along a path (`cadSweep`), or a cut plane stretched.
    Revolve,
    Sweep,
    Stretch,
    /// The selection cut by a plane (`cadTrim`, Cmd CUT).
    Trim,
    /// Selects what is inside a box given by two corners and a height (`cadSelectBox`).
    SelectBox,
    /// The area of the faces clicked (`cadArea`).
    Area,
    /// A finish on the faces clicked (`PAINT` with faces, the Paint tool).
    Paint,
    /// A NURBS surface fitted to faces of a mesh (`cadNurbsFit`, Cmd NURBSFIT).
    NurbsFit,
    /// A mesh hollowed with a wall, the faces clicked left open (`cadShell`, Cmd SHELL).
    Shell,
}

impl Kind {
    #[allow(dead_code)]
    pub const ALL: [Kind; 25] = [
        Kind::Move,
        Kind::Copy,
        Kind::Rotate,
        Kind::Scale,
        Kind::Mirror,
        Kind::Erase,
        Kind::Ruler,
        Kind::Protractor,
        Kind::Array,
        Kind::Offset,
        Kind::Explode,
        Kind::Fillet,
        Kind::Chamfer,
        Kind::Divide,
        Kind::Break,
        Kind::PushPull,
        Kind::Revolve,
        Kind::Sweep,
        Kind::Stretch,
        Kind::Trim,
        Kind::SelectBox,
        Kind::Area,
        Kind::Paint,
        Kind::NurbsFit,
        Kind::Shell,
    ];

    /// The measuring tools need no selection: they start at their first point.
    pub fn measures(self) -> bool {
        matches!(self, Kind::Ruler | Kind::Protractor)
    }

    /// Fillet and Chamfer pick an edge of a mesh and don't use the selection.
    pub fn rounds(self) -> bool {
        matches!(self, Kind::Fillet | Kind::Chamfer | Kind::PushPull)
    }

    /// Divide and Break pick a curve by pointing at it, then points on it.
    pub fn cuts(self) -> bool {
        matches!(self, Kind::Divide | Kind::Break | Kind::Area | Kind::SelectBox | Kind::Paint | Kind::NurbsFit | Kind::Shell)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Move => "Move",
            Kind::Copy => "Copy",
            Kind::Rotate => "Rotate",
            Kind::Scale => "Scale",
            Kind::Mirror => "Mirror",
            Kind::Erase => "Erase",
            Kind::Ruler => "Distance",
            Kind::Protractor => "Angle",
            Kind::Array => "Array",
            Kind::Offset => "Offset",
            Kind::Explode => "Explode",
            Kind::Fillet => "Fillet",
            Kind::Chamfer => "Chamfer",
            Kind::Divide => "Divide",
            Kind::Break => "Break",
            Kind::PushPull => "Push/pull",
            Kind::Revolve => "Revolve",
            Kind::Sweep => "Sweep",
            Kind::Stretch => "Stretch",
            Kind::Trim => "Trim",
            Kind::SelectBox => "Select by volume",
            Kind::Area => "Area",
            Kind::Paint => "Paint",
            Kind::NurbsFit => "NURBS from faces",
            Kind::Shell => "Shell",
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
    pub(crate) p2: Option<DVec3>,
    pub(crate) axis: DVec3,
    pub(crate) angle: f64,
    factor: f64,
    normal: Option<DVec3>,
    /// Copy: places copies until Esc, each from a base point again (`M`, `cadCopy.Multiple`).
    multiple: bool,
    /// How the selection looks now (`ToolsBase3D.Preview`): the same matrix the command applies.
    pub preview: Option<DMat4>,
    /// The ruler's and protractor's marked points, and the one under the mouse.
    pub pts: Vec<DVec3>,
    cursor: Option<DVec3>,
    /// The Array tool's answers so far.
    pub arr: crate::array_tool::ArrayState,
    /// The Offset tool's last distance, and whether it makes a shell.
    pub offset: f64,
    pub shell: bool,
    /// Fillet / Chamfer: the radius or distance, and the edge chosen (its mesh and the point clicked), waiting for it.
    pub size: f64,
    pub edge: Option<(usize, DVec3)>,
    /// Divide / Break: the curve chosen (stage 2: where to cut it; Break's stage 3: the second point).
    pub curve: Option<usize>,
    /// Area: the faces chosen, (mesh, face).
    pub faces: Vec<(usize, usize, f64)>,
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
            pts: Vec::new(),
            cursor: None,
            arr: Default::default(),
            offset: 0.1,
            shell: false,
            size: 0.05,
            edge: None,
            curve: None,
            faces: Vec::new(),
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
    /// The last total the ruler gave, and the last angle the protractor gave (`LastLength`, `LastAngle`).
    pub report_length: Option<f64>,
    pub report_angle: Option<f64>,
    pub report_area: Option<f64>,
    /// The point being handled was typed, not clicked (`cadArray`'s `$bTyped`).
    typing: bool,
    /// The entity under the mouse (the window sets it each frame).
    pub hover: Option<usize>,
    /// Ctrl is held (the window sets it each frame): picks add to what there is.
    pub add_pick: bool,
    /// A box the tool chose, for the window to select what is in it (lo, hi, also what it cuts).
    pub box_request: Option<(DVec3, DVec3, bool)>,
    /// A control point of a NURBS surface being moved (its grip): the entity and the point.
    pub grip: Option<(usize, usize)>,
    /// The control points per side NURBS from faces asked for last.
    density: usize,
    /// The wall Shell asked for last.
    wall: f64,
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
            report_length: None,
            report_angle: None,
            report_area: None,
            typing: false,
            hover: None,
            add_pick: false,
            box_request: None,
            grip: None,
            density: 8,
            wall: 0.1,
        }
    }
}

impl Editor {
    /// Drops the selection and the tool (another design, or an Undo).
    pub fn reset(&mut self) {
        self.selection.clear();
        self.tool = None;
        self.drawing = None;
        self.grip = None;
        self.prompt.clear();
    }

    /// Takes control point `k` of the NURBS surface `i`: the next point given is where it goes.
    pub fn take_grip(&mut self, i: usize, k: usize) {
        self.message.clear();
        self.grip = Some((i, k));
        self.show_prompt();
    }

    /// Starts drawing a shape: the selection goes (`cadEntityBuilder.Start`).
    pub fn start_draw(&mut self, shape: Shape, d: &Design) {
        self.message.clear();
        self.selection.clear();
        self.tool = None;
        self.grip = None;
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
        self.grip = None;
        self.last = Some(Again::Edit(kind));
        self.tool = Some(Tool::new(kind));
        self.run(d);
    }

    /// With entities selected the tool takes its first step; else it asks for them (`Run`).
    fn run(&mut self, d: &mut Design) {
        let Some(t) = &mut self.tool else { return };
        if t.kind.rounds() || t.kind.cuts() {
            t.edge = None;
            t.curve = None;
            t.faces.clear();
            t.p2 = None;
            t.stage = 1;
            // Shell hollows the selected mesh, else the first one clicked
            if t.kind == Kind::Shell {
                t.shell = false;
                t.edge = self.selection.iter().find(|&&i| d.entities().get(i).is_some_and(|e| e.entity == "MESH")).map(|&i| (i, DVec3::ZERO));
            }
            // NURBS from faces starts with all the faces of a selected mesh
            if t.kind == Kind::NurbsFit {
                if let Some(&i) = self.selection.iter().find(|&&i| d.entities().get(i).is_some_and(|e| e.entity == "MESH")) {
                    let (faces, _) = sumi_geom::imprint::mesh_of(&d.entities()[i]);
                    t.faces = faces.iter().enumerate().map(|(f, p)| (i, f, sumi_geom::imprint::polygon_area(p))).collect();
                }
            }
            self.show_prompt();
            return;
        }
        if t.kind.measures() {
            t.pts.clear();
            t.cursor = None;
            t.base = None;
            t.stage = 1;
            self.show_prompt();
            return;
        }
        if self.selection.is_empty() {
            t.stage = 0;
            self.prompt = "Select entities, then Enter".into();
            return;
        }
        if t.kind == Kind::Explode {
            self.message = match d.explode(&mut self.history, &self.selection) {
                Ok((_, n)) => format!("{n} entities exploded"),
                Err(e) => e,
            };
            self.finish();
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
        if self.grip.is_some() {
            self.prompt = "Move control point: where it goes [Esc: leave it]".into();
            return;
        }
        let Some(t) = &self.tool else {
            self.prompt.clear();
            return;
        };
        if t.kind.measures() {
            self.prompt = measure_prompt(t);
            return;
        }
        if crate::solid_tools::is_solid_tool(t.kind) && t.stage > 0 {
            self.prompt = format!("{n} elements -> {}", crate::solid_tools::prompt(t.kind, t.stage, t.angle));
            return;
        }
        if t.kind.cuts() {
            if t.kind == Kind::SelectBox {
                let step = match t.stage {
                    1 => "First corner of the box",
                    2 => "Opposite corner [C: also what the box cuts]",
                    _ => "Height of the box, or Enter for all the height",
                };
                self.prompt = format!("Select by volume -> {step}{}", if t.shell { " [crossing]" } else { "" });
                return;
            }
            if t.kind == Kind::NurbsFit {
                self.prompt = if t.stage == 2 {
                    format!("NURBS from faces -> Control points per side [{}] [R: {} the faces]", self.density, if t.shell { "keep" } else { "replace" })
                } else if t.faces.is_empty() {
                    "NURBS from faces -> Click the faces to convert (Ctrl adds more)".into()
                } else {
                    format!("NURBS from faces -> {} faces [Ctrl+click adds or removes; Enter: continue]", t.faces.len())
                };
                return;
            }
            if t.kind == Kind::Shell {
                self.prompt = if t.stage == 2 {
                    let (way, other) = if t.shell { ("outward", "inward") } else { ("inward", "outward") };
                    format!("Shell -> Wall thickness, {way} [{}] [O: {other}]", trim_num(self.wall, 3))
                } else if t.edge.is_none() {
                    "Shell -> Click the solid to hollow".into()
                } else if t.faces.is_empty() {
                    "Shell -> Click the faces to leave open [Enter: closed]".into()
                } else {
                    format!("Shell -> {} faces open [click adds or removes; Enter: continue]", t.faces.len())
                };
                return;
            }
            if t.kind == Kind::Paint {
                self.prompt = if t.faces.is_empty() {
                    "Paint -> Click faces of meshes (Ctrl adds more) [Esc: exit]".into()
                } else {
                    format!("Paint -> {} faces: type the finish's name, or - to take it away [Ctrl+click adds or removes]", t.faces.len())
                };
                return;
            }
            if t.kind == Kind::Area {
                let total = crate::solid_tools::area_total(t);
                self.prompt = if t.faces.is_empty() {
                    "Area -> Click a face of a mesh (Ctrl adds more) [Esc: exit]".into()
                } else {
                    format!("Area -> {} faces: {:.3} m² [Ctrl+click adds or removes; Enter: finish]", t.faces.len(), total.unwrap_or(0.0))
                };
                return;
            }
            let step = match (t.kind, t.stage) {
                (_, 1) => "Point at the curve to cut: a line, polyline, circle or arc [Esc: exit]",
                (Kind::Divide, _) => "Point where to cut it",
                (_, 2) => "First point of what goes",
                _ => "Second point of what goes",
            };
            self.prompt = format!("{} -> {step}", t.kind.name());
            return;
        }
        if t.kind.rounds() {
            let what = if t.kind == Kind::Chamfer { "distance" } else { "radius" };
            self.prompt = if t.kind == Kind::PushPull {
                if t.stage == 1 {
                    "Push/pull -> Click a face of a mesh [Esc: exit]".to_string()
                } else {
                    format!("Push/pull -> Distance (negative: in) [{}]", trim_num(t.size, 3))
                }
            } else if t.stage == 1 {
                format!("{} -> Pick an edge or a corner of a mesh [{what} {}; type a number to change it]", t.kind.name(), trim_num(t.size, 3))
            } else {
                format!("{} -> {} [{}]", t.kind.name(), what, trim_num(t.size, 3))
            };
            return;
        }
        if t.kind == Kind::Array && t.stage > 0 {
            self.prompt = format!("{n} elements -> {}", t.arr.prompt(t.stage));
            return;
        }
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
            (Kind::Explode, _) => "Select entities to explode",
            (Kind::Offset, _) if t.shell => "Shell wall (negative: inside) [S: offset copy]",
            (Kind::Offset, _) => "Distance (negative: smaller; for a curve, negative: to its right) [S: shell]",
            (Kind::Ruler | Kind::Protractor | Kind::Array | Kind::Fillet | Kind::Chamfer | Kind::Divide | Kind::Break | Kind::PushPull | Kind::Revolve | Kind::Sweep | Kind::Stretch | Kind::Trim | Kind::Area | Kind::SelectBox | Kind::Paint | Kind::NurbsFit | Kind::Shell, _) => "",
        };
        let extra = match (t.kind, t.stage) {
            (Kind::Rotate, 3) => format!(" [{}]", trim_num(t.angle, 2)),
            (Kind::Scale, 2) => format!(" [{}]", trim_num(t.factor, 4)),
            (Kind::Offset, _) => format!(" [{}]", trim_num(t.offset, 3)),
            _ => String::new(),
        };
        self.prompt = if t.stage == 0 { step.into() } else { format!("{n} elements -> {step}{extra}") };
    }

    /// The ruler's and protractor's points (`cadRuler.Point`, `cadProtractor.Point`).
    fn measure_point(&mut self, p: DVec3, definitive: bool) {
        let Some(t) = &mut self.tool else { return };
        t.cursor = Some(p);
        if definitive {
            t.pts.push(p);
            t.base = Some(p);
            if t.kind == Kind::Protractor && t.pts.len() == 3 {
                match se_core::measure::angle(t.pts[0], t.pts[1], t.pts[2]) {
                    Some(a) => {
                        self.message = format!("Angle = {:.3}°", a);
                        self.report_angle = Some(a);
                        self.run_measure();
                        return;
                    }
                    None => {
                        self.message = "The points must differ from the vertex".into();
                        t.pts.pop();
                        t.base = t.pts.last().copied();
                    }
                }
            }
        }
        self.show_prompt();
    }

    /// Enter ends a ruler's measure and starts another; with nothing marked it leaves the tool.
    fn measure_enter(&mut self) {
        let Some(t) = &mut self.tool else { return };
        match (t.kind, t.pts.len()) {
            (_, 0) => {
                self.tool = None;
                self.prompt.clear();
            }
            (Kind::Ruler, n) if n >= 2 => {
                let segs = se_core::measure::segments(&t.pts);
                let total: f64 = segs.iter().sum();
                self.message = format!("Last segment = {:.3}, Total length = {:.3}", segs[segs.len() - 1], total);
                self.report_length = Some(total);
                self.run_measure();
            }
            _ => self.show_prompt(),
        }
    }

    /// Another measure, from the first point.
    fn run_measure(&mut self) {
        if let Some(t) = &mut self.tool {
            t.pts.clear();
            t.cursor = None;
            t.base = None;
            t.stage = 1;
        }
        self.show_prompt();
    }

    /// The box is chosen: the tool ends and the window selects what is in it.
    fn box_done(&mut self, height: Option<f64>) {
        let Some(t) = self.tool.take() else { return };
        let (Some(a), Some(b)) = (t.base, t.p2) else { return };
        let (mut lo, mut hi) = (a.min(b), a.max(b));
        match height {
            Some(h) => hi.y = lo.y + h,
            None if (b.y - a.y).abs() < 1e-6 => {
                lo.y = -1e9;
                hi.y = 1e9;
            }
            None => {}
        }
        self.box_request = Some((lo, hi, t.shell));
        self.prompt.clear();
    }

    /// Divide / Break clicks: the curve under the mouse, then the points.
    fn cut_point(&mut self, p: DVec3, d: &mut Design) {
        let hover = self.hover;
        let Some(t) = &mut self.tool else { return };
        if t.kind == Kind::SelectBox {
            match t.stage {
                1 => {
                    t.base = Some(p);
                    t.stage = 2;
                }
                2 => {
                    let b = t.base.unwrap_or(p);
                    t.p2 = Some(p);
                    if (p.y - b.y).abs() < 1e-6 {
                        t.stage = 3;
                    } else {
                        self.box_done(None);
                    }
                }
                _ => {}
            }
            return;
        }
        if matches!(t.kind, Kind::NurbsFit | Kind::Shell) && t.stage == 2 {
            return;
        }
        if t.kind == Kind::Shell {
            let Some(i) = hover.filter(|&i| d.entities().get(i).is_some_and(|e| e.entity == "MESH")) else {
                self.message = "Click a face of a mesh".into();
                return;
            };
            // the first click (or one on another mesh) chooses the solid; then each click opens or closes a face
            if t.edge.map(|e| e.0) != Some(i) {
                t.edge = Some((i, p));
                t.faces.clear();
                return;
            }
            let (faces, _) = sumi_geom::imprint::mesh_of(&d.entities()[i]);
            let Some(f) = sumi_geom::imprint::face_near(&faces, p) else { return };
            match t.faces.iter().position(|x| x.1 == f) {
                Some(k) => drop(t.faces.remove(k)),
                None => t.faces.push((i, f, sumi_geom::imprint::polygon_area(&faces[f]))),
            }
            return;
        }
        if matches!(t.kind, Kind::Area | Kind::Paint | Kind::NurbsFit) {
            let Some(i) = hover.filter(|&i| d.entities().get(i).is_some_and(|e| e.entity == "MESH")) else {
                self.message = "Click a face of a mesh".into();
                return;
            };
            let (faces, _) = sumi_geom::imprint::mesh_of(&d.entities()[i]);
            let Some(f) = sumi_geom::imprint::face_near(&faces, p) else { return };
            // Ctrl adds or removes; a plain click starts again
            let area = sumi_geom::imprint::polygon_area(&faces[f]);
            // the faces of a surface to fit are all of one mesh
            if t.kind == Kind::NurbsFit && t.faces.first().is_some_and(|x| x.0 != i) {
                t.faces.clear();
            }
            if self.add_pick {
                match t.faces.iter().position(|x| (x.0, x.1) == (i, f)) {
                    Some(k) => drop(t.faces.remove(k)),
                    None => t.faces.push((i, f, area)),
                }
            } else {
                t.faces = vec![(i, f, area)];
            }
            return;
        }
        match (t.kind, t.stage) {
            (_, 1) => match hover.filter(|&i| d.entities().get(i).is_some_and(|e| sumi_geom::imprint::curve_points(e).is_some())) {
                Some(i) => {
                    t.curve = Some(i);
                    t.stage = 2;
                }
                None => self.message = "Point at a line, polyline, circle or arc".into(),
            },
            (Kind::Divide, _) => {
                let i = t.curve.take();
                t.stage = 1;
                if let Some(i) = i {
                    self.message = d.cut_curve(&mut self.history, i, p, None).unwrap_or_else(|e| e);
                }
            }
            (_, 2) => {
                t.p2 = Some(p);
                t.stage = 3;
            }
            _ => {
                let (i, p1) = (t.curve.take(), t.p2.take());
                t.stage = 1;
                if let (Some(i), Some(p1)) = (i, p1) {
                    self.message = d.cut_curve(&mut self.history, i, p1, Some(p)).unwrap_or_else(|e| e);
                }
            }
        }
    }

    /// Fillet / Chamfer with the size: the edge chosen is rounded, and the tool asks for another.
    fn round_run(&mut self, size: f64, d: &mut Design) {
        let Some(t) = &mut self.tool else { return };
        let (chamfer, edge, push) = (t.kind == Kind::Chamfer, t.edge.take(), t.kind == Kind::PushPull);
        t.stage = 1;
        let Some((i, p)) = edge else { return };
        let done = if push { d.push_pull(&mut self.history, i, p, size) } else { d.fillet(&mut self.history, i, p, size, chamfer) };
        self.message = match done {
            Ok(m) => m,
            Err(e) => e,
        };
        self.show_prompt();
    }

    /// The Offset tool with its distance: the selected meshes grow, shrink or become shells.
    fn offset_run(&mut self, dist: f64, d: &mut Design) {
        let shell = self.tool.as_ref().is_some_and(|t| t.shell);
        let curves = !self.selection.is_empty()
            && self.selection.iter().all(|&i| d.entities().get(i).is_some_and(|e| matches!(e.entity.as_str(), "LINE" | "POLYLINE" | "LWPOLYLINE" | "RECTANGLE" | "CIRCLE" | "ARC")));
        if curves {
            match d.offset_curve(&mut self.history, &self.selection, dist) {
                Ok(m) => {
                    self.message = format!("{} curves offset", m.len());
                    self.finish();
                }
                Err(e) => self.message = e,
            }
            return;
        }
        match d.offset_mesh(&mut self.history, &self.selection, dist, shell) {
            Ok(m) => {
                self.message = format!("{} meshes {}", m.len(), if shell { "made hollow" } else { "offset" });
                self.finish();
            }
            Err(e) => self.message = e,
        }
    }

    /// Shell with its wall: the mesh chosen is hollowed, the faces picked left open.
    fn shell_run(&mut self, thickness: f64, d: &mut Design) {
        let Some(t) = &self.tool else { return };
        let Some((mesh, _)) = t.edge else { return };
        let (open, outward): (Vec<usize>, bool) = (t.faces.iter().map(|f| f.1).collect(), t.shell);
        self.wall = thickness;
        match d.shell_mesh(&mut self.history, mesh, &open, thickness, outward) {
            Ok(m) => {
                self.finish();
                self.message = m;
            }
            Err(e) => self.message = e,
        }
    }

    /// NURBS from faces with its density: the surface is selected and the tool ends.
    fn fit_run(&mut self, density: usize, d: &mut Design) {
        let Some(t) = &self.tool else { return };
        let Some(mesh) = t.faces.first().map(|f| f.0) else { return };
        let (faces, replace): (Vec<usize>, bool) = (t.faces.iter().map(|f| f.1).collect(), t.shell);
        self.density = density;
        match d.nurbs_fit(&mut self.history, mesh, &faces, density, replace) {
            Ok((at, m)) => {
                self.finish();
                self.selection = vec![at];
                self.message = m;
            }
            Err(e) => self.message = e,
        }
    }

    /// Ends the tool and lets the selection go (`ToolsBase.Finish`).
    fn finish(&mut self) {
        self.tool = None;
        self.selection.clear();
        self.prompt.clear();
    }

    /// Esc: the tool stops (`Cancel`); with no tool, the selection goes.
    pub fn cancel(&mut self) {
        if self.grip.is_some() {
            self.grip = None;
        } else if self.drawing.is_some() {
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
        if let Some((i, k)) = self.grip {
            if definitive {
                self.grip = None;
                if let Err(e) = d.move_control_point(&mut self.history, i, k, p) {
                    self.message = e;
                }
                self.show_prompt();
            }
            return;
        }
        let Some(t) = &mut self.tool else { return };
        if t.stage == 0 {
            return;
        }
        let mut apply: Option<(DMat4, bool)> = None;
        if t.kind.measures() {
            self.measure_point(p, definitive);
            return;
        }
        if crate::solid_tools::is_solid_tool(t.kind) {
            self.solid_point(p, definitive, d);
            self.show_prompt();
            return;
        }
        if t.kind.cuts() {
            if definitive {
                self.cut_point(p, d);
            }
            self.show_prompt();
            return;
        }
        if t.kind.rounds() {
            if definitive && t.stage == 1 {
                match self.hover.filter(|&i| d.entities().get(i).is_some_and(|e| e.entity == "MESH")) {
                    Some(i) => {
                        t.edge = Some((i, p));
                        t.stage = 2;
                    }
                    None => self.message = "Point at a face of a mesh, near the edge or the corner to round".into(),
                }
            }
            self.show_prompt();
            return;
        }
        if t.kind == Kind::Array {
            let typed = self.typing;
            self.array_point(p, definitive, typed, d);
            self.show_prompt();
            return;
        }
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
            Kind::Erase | Kind::Ruler | Kind::Protractor | Kind::Array | Kind::Offset | Kind::Explode | Kind::Fillet | Kind::Chamfer | Kind::Divide | Kind::Break | Kind::PushPull | Kind::Revolve | Kind::Sweep | Kind::Stretch | Kind::Trim | Kind::Area | Kind::SelectBox | Kind::Paint | Kind::NurbsFit | Kind::Shell => {}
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
        if self.grip.take().is_some() {
            self.show_prompt();
            return;
        }
        let Some(t) = &mut self.tool else { return };
        if t.kind == Kind::Shell && t.edge.is_some() {
            if t.stage == 2 {
                self.shell_run(self.wall, d);
            } else {
                t.stage = 2;
                self.show_prompt();
            }
            return;
        }
        if t.kind == Kind::NurbsFit && !t.faces.is_empty() {
            if t.stage == 2 {
                self.fit_run(self.density, d);
            } else {
                t.stage = 2;
                self.show_prompt();
            }
            return;
        }
        let mut apply = None;
        if t.kind.measures() {
            self.measure_enter();
            return;
        }
        if crate::solid_tools::is_solid_tool(t.kind) && t.stage > 0 {
            self.solid_enter(d);
            self.show_prompt();
            return;
        }
        if t.kind == Kind::SelectBox {
            if t.stage == 3 {
                self.box_done(None);
            }
            return;
        }
        if t.kind == Kind::Paint && !t.faces.is_empty() {
            self.message = format!("Type the finish's name: {}", d.finish_names().join(", "));
            return;
        }
        if t.kind == Kind::Area && !t.faces.is_empty() {
            let total = crate::solid_tools::area_total(t).unwrap_or(0.0);
            self.message = format!("Area = {total:.3} m² ({} faces)", t.faces.len());
            self.report_area = Some(total);
            t.faces.clear();
            self.show_prompt();
            return;
        }
        if t.kind.cuts() {
            // Enter ends the tool
            self.tool = None;
            self.prompt.clear();
            return;
        }
        if t.kind.rounds() {
            if t.stage == 2 {
                let s = t.size;
                self.round_run(s, d);
            } else {
                // Enter without an edge ends the tool
                self.tool = None;
                self.prompt.clear();
            }
            return;
        }
        if t.kind == Kind::Array && t.stage > 0 {
            self.array_enter(d);
            self.show_prompt();
            return;
        }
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
            (Kind::Offset, _) => {
                let d0 = t.offset;
                self.offset_run(d0, d);
                return;
            }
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
                Some(p) => {
                    self.typing = true;
                    self.point(p, true, d);
                    self.typing = false;
                }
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
        if t.kind == Kind::Shell {
            if t.stage == 2 && f > 0.0 {
                self.shell_run(f, d);
            } else {
                self.message = "The thickness must be over zero".into();
            }
            return;
        }
        if t.kind == Kind::NurbsFit {
            if t.stage == 2 && f >= 2.0 {
                self.fit_run(f.min(32.0) as usize, d);
            } else {
                self.message = format!("Bad input: {f}");
            }
            return;
        }
        if t.kind == Kind::SelectBox {
            if t.stage == 3 && f > 0.0 {
                self.box_done(Some(f));
            } else {
                self.message = format!("Bad input: {f}");
            }
            return;
        }
        if crate::solid_tools::is_solid_tool(t.kind) {
            self.solid_value(f, d);
            self.show_prompt();
            return;
        }
        if t.kind.rounds() {
            if f <= 0.0 && t.kind != Kind::PushPull || f == 0.0 {
                self.message = "The size must be more than 0".into();
                return;
            }
            t.size = f;
            if t.stage == 2 {
                self.round_run(f, d);
            } else {
                self.show_prompt();
            }
            return;
        }
        if t.kind == Kind::Offset {
            if f == 0.0 {
                self.message = "The distance must not be zero".into();
                return;
            }
            t.offset = f;
            self.offset_run(f, d);
            return;
        }
        if t.kind == Kind::Array {
            self.array_value(f, d);
            self.show_prompt();
            return;
        }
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
        if t.kind == Kind::Paint {
            let faces: Vec<(usize, usize)> = t.faces.iter().map(|f| (f.0, f.1)).collect();
            if faces.is_empty() {
                self.message = "Click faces of meshes first".into();
                return;
            }
            let names = d.finish_names();
            let name = if w == "-" {
                Some(String::new())
            } else {
                names.iter().find(|n| n.eq_ignore_ascii_case(w)).cloned()
            };
            match name {
                Some(name) => {
                    let n = d.paint_faces(&mut self.history, &faces, &name);
                    t.faces.clear();
                    self.message = if name.is_empty() { format!("{n} faces lost their finish") } else { format!("{n} faces got {name}") };
                }
                None => self.message = format!("No finish {w}. They are: {}", names.join(", ")),
            }
            self.show_prompt();
            return;
        }
        if t.kind == Kind::Shell && t.stage == 2 && w.eq_ignore_ascii_case("o") {
            // `shell` is the Outward switch here
            t.shell = !t.shell;
            self.show_prompt();
            return;
        }
        if t.kind == Kind::NurbsFit && t.stage == 2 && w.eq_ignore_ascii_case("r") {
            // `shell` is the Replace switch here
            t.shell = !t.shell;
            self.show_prompt();
            return;
        }
        if t.kind == Kind::SelectBox && w.eq_ignore_ascii_case("c") {
            t.shell = !t.shell;
            self.show_prompt();
            return;
        }
        if t.kind == Kind::Trim && t.stage == 4 && w.eq_ignore_ascii_case("b") {
            self.solid_enter(d);
            return;
        }
        if t.kind == Kind::Offset {
            if w.eq_ignore_ascii_case("s") {
                t.shell = !t.shell;
            } else {
                self.message = format!("Bad input: {w}");
            }
            self.show_prompt();
            return;
        }
        if t.kind == Kind::Array {
            self.array_word(w, d);
            self.show_prompt();
            return;
        }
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
        self.drawing.is_none() && self.grip.is_none() && self.tool.as_ref().is_none_or(|t| t.stage == 0)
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
/// What a measuring tool asks and says now (`cadRuler.StepPrompt`, `cadProtractor.StepPrompt`).
fn measure_prompt(t: &Tool) -> String {
    let mut chain = t.pts.clone();
    if let (Some(c), true) = (t.cursor, !t.pts.is_empty()) {
        chain.push(c);
    }
    let step = match t.kind {
        Kind::Ruler => match chain.len() {
            0 => "First point".to_string(),
            1 => "Next point [Enter: finish]".to_string(),
            _ => {
                let segs = se_core::measure::segments(&chain);
                let total: f64 = segs.iter().sum();
                format!("Last segment = {:.3}, Total length = {:.3} [Enter: finish]", segs[segs.len() - 1], total)
            }
        },
        _ => match t.pts.len() {
            0 => "First point".to_string(),
            1 => "Vertex".to_string(),
            _ => match t.cursor.and_then(|c| se_core::measure::angle(t.pts[0], t.pts[1], c)) {
                Some(a) => format!("Last point: Angle = {a:.3}°"),
                None => "Last point".to_string(),
            },
        },
    };
    format!("{} -> {step}", t.kind.name())
}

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
pub(crate) fn trim_num(x: f64, decimals: usize) -> String {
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
