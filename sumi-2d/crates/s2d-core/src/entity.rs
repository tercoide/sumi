//! Entities: what every entity has (`Entity`) and each gender's own data (`EntityKind`).
//!
//! Gambas keeps an entity's data in `P`, `fParam`, `iParam`, `sParam`, `pBlock` and `pData`, by index
//! constants (`ipa…`, `iii…`, `sda…`). Here each gender has a struct with named fields; the slot each field
//! comes from is noted where it isn't obvious, for the DXF and `.gcd` readers.
//!
//! Genders that only exist while building (ARC3POINT, RECTANGLE, POLYGON) are tools, not entities: they
//! finish as ARC or LWPOLYLINE. DXF structure records (SEQEND, ENDBLK, VERTEX) live inside their owner.
//! TEXT is read as MTEXT: a DXF TEXT as in Gambas (`cadDxfText`), and GambasCAD's own TEXT (`cadText`) too.

use glam::{DVec2, DVec3};

use crate::text::{RichText, TextFrame};
use crate::Handle;

/// One entity: the data every gender has, and its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub handle: Handle,
    /// Layer name ("0" by default)
    pub layer: String,
    /// Colour index: 0 ByBlock, 1..255, 256 ByLayer
    pub color: i32,
    /// Line width (`Lineweights`): hundredths of a mm, -1 ByLayer, -2 ByBlock, -3 Default
    pub line_width: i32,
    /// Line type name as the LTYPE table has it (upper case); "BYLAYER" and "BYBLOCK" as such
    pub line_type: String,
    pub line_type_scale: f64,
    /// In a paper sheet (DXF code 67)
    pub paper_space: bool,
    pub visible: bool,
    /// Normal of the entity's plane (DXF 210); (0, 0, 1) for everything drawn here
    pub extrusion: DVec3,
    pub kind: EntityKind,
}

/// Each gender's own data. One variant per gender saved in a file.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityKind {
    Line(Line),
    Ray(Ray),
    Point(Point),
    Circle(Circle),
    Arc(Arc),
    Ellipse(Ellipse),
    LwPolyline(LwPolyline),
    Polyline(Polyline),
    Spline(Spline),
    Solid(Solid),
    Face3d(Face3d),
    MText(MText),
    Attdef(Attribute),
    Attrib(Attribute),
    Insert(Insert),
    Dimension(Dimension),
    Leader(Leader),
    MultiLeader(MultiLeader),
    Hatch(Hatch),
    MLine(MLine),
    Image(Image),
    Viewport(Viewport),
    /// ACAD_TABLE: shown as the insert of its `*T` block, never edited
    Table(Insert),
}

