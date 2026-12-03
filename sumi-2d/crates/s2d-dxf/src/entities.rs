//! One entity record → `Entity` (`clsEntities.DXFImportToEntity` and each class's `ImportDXF`).
//!
//! Gambas reads only X and Y for most genders; Z is read here too (code 30...) so a round trip keeps it.

use glam::{DVec2, DVec3};
use s2d_core::entity::{
    Arc, Attribute, Circle, Dimension, DimensionKind, Ellipse, Image, Leader, LeaderBranch, MLine, MLineVertex,
    MultiLeader, Face3d, Insert, Line, LwPolyline, LwVertex, MText, Point, PolyVertex, Polyline,
    Ray, Solid, Spline, Viewport,
};
use s2d_core::text::{RichText, TextFrame};
use s2d_core::{lineweights, Drawing, Entity, EntityKind, Handle};

use crate::tags::{self, Record};

/// What a record gave.
pub enum Read {
    Entity(Box<Entity>),
    /// A VERTEX: it belongs to the POLYLINE before it
    Vertex(PolyVertex),
    /// The end of a POLYLINE's vertices or an INSERT's ATTRIBs
    SeqEnd,
    /// A gender GambasCAD doesn't read (3D solids, meshes, regions...)
    Unsupported,
    /// Its data can't make an entity (the reason, for the log)
    Invalid(&'static str),
}

pub fn read(r: &Record, drw: &mut Drawing, warnings: &mut Vec<String>) -> Read {
    let kind = match r.kind.to_ascii_uppercase().as_str() {
        "LINE" => EntityKind::Line(Line { start: point(r, 10), end: point(r, 11) }),
        "RAY" => {
            // 11 is a direction; Gambas keeps a second point one unit along it
            let base = point(r, 10);
            let mut dir = point(r, 11);
            if dir.x == 0.0 && dir.y == 0.0 {
                dir = DVec3::X;
            }
            EntityKind::Ray(Ray { base, through: base + dir })
        }
        "POINT" => EntityKind::Point(Point { at: point(r, 10), thickness: if r.has(39) { r.f64(39) } else { 1.0 } }),
        "CIRCLE" => {
            if !r.has(40) {
                return Read::Invalid("a CIRCLE without radius");
            }
            EntityKind::Circle(Circle { center: point(r, 10), radius: r.f64(40) })
        }
        "ARC" => {
            if !r.has(40) {
                return Read::Invalid("an ARC without radius");
            }
            EntityKind::Arc(Arc {
                center: point(r, 10),
                radius: r.f64(40),
                start_angle: r.f64(50).to_radians(),
                end_angle: r.f64(51).to_radians(),
            })
        }
        "ELLIPSE" => EntityKind::Ellipse(Ellipse {
            center: point(r, 10),
            major_axis: point(r, 11),
            ratio: r.f64(40),
            start_param: r.f64(41),
            end_param: if r.has(42) { r.f64(42) } else { std::f64::consts::TAU },
        }),
        "LWPOLYLINE" => EntityKind::LwPolyline(lwpolyline(r)),
        "SOLID" => EntityKind::Solid(Solid { corners: corners(r) }),
        "3DFACE" => EntityKind::Face3d(Face3d { corners: corners(r), invisible_edges: r.i32(70) }),
        "POLYLINE" => EntityKind::Polyline(Polyline {
            flags: r.i32(70),
            elevation: r.f64(30),
            mesh_size: [r.i32(71), r.i32(72)],
            vertices: Vec::new(),
        }),
        "VERTEX" => return Read::Vertex(vertex(r)),
        "SEQEND" => return Read::SeqEnd,
        "SPLINE" => match spline(r) {
            Some(sp) => EntityKind::Spline(sp),
            None => return Read::Invalid("a SPLINE without control points"),
        },
        "INSERT" => EntityKind::Insert(insert(r)),
        "ATTDEF" => EntityKind::Attdef(attribute(r, "AcDbAttributeDefinition")),
        "ATTRIB" => EntityKind::Attrib(attribute(r, "AcDbAttribute")),
        "MTEXT" => EntityKind::MText(mtext(r)),
        "TEXT" => EntityKind::MText(text_to_mtext(r)),
        "VIEWPORT" => EntityKind::Viewport(viewport(r, drw)),
        "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" => EntityKind::Dimension(dimension(r, drw)),
        "HATCH" => EntityKind::Hatch(crate::hatch::read(r)),
        "LEADER" => match leader(r, drw) {
            Some(l) => EntityKind::Leader(l),
            None => return Read::Invalid("a LEADER with less than two points"),
        },
        "MULTILEADER" | "MLEADER" => match multileader(r) {
            Some(m) => EntityKind::MultiLeader(m),
            None => return Read::Invalid("a MULTILEADER without leader lines"),
        },
        "MLINE" => match mline(r) {
            Some(m) => EntityKind::MLine(m),
            None => return Read::Invalid("an MLINE with less than two vertices"),
        },
        "IMAGE" => match image(r) {
            Some(i) => EntityKind::Image(i),
            None => return Read::Invalid("an IMAGE without size in pixels"),
        },
        // a table is shown as the insert of its *T block: only what comes before its own data
        "ACAD_TABLE" => {
            let end = r.tags.iter().position(|t| t.is(100, "AcDbTable")).unwrap_or(r.tags.len());
            EntityKind::Table(insert(&Record { kind: r.kind, tags: &r.tags[..end] }))
        }
        _ => return Read::Unsupported,
    };
    let mut e = common(r, kind, drw, warnings);
    // a DXF TEXT is in its OCS but becomes an MTEXT, which is not: its points are mirrored here
    if r.kind.eq_ignore_ascii_case("TEXT") && e.seen_from_below() {
        if let EntityKind::MText(m) = &mut e.kind {
            m.at.x = -m.at.x;
            if let s2d_core::text::TextFrame::Fit { end } | s2d_core::text::TextFrame::Aligned { end } = &mut m.content.frame {
                end.x = -end.x;
            }
        }
        e.extrusion = DVec3::Z;
    }
    e.to_world();
    Read::Entity(Box::new(e))
}

/// The point of codes `code`, `code + 10`, `code + 20` (x, y, z): the first of each.
pub fn point(r: &Record, code: i32) -> DVec3 {
    DVec3::new(r.f64(code), r.f64(code + 10), r.f64(code + 20))
}

/// Every point of a repeated code: each `code` starts one, `code + 10` and `code + 20` fill it.
fn points(r: &Record, code: i32) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = Vec::new();
    for t in r.tags {
        if t.code == code {
            out.push(DVec3::new(t.f64(), 0.0, 0.0));
        } else if let Some(p) = out.last_mut() {
            if t.code == code + 10 {
                p.y = t.f64();
            } else if t.code == code + 20 {
                p.z = t.f64();
            }
        }
    }
    out
}

