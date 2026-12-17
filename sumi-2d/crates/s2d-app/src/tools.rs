//! Tools: drawing (line, polyline, circle, arc, rectangle, polygon, ellipse, point), editing (erase, move, copy,
//! rotate, scale, mirror, stretch, array, explode) and cutting (offset, trim, break, divide, on `s2d_core::curves`;
//! fillet, chamfer, on `s2d_core::corner`), as Gambas'
//! `ToolsBase` and its tools. Each tool is in a named step (`step`, Gambas' `ExpectedParam`); a click gives a
//! point, the command line gives text (a point "x,y", a relative one "@dx,dy", a number, a letter), Enter and the
//! right click give empty text, which takes the default or ends. Editing tools ask for a selection first when
//! there is none ("select"): clicks and windows select, Enter goes on.

use glam::{DVec2, DVec3};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;
use std::sync::Mutex;

use s2d_core::entity::{Arc, Circle, Ellipse, Line, LwPolyline, LwVertex, Point};
use s2d_core::transform::Similarity;
use s2d_core::{curves, lineweights, Entity, EntityKind, Handle};

use crate::blockui::InsertJob;
use crate::doc::Doc;
use crate::dimtool::{self, DimBuild};
use crate::builders::{self, Build};
use crate::textedit::{TextEdit, TextKey};
use crate::i18n::{tf, tr};

/// Coordinates beyond this are refused (Gambas' `gcd.MaxCoordinate`).
pub const MAX_COORDINATE: f64 = 1e9;

/// Decimals of distances, areas and angles the measuring tools give (the program's `DigitsInquiries`).
static INQUIRY_DIGITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(2);

pub fn set_inquiry_digits(n: i32) {
    INQUIRY_DIGITS.store(n.clamp(0, 8) as usize, std::sync::atomic::Ordering::Relaxed);
}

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
    Offset,
    Trim,
    Break,
    Divide,
    Fillet,
    Chamfer,
    Explode,
    Array,
    Stretch,
    Ruler,
    Protractor,
    Area,
    Text,
    Hatch,
    DimLinear,
    DimAligned,
    DimAngular,
    DimDiameter,
    DimRadius,
    DimOrdinate,
    DimArc,
    DimHorizontal,
    DimVertical,
    DimBaseline,
    DimContinue,
    // the builders (`builders.rs`)
    Ray,
    Spline,
    Solid,
    Face3d,
    MLine,
    Leader,
    MultiLeader,
    Attdef,
    Text3d,
    Viewport,
    SelectPoly,
    /// Placing a block chosen in the Blocks tab (`blockui`)
    Insert,
    /// Points for a dialog (the block creator's insertion point, the print window): the step is the prompt
    Pick,
}

impl Tool {
    /// Every tool (the toolbar's groups must hold each once)
    #[cfg(test)]
    pub const ALL: [Tool; 52] = [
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
        Tool::Offset,
        Tool::Trim,
        Tool::Break,
        Tool::Divide,
        Tool::Fillet,
        Tool::Chamfer,
        Tool::Explode,
        Tool::Array,
        Tool::Stretch,
        Tool::Ruler,
        Tool::Protractor,
        Tool::Area,
        Tool::Text,
        Tool::Hatch,
        Tool::DimLinear,
        Tool::DimAligned,
        Tool::DimAngular,
        Tool::DimDiameter,
        Tool::DimRadius,
        Tool::DimOrdinate,
        Tool::DimArc,
        Tool::DimHorizontal,
        Tool::DimVertical,
        Tool::DimBaseline,
        Tool::DimContinue,
        Tool::Ray,
        Tool::Spline,
        Tool::Solid,
        Tool::Face3d,
        Tool::MLine,
        Tool::Leader,
        Tool::MultiLeader,
        Tool::Attdef,
        Tool::Text3d,
        Tool::Viewport,
        Tool::SelectPoly,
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
            Tool::Offset => "Offset",
            Tool::Trim => "Trim",
            Tool::Break => "Break",
            Tool::Divide => "Divide",
            Tool::Fillet => "Fillet",
            Tool::Chamfer => "Chamfer",
            Tool::Explode => "Explode",
            Tool::Array => "Array",
            Tool::Stretch => "Stretch",
            Tool::Ruler => "Ruler",
            Tool::Protractor => "Protractor",
            Tool::Area => "Area",
            Tool::Text => "Text",
            Tool::Hatch => "Hatch",
            Tool::DimLinear => "Linear dim",
            Tool::DimAligned => "Aligned dim",
            Tool::DimAngular => "Angle dim",
            Tool::DimDiameter => "Diameter dim",
            Tool::DimRadius => "Radius dim",
            Tool::DimOrdinate => "Ordinate dim",
            Tool::DimArc => "Arc dim",
            Tool::DimHorizontal => "Horizontal dim",
            Tool::DimVertical => "Vertical dim",
            Tool::DimBaseline => "Baseline dim",
            Tool::DimContinue => "Continue dim",
            Tool::Ray => "Ray",
            Tool::Spline => "Spline",
            Tool::Solid => "Solid",
            Tool::Face3d => "3D face",
            Tool::MLine => "Multiline",
            Tool::Leader => "Leader",
            Tool::MultiLeader => "Multileader",
            Tool::Attdef => "Attribute definition",
            Tool::Text3d => "3D text",
            Tool::Viewport => "Viewport",
            Tool::SelectPoly => "Select with polyline",
            Tool::Insert => "Insert",
            Tool::Pick => "Pick",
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
            "OFFSET" | "O" => Tool::Offset,
            "TRIM" | "TR" => Tool::Trim,
            "BREAK" | "BR" => Tool::Break,
            "DIVIDE" | "DIV" => Tool::Divide,
            "FILLET" | "F" => Tool::Fillet,
            "CHAMFER" | "CHA" => Tool::Chamfer,
            "EXPLODE" | "X" => Tool::Explode,
            "ARRAY" | "AR" => Tool::Array,
            "STRETCH" | "S" => Tool::Stretch,
            "RULER" | "DIST" | "DI" => Tool::Ruler,
            "PROTRACTOR" | "MEASUREANGLE" => Tool::Protractor,
            "AREA" | "AA" => Tool::Area,
            "MTEXT" | "MT" | "TEXT" | "T" => Tool::Text,
            "HATCH" | "H" | "BHATCH" => Tool::Hatch,
            "DIMLINEAR" | "DLI" => Tool::DimLinear,
            "DIMALIGNED" | "DAL" => Tool::DimAligned,
            "DIMANGULAR" | "DAN" => Tool::DimAngular,
            "DIMDIAMETER" | "DDI" => Tool::DimDiameter,
            "DIMRADIUS" | "DRA" => Tool::DimRadius,
            "DIMORDINATE" | "DOR" => Tool::DimOrdinate,
            "DIMARC" | "DAR" => Tool::DimArc,
            "DIMHORIZONTAL" | "DHO" => Tool::DimHorizontal,
            "DIMVERTICAL" | "DVE" => Tool::DimVertical,
            "DIMBASELINE" | "DBA" => Tool::DimBaseline,
            "DIMCONTINUE" | "DCO" => Tool::DimContinue,
            "INSERT" | "I" | "DDINSERT" => Tool::Insert,
            "SELECT" => Tool::Select,
            "RAY" => Tool::Ray,
            "SPLINE" | "SPL" => Tool::Spline,
            "SOLID" | "SO" => Tool::Solid,
            "3DFACE" | "3F" => Tool::Face3d,
            "MLINE" | "ML" => Tool::MLine,
            "LEADER" | "LEAD" => Tool::Leader,
            "MLEADER" | "MLD" => Tool::MultiLeader,
            "ATTDEF" | "ATT" => Tool::Attdef,
            "TEXT3D" | "3DTEXT" => Tool::Text3d,
            "MVIEW" | "MV" | "VIEWPORT" => Tool::Viewport,
            "SELECTPOLY" | "WPOLYGON" | "WP" => Tool::SelectPoly,
            _ => return None,
        })
    }
}

/// A tool at work.
#[derive(Debug, Clone, Default)]
pub struct Job {
    pub tool: Tool,
    /// Pick: Enter ends it without a point
    pub pick_optional: bool,
    /// The named step: what the tool waits for
    pub step: &'static str,
    /// The points given
    pub points: Vec<DVec2>,
    /// Copy: several copies
    multiple: bool,
    /// Mirror: the angle of its line, once given; Arc: its start angle
    angle: f64,
    /// Arc: its radius; Ellipse: the ratio of its axes; Polygon: its sides; Offset: its distance; Divide: the
    /// first point's parameter on the entity
    value: f64,
    /// Break, Divide: the entity chosen
    target: Option<Handle>,
    /// Trim: the cutting edges
    edges: Vec<Handle>,
    /// Stretch: the selection windows (the points inside them move)
    windows: Vec<(DVec2, DVec2)>,
    /// What a measuring tool found, for the app to show when it ends
    pub info: Option<String>,
    /// Text: the text being written or edited
    pub text: Option<TextEdit>,
    /// Hatch: its pattern and the boundaries marked
    pub hatch: Option<HatchJob>,
    /// The dimension tools: the dimension being drawn
    pub dim: Option<DimBuild>,
    /// Insert: the block being placed
    pub insert: Option<InsertJob>,
    /// The builders: what is being built
    pub build: Option<Build>,
    /// Pick: the prompt after the first point
    next_prompt: &'static str,
}

/// A hatch being made (Gambas' `cadHatchBuilder` with `FHatch`).
#[derive(Debug, Clone, PartialEq)]
pub struct HatchJob {
    /// One of `hatch_patterns()`
    pub pattern: String,
    pub scale: f64,
    /// Degrees
    pub angle: f64,
    /// The boundaries marked, closed: by points (the area's outside, then its islands) and by entities
    pub loops: Vec<Vec<DVec2>>,
    /// The points clicked inside
    pub seeds: Vec<DVec2>,
}