impl EntityKind {
    /// The gender's name, as Gambas' `Gender` and the DXF's entity name.
    pub fn gender(&self) -> &'static str {
        match self {
            EntityKind::Line(_) => "LINE",
            EntityKind::Ray(_) => "RAY",
            EntityKind::Point(_) => "POINT",
            EntityKind::Circle(_) => "CIRCLE",
            EntityKind::Arc(_) => "ARC",
            EntityKind::Ellipse(_) => "ELLIPSE",
            EntityKind::LwPolyline(_) => "LWPOLYLINE",
            EntityKind::Polyline(_) => "POLYLINE",
            EntityKind::Spline(_) => "SPLINE",
            EntityKind::Solid(_) => "SOLID",
            EntityKind::Face3d(_) => "3DFACE",
            EntityKind::MText(_) => "MTEXT",
            EntityKind::Attdef(_) => "ATTDEF",
            EntityKind::Attrib(_) => "ATTRIB",
            EntityKind::Insert(_) => "INSERT",
            EntityKind::Dimension(_) => "DIMENSION",
            EntityKind::Leader(_) => "LEADER",
            EntityKind::MultiLeader(_) => "MULTILEADER",
            EntityKind::Hatch(_) => "HATCH",
            EntityKind::MLine(_) => "MLINE",
            EntityKind::Image(_) => "IMAGE",
            EntityKind::Viewport(_) => "VIEWPORT",
            EntityKind::Table(_) => "ACAD_TABLE",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub start: DVec3,
    pub end: DVec3,
}

/// Infinite on one side: from `base` through `through` (Gambas' P[0], P[1]).
#[derive(Debug, Clone, PartialEq)]
pub struct Ray {
    pub base: DVec3,
    pub through: DVec3,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub at: DVec3,
    /// DXF 39; 1 when the file has none, as Gambas (fParam[0])
    pub thickness: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Circle {
    pub center: DVec3,
    pub radius: f64,
}

/// Counterclockwise from `start_angle` to `end_angle`, as in DXF.
#[derive(Debug, Clone, PartialEq)]
pub struct Arc {
    pub center: DVec3,
    pub radius: f64,
    pub start_angle: f64,
    pub end_angle: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ellipse {
    pub center: DVec3,
    /// End of the major axis, relative to the center (DXF 11)
    pub major_axis: DVec3,
    /// Minor / major (DXF 40)
    pub ratio: f64,
    /// Parameters, radians; 0 and 2π for a whole ellipse
    pub start_param: f64,
    pub end_param: f64,
}

/// One vertex of an LWPOLYLINE: position, bulge of the segment that starts here, widths.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LwVertex {
    pub at: DVec2,
    /// tan(¼ of the arc's angle); 0 = straight, > 0 counterclockwise
    pub bulge: f64,
    pub start_width: f64,
    pub end_width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LwPolyline {
    pub vertices: Vec<LwVertex>,
    pub closed: bool,
    /// Z of every vertex (DXF 38)
    pub elevation: f64,
    /// DXF 43; 0 = the vertices' own widths
    pub constant_width: f64,
}

/// The old POLYLINE with its VERTEX records (2D, 3D, polyface and polygon meshes).
#[derive(Debug, Clone, PartialEq)]
pub struct Polyline {
    /// DXF 70: 1 closed, 8 3D, 16 polygon mesh, 64 polyface mesh...
    pub flags: i32,
    /// Z of a 2D polyline (the 30 of its own point)
    pub elevation: f64,
    /// Polygon mesh: vertices in M and N (DXF 71, 72); polyface mesh: vertex and face counts
    pub mesh_size: [i32; 2],
    pub vertices: Vec<PolyVertex>,
}

impl Polyline {
    pub fn closed(&self) -> bool {
        self.flags & 1 != 0
    }
}

/// `cadVERTEX`'s parameters, by their DXF codes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PolyVertex {
    pub at: DVec3,
    pub start_width: f64,
    pub end_width: f64,
    pub bulge: f64,
    /// DXF 70
    pub flags: i32,
    /// DXF 50, radians
    pub curve_direction: f64,
    /// Polyface faces: DXF 71..74
    pub face: [i32; 4],
}

/// Gambas' `SPline` object (`pBlock`), as DXF has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Spline {
    pub degree: i32,
    /// DXF 70: 1 closed, 2 periodic, 4 rational, 8 planar, 16 linear
    pub flags: i32,
    pub knots: Vec<f64>,
    pub knot_tolerance: f64,
    pub control_points: Vec<DVec3>,
    pub control_tolerance: f64,
    /// Empty unless rational
    pub weights: Vec<f64>,
    pub fit_points: Vec<DVec3>,
    pub fit_tolerance: f64,
    pub start_tangent: Option<DVec3>,
    pub end_tangent: Option<DVec3>,
}

impl Spline {
    pub fn closed(&self) -> bool {
        self.flags & 1 != 0
    }

    pub fn periodic(&self) -> bool {
        self.flags & 2 != 0
    }