fn vertex(r: &Record) -> PolyVertex {
    PolyVertex {
        at: point(r, 10),
        start_width: r.f64(40),
        end_width: r.f64(41),
        bulge: r.f64(42),
        flags: r.i32(70),
        curve_direction: r.f64(50).to_radians(),
        face: [r.i32(71), r.i32(72), r.i32(73), r.i32(74)],
    }
}

/// Fit points and tangents are kept to write them back; the curve is built from the control points.
fn spline(r: &Record) -> Option<Spline> {
    let control_points = points(r, 10);
    if control_points.is_empty() {
        return None;
    }
    let all = |code: i32| r.tags.iter().filter(|t| t.code == code).map(|t| t.f64()).collect::<Vec<_>>();
    Some(Spline {
        degree: r.i32(71),
        flags: r.i32(70),
        knots: all(40),
        knot_tolerance: if r.has(42) { r.f64(42) } else { 1e-6 },
        control_points,
        control_tolerance: if r.has(43) { r.f64(43) } else { 1e-6 },
        weights: all(41),
        fit_points: points(r, 11),
        fit_tolerance: if r.has(44) { r.f64(44) } else { 1e-6 },
        start_tangent: r.has(12).then(|| point(r, 12)),
        end_tangent: r.has(13).then(|| point(r, 13)),
    })
}