/// The patterns offered: SOLID, then the bundled ones.
pub fn hatch_patterns() -> Vec<String> {
    std::iter::once("SOLID".to_string()).chain(s2d_core::patterns::all().into_iter().map(|p| p.name)).collect()
}

/// Array: the most copies a side (and in all), as Gambas (thousands of thousands would hang the program).
const MAX_COPIES: f64 = 10000.0;

/// The values tools remember between uses (Gambas' `Config.ToolParams`, "TOOL.name"; kept while the program runs,
/// until there is a settings file).
static TOOL_PARAMS: Mutex<BTreeMap<String, f64>> = Mutex::new(BTreeMap::new());

fn remembered(name: &str, default: f64) -> f64 {
    TOOL_PARAMS.lock().ok().and_then(|m| m.get(name).copied()).unwrap_or(default)
}

fn remember(name: &str, v: f64) {
    if let Ok(mut m) = TOOL_PARAMS.lock() {
        m.insert(name.to_string(), v);
    }
}

/// Before a tool starts: Offset and Trim start with nothing selected; Break and Divide keep a selection of one
/// curve they can cut, and drop any other.
pub fn prepare(tool: Tool, doc: &mut Doc) {
    let keep = match tool {
        Tool::Offset | Tool::Trim | Tool::Fillet | Tool::Chamfer => false,
        Tool::Break | Tool::Divide => {
            let sel = doc.selected();
            sel.len() == 1 && curves::can_cut(&sel[0].kind)
        }
        _ => true,
    };
    if !keep {
        doc.selection.clear();
    }
}

/// What a tool was given.
pub enum Input {
    Point(DVec2),
    /// Typed text; "" is Enter (or a right click)
    Text(String),
    /// Something was picked in a step that takes the first pick (`picks`): where the click was (or where the window
    /// ended), and the window's center (the click again for a click)
    Picked { at: DVec2, center: DVec2 },
}

impl Job {
    /// Starts a tool: editing tools ask for a selection when there is none.
    pub fn start(tool: Tool, doc: Option<&Doc>) -> Job {
        let step = match tool {
            Tool::Select => "",
            _ if builders::builds(tool) => {
                return Job { tool, step: builders::first_step(tool), build: Some(Build::new(tool, doc)), ..Default::default() };
            }
            Tool::Line | Tool::Polyline => "first",
            Tool::Circle | Tool::Arc | Tool::Ellipse => "center",
            Tool::Arc3 | Tool::Rectangle => "first",
            Tool::Polygon => "sides",
            Tool::Point => "point",
            Tool::Ruler | Tool::Protractor | Tool::Area => "first",
            Tool::Text => {
                let text = doc.map(TextEdit::new);
                return Job { tool, step: "place", text, ..Default::default() };
            }
            _ if dimtool::kind_of(tool).is_some() => {
                let dim = doc.and_then(|d| DimBuild::new(tool, d));
                return Job { tool, step: "point1", dim, ..Default::default() };
            }
            Tool::Hatch => {
                // the last pattern, scale and angle (Gambas' `Drawing.LastHatch`, `LastScale`, `LastAngle`)
                let names = hatch_patterns();
                let pattern = names.get(remembered("HATCH.pattern", 0.0) as usize).unwrap_or(&names[0]).clone();
                let scale = remembered("HATCH.scale", 1.0);
                let hatch = HatchJob { pattern, scale: if scale > 0.0 { scale } else { 1.0 }, angle: remembered("HATCH.angle", 0.0), loops: vec![], seeds: vec![] };
                return Job { tool, step: "options", hatch: Some(hatch), ..Default::default() };
            }
            Tool::Offset => {
                let value = remembered("OFFSET.distance", 0.1);
                return Job { tool, step: "distance", value: if value > 0.0 { value } else { 0.1 }, ..Default::default() };
            }
            Tool::Trim => "edges",
            // the block comes from the Blocks tab (`Job::insert_block`)
            Tool::Insert => "choose",
            Tool::Fillet | Tool::Chamfer => {
                let st = doc.map(|d| &d.drawing.settings);
                let value = st.map_or(0.0, |s| if tool == Tool::Fillet { s.fillet_radius } else { s.chamfer_distance1 }).max(0.0);
                return Job { tool, step: if tool == Tool::Fillet { "radius" } else { "size" }, value, ..Default::default() };
            }
            // with a selection the app explodes it at once
            Tool::Explode => "pick",
            Tool::Array if doc.is_some_and(|d| !d.selection.is_empty()) => "type",
            Tool::Break | Tool::Divide => {
                // a selection of one curve is the entity (`prepare` dropped any other)
                let sel = doc.map(|d| d.selected()).unwrap_or_default();
                let step = if tool == Tool::Break { "point" } else { "first" };
                return match sel.as_slice() {
                    [e] if curves::can_cut(&e.kind) => Job { tool, step, target: Some(e.handle), ..Default::default() },
                    _ => Job { tool, step: "pick", ..Default::default() },
                };
            }
            _ if doc.is_none_or(|d| d.selection.is_empty()) => "select",
            Tool::Erase => "select",
            Tool::Mirror => "first",
            _ => "base",
        };
        Job { tool, step, ..Default::default() }
    }

    /// Move with its base point already given: the selection follows the mouse (what is pasted).
    pub fn move_from(base: DVec2) -> Job {
        Job { tool: Tool::Move, step: "final", points: vec![base], ..Default::default() }
    }

    /// The last point given, for the perpendicular snap.
    pub fn last_point(&self) -> Option<DVec2> {
        self.points.last().copied()
    }

    /// Ended (it goes back to selecting).
    /// Asks for `count` points for a dialog, `prompt` on the command line (the next ones: `then`).
    pub fn pick(prompt: &'static str, then: &'static str, count: usize) -> Job {
        Job { tool: Tool::Pick, step: prompt, value: count as f64, next_prompt: then, ..Default::default() }
    }

    /// How many points a Pick asks for.
    pub fn picks_wanted(&self) -> usize {
        self.value as usize
    }

    /// A point for the dialog; with all of them it is done.
    fn pick_input(&mut self, input: Input, mouse: Option<DVec2>) -> Result<(), String> {
        let p = match input {
            Input::Point(p) => p,
            Input::Text(t) if t.trim().is_empty() && self.pick_optional => {
                self.step = "done";
                return Ok(());
            }
            Input::Text(t) if !t.trim().is_empty() => parse_point(&t, self.points.last().copied(), mouse)?,
            _ => return Ok(()),
        };
        self.points.push(p);
        if self.points.len() >= self.picks_wanted() {
            self.step = "done";
        } else {
            self.step = self.next_prompt;
        }
        Ok(())
    }

    pub fn done(&self) -> bool {
        self.step == "done"
    }

    /// Clicks select (the Select tool, or a tool's selection step).
    pub fn selecting(&self) -> bool {
        self.tool == Tool::Select || matches!(self.step, "select" | "edges" | "contour") || self.picks()
    }

    /// Only windows select (Stretch's selection: its windows say which points move); single clicks don't.
    pub fn windows_only(&self) -> bool {
        self.tool == Tool::Stretch && self.step == "select"
    }

    /// A selection window was drawn (Stretch keeps them).
    pub fn note_window(&mut self, lo: DVec2, hi: DVec2) {
        if self.windows_only() {
            self.windows.push((lo, hi));
        }
    }

    /// Steps that only take typed text (or Enter).
    fn typed_only(&self) -> bool {
        matches!(self.step, "keep" | "distance" | "size" | "options") || (self.tool == Tool::Fillet && self.step == "radius") || (self.tool == Tool::Array && self.step != "center")
            || (self.tool == Tool::Insert && matches!(self.step, "choose" | "attribs"))
            || self.build_typed_only()
    }

    /// A selection step that adds to what is selected until Enter.
    pub fn adds_to_selection(&self) -> bool {
        matches!(self.step, "select" | "edges" | "contour")
    }

    /// A selection step that goes back to the tool with the first pick (Gambas' `AskSelection` with `bFirstOnly`):
    /// send it `Input::Picked`.
    pub fn picks(&self) -> bool {
        matches!(self.step, "pick" | "cut") || (matches!(self.tool, Tool::Fillet | Tool::Chamfer) && matches!(self.step, "first" | "second"))
    }

    /// Windows cross whatever their direction (Trim's parts to cut).
    pub fn crossing_only(&self) -> bool {
        self.step == "cut" || self.windows_only()
    }

    /// Clicks are points for the tool.
    pub fn wants_points(&self) -> bool {
        !self.selecting() && !self.typed_only()
    }

    /// Its points snap to what is drawn (Offset's side and a selection polygon don't, as Gambas).
    pub fn snaps(&self) -> bool {
        self.wants_points() && !matches!(self.tool, Tool::Offset | Tool::Hatch | Tool::SelectPoly)
    }