    pub fn rational(&self) -> bool {
        self.flags & 4 != 0
    }
}

/// Filled triangle or quadrilateral, corners in DXF order (the 3rd and 4th cross over).
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    pub corners: [DVec3; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Face3d {
    pub corners: [DVec3; 4],
    /// DXF 70: bit n = edge n invisible
    pub invisible_edges: i32,
}

/// MTEXT: the insertion point and Gambas' `rtext` (its runs, already parsed from the format codes).
#[derive(Debug, Clone, PartialEq)]
pub struct MText {
    pub at: DVec3,
    pub content: RichText,
}

/// A DXF TEXT's fields, to make the MTEXT that looks the same (`cadDxfText.ToMText`).
pub struct DxfText<'a> {
    pub at: DVec3,
    /// DXF 11, the point of a justified text
    pub align_at: Option<DVec3>,
    pub text: &'a str,
    pub height: f64,
    pub rotation: f64,
    pub style: &'a str,
    pub width_factor: f64,
    pub oblique: f64,
    /// DXF 72: 0 left, 1 center, 2 right, 3 aligned, 4 middle, 5 fit (−1 or absent: left)
    pub h_justify: i32,
    /// DXF 73 (TEXT) or 74 (ATTRIB): 0 baseline, 1 bottom, 2 middle, 3 top
    pub v_justify: i32,
}

impl MText {
    /// One line of plain text (only `%%` codes), its width factor and oblique angle in every run, its
    /// justification as the attachment. Aligned and Fit keep their second point; they are fitted when laid out.
    pub fn from_dxf_text(d: &DxfText) -> MText {
        let mut t = RichText::new();
        t.height = if d.height > 0.0 { d.height } else { 1.0 };
        t.rotation = d.rotation;
        t.style = if d.style.is_empty() { "standard".into() } else { d.style.to_lowercase() };
        t.load(d.text, true);
        t.scale_chars(if d.width_factor > 0.0 { d.width_factor } else { 1.0 }, d.oblique);
        let h = d.h_justify.max(0);
        let mut v = d.v_justify;
        let Some(second) = d.align_at else {
            // without a second point it is plain left / baseline
            t.attach_row = 2;
            return MText { at: d.at, content: t };
        };
        t.attach_col = match h {
            1 | 4 => 1,
            2 => 2,
            _ => 0,
        };
        if h == 4 {
            v = 2;
        }
        if h == 3 || h == 5 {
            v = 0;
            t.frame = if h == 3 { TextFrame::Aligned { end: second } } else { TextFrame::Fit { end: second } };
        }
        // the insertion point: the second point when justified, else the first
        let mut at = if h == 3 || h == 5 || (h == 0 && v == 0) { d.at } else { second };
        t.attach_row = match v {
            3 => 0,
            2 => 1,
            _ => 2,
        };
        // bottom: the MTEXT sits on the baseline, a third of the height above the bottom of the descenders
        if v == 1 {
            let up = t.height / 3.0;
            at.x -= up * t.rotation.sin();
            at.y += up * t.rotation.cos();
        }
        MText { at, content: t }
    }
}

/// ATTDEF and ATTRIB: a one-line text (a DXF TEXT's fields) with a tag.
#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub at: DVec3,
    /// DXF 11, used when the text is justified
    pub align_at: Option<DVec3>,
    pub text: String,
    pub style: String,
    pub height: f64,
    pub rotation: f64,
    pub width_factor: f64,
    pub oblique: f64,
    /// DXF 72 and 74 / 73 as they came (-1 = not in the file)
    pub h_justify: i32,
    pub v_justify: i32,
    /// DXF 71
    pub generation_flags: i32,
    pub tag: String,
    /// ATTDEF only
    pub prompt: String,
    /// DXF 70: 1 invisible, 2 constant, 4 verify, 8 preset
    pub flags: i32,
}