fn insert(r: &Record) -> Insert {
    let scale = |code: i32| if r.has(code) { r.f64(code) } else { 1.0 };
    let mut sz = scale(43);
    if sz == 0.0 {
        sz = 1.0;
    }
    Insert {
        block: r.str(2).to_string(),
        at: point(r, 10),
        scale: DVec3::new(scale(41), scale(42), sz),
        rotation: r.f64(50).to_radians(),
        attribs: Vec::new(),
        columns: if r.has(70) { r.i32(70).max(1) } else { 1 },
        rows: if r.has(71) { r.i32(71).max(1) } else { 1 },
        column_spacing: r.f64(44),
        row_spacing: r.f64(45),
    }
}

/// ATTDEF and ATTRIB: a DXF TEXT's fields (`cadDxfText.ImportDXF`), then the attribute's own after its subclass
/// marker. Files without subclass markers (R12) have them anywhere: Gambas lost their tags.
fn attribute(r: &Record, marker: &str) -> Attribute {
    let mut a = Attribute {
        at: point(r, 10),
        align_at: r.has(11).then(|| point(r, 11)),
        text: r.tags.iter().filter(|t| t.code == 1).map(|t| t.value.as_str()).collect(),
        style: r.str(7).to_lowercase(),
        height: r.f64(40),
        rotation: r.f64(50).to_radians(),
        width_factor: if r.has(41) { r.f64(41) } else { 1.0 },
        oblique: r.f64(51).to_radians(),
        h_justify: if r.has(72) { r.i32(72) } else { -1 },
        v_justify: r.i32(73),
        generation_flags: r.i32(71),
        tag: String::new(),
        prompt: String::new(),
        flags: 0,
    };
    if a.style.is_empty() {
        a.style = "standard".into();
    }
    let mut own = !r.has(100);
    for t in r.tags {
        if t.is(100, marker) {
            own = true;
        }
        if !own {
            continue;
        }
        match t.code {
            2 => a.tag = t.value.clone(),
            3 => a.prompt = t.value.clone(),
            70 => a.flags = t.i32(),
            74 => a.v_justify = t.i32(),
            _ => {}
        }
    }
    a
}

/// MTEXT (`cadMText.ImportDXF`). What follows a 101 belongs to an embedded object and is not read.
fn mtext(r: &Record) -> MText {
    let own = r.tags.iter().position(|t| t.code == 101).map_or(r.tags, |end| &r.tags[..end]);
    let r = Record { kind: r.kind, tags: own };
    let mut t = RichText::new();
    t.height = r.f64(40);
    if t.height <= 0.0 {
        t.height = 1.0;
    }
    t.set_attachment(r.i32(71));
    if r.has(72) {
        t.draw_direction = r.i32(72);
    }
    if r.has(7) && !r.str(7).is_empty() {
        t.style = r.str(7).to_lowercase();
    }
    // degrees (as AutoCAD writes it; the DXF reference says radians); a direction vector wins
    t.rotation = r.f64(50).to_radians();
    let dir = point(&r, 11);
    if dir.x != 0.0 || dir.y != 0.0 {
        t.rotation = dir.y.atan2(dir.x);
    }
    let width = r.f64(41);
    if width > 0.0 {
        t.frame = TextFrame::Box { width };
    }
    if r.has(44) {
        t.line_spacing = r.f64(44);
    }
    t.background_fill = r.i32(90);
    t.background_color = r.i32(63);
    // long texts come in pieces of 250 in 3, before the 1
    let mut text: String = r.tags.iter().filter(|t| t.code == 3).map(|t| t.value.as_str()).collect();
    text.push_str(r.str(1));
    t.load(&text, false);
    MText { at: point(&r, 10), content: t }
}