    /// What the status bar asks.
    pub fn prompt(&self, mouse: Option<DVec2>, zoom: f64) -> String {
        let shown = |x: f64| format!("{x:.4}").trim_end_matches('0').trim_end_matches('.').to_string();
        match (self.tool, self.step) {
            (Tool::Select, _) => tr("Command, or click / drag a window to select"),
            (Tool::Ruler | Tool::Protractor | Tool::Area, _) => self.measure_prompt(mouse),
            (Tool::Text, _) if self.text.as_ref().is_some_and(|t| t.original.is_some()) => {
                tr("Editing the text. Enter or a click in the drawing ends, Ctrl+Enter adds a line")
            }
            (Tool::Text, _) => tr("Type the text; click to place it, or drag from point 1 to point 2. Enter ends, Ctrl+Enter adds a line"),
            (Tool::Hatch, "contour") => tr("Select the boundary entities, then press Enter"),
            (Tool::Hatch, "points") => match self.hatch.as_ref().map_or(0, |h| h.seeds.len()) {
                0 => tr("Click inside the areas to hatch, then press Enter"),
                n => tf("Areas marked: {0}. Click inside more areas, or press Enter", &[&n]),
            },
            (Tool::Hatch, _) => tr("Hatch: choose the pattern and mark the boundary"),
            _ if self.dim.is_some() => self.dim_prompt(),
            _ if self.build.is_some() => self.build_prompt(),
            (Tool::Insert, "choose") => tr("Insert: choose a block in the Blocks tab"),
            (Tool::Insert, "attribs") => tr("Insert: the attribute values"),
            (Tool::Pick, prompt) => tr(prompt),
            (Tool::Insert, _) => tf("Insertion point of block {0}", &[&self.insert.as_ref().map_or("", |i| i.block.as_str())]),
            (Tool::Stretch, "select") => tr("Stretch: select with crossing windows, Enter when done"),
            (_, "select") => tf("{0}: select entities, Enter when done", &[&tr(self.tool.name())]),
            (Tool::Line, "first") => tr("Line: first point"),
            (Tool::Line, _) => tr("Line: next point, or a length (Enter ends)"),
            (Tool::Polyline, "first") => tr("Polyline: first point"),
            (Tool::Polyline, _) => tr("Polyline: next point, or a length (C closes, Enter ends)"),
            (Tool::Circle, "center") => tr("Circle: center"),
            (Tool::Circle, _) => tr("Circle: a point on it, or the radius"),
            (Tool::Arc, "center") => tr("Arc: center"),
            (Tool::Arc, "radius") => tr("Arc: radius, or a point at that distance"),
            (Tool::Arc, "start") => tr("Arc: start angle, or a point"),
            (Tool::Arc, _) => tr("Arc: end angle, or a point (counterclockwise)"),
            (Tool::Arc3, "first") => tr("Arc: first point"),
            (Tool::Arc3, "second") => tr("Arc: second point"),
            (Tool::Arc3, _) => tr("Arc: third point"),
            (Tool::Rectangle, "first") => tr("Rectangle: first corner"),
            (Tool::Rectangle, _) => tr("Rectangle: opposite corner, or @width,height"),
            (Tool::Polygon, "sides") => tr("Polygon: number of sides (3 to 1000)"),
            (Tool::Polygon, "center") => tr("Polygon: center"),
            (Tool::Polygon, _) => tr("Polygon: a vertex, or the radius"),
            (Tool::Ellipse, "center") => tr("Ellipse: center"),
            (Tool::Ellipse, "axis") => tr("Ellipse: end of the first axis"),
            (Tool::Ellipse, "ratio") => tr("Ellipse: ratio of the other axis, or a point [0.5]"),
            (Tool::Ellipse, "start") => tr("Ellipse: start angle [0]"),
            (Tool::Ellipse, _) => tr("Ellipse: end angle [360]"),
            (Tool::Point, _) => tr("Point: where (Enter ends)"),
            (Tool::Copy, "base") if self.multiple => tr("Copy: base point for the next copy (Enter ends)"),
            (Tool::Copy, "base") => tr("Copy: base point (M: multiple copies)"),
            (_, "base") => tf("{0}: base point", &[&tr(self.tool.name())]),
            (_, "final") => tf("{0}: destination point, or @dx,dy", &[&tr(self.tool.name())]),
            (Tool::Rotate, "angle") => tf("Rotate: angle, or click a point [{0}]", &[&shown(self.rotate_angle(mouse).to_degrees())]),
            (Tool::Scale, "factor") => tf("Scale: factor, or move the mouse and click [{0}]", &[&shown(self.scale_factor(mouse, zoom))]),
            (Tool::Mirror, "first") => tr("Mirror: first point of the mirror line"),
            (Tool::Mirror, "second") => tr("Mirror: second point of the mirror line, or its angle [90]"),
            (Tool::Mirror, "keep") => tr("Mirror: keep originals (Y/N) [Y]"),
            (Tool::Offset, "distance") => tf("Offset distance [{0}]", &[&shown(self.value)]),
            (Tool::Offset, "pick") => tr("Offset: entity to offset (Enter ends)"),
            (Tool::Offset, _) => tr("Offset: side to offset"),
            (Tool::Trim, "edges") => tr("Trim: select cutting edges (Enter: all)"),
            (Tool::Trim, _) => tr("Trim: click the parts to trim (Enter ends)"),
            (Tool::Break | Tool::Divide, "pick") => tf("{0}: select only one entity", &[&tr(self.tool.name())]),
            (Tool::Break, _) => tr("Break: point where the entity breaks"),
            (Tool::Divide, "first") => tr("Divide: first break point"),
            (Tool::Divide, _) => tr("Divide: second break point"),
            (Tool::Fillet, "radius") => tf("Fillet radius [{0}]", &[&shown(self.value)]),
            (Tool::Chamfer, "size") => tf("Chamfer distance [{0}]", &[&shown(self.value)]),
            (Tool::Fillet | Tool::Chamfer, "first") => tf("{0}: select first line", &[&tr(self.tool.name())]),
            (Tool::Fillet | Tool::Chamfer, _) => tf("{0}: select second line", &[&tr(self.tool.name())]),
            (Tool::Explode, _) => tr("Explode: select an entity"),
            (Tool::Array, "type") => tf("Array: orthogonal or polar (O/P) [{0}]", &[&if remembered("ARRAY.type", 0.0) == 1.0 { "P" } else { "O" }]),
            (Tool::Array, "columns") => tf("Array: columns [{0}]", &[&remembered("ARRAY.columns", 1.0)]),
            (Tool::Array, "dx") => tf("Array: distance X [{0}]", &[&shown(remembered("ARRAY.dx", 0.0))]),
            (Tool::Array, "rows") => tf("Array: rows [{0}]", &[&remembered("ARRAY.rows", 1.0)]),
            (Tool::Array, "dy") => tf("Array: distance Y [{0}]", &[&shown(remembered("ARRAY.dy", 0.0))]),
            (Tool::Array, "count") => tf("Array: repetitions [{0}]", &[&remembered("ARRAY.count", 1.0)]),
            (Tool::Array, "angle") => tf("Array: angle [{0}]", &[&shown(remembered("ARRAY.angle", 45.0))]),
            (Tool::Array, _) => tr("Array: center point (Enter cancels)"),
            _ => tr(self.tool.name()),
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

    /// Stretch, while the second point is asked: whether a point moves (inside a window; with no windows, all
    /// of them) and by how much, to show the stretched entities as the mouse goes (Gambas' live stretch).
    pub fn stretch_preview(&self, mouse: Option<DVec2>) -> Option<(Vec<(DVec2, DVec2)>, DVec2)> {
        let m = mouse?;
        (self.tool == Tool::Stretch && self.step == "final").then(|| (self.windows.clone(), m - self.base()))
    }

    /// The entity a builder would make with the mouse where it is (shown while building).
    pub fn ghost(&self, mouse: Option<DVec2>) -> Option<EntityKind> {
        let m = mouse?;
        let base = self.base();
        match (self.tool, self.step) {
            // what is being measured: the points and the mouse
            (Tool::Ruler | Tool::Protractor | Tool::Area, _) if !self.points.is_empty() => {
                let mut pts = self.points.clone();
                pts.push(m);
                let mut k = polyline(&pts)?;
                if let (EntityKind::LwPolyline(p), Tool::Area) = (&mut k, self.tool) {
                    p.closed = p.vertices.len() > 2;
                }
                Some(k)
            }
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
        match self.tool {
            Tool::Offset | Tool::Trim | Tool::Break | Tool::Divide => return self.cutting(doc, input, mouse),
            Tool::Fillet | Tool::Chamfer => return self.corner(doc, input),
            Tool::Explode => return self.explode(doc, input),
            Tool::Array if self.step != "select" => return self.array(doc, input, mouse),
            Tool::Ruler | Tool::Protractor | Tool::Area => return self.measure(input, mouse),
            Tool::Text => return self.text_input(doc, input, mouse),
            Tool::Hatch => return self.hatch_input(doc, input),
            Tool::Insert => return self.insert_input(doc, input, mouse),
            Tool::Pick => return self.pick_input(input, mouse),
            _ if self.build.is_some() => return self.build_input(doc, input, mouse),
            _ if self.dim.is_some() => return self.dim_input(doc, input, mouse),
            _ => {}
        }
        let text = match &input {
            Input::Text(t) => Some(t.trim().to_string()),
            Input::Point(_) | Input::Picked { .. } => None,
        };
        let enter = text.as_deref() == Some("");

        // selecting: Enter goes on, or ends when nothing is selected
        if self.step == "select" {
            if !enter {
                return Err(tr("Select entities, then Enter"));
            }
            if doc.selection.is_empty() {
                self.step = "done";
            } else if self.tool == Tool::Erase {
                doc.delete_selection();
                self.step = "done";
            } else if self.tool == Tool::Array {
                self.step = "type";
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
                    _ => return Err(tr("Bad input: Y or N")),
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
            Input::Picked { .. } => return Ok(()),
            Input::Text(t) if t.trim().is_empty() => None,
            Input::Text(t) => Some(parse_point(&t, last, mouse)?),
        };
        let Some(p) = p else {
            return self.enter(doc, mouse, zoom);
        };
        if p.x.abs() > MAX_COORDINATE || p.y.abs() > MAX_COORDINATE {
            return Err(tr("Too far: coordinates up to 1e9"));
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
            (Tool::Move | Tool::Copy | Tool::Stretch, "final") => match mouse {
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
                    return Err(tr("Bad input: a factor between 1e-6 and 1e6"));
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
                    return Err(tr("The radius must be more than 0"));
                }
                let kind = EntityKind::Circle(Circle { center: base.extend(0.0), radius: n });
                add(doc, "Circle", kind);
                self.step = "done";
            }
            (Tool::Arc, "radius") => {
                if !(n > 0.0 && n < MAX_COORDINATE) {
                    return Err(tr("The radius must be more than 0"));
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
                    return Err(tr("A polygon needs from 3 to 1000 sides"));
                }
                self.value = n.round();
                self.step = "center";
            }
            (Tool::Polygon, _) => {
                if !(n > 0.0 && n < MAX_COORDINATE) {
                    return Err(tr("The radius must be more than 0"));
                }
                // a typed radius: the first vertex on +X of the center, as Gambas
                let kind = polygon(base, base + DVec2::X * n, self.value as usize).ok_or("The radius must be more than 0")?;
                add(doc, "Polygon", kind);
                self.step = "done";
            }
            (Tool::Ellipse, "ratio") => {
                if !(n > 0.0 && n <= 1e6) {
                    return Err(tr("The axis ratio must be more than 0"));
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
                    return Err(tr("The same point twice"));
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
                    return Err(tr("Click away from the center"));
                }
                return self.value(doc, d.y.atan2(d.x).to_degrees());
            }
            (Tool::Arc3 | Tool::Rectangle, "first") => {
                self.points = vec![p];
                self.step = "second";
            }
            (Tool::Arc3, "second") => {
                if self.points.last() == Some(&p) {
                    return Err(tr("The same point twice"));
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
                    return Err(tr("The axis point is on the center"));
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
            (Tool::Stretch, "final") => {
                // the points inside the windows move; with no windows (a selection made before), all of them
                let windows = self.windows.clone();
                let caught = move |q: DVec2| windows.is_empty() || windows.iter().any(|(lo, hi)| q.x >= lo.x && q.x <= hi.x && q.y >= lo.y && q.y <= hi.y);
                doc.stretch_selection(&caught, p - self.base());
                doc.selection.clear();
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
                    return Err(tr("Click away from the base point"));
                }
                return self.value(doc, d.y.atan2(d.x).to_degrees());
            }
            (Tool::Scale, "factor") => return self.value(doc, self.scale_factor(Some(p), zoom)),
            (Tool::Mirror, "second") => {
                let d = p - self.base();
                if d.length() == 0.0 {
                    return Err(tr("The mirror line needs two points"));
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

/// The cutting tools (Gambas' `cadOffset`, `cadTrim`, `cadBreak`, `cadDivide`):
/// - Offset: "distance" (typed; Enter keeps the last one), "pick" (the entity; Enter ends), "side" (a click on the
///   side the copy goes; then "pick" again).
/// - Trim: "edges" (the cutting edges, selected until Enter; none selected: everything cuts), "cut" (each pick trims
///   what is between the cuts on each side of the click; with a window that catches several, of its center; Enter
///   ends). A trimmed edge still cuts, and so do its pieces.
/// - Break: "pick" (one entity), "point" (where it breaks: the entity's nearest point). A closed polyline opens
///   there; circles and whole ellipses need two points (Divide).
/// - Divide: "pick", "first", "second": what lies between the two points goes (in closed curves, from the first
///   to the second along the curve).
impl Job {
    fn cutting(&mut self, doc: &mut Doc, input: Input, mouse: Option<DVec2>) -> Result<(), String> {
        let enter = matches!(&input, Input::Text(t) if t.trim().is_empty());
        match (self.tool, self.step) {
            (Tool::Offset, "distance") => {
                if let Input::Text(t) = &input {
                    if !enter {
                        let d = t.trim().parse::<f64>().ok().filter(|d| *d > 0.0 && *d < MAX_COORDINATE).ok_or("Bad input")?;
                        self.value = d;
                        remember("OFFSET.distance", d);
                    }
                    self.step = "pick";
                }
                Ok(())
            }
            (_, "pick" | "cut") | (Tool::Offset, "side") | (Tool::Break, "point") | (Tool::Divide, "first" | "second") if enter => {
                doc.selection.clear();
                self.step = "done";
                Ok(())
            }
            (Tool::Trim, "edges") if enter => {
                self.edges = if doc.selection.is_empty() {
                    doc.drawing.blocks.get(&doc.sheet_block()).map(|b| b.entities.values().filter(|e| e.visible).map(|e| e.handle).collect()).unwrap_or_default()
                } else {
                    doc.selected().iter().map(|e| e.handle).collect()
                };
                doc.selection.clear();
                self.step = "cut";
                Ok(())
            }
            (Tool::Offset, "pick") => {
                let Input::Picked { .. } = input else { return Ok(()) };
                let offsettable = |k: &EntityKind| curves::can_cut(k);
                if doc.selected().iter().any(|e| offsettable(&e.kind)) {
                    self.step = "side";
                    Ok(())
                } else {
                    doc.selection.clear();
                    Err(tr("Can't offset those entities"))
                }
            }
            (Tool::Offset, "side") => {
                let Input::Point(p) = input else { return Ok(()) };
                self.offset(doc, p)
            }
            (Tool::Trim, "cut") => {
                let Input::Picked { at, center } = input else { return Ok(()) };
                self.trim(doc, at, center)
            }
            (Tool::Break | Tool::Divide, "pick") => {
                let Input::Picked { .. } = input else { return Ok(()) };
                let sel = doc.selected();
                doc.selection.clear();
                match sel.as_slice() {
                    [e] if curves::can_cut(&e.kind) => {
                        doc.selection.insert(e.handle);
                        self.target = Some(e.handle);
                        self.step = if self.tool == Tool::Break { "point" } else { "first" };
                        Ok(())
                    }
                    [_] => Err(format!("Can't {} that entity", self.tool.name().to_lowercase())),
                    _ => Err(tr("Select only one entity")),
                }
            }
            (Tool::Break, "point") | (Tool::Divide, "first" | "second") => {
                let p = match input {
                    Input::Point(p) => p,
                    Input::Text(t) => parse_point(&t, self.points.last().copied(), mouse)?,
                    Input::Picked { .. } => return Ok(()),
                };
                self.points.push(p);
                if self.tool == Tool::Break { self.break_at(doc, p) } else { self.divide_at(doc, p) }
            }
            _ => Ok(()),
        }
    }

    /// Offset: a parallel copy of each selected curve on the side of `p` (one undo step), then the next entity.
    fn offset(&mut self, doc: &mut Doc, p: DVec2) -> Result<(), String> {
        let mut error = String::new();
        let mut added = Vec::new();
        for e in doc.selected() {
            match curves::offset(&e.kind, self.value, p) {
                Ok(kind) => {
                    let mut copy = e.clone();
                    copy.handle = doc.drawing.new_handle();
                    copy.kind = kind;
                    added.push(copy);
                }
                Err(why) => error = why,
            }
        }
        doc.edit("Offset", vec![], vec![], added);
        doc.selection.clear();
        self.step = "pick";
        if error.is_empty() { Ok(()) } else { Err(error) }
    }

    /// Trim: each picked entity loses what lies between the cuts on each side of the click (one undo step).
    fn trim(&mut self, doc: &mut Doc, at: DVec2, center: DVec2) -> Result<(), String> {
        let picked: Vec<Handle> = doc.selected().iter().map(|e| e.handle).collect();
        doc.selection.clear();
        let p = if picked.len() > 1 { center } else { at };
        let block = doc.sheet_block();
        // what the trims did so far: an entity as it is now, or None if it went
        let mut now: HashMap<Handle, Option<Entity>> = HashMap::new();
        let mut added: Vec<Handle> = Vec::new();
        let mut error = String::new();
        for h in picked {
            let e = match now.get(&h) {
                Some(x) => x.clone(),
                None => doc.drawing.blocks.get(&block).and_then(|b| b.entities.get(&h)).cloned(),
            };
            let Some(e) = e else { continue };
            if !curves::can_cut(&e.kind) {
                error = "Can't trim that entity".into();
                continue;
            }
            let cuts = {
                let b = doc.drawing.blocks.get(&block);
                let edges: Vec<&Entity> = self
                    .edges
                    .iter()
                    .filter(|x| **x != h)
                    .filter_map(|x| match now.get(x) {
                        Some(y) => y.as_ref(),
                        None => b.and_then(|b| b.entities.get(x)),
                    })
                    .collect();
                curves::crossings(&doc.drawing, &e, &edges)
            };
            let Some(keep) = curves::trim_ranges(&e.kind, &cuts, curves::param_at(&e.kind, p)) else {
                error = "Nothing cuts that entity there".into();
                continue;
            };
            if keep.is_empty() {
                // it was whole between two cuts: it goes
                now.insert(h, None);
                self.edges.retain(|x| *x != h);
                continue;
            }
            let was_edge = self.edges.contains(&h);
            for (i, part) in curves::apply_ranges(&mut doc.drawing, &e, &keep).into_iter().enumerate() {
                if i > 0 {
                    added.push(part.handle);
                    if was_edge {
                        self.edges.push(part.handle);
                    }
                }
                now.insert(part.handle, Some(part));
            }
        }
        let (mut changed, mut deleted) = (Vec::new(), Vec::new());
        for (h, e) in &now {
            if added.contains(h) {
                continue;
            }
            match e {
                Some(e) => changed.push(e.clone()),
                None => deleted.push(*h),
            }
        }
        let added: Vec<Entity> = added.iter().filter_map(|h| now.get(h).cloned().flatten()).collect();
        doc.edit("Trim entities", changed, deleted, added);
        if error.is_empty() { Ok(()) } else { Err(error) }
    }

    /// The entity chosen, if it is still there.
    fn target(&self, doc: &Doc) -> Option<Entity> {
        let h = self.target?;
        doc.drawing.blocks.get(&doc.sheet_block()).and_then(|b| b.entities.get(&h)).cloned()
    }

    /// Break: the entity in two at its point nearest to `p`.
    fn break_at(&mut self, doc: &mut Doc, p: DVec2) -> Result<(), String> {
        let Some(e) = self.target(doc) else {
            self.step = "pick";
            return Err(tr("Select only one entity"));
        };
        let r = curves::range(&e.kind);
        let t = curves::param_at(&e.kind, p);
        let keep = if r.closed {
            if !matches!(e.kind, EntityKind::LwPolyline(_)) {
                return Err(tr("A closed curve is broken at two points: use Divide"));
            }
            // it opens there
            vec![[t, t + r.length()]]
        } else {
            if t <= r.start + r.tolerance() || t >= r.end - r.tolerance() {
                return Err(tr("Can't break at an end"));
            }
            vec![[r.start, t], [t, r.end]]
        };
        apply_keep(doc, &e, &keep, "Break");
        self.step = "done";
        Ok(())
    }

    /// Divide: the first point is kept; with the second, what lies between them goes.
    fn divide_at(&mut self, doc: &mut Doc, p: DVec2) -> Result<(), String> {
        let Some(e) = self.target(doc) else {
            self.step = "pick";
            return Err(tr("Select only one entity"));
        };
        let t = curves::param_at(&e.kind, p);
        if self.step == "first" {
            self.value = t;
            self.step = "second";
            return Ok(());
        }
        let r = curves::range(&e.kind);
        let tol = r.tolerance();
        if (t - self.value).abs() <= tol {
            return Err(tr("The two points are the same"));
        }
        let first = self.value;
        let keep = if r.closed {
            // what goes from the second point round to the first remains
            if first < t { vec![[t, first + r.length()]] } else { vec![[t, first]] }
        } else {
            let (a, b) = (first.min(t), first.max(t));
            let mut keep = Vec::new();
            if a > r.start + tol {
                keep.push([r.start, a]);
            }
            if b < r.end - tol {
                keep.push([b, r.end]);
            }
            if keep.is_empty() {
                return Err(tr("Nothing would remain: use Erase"));
            }
            keep
        };
        apply_keep(doc, &e, &keep, "Divide");
        self.step = "done";
        Ok(())
    }
}

/// Fillet and Chamfer (`cadFillet`, `cadChamfer`): "radius" / "size" (typed; Enter keeps the drawing's,
/// $FILLETRAD / $CHAMFERA, which it becomes), "first" and "second" (lines or straight segments of polylines, by a
/// click on the side that stays). Enter while picking ends; when the corner can't be made it says why and asks for
/// the first line again.
/// Explode (`cadExplode`): a pick, or the selection there was, is exploded (`s2d_core::explode`).
/// Array (`cadArray`): the selection, "type" O or P, then columns, dx, rows, dy, or count, angle and a center; the
/// numbers offered are the last ones given.
impl Job {
    fn corner(&mut self, doc: &mut Doc, input: Input) -> Result<(), String> {
        let enter = matches!(&input, Input::Text(t) if t.trim().is_empty());
        if matches!(self.step, "radius" | "size") {
            let Input::Text(t) = &input else { return Ok(()) };
            if !enter {
                let v = t.trim().parse::<f64>().ok().filter(|v| *v >= 0.0 && *v < MAX_COORDINATE).ok_or("Bad input")?;
                self.value = v;
                let st = &mut doc.drawing.settings;
                if self.tool == Tool::Fillet { st.fillet_radius = v } else { st.chamfer_distance1 = v }
            }
            doc.selection.clear();
            self.step = "first";
            return Ok(());
        }
        if enter {
            doc.selection.clear();
            self.step = "done";
            return Ok(());
        }
        let Input::Picked { at, .. } = input else { return Ok(()) };
        let sel = doc.selected();
        // what the first pick chose stays shown
        doc.selection = self.target.into_iter().collect();
        let [e] = sel.as_slice() else { return Err(tr("Pick one line")) };
        if !s2d_core::corner::picks_a_line(e, at) {
            return Err(tr("Pick a line or a straight segment of a polyline"));
        }
        if self.step == "first" {
            self.target = Some(e.handle);
            self.points = vec![at];
            doc.selection = [e.handle].into_iter().collect();
            self.step = "second";
            return Ok(());
        }
        // the same line again: the second is still awaited
        if Some(e.handle) == self.target && matches!(e.kind, EntityKind::Line(_)) {
            return Ok(());
        }
        let Some(e1) = self.target(doc) else {
            self.step = "first";
            return Err(tr("Select first line"));
        };
        let p1 = self.points[0];
        let made = if self.tool == Tool::Fillet {
            s2d_core::corner::fillet(&mut doc.drawing, &e1, p1, e, at, self.value)
        } else {
            s2d_core::corner::chamfer(&mut doc.drawing, &e1, p1, e, at, self.value)
        };
        doc.selection.clear();
        match made {
            Ok(edit) => {
                doc.edit(self.tool.name(), edit.changed, edit.deleted, edit.added);
                self.step = "done";
                Ok(())
            }
            Err(why) => {
                self.target = None;
                self.step = "first";
                Err(why)
            }
        }
    }

    fn explode(&mut self, doc: &mut Doc, input: Input) -> Result<(), String> {
        if matches!(&input, Input::Text(t) if t.trim().is_empty()) {
            self.step = "done";
            return Ok(());
        }
        let Input::Picked { .. } = input else { return Ok(()) };
        let (mut deleted, mut added, mut blocks) = (Vec::new(), Vec::new(), Vec::new());
        let mut error = String::new();
        for e in doc.selected() {
            match s2d_core::explode::explode(&mut doc.drawing, &e) {
                Ok(x) => {
                    deleted.push(e.handle);
                    added.extend(x.parts);
                    blocks.extend(x.blocks);
                }
                Err(why) => error = why,
            }
        }
        doc.selection.clear();
        doc.edit_with_blocks("Explode", vec![], deleted, added, blocks);
        self.step = "done";
        if error.is_empty() { Ok(()) } else { Err(error) }
    }

    fn array(&mut self, doc: &mut Doc, input: Input, mouse: Option<DVec2>) -> Result<(), String> {
        let text = match input {
            Input::Text(t) => t.trim().to_string(),
            Input::Point(p) if self.step == "center" => return self.polar_array(doc, p),
            _ => return Ok(()),
        };
        // a number typed, else (Enter, or not a number: Gambas' `Try`) the one offered
        let number = |name: &str, default: f64| {
            let old = remembered(name, default);
            if text.is_empty() { old } else { text.parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(old) }
        };
        let count = |name: &str| number(name, 1.0).trunc().max(1.0);
        let too_many = || Err(format!("At most {MAX_COPIES} copies"));
        match self.step {
            "type" => {
                let t = text.chars().next().map(|c| c.to_ascii_uppercase());
                let polar = match t {
                    None => remembered("ARRAY.type", 0.0) == 1.0,
                    Some('O') => false,
                    Some('P') => true,
                    _ => return Err(tr("Bad input")),
                };
                remember("ARRAY.type", if polar { 1.0 } else { 0.0 });
                self.step = if polar { "count" } else { "columns" };
            }
            "columns" => {
                let n = count("ARRAY.columns");
                if n > MAX_COPIES {
                    return too_many();
                }
                remember("ARRAY.columns", n);
                self.step = if n > 1.0 { "dx" } else { "rows" };
            }
            "dx" | "dy" => {
                let name = if self.step == "dx" { "ARRAY.dx" } else { "ARRAY.dy" };
                let d = number(name, 0.0);
                remember(name, if d.abs() > MAX_COORDINATE { 0.0 } else { d });
                if self.step == "dx" {
                    self.step = "rows";
                } else {
                    self.orthogonal_array(doc);
                }
            }
            "rows" => {
                let n = count("ARRAY.rows");
                if n > MAX_COPIES || n * remembered("ARRAY.columns", 1.0) > MAX_COPIES {
                    return too_many();
                }
                remember("ARRAY.rows", n);
                if n > 1.0 {
                    self.step = "dy";
                } else {
                    self.orthogonal_array(doc);
                }
            }
            "count" => {
                let n = count("ARRAY.count");
                if n > MAX_COPIES {
                    return too_many();
                }
                remember("ARRAY.count", n);
                self.step = "angle";
            }
            "angle" => {
                let a = number("ARRAY.angle", 45.0);
                remember("ARRAY.angle", if a == 0.0 { 45.0 } else { a });
                self.step = "center";
            }
            _ => {
                if text.is_empty() {
                    // Enter: no array
                    doc.selection.clear();
                    self.step = "done";
                    return Ok(());
                }
                let p = parse_point(&text, self.points.last().copied(), mouse)?;
                return self.polar_array(doc, p);
            }
        }
        Ok(())
    }

    /// Columns by rows, each `dx`, `dy` from the last (the first one is the original).
    fn orthogonal_array(&mut self, doc: &mut Doc) {
        let (nx, ny) = (remembered("ARRAY.columns", 1.0) as usize, remembered("ARRAY.rows", 1.0) as usize);
        let (dx, dy) = (remembered("ARRAY.dx", 0.0), remembered("ARRAY.dy", 0.0));
        let moves: Vec<Similarity> = (0..nx)
            .flat_map(|x| (0..ny).map(move |y| (x, y)))
            .filter(|&(x, y)| x > 0 || y > 0)
            .map(|(x, y)| Similarity::translation(DVec2::new(dx * x as f64, dy * y as f64)))
            .collect();
        doc.copy_selection("Array", &moves);
        doc.selection.clear();
        self.step = "done";
    }

    /// `count` in all, turned `angle` each about `center` (the first one is the original).
    fn polar_array(&mut self, doc: &mut Doc, center: DVec2) -> Result<(), String> {
        let (n, a) = (remembered("ARRAY.count", 1.0) as usize, remembered("ARRAY.angle", 45.0).to_radians());
        let moves: Vec<Similarity> = (1..n).map(|k| Similarity::rotation(center, a * k as f64)).collect();
        doc.copy_selection("Array", &moves);
        doc.selection.clear();
        self.step = "done";
        Ok(())
    }
}

/// Text (`cadTextBuilder`, in `textedit`): a click places a new text (and moves it again), or ends an edit; Enter
/// (or the right button) ends: the text goes in the drawing, unless it is empty. Text typed on the command line is
/// written at the caret.
impl Job {
    /// Edits an MTEXT of the drawing (a double click on it): it is hidden until the edit ends.
    pub fn edit_text(doc: &mut Doc, e: &Entity) -> Option<Job> {
        let text = TextEdit::edit(e)?;
        doc.set_hidden(e.handle, true);
        doc.selection.clear();
        Some(Job { tool: Tool::Text, step: "typing", text: Some(text), ..Default::default() })
    }

    fn text_input(&mut self, doc: &mut Doc, input: Input, mouse: Option<DVec2>) -> Result<(), String> {
        let Some(t) = self.text.as_mut() else {
            self.step = "done";
            return Ok(());
        };
        match input {
            Input::Point(p) if t.original.is_none() => {
                t.move_to(p);
                t.placed = true;
                self.step = "typing";
                return Ok(());
            }
            Input::Text(s) if !s.trim().is_empty() => {
                t.key(TextKey::Type(s));
                return Ok(());
            }
            Input::Picked { .. } => return Ok(()),
            _ => {}
        }
        // Enter, or a click while editing: it ends
        if !t.placed {
            // Enter before a click: it stays where the mouse has it
            if let Some(m) = mouse {
                t.move_to(m);
            }
            t.placed = true;
        }
        t.finish(doc);
        self.step = "done";
        Ok(())
    }

    /// A drag while a new text isn't placed: its point 1 and point 2.
    pub fn text_drag(&mut self, a: DVec2, b: DVec2) {
        if let Some(t) = self.text.as_mut().filter(|t| t.original.is_none()) {
            t.drag(a, b);
            self.step = "typing";
        }
    }

    /// The tool is left without ending (Esc, another tool): an edited text shows again, unchanged.
    pub fn abandon(&mut self, doc: &mut Doc) {
        self.build_abandon(doc);
        if let Some(t) = self.text.take() {
            t.cancel(doc);
        }
    }
}

/// Hatch (`cadHatchBuilder`): the dialog ("options") chooses the pattern, its scale and angle, and how the
/// boundary is marked: "contour" selects entities (Enter goes back: each connected group of them gives its
/// outside), "points" takes clicks inside closed areas (each gives the area and its islands; Enter goes back).
/// OK makes the HATCH (one undo step); several selections and points can be marked first.
impl Job {
    fn hatch_input(&mut self, doc: &mut Doc, input: Input) -> Result<(), String> {
        let enter = matches!(&input, Input::Text(t) if t.trim().is_empty());
        let Some(h) = self.hatch.as_mut() else {
            self.step = "done";
            return Ok(());
        };
        match (self.step, input) {
            ("contour", _) if enter => {
                let chosen: Vec<Entity> = doc.selected().into_iter().filter(|e| s2d_core::boundary::can_bound(&e.kind)).collect();
                let had = !doc.selection.is_empty();
                doc.selection.clear();
                self.step = "options";
                if chosen.is_empty() {
                    return if had { Err(tr("None of the selected entities can be a boundary (lines, polylines, arcs, circles, ellipses or splines)")) } else { Ok(()) };
                }
                let refs: Vec<&Entity> = chosen.iter().collect();
                let found = s2d_core::boundary::outer_loops(&refs);
                if found.is_empty() {
                    return Err(tr("The selected entities close no area"));
                }
                h.loops.extend(found);
            }
            ("points", _) if enter => self.step = "options",
            ("points", Input::Point(p)) => {
                let block = doc.sheet_block();
                let drw = &doc.drawing;
                let shown = |e: &&Entity| e.visible && s2d_core::boundary::can_bound(&e.kind) && drw.layers.get(&e.layer).is_none_or(|l| l.visible && !l.frozen);
                let entities: Vec<&Entity> = drw.blocks.get(&block).map_or(vec![], |b| b.entities.values().filter(shown).collect());
                let found = s2d_core::boundary::loops_at(&entities, p);
                if found.is_empty() {
                    return Err(tr("There is no closed area around that point"));
                }
                // the same area twice would cancel itself in the odd-even fill
                if h.loops.iter().any(|l| same_loop(l, &found[0])) {
                    return Err(tr("That area is already marked"));
                }
                h.loops.extend(found);
                h.seeds.push(p);
            }
            _ => {}
        }
        Ok(())
    }

    /// The dialog's buttons: mark by "contour" or by "points".
    pub fn hatch_mode(&mut self, doc: &mut Doc, step: &'static str) {
        if let Some(h) = &self.hatch {
            remember_hatch(h);
        }
        doc.selection.clear();
        self.step = step;
    }

    /// OK: the HATCH with what was marked (one undo step).
    pub fn hatch_ok(&mut self, doc: &mut Doc) -> Result<(), String> {
        let Some(h) = &self.hatch else { return Ok(()) };
        if h.loops.is_empty() {
            return Err(tr("Mark the boundary first: select its entities, or pick points inside it"));
        }
        remember_hatch(h);
        let kind = EntityKind::Hatch(make_hatch(h));
        let h = doc.drawing.new_handle();
        let e = doc.new_entity(h, kind);
        doc.add_entity("Hatch", e);
        self.step = "done";
        Ok(())
    }
}

/// The last pattern, scale and angle are offered next time.
fn remember_hatch(h: &HatchJob) {
    let index = hatch_patterns().iter().position(|n| *n == h.pattern).unwrap_or(0);
    remember("HATCH.pattern", index as f64);
    remember("HATCH.scale", if h.scale > 0.0 { h.scale } else { 1.0 });
    remember("HATCH.angle", h.angle);
}

/// The same points from start to end.
fn same_loop(a: &[DVec2], b: &[DVec2]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (*p - *q).abs().max_element() <= 1e-9 * (1.0 + p.abs().max_element()))
}

/// The HATCH: each boundary a closed polyline loop (the first external), the pattern's lines laid at the scale
/// and angle (SOLID has none).
pub fn make_hatch(h: &HatchJob) -> s2d_core::entity::Hatch {
    use s2d_core::entity::{Hatch, HatchEdge, HatchLoop};
    let solid = h.pattern.eq_ignore_ascii_case("SOLID");
    let scale = if h.scale > 0.0 { h.scale } else { 1.0 };
    let loops = h
        .loops
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let mut pts = l.clone();
            if pts.len() > 1 && pts.first() == pts.last() {
                pts.pop();
            }
            let vertices = pts.into_iter().map(|at| LwVertex { at, ..Default::default() }).collect();
            // DXF 92: 2 a polyline, 1 external
            HatchLoop { flags: if i == 0 { 3 } else { 2 }, edges: vec![HatchEdge::Polyline { vertices, closed: true }], sources: vec![] }
        })
        .collect();
    let pattern_lines = if solid { vec![] } else { s2d_core::patterns::find(&h.pattern).map_or(vec![], |p| p.lines(scale, h.angle)) };
    Hatch {
        pattern: h.pattern.to_uppercase(),
        solid,
        associative: false,
        angle: h.angle.to_radians(),
        scale,
        pattern_type: 1,
        style: 0,
        loops,
        pattern_lines,
        seed_points: h.seeds.clone(),
    }
}

/// Measuring (Gambas' `cadRuler`, `cadProtractor`, `cadArea`): points, the result on the prompt as the mouse moves,
/// and on the message line when it ends. Ruler: points until Enter (the last segment and the whole length).
/// Protractor: first point, center, last point (the angle counterclockwise from the first to the last, 0 to 360).
/// Area: corners until Enter (the area and the perimeter, closed: Gambas leaves the closing side out, a bug).
impl Job {
    fn measure(&mut self, input: Input, mouse: Option<DVec2>) -> Result<(), String> {
        let p = match input {
            Input::Point(p) => p,
            Input::Text(t) if t.trim().is_empty() => {
                self.info = self.measured(None);
                self.step = "done";
                return Ok(());
            }
            Input::Text(t) => parse_point(&t, self.points.last().copied(), mouse)?,
            Input::Picked { .. } => return Ok(()),
        };
        self.points.push(p);
        self.step = match (self.tool, self.points.len()) {
            (Tool::Protractor, 1) => "center",
            (Tool::Protractor, 2) => "last",
            (Tool::Protractor, _) => {
                self.info = self.measured(None);
                "done"
            }
            _ => "next",
        };
        Ok(())
    }

    /// The result with the points given (and the mouse, while measuring); None until there is one.
    fn measured(&self, mouse: Option<DVec2>) -> Option<String> {
        let mut pts = self.points.clone();
        pts.extend(mouse);
        let digits = INQUIRY_DIGITS.load(std::sync::atomic::Ordering::Relaxed);
        let f = |x: f64| format!("{x:.digits$}");
        let length = |p: &[DVec2]| p.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
        match self.tool {
            Tool::Ruler if pts.len() > 1 => {
                let last = pts[pts.len() - 2].distance(pts[pts.len() - 1]);
                Some(format!("Last segment = {} - Total length = {}", f(last), f(length(&pts))))
            }
            Tool::Protractor if pts.len() > 2 => Some(format!("Angle = {}", f(protractor_angle(pts[0], pts[1], pts[2])))),
            Tool::Area if pts.len() > 2 => {
                let area = pts.iter().zip(pts.iter().cycle().skip(1)).map(|(a, b)| a.perp_dot(*b)).sum::<f64>().abs() / 2.0;
                let perimeter = length(&pts) + pts[pts.len() - 1].distance(pts[0]);
                Some(format!("Area = {} - Perimeter = {}", f(area), f(perimeter)))
            }
            _ => None,
        }
    }

    fn measure_prompt(&self, mouse: Option<DVec2>) -> String {
        if let Some(r) = self.measured(mouse) {
            return r;
        }
        match (self.tool, self.step) {
            (Tool::Ruler, _) => "Ruler: click the points to measure (Enter ends)".into(),
            (Tool::Protractor, "first") => "Protractor: first point".into(),
            (Tool::Protractor, "center") => "Protractor: center".into(),
            (Tool::Protractor, _) => "Protractor: last point".into(),
            _ => "Area: click the corners of the area (Enter ends)".into(),
        }
    }
}

/// The angle at `center` from `first` to `last`, counterclockwise, 0 to 360 degrees.
fn protractor_angle(first: DVec2, center: DVec2, last: DVec2) -> f64 {
    let (v1, v2) = (first - center, last - center);
    let a = v1.perp_dot(v2).abs().atan2(v1.dot(v2)).to_degrees();
    if v1.perp_dot(v2) < 0.0 { 360.0 - a } else { a }
}

/// Puts the parts `keep` of `e` in its place (the first takes its handle) as one undo step (`cadBreak.ApplyKeep`).
fn apply_keep(doc: &mut Doc, e: &Entity, keep: &[[f64; 2]], name: &str) {
    let mut parts = curves::apply_ranges(&mut doc.drawing, e, keep);
    if parts.is_empty() {
        return;
    }
    let first = parts.remove(0);
    doc.edit(name, vec![first], vec![], parts);
    doc.selection.clear();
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

pub(crate) fn add(doc: &mut Doc, name: &str, kind: EntityKind) {
    let h = doc.drawing.new_handle();
    let e = doc.new_entity(h, kind);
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

    fn entities(doc: &Doc) -> Vec<Entity> {
        doc.drawing.blocks[&doc.sheet_block()].entities.values().cloned().collect()
    }

    fn pick(job: &mut Job, doc: &mut Doc, h: Handle, at: DVec2) -> Result<(), String> {
        doc.selection = [h].into_iter().collect();
        job.input(doc, Input::Picked { at, center: at }, Some(at), 1.0)
    }

    fn ends(e: &Entity) -> (DVec2, DVec2) {
        let EntityKind::Line(l) = &e.kind else { panic!("{e:?}") };
        (l.start.truncate(), l.end.truncate())
    }

    #[test]
    fn offset_asks_the_distance_the_entity_and_the_side() {
        let mut doc = doc_with_line();
        let h = entities(&doc)[0].handle;
        doc.select_all();
        prepare(Tool::Offset, &mut doc);
        assert!(doc.selection.is_empty());
        let mut job = Job::start(Tool::Offset, Some(&doc));
        assert_eq!(job.step, "distance");
        assert!(job.input(&mut doc, Input::Text("-1".into()), None, 1.0).is_err());
        job.input(&mut doc, Input::Text("2".into()), None, 1.0).unwrap();
        assert_eq!(job.step, "pick");
        pick(&mut job, &mut doc, h, DVec2::new(5.0, 0.0)).unwrap();
        assert_eq!(job.step, "side");
        job.input(&mut doc, Input::Point(DVec2::new(5.0, 3.0)), None, 1.0).unwrap();
        let all = entities(&doc);
        assert_eq!(all.len(), 2);
        assert_eq!(ends(&all[1]), (DVec2::new(0.0, 2.0), DVec2::new(10.0, 2.0)));
        assert_eq!((job.step, doc.selection.len()), ("pick", 0));
        job.input(&mut doc, Input::Text(String::new()), None, 1.0).unwrap();
        assert!(job.done());
        // the distance is offered next time
        assert_eq!(Job::start(Tool::Offset, Some(&doc)).value, 2.0);
        doc.undo();
        assert_eq!(entities(&doc).len(), 1);
    }

    #[test]
    fn trim_with_every_entity_cutting() {
        let mut doc = doc_with_line();
        add(&mut doc, "Line", line(DVec2::new(5.0, -5.0), DVec2::new(5.0, 5.0)).unwrap());
        add(&mut doc, "Circle", circle(DVec2::new(8.0, 0.0), DVec2::new(9.0, 0.0)).unwrap());
        let [h, v, c] = [0, 1, 2].map(|i| entities(&doc)[i].handle);
        let mut job = Job::start(Tool::Trim, Some(&doc));
        assert_eq!(job.step, "edges");
        // nothing selected: everything cuts
        job.input(&mut doc, Input::Text(String::new()), None, 1.0).unwrap();
        assert_eq!(job.step, "cut");
        // the horizontal line between the vertical one (x = 5) and the circle (x = 7)
        pick(&mut job, &mut doc, h, DVec2::new(6.0, 0.0)).unwrap();
        let all = entities(&doc);
        assert_eq!(all.len(), 4);
        assert_eq!(ends(&all[0]), (DVec2::ZERO, DVec2::new(5.0, 0.0)));
        let (a, b) = ends(&all[3]);
        assert!(a.distance(DVec2::new(7.0, 0.0)) < 1e-9 && b == DVec2::new(10.0, 0.0), "{a} {b}");
        // the vertical line's top: the trimmed horizontal line still cuts it, at its end
        pick(&mut job, &mut doc, v, DVec2::new(5.0, 4.0)).unwrap();
        assert_eq!(ends(&entities(&doc)[1]), (DVec2::new(5.0, -5.0), DVec2::new(5.0, 0.0)));
        // the circle's upper half goes (the piece of line inside it cuts it at x = 7 and 9): the lower one stays
        pick(&mut job, &mut doc, c, DVec2::new(7.5, 0.5)).unwrap();
        let Some(EntityKind::Arc(arc)) = entities(&doc).iter().find(|e| e.handle == c).map(|e| e.kind.clone()) else { panic!() };
        assert!((arc.start_angle - std::f64::consts::PI).abs() < 1e-9 && arc.end_angle.abs() < 1e-9, "{arc:?}");
        // the vertical line's only cut is now at its end (as Gambas: that counts), so all of it goes
        pick(&mut job, &mut doc, v, DVec2::new(5.0, -4.0)).unwrap();
        assert!(entities(&doc).iter().all(|e| e.handle != v));
        // nothing cuts a line alone
        add(&mut doc, "Line", line(DVec2::new(0.0, 20.0), DVec2::new(1.0, 20.0)).unwrap());
        let alone = entities(&doc).last().unwrap().handle;
        assert!(pick(&mut job, &mut doc, alone, DVec2::new(0.5, 20.0)).is_err());
        // each pick is one undo step
        doc.undo();
        doc.undo();
        assert_eq!(ends(&entities(&doc)[1]), (DVec2::new(5.0, -5.0), DVec2::new(5.0, 0.0)));
        doc.undo();
        doc.undo();
        doc.undo();
        assert_eq!(entities(&doc).len(), 3);
        assert_eq!(ends(&entities(&doc)[1]), (DVec2::new(5.0, -5.0), DVec2::new(5.0, 5.0)));
    }

    #[test]
    fn break_and_divide() {
        let mut doc = doc_with_line();
        let h = entities(&doc)[0].handle;
        // a line selected: Break goes straight to the point
        doc.select_all();
        prepare(Tool::Break, &mut doc);
        let mut job = Job::start(Tool::Break, Some(&doc));
        assert_eq!(job.step, "point");
        assert!(job.input(&mut doc, Input::Text("0,0".into()), None, 1.0).is_err(), "not at an end");
        job.input(&mut doc, Input::Text("4,1".into()), None, 1.0).unwrap();
        assert!(job.done());
        let all = entities(&doc);
        assert_eq!(all.len(), 2);
        assert_eq!((ends(&all[0]), ends(&all[1])), ((DVec2::ZERO, DVec2::new(4.0, 0.0)), (DVec2::new(4.0, 0.0), DVec2::new(10.0, 0.0))));
        assert_eq!(all[0].handle, h);
        doc.undo();
        assert_eq!(entities(&doc).len(), 1);
        // a circle can't be broken at one point; Divide takes a piece out of it
        add(&mut doc, "Circle", circle(DVec2::new(20.0, 0.0), DVec2::new(21.0, 0.0)).unwrap());
        let c = entities(&doc)[1].handle;
        let mut job = Job::start(Tool::Break, Some(&doc));
        pick(&mut job, &mut doc, c, DVec2::new(21.0, 0.0)).unwrap();
        assert!(job.input(&mut doc, Input::Point(DVec2::new(21.0, 0.0)), None, 1.0).is_err());
        doc.selection.clear();
        let mut job = Job::start(Tool::Divide, Some(&doc));
        assert_eq!(job.step, "pick");
        pick(&mut job, &mut doc, c, DVec2::new(21.0, 0.0)).unwrap();
        job.input(&mut doc, Input::Point(DVec2::new(21.0, 0.0)), None, 1.0).unwrap();
        job.input(&mut doc, Input::Point(DVec2::new(20.0, 3.0)), None, 1.0).unwrap();
        assert!(job.done());
        let Some(EntityKind::Arc(a)) = entities(&doc).iter().find(|e| e.handle == c).map(|e| e.kind.clone()) else { panic!() };
        assert!((a.start_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9 && a.end_angle.abs() < 1e-9, "{a:?}");
    }

    fn text(job: &mut Job, doc: &mut Doc, t: &str) -> Result<(), String> {
        job.input(doc, Input::Text(t.into()), None, 1.0)
    }

    #[test]
    fn fillet_and_chamfer_by_picks() {
        let mut doc = doc_with_line();
        add(&mut doc, "Line", line(DVec2::new(5.0, -5.0), DVec2::new(5.0, 10.0)).unwrap());
        let [h, v] = [0, 1].map(|i| entities(&doc)[i].handle);
        let mut job = Job::start(Tool::Fillet, Some(&doc));
        assert_eq!((job.step, job.value), ("radius", 0.0));
        text(&mut job, &mut doc, "2").unwrap();
        assert_eq!(doc.drawing.settings.fillet_radius, 2.0, "it becomes $FILLETRAD");
        pick(&mut job, &mut doc, h, DVec2::new(1.0, 0.0)).unwrap();
        assert_eq!(job.step, "second");
        // the same line again: still waiting for the second
        pick(&mut job, &mut doc, h, DVec2::new(2.0, 0.0)).unwrap();
        assert_eq!(job.step, "second");
        pick(&mut job, &mut doc, v, DVec2::new(5.0, 8.0)).unwrap();
        assert!(job.done());
        let all = entities(&doc);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2].kind.gender(), "ARC");
        let (a, b) = ends(&all[0]);
        assert!(a == DVec2::ZERO && b.distance(DVec2::new(3.0, 0.0)) < 1e-9);
        // one undo step
        doc.undo();
        assert_eq!(entities(&doc).len(), 2);
        // Chamfer too large: says so and asks for the first line again
        let mut job = Job::start(Tool::Chamfer, Some(&doc));
        text(&mut job, &mut doc, "20").unwrap();
        pick(&mut job, &mut doc, h, DVec2::new(1.0, 0.0)).unwrap();
        assert!(pick(&mut job, &mut doc, v, DVec2::new(5.0, 8.0)).is_err());
        assert_eq!(job.step, "first");
        assert_eq!(entities(&doc).len(), 2);
    }

    #[test]
    fn explode_a_polyline() {
        let mut doc = Doc::new(Drawing::blank(), None);
        add(&mut doc, "Rectangle", rectangle(DVec2::ZERO, DVec2::new(4.0, 2.0)).unwrap());
        doc.select_all();
        let mut job = Job::start(Tool::Explode, Some(&doc));
        job.input(&mut doc, Input::Picked { at: DVec2::ZERO, center: DVec2::ZERO }, None, 1.0).unwrap();
        assert!(job.done());
        let all = entities(&doc);
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|e| e.kind.gender() == "LINE"));
        doc.undo();
        assert_eq!(entities(&doc)[0].kind.gender(), "LWPOLYLINE");
        // what doesn't explode says so and stays
        add(&mut doc, "Circle", circle(DVec2::ZERO, DVec2::X).unwrap());
        let c = entities(&doc)[1].handle;
        let mut job = Job::start(Tool::Explode, Some(&doc));
        assert!(pick(&mut job, &mut doc, c, DVec2::X).is_err());
        assert_eq!(entities(&doc).len(), 2);
    }

    #[test]
    fn arrays_orthogonal_and_polar() {
        let mut doc = doc_with_line();
        doc.select_all();
        let mut job = Job::start(Tool::Array, Some(&doc));
        assert_eq!(job.step, "type");
        for t in ["o", "3", "20", "2", "5"] {
            text(&mut job, &mut doc, t).unwrap();
        }
        assert!(job.done());
        // 3 columns by 2 rows: 5 copies
        let all = entities(&doc);
        assert_eq!(all.len(), 6);
        assert_eq!(ends(&all[5]), (DVec2::new(40.0, 5.0), DVec2::new(50.0, 5.0)));
        doc.undo();
        // polar: 4 in all, 90° each about the origin; the numbers offered are the last ones
        doc.select_all();
        let mut job = Job::start(Tool::Array, Some(&doc));
        text(&mut job, &mut doc, "P").unwrap();
        assert!(job.prompt(None, 1.0).contains("[1]"));
        text(&mut job, &mut doc, "4").unwrap();
        text(&mut job, &mut doc, "90").unwrap();
        assert_eq!(job.step, "center");
        job.input(&mut doc, Input::Point(DVec2::ZERO), None, 1.0).unwrap();
        let all = entities(&doc);
        assert_eq!(all.len(), 4);
        let (a, b) = ends(&all[2]);
        assert!(a.length() < 1e-9 && b.distance(DVec2::new(-10.0, 0.0)) < 1e-9, "{a} {b}");
        // polar is offered next time
        assert!(Job { tool: Tool::Array, step: "type", ..Default::default() }.prompt(None, 1.0).ends_with("[P]"));
        // too many
        doc.select_all();
        let mut job = Job::start(Tool::Array, Some(&doc));
        text(&mut job, &mut doc, "O").unwrap();
        assert!(text(&mut job, &mut doc, "20000").is_err());
    }

    #[test]
    fn stretch_moves_the_points_inside_its_windows() {
        let mut doc = doc_with_line();
        add(&mut doc, "Circle", circle(DVec2::new(9.0, 5.0), DVec2::new(10.0, 5.0)).unwrap());
        add(&mut doc, "Circle", circle(DVec2::new(0.0, 5.0), DVec2::new(1.0, 5.0)).unwrap());
        let mut job = Job::start(Tool::Stretch, Some(&doc));
        assert!(job.windows_only() && job.crossing_only());
        // a window round the line's right end and the first circle's center
        doc.selection = entities(&doc)[..2].iter().map(|e| e.handle).collect();
        job.note_window(DVec2::new(8.0, -1.0), DVec2::new(12.0, 6.0));
        text(&mut job, &mut doc, "").unwrap();
        assert_eq!(job.step, "base");
        job.input(&mut doc, Input::Point(DVec2::ZERO), None, 1.0).unwrap();
        text(&mut job, &mut doc, "@2,1").unwrap();
        assert!(job.done());
        let all = entities(&doc);
        assert_eq!(ends(&all[0]), (DVec2::ZERO, DVec2::new(12.0, 1.0)));
        let EntityKind::Circle(c) = &all[1].kind else { panic!() };
        assert_eq!(c.center.truncate(), DVec2::new(11.0, 6.0));
        let EntityKind::Circle(c) = &all[2].kind else { panic!() };
        assert_eq!(c.center.truncate(), DVec2::new(0.0, 5.0), "not selected");
        doc.undo();
        assert_eq!(ends(&entities(&doc)[0]), (DVec2::ZERO, DVec2::new(10.0, 0.0)));
    }

    #[test]
    fn ruler_protractor_and_area() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let pt = |job: &mut Job, doc: &mut Doc, x: f64, y: f64| job.input(doc, Input::Point(DVec2::new(x, y)), None, 1.0).unwrap();
        let mut job = Job::start(Tool::Ruler, Some(&doc));
        pt(&mut job, &mut doc, 0.0, 0.0);
        pt(&mut job, &mut doc, 3.0, 4.0);
        assert_eq!(job.prompt(Some(DVec2::new(3.0, 6.0)), 1.0), "Last segment = 2.00 - Total length = 7.00");
        text(&mut job, &mut doc, "").unwrap();
        assert!(job.done());
        assert_eq!(job.info.as_deref(), Some("Last segment = 5.00 - Total length = 5.00"));
        // counterclockwise from the first to the last
        let mut job = Job::start(Tool::Protractor, Some(&doc));
        pt(&mut job, &mut doc, 1.0, 0.0);
        pt(&mut job, &mut doc, 0.0, 0.0);
        assert_eq!(job.prompt(Some(DVec2::new(0.0, -1.0)), 1.0), "Angle = 270.00");
        pt(&mut job, &mut doc, 0.0, 1.0);
        assert!(job.done());
        assert_eq!(job.info.as_deref(), Some("Angle = 90.00"));
        // a 4 x 3 rectangle, closed
        let mut job = Job::start(Tool::Area, Some(&doc));
        for (x, y) in [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)] {
            pt(&mut job, &mut doc, x, y);
        }
        text(&mut job, &mut doc, "").unwrap();
        assert_eq!(job.info.as_deref(), Some("Area = 12.00 - Perimeter = 14.00"));
        assert!(entities(&doc).is_empty(), "measuring draws nothing");
    }

    #[test]
    fn hatch_by_points_and_by_selection() {
        let mut doc = Doc::new(Drawing::blank(), None);
        add(&mut doc, "Rectangle", rectangle(DVec2::ZERO, DVec2::new(10.0, 10.0)).unwrap());
        add(&mut doc, "Circle", circle(DVec2::new(5.0, 5.0), DVec2::new(7.0, 5.0)).unwrap());
        let mut job = Job::start(Tool::Hatch, Some(&doc));
        assert_eq!(job.step, "options");
        assert!(job.hatch_ok(&mut doc).is_err(), "no boundary yet");
        job.hatch.as_mut().unwrap().pattern = "Cross_Hatch_Fine".into();
        job.hatch_mode(&mut doc, "points");
        assert!(job.wants_points() && !job.snaps());
        // outside: nothing; inside the square: it and the circle as an island; the same area again: refused
        assert!(job.input(&mut doc, Input::Point(DVec2::new(20.0, 5.0)), None, 1.0).is_err());
        job.input(&mut doc, Input::Point(DVec2::new(1.0, 1.0)), None, 1.0).unwrap();
        assert!(job.input(&mut doc, Input::Point(DVec2::new(9.0, 1.0)), None, 1.0).is_err());
        assert_eq!(job.hatch.as_ref().unwrap().loops.len(), 2);
        text(&mut job, &mut doc, "").unwrap();
        assert_eq!(job.step, "options");
        job.hatch_ok(&mut doc).unwrap();
        assert!(job.done());
        let all = entities(&doc);
        let EntityKind::Hatch(h) = &all[2].kind else { panic!("{:?}", all[2].kind) };
        assert_eq!((h.pattern.as_str(), h.loops.len(), h.pattern_lines.len(), h.solid), ("CROSS_HATCH_FINE", 2, 2, false));
        // it draws its lines inside the square, not in the circle
        assert!(!s2d_core::geometry::entity_shapes(&doc.drawing, &all[2]).strokes.is_empty());
        doc.undo();
        assert_eq!(entities(&doc).len(), 2);
        // the pattern is offered again; by selection: the circle alone, SOLID
        let mut job = Job::start(Tool::Hatch, Some(&doc));
        assert_eq!(job.hatch.as_ref().unwrap().pattern, "Cross_Hatch_Fine");
        job.hatch.as_mut().unwrap().pattern = "SOLID".into();
        job.hatch_mode(&mut doc, "contour");
        assert!(job.selecting() && job.adds_to_selection());
        doc.selection = [entities(&doc)[1].handle].into_iter().collect();
        text(&mut job, &mut doc, "").unwrap();
        job.hatch_ok(&mut doc).unwrap();
        let EntityKind::Hatch(h) = &entities(&doc)[2].kind else { panic!() };
        assert!(h.solid && h.loops.len() == 1 && h.pattern_lines.is_empty());
    }
}