impl Attribute {
    /// The text as an MTEXT, for drawing it.
    pub fn to_mtext(&self) -> MText {
        MText::from_dxf_text(&DxfText {
            at: self.at,
            align_at: self.align_at,
            text: &self.text,
            height: self.height,
            rotation: self.rotation,
            style: &self.style,
            width_factor: self.width_factor,
            oblique: self.oblique,
            h_justify: self.h_justify,
            v_justify: self.v_justify,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Insert {
    pub block: String,
    pub at: DVec3,
    pub scale: DVec3,
    pub rotation: f64,
    /// ATTRIBs (each an `EntityKind::Attrib`)
    pub attribs: Vec<Entity>,
    /// MINSERT rows and columns (1 = none)
    pub columns: i32,
    pub rows: i32,
    pub column_spacing: f64,
    pub row_spacing: f64,
}

/// Every DIMENSION type. Its visible parts are built into an anonymous block (`*D…`), as Gambas does.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    pub kind: DimensionKind,
    pub style: String,
    /// The anonymous block with the lines, arrows and text ("" until built)
    pub block: String,
    /// The block came with the file and is shown as it is until the dimension is edited; false: the program
    /// builds it (`rdim.regen`)
    pub keep_file_block: bool,
    /// The DXF points by code: `points[i]` is code `10 + i` (Gambas' P[i]). What each one means depends on
    /// the kind (linear: 10 on the dimension line, 11 text, 13 and 14 the measured points).
    pub points: [DVec3; 8],
    /// Gambas' `rdim`; angles in radians
    pub rotation: f64,
    pub oblique: f64,
    pub measure: f64,
    pub text_rotation: f64,
    pub horizontal_direction: f64,
    /// DXF 40 of radius and diameter dimensions
    pub leader_length: f64,
    /// DXF 40, 41 of ARC_DIMENSION
    pub arc_start: f64,
    pub arc_end: f64,
    /// DXF 40 of LARGE_RADIAL_DIMENSION
    pub jog_angle: f64,
    /// DXF 71, 1..9 (5 = middle center)
    pub attachment: i32,
    /// "" = the measure; "<>" inside it stands for the measure; " " = no text
    pub text_override: String,
    /// The user placed the text at point 11 (DXF 70 bit 128)
    pub user_text_position: bool,
    /// An ordinate dimension measuring X (DXF 70 bit 64)
    pub ordinate_x: bool,
    /// Per-entity DIMSTYLE overrides (XDATA DSTYLE): variable name → value as text
    pub overrides: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DimensionKind {
    Linear,
    Aligned,
    Angular3Point,
    Radius,
    Diameter,
    Ordinate,
    Arc,
    LargeRadial,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Leader {
    pub points: Vec<DVec3>,
    pub style: String,
    pub arrow: bool,
    /// Spline path instead of straight segments (DXF 72)
    pub spline: bool,
    /// DXF 73: 0 text, 1 tolerance, 2 block, 3 none
    pub creation: i32,
    /// DXF 74 and 75 (-1 = not in the file)
    pub hook_direction: i32,
    pub hook: i32,
    pub text_height: f64,
    pub text_width: f64,
    /// The MTEXT it annotates
    pub annotation: Handle,
}

/// Gambas' `MLeader`; the arrows, lines and text are drawn from this data.
#[derive(Debug, Clone, PartialEq)]
pub struct MultiLeader {
    pub style: String,
    /// The text's insertion point (context 12)
    pub text_at: DVec3,
    /// The MTEXT string, with its format codes ("" = no text)
    pub text: String,
    pub text_height: f64,
    /// 1..9 like MTEXT's 71
    pub text_attachment: i32,
    pub text_direction: DVec2,
    pub arrow_size: f64,
    pub landing_gap: f64,
    pub dogleg_length: f64,
    pub scale: f64,
    pub has_dogleg: bool,
    pub has_landing: bool,
    /// 0 invisible, 1 straight, 2 spline
    pub leader_type: i32,
    pub branches: Vec<LeaderBranch>,
}

/// One branch of a MULTILEADER: where it meets the text (its landing) and its leader lines.
#[derive(Debug, Clone, PartialEq)]
pub struct LeaderBranch {
    pub connection: DVec3,
    pub dogleg_direction: DVec2,
    pub dogleg_length: f64,
    /// Each leader line from its arrow towards the connection (which is not repeated here)
    pub lines: Vec<Vec<DVec3>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hatch {
    pub pattern: String,
    pub solid: bool,
    pub associative: bool,
    pub angle: f64,
    pub scale: f64,
    /// DXF 76: 0 user, 1 predefined, 2 custom
    pub pattern_type: i32,
    /// DXF 75: 0 odd parity, 1 outermost, 2 ignore
    pub style: i32,
    pub loops: Vec<HatchLoop>,
    /// The pattern's lines, as the file gives them (DXF 53...)
    pub pattern_lines: Vec<PatternLine>,
    pub seed_points: Vec<DVec2>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HatchLoop {
    /// DXF 92: 1 external, 2 polyline, 16 outermost...
    pub flags: i32,
    pub edges: Vec<HatchEdge>,
    /// Entities it was made from, when associative
    pub sources: Vec<Handle>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HatchEdge {
    /// A polyline loop is a single edge
    Polyline { vertices: Vec<LwVertex>, closed: bool },
    Line { start: DVec2, end: DVec2 },
    /// Angles as the file has them: a clockwise edge (`ccw` false) has them mirrored, as AutoCAD writes it
    Arc { center: DVec2, radius: f64, start_angle: f64, end_angle: f64, ccw: bool },
    Ellipse { center: DVec2, major_axis: DVec2, ratio: f64, start_angle: f64, end_angle: f64, ccw: bool },
    Spline(Spline),
}

/// One line family of a hatch pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternLine {
    pub angle: f64,
    pub base: DVec2,
    pub offset: DVec2,
    /// Dash lengths: > 0 drawn, < 0 gap, 0 a dot
    pub dashes: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MLine {
    pub style: String,
    pub scale: f64,
    /// 0 top, 1 zero, 2 bottom
    pub justification: i32,
    /// DXF 71: 1 has vertices, 2 closed...
    pub flags: i32,
    pub vertices: Vec<MLineVertex>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MLineVertex {
    pub at: DVec3,
    pub direction: DVec3,
    pub miter: DVec3,
    /// Per element: the segment and fill parameters (DXF 41, 42) as the file has them
    pub element_params: Vec<Vec<f64>>,
    pub fill_params: Vec<Vec<f64>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub at: DVec3,
    /// One pixel's step along the image's rows and columns (DXF 11, 12)
    pub u: DVec3,
    pub v: DVec3,
    pub width_px: i32,
    pub height_px: i32,
    /// The image file (its IMAGEDEF's), resolved next to the drawing when it isn't where the file says
    pub path: String,
    /// DXF 70: 1 visible, 2 shown when not aligned, 8 transparency
    pub flags: i32,
}

/// A window of a paper sheet onto the Model. Viewport 1 is the paper itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewport {
    /// DXF 69
    pub id: i32,
    /// Its rectangle on the paper
    pub min: DVec2,
    pub max: DVec2,
    /// What it shows: paper = model × `scale` + `pan`
    pub pan: DVec2,
    pub scale: f64,
    /// DXF 68: 0 off, > 0 on
    pub status: i32,
    /// DXF 90: 0x20000 = off, others (perspective, clipping, grid...) as AutoCAD
    pub flags: i32,
    /// Layers frozen in this viewport only, by name
    pub frozen_layers: Vec<String>,
}

impl Viewport {
    /// Off: the 0x20000 flag; files without flags (R12) say it with status 0. AutoCAD writes status 0 for the
    /// viewports of layouts not yet shown, which are on: Gambas (`cadViewport.ImportDXF`) takes them as off.
    pub fn visible(&self) -> bool {
        if self.flags != 0 { self.flags & 0x20000 == 0 } else { self.status != 0 }
    }
}