/// A DXF TEXT becomes an MTEXT that looks the same (`cadDxfText.ToMText`): one line of plain text (only `%%`
/// codes), its width factor and oblique angle in every run, its justification as the MTEXT's attachment.
/// Aligned and Fit keep their second point and are fitted when laid out, with the font's real widths.
fn text_to_mtext(r: &Record) -> MText {
    let mut t = RichText::new();
    t.height = r.f64(40);
    if t.height <= 0.0 {
        t.height = 1.0;
    }
    t.rotation = r.f64(50).to_radians();
    t.style = r.str(7).to_lowercase();
    if t.style.is_empty() {
        t.style = "standard".into();
    }
    let text: String = r.tags.iter().filter(|t| t.code == 1).map(|t| t.value.as_str()).collect();
    t.load(&text, true);
    let width_factor = if r.has(41) && r.f64(41) > 0.0 { r.f64(41) } else { 1.0 };
    t.scale_chars(width_factor, r.f64(51).to_radians());

    // 72: 0 left, 1 center, 2 right, 3 aligned, 4 middle, 5 fit; 73: 0 baseline, 1 bottom, 2 middle, 3 top
    let h = if r.has(72) { r.i32(72).max(0) } else { 0 };
    let mut v = r.i32(73);
    let second = r.has(11).then(|| point(r, 11));
    let Some(second) = second else {
        // without a second point it is plain left / baseline at 10
        t.attach_row = 2;
        return MText { at: point(r, 10), content: t };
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
    let mut at = if h == 3 || h == 5 || (h == 0 && v == 0) { point(r, 10) } else { second };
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

/// DIMENSION, ARC_DIMENSION and LARGE_RADIAL_DIMENSION (`cadDimension.ImportDXF`).
fn dimension(r: &Record, drw: &Drawing) -> Dimension {
    let gender = r.kind.to_ascii_uppercase();
    let mut d = Dimension {
        kind: DimensionKind::Linear,
        style: String::new(),
        block: String::new(),
        keep_file_block: false,
        points: [DVec3::ZERO; 8],
        rotation: 0.0,
        oblique: 0.0,
        measure: 0.0,
        text_rotation: 0.0,
        horizontal_direction: 0.0,
        leader_length: 0.0,
        arc_start: 0.0,
        arc_end: 0.0,
        jog_angle: 0.0,
        attachment: 5,
        text_override: String::new(),
        user_text_position: false,
        ordinate_x: false,
        overrides: Vec::new(),
    };
    let (mut kind_flags, mut seen_70, mut seen_71) = (0, false, false);
    let mut in_xdata = false;
    let mut xdata_code = 0;
    let mut overrides: Vec<(i32, String)> = Vec::new();
    for t in r.tags {
        if in_xdata {
            // pairs: 1070 the variable's DXF code, then its value (1040, 1070, 1000 or a 1005 handle)
            if t.is(1002, "}") {
                in_xdata = false;
            } else if t.code == 1070 && xdata_code == 0 {
                xdata_code = t.i32();
            } else if xdata_code != 0 {
                if t.code != 1005 {
                    overrides.push((xdata_code, t.value.clone()));
                }
                xdata_code = 0;
            }
            continue;
        }
        match t.code {
            2 if d.block.is_empty() => d.block = t.value.clone(),
            10..=17 => d.points[(t.code - 10) as usize].x = t.f64(),
            20..=27 => d.points[(t.code - 20) as usize].y = t.f64(),
            30..=37 => d.points[(t.code - 30) as usize].z = t.f64(),
            1 => d.text_override = t.value.clone(),
            3 => d.style = t.value.clone(),
            40 => match gender.as_str() {
                "ARC_DIMENSION" => d.arc_start = t.f64(),
                "LARGE_RADIAL_DIMENSION" => d.jog_angle = t.f64(),
                _ => d.leader_length = t.f64(),
            },
            41 if gender == "ARC_DIMENSION" => d.arc_end = t.f64(),
            42 => d.measure = t.f64(),
            50 => d.rotation = t.f64().to_radians(),
            51 => d.horizontal_direction = t.f64().to_radians(),
            52 => d.oblique = t.f64().to_radians(),
            53 => d.text_rotation = t.f64().to_radians(),
            // ARC_DIMENSION repeats 70 and 71 in its subclass with another meaning
            70 if !seen_70 => {
                kind_flags = t.i32();
                seen_70 = true;
            }
            71 if !seen_71 => {
                d.attachment = t.i32();
                seen_71 = true;
            }
            1000 if t.value == "DSTYLE" => in_xdata = true,
            _ => {}
        }
    }
    d.ordinate_x = kind_flags & 64 != 0;
    d.user_text_position = kind_flags & 128 != 0;
    d.kind = match gender.as_str() {
        "ARC_DIMENSION" => DimensionKind::Arc,
        "LARGE_RADIAL_DIMENSION" => DimensionKind::LargeRadial,
        _ => match kind_flags & 15 {
            1 => DimensionKind::Aligned,
            2 => {
                two_lines_to_three_points(&mut d.points);
                DimensionKind::Angular3Point
            }
            3 => DimensionKind::Diameter,
            4 => DimensionKind::Radius,
            5 => DimensionKind::Angular3Point,
            6 => DimensionKind::Ordinate,
            _ => DimensionKind::Linear,
        },
    };
    // the style named, else the drawing's first; overrides only for variables GambasCAD knows, with a valid value
    if !drw.dim_styles.contains_key(&d.style) {
        d.style = drw.dim_styles.keys().next().cloned().unwrap_or_else(|| "standard".into());
    }
    let mut check = drw.dim_styles.get(&d.style).cloned().unwrap_or_default();
    for (code, value) in overrides {
        let var = s2d_core::tables::DimStyle::var_for_code(code);
        if !var.is_empty() && check.set_text(var, &value) {
            d.overrides.retain(|(n, _)| n != var);
            d.overrides.push((var.to_string(), value));
        }
    }
    // the block the file brings is used until the dimension is edited
    match drw.blocks.get(&d.block) {
        Some(b) => d.keep_file_block = !b.entities.is_empty(),
        None => d.block.clear(),
    }
    d
}

/// An angular dimension by two lines (13-14 the first, 15-10 the second, 16 where the arc goes) becomes a
/// three point one: 13 and 14 the lines' far ends, 15 the vertex, 10 the arc's place (Gambas' conversion).
fn two_lines_to_three_points(p: &mut [DVec3; 8]) {
    let Some(vertex) = line_line(p[3].truncate(), p[4].truncate(), p[5].truncate(), p[0].truncate()) else { return };
    if vertex.distance(p[3].truncate()) > vertex.distance(p[4].truncate()) {
        p[4] = p[3];
    }
    let mut second = p[0];
    if vertex.distance(p[5].truncate()) > vertex.distance(second.truncate()) {
        second = p[5];
    }
    p[3] = p[4];
    p[4] = DVec3::new(second.x, second.y, p[3].z);
    p[0] = p[6];
    p[5] = vertex.extend(p[3].z);
}

/// Where the infinite lines AB and CD cross (`puntos.lineLineIntersection2`); None if parallel.
fn line_line(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<DVec2> {
    // touching ends first, as Gambas
    for (p, q) in [(a, c), (a, d), (b, c), (b, d)] {
        if p == q {
            return Some(p);
        }
    }
    let (a1, b1) = (b.y - a.y, a.x - b.x);
    let c1 = a1 * a.x + b1 * a.y;
    let (a2, b2) = (d.y - c.y, c.x - d.x);
    let c2 = a2 * c.x + b2 * c.y;
    let det = a1 * b2 - a2 * b1;
    if det == 0.0 {
        return None;
    }
    Some(DVec2::new((b2 * c1 - b1 * c2) / det, (a1 * c2 - a2 * c1) / det))
}

/// LEADER (`cadLeader.ImportDXF`); its dimension style, else the current one (`SetStyle`).
fn leader(r: &Record, drw: &Drawing) -> Option<Leader> {
    let points = points(r, 10);
    if points.len() < 2 {
        return None;
    }
    // the style named, else the current one, else the first
    let current = &drw.settings.current_dim_style;
    let style = [r.str(3), current.as_str()]
        .into_iter()
        .find(|s| drw.dim_styles.contains_key(*s))
        .map(str::to_string)
        .unwrap_or_else(|| drw.dim_styles.keys().next().cloned().unwrap_or_default());
    let int = |code: i32, default: i32| if r.has(code) { r.i32(code) } else { default };
    Some(Leader {
        points,
        style,
        arrow: int(71, 1) != 0,
        spline: r.i32(72) != 0,
        creation: int(73, 3),
        hook_direction: int(74, 1),
        hook: int(75, -1),
        text_height: r.f64(40),
        text_width: r.f64(41),
        annotation: Handle(tags::handle(r.str(340))),
    })
}

/// MULTILEADER (`cadMULTILEADER.ImportDXF`): the context data (300 `CONTEXT_DATA{` … 301) with its leaders
/// (302 `LEADER{` … 303) and their lines (304 `LEADER_LINE{` … 305), then the entity's own properties.
fn multileader(r: &Record) -> Option<MultiLeader> {
    let mut m = MultiLeader {
        style: "Standard".into(),
        text_at: DVec3::ZERO,
        text: String::new(),
        text_height: 2.5,
        text_attachment: 1,
        text_direction: DVec2::X,
        arrow_size: 2.5,
        landing_gap: 0.625,
        dogleg_length: 5.0,
        scale: 1.0,
        has_dogleg: true,
        has_landing: true,
        leader_type: 1,
        branches: Vec::new(),
    };
    let (mut in_context, mut in_leader, mut in_line, mut has_text) = (false, false, false, false);
    let mut branch: Option<LeaderBranch> = None;
    let mut line: Vec<DVec3> = Vec::new();
    for t in r.tags {
        match (t.code, t.value.trim()) {
            (300, "CONTEXT_DATA{") => in_context = true,
            (301, _) => in_context = false,
            (302, "LEADER{") => {
                in_leader = true;
                branch = Some(LeaderBranch { connection: DVec3::ZERO, dogleg_direction: DVec2::X, dogleg_length: 0.0, lines: Vec::new() });
            }
            (303, _) => {
                in_leader = false;
                m.branches.extend(branch.take());
            }
            (304, "LEADER_LINE{") if in_leader => in_line = true,
            (305, _) => {
                in_line = false;
                if let Some(b) = branch.as_mut() {
                    b.lines.push(std::mem::take(&mut line));
                }
            }
            _ if in_line => match t.code {
                10 => line.push(DVec3::new(t.f64(), 0.0, 0.0)),
                20 | 30 => {
                    if let Some(p) = line.last_mut() {
                        if t.code == 20 { p.y = t.f64() } else { p.z = t.f64() }
                    }
                }
                _ => {}
            },
            _ if in_leader => {
                if let Some(b) = branch.as_mut() {
                    match t.code {
                        10 => b.connection.x = t.f64(),
                        20 => b.connection.y = t.f64(),
                        30 => b.connection.z = t.f64(),
                        11 => b.dogleg_direction.x = t.f64(),
                        21 => b.dogleg_direction.y = t.f64(),
                        40 => b.dogleg_length = t.f64(),
                        _ => {}
                    }
                }
            }
            _ if in_context => match t.code {
                40 => m.scale = t.f64(),
                41 => m.text_height = t.f64(),
                140 => m.arrow_size = t.f64(),
                145 => m.landing_gap = t.f64(),
                290 => has_text = t.i32() == 1,
                304 => m.text = t.value.clone(),
                12 => m.text_at.x = t.f64(),
                22 => m.text_at.y = t.f64(),
                32 => m.text_at.z = t.f64(),
                13 => m.text_direction.x = t.f64(),
                23 => m.text_direction.y = t.f64(),
                171 => m.text_attachment = t.i32(),
                _ => {}
            },
            _ => match t.code {
                170 => m.leader_type = t.i32(),
                290 => m.has_landing = t.i32() == 1,
                291 => m.has_dogleg = t.i32() == 1,
                41 => m.dogleg_length = t.f64(),
                _ => {}
            },
        }
    }
    if !has_text {
        m.text.clear();
    }
    if !(1..=9).contains(&m.text_attachment) {
        m.text_attachment = 1;
    }
    if m.text_direction == DVec2::ZERO {
        m.text_direction = DVec2::X;
    }
    (!m.branches.is_empty()).then_some(m)
}

/// MLINE: every vertex with its direction, miter and each element's parameters (Gambas kept the vertices and the
/// offsets of the first one; they are worked out from this data when drawn).
fn mline(r: &Record) -> Option<MLine> {
    let mut m = MLine {
        style: r.str(2).to_string(),
        scale: if r.has(40) { r.f64(40) } else { 1.0 },
        justification: r.i32(70),
        flags: r.i32(71),
        vertices: Vec::new(),
    };
    // per vertex: 11 position, 12 direction, 13 miter, then per element 74 n + 41 × n, 75 n + 42 × n
    let mut i = 0;
    let tags = r.tags;
    let xyz = |i: usize| DVec3::new(tags[i].f64(), tags.get(i + 1).map_or(0.0, |t| t.f64()), tags.get(i + 2).map_or(0.0, |t| t.f64()));
    while i < tags.len() {
        match tags[i].code {
            11 => {
                m.vertices.push(MLineVertex { at: xyz(i), direction: DVec3::ZERO, miter: DVec3::ZERO, element_params: Vec::new(), fill_params: Vec::new() });
                i += 3;
            }
            12 | 13 => {
                if let Some(v) = m.vertices.last_mut() {
                    if tags[i].code == 12 { v.direction = xyz(i) } else { v.miter = xyz(i) }
                }
                i += 3;
            }
            74 | 75 => {
                let n = tags[i].i32().max(0) as usize;
                let code = if tags[i].code == 74 { 41 } else { 42 };
                let values: Vec<f64> = tags[i + 1..].iter().take(n).take_while(|t| t.code == code).map(|t| t.f64()).collect();
                let used = values.len();
                if let Some(v) = m.vertices.last_mut() {
                    if code == 41 { v.element_params.push(values) } else { v.fill_params.push(values) }
                }
                i += 1 + used;
            }
            _ => i += 1,
        }
    }
    (m.vertices.len() >= 2).then_some(m)
}

/// IMAGE: corner 10, one pixel's step along U (11) and V (12), size 13/23 in pixels; the file comes from its
/// IMAGEDEF (340), which OBJECTS brings later: `path` holds that handle until the reader resolves it.
fn image(r: &Record) -> Option<Image> {
    let (w, h) = (r.f64(13) as i32, r.f64(23) as i32);
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(Image {
        at: point(r, 10),
        u: point(r, 11),
        v: point(r, 12),
        width_px: w,
        height_px: h,
        path: r.str(340).trim().to_string(),
        flags: r.i32(70),
    })
}

/// VIEWPORT (`cadViewport.ImportDXF`): its rectangle on the paper (center 10, size 40 × 41) and what it shows
/// (view center 12 + target 17, view height 45), as paper = model × scale + pan.
fn viewport(r: &Record, drw: &Drawing) -> Viewport {
    let center = DVec2::new(r.f64(10), r.f64(20));
    let half = DVec2::new(r.f64(40), r.f64(41)) / 2.0;
    let view_height = if r.f64(45) == 0.0 { 1.0 } else { r.f64(45) };
    let scale = 2.0 * half.y / view_height;
    let view = DVec2::new(r.f64(12) + r.f64(17), r.f64(22) + r.f64(27));
    let frozen_layers = r
        .tags
        .iter()
        .filter(|t| t.code == 331)
        .filter_map(|t| {
            let h = tags::handle(&t.value);
            drw.layers.values().find(|l| l.handle.0 == h).map(|l| l.name.clone())
        })
        .collect();
    Viewport {
        id: r.i32(69),
        min: center - half,
        max: center + half,
        pan: center - view * scale,
        scale,
        status: r.i32(68),
        flags: r.i32(90),
        frozen_layers,
    }
}

/// SOLID and 3DFACE: corners 10..13; without the fourth, a triangle repeats the third.
fn corners(r: &Record) -> [DVec3; 4] {
    let mut c = [point(r, 10), point(r, 11), point(r, 12), point(r, 13)];
    if !r.has(13) {
        c[3] = c[2];
    }
    c
}

fn lwpolyline(r: &Record) -> LwPolyline {
    let mut p = LwPolyline {
        vertices: Vec::new(),
        closed: r.i32(70) & 1 != 0,
        elevation: r.f64(38),
        constant_width: r.f64(43),
    };
    // each 10 starts a vertex; 20, 40, 41, 42 belong to the last one
    for t in r.tags {
        match t.code {
            10 => p.vertices.push(LwVertex { at: DVec2::new(t.f64(), 0.0), ..Default::default() }),
            20 | 40 | 41 | 42 => {
                if let Some(v) = p.vertices.last_mut() {
                    match t.code {
                        20 => v.at.y = t.f64(),
                        40 => v.start_width = t.f64(),
                        41 => v.end_width = t.f64(),
                        _ => v.bulge = t.f64(),
                    }
                }
            }
            _ => {}
        }
    }
    // older GambasCAD versions wrote a closed polyline with its first point again at the end
    if p.closed && p.vertices.len() > 1 && p.vertices.last().unwrap().at == p.vertices[0].at {
        p.vertices.pop();
    }
    p
}

/// The data every entity has. A layer missing from the table is created (with a warning), as Gambas does.
fn common(r: &Record, kind: EntityKind, drw: &mut Drawing, warnings: &mut Vec<String>) -> Entity {
    let mut layer = r.str(8).to_string();
    if layer.is_empty() {
        layer = "0".into();
    }
    if !drw.layers.contains_key(&layer) {
        add_missing_layer(&layer, drw);
        warnings.push(format!("The layer {layer} is not in the LAYER table; it was created"));
    }
    let mut handle = Handle(tags::handle(r.str(5)));
    if handle.0 == 0 {
        handle = drw.new_handle();
    }
    Entity {
        handle,
        layer,
        // without 62 the entity is ByLayer, without 370 too (as ODA writes it)
        color: if r.has(62) { r.i32(62) } else { 256 },
        line_width: if r.has(370) { lineweights::snap(r.i32(370)) } else { lineweights::BY_LAYER },
        line_type: line_type(r, drw),
        line_type_scale: if r.has(48) { r.f64(48) } else { 1.0 },
        paper_space: r.i32(67) == 1,
        // 60 = 1: invisible (the other visibility states of dynamic blocks)
        visible: r.i32(60) == 0,
        extrusion: if r.has(210) || r.has(220) || r.has(230) { point(r, 210) } else { DVec3::Z },
        kind,
    }
}

/// The entity's line type as the table names it: a name the table doesn't have takes its first line type;
/// without code 6, BYLAYER if the table has it (`GetLTypeByName`).
fn line_type(r: &Record, drw: &Drawing) -> String {
    let wanted = r.get(6).unwrap_or("BYLAYER").to_uppercase();
    if drw.line_types.contains_key(&wanted) {
        return wanted;
    }
    drw.line_types.keys().next().cloned().unwrap_or_default()
}

fn add_missing_layer(name: &str, drw: &mut Drawing) {
    let handle = drw.new_handle();
    let line_type = if drw.line_types.contains_key("CONTINUOUS") {
        "CONTINUOUS".to_string()
    } else {
        drw.line_types.keys().next().cloned().unwrap_or_default()
    };
    drw.layers.insert(
        name.to_string(),
        s2d_core::tables::Layer {
            handle,
            name: name.to_string(),
            color: 7,
            line_type,
            line_width: lineweights::BY_DEFAULT,
            visible: true,
            frozen: false,
            locked: false,
            printable: true,
        },
    );
}
