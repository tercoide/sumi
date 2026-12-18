//! Las herramientas del asistente sobre el dibujo (el `AssistantBridge` de GambasCAD, los comandos de `Cmd` que llama y
//! `AssistantTools`): lo que se le dice al modelo que puede usar (`schemas`), el resumen del dibujo que acompaña a cada
//! pedido (`context`), y cada herramienta ejecutada sobre el dibujo abierto (`run`), con su resultado como JSON
//! (`{"ok", "created", "modified", "deleted", ...}` o `{"ok": false, "error"}`).
//!
//! Los ids son los handles de las entidades en hexadecimal, como en el DXF. Las entidades van y vienen en la hoja que
//! se muestra. Borrar, o cambiar más de `CONFIRM_ABOVE` entidades, pregunta primero al usuario (`question`).

use std::collections::BTreeMap;

use glam::{DVec2, DVec3};
use serde_json::{json, Map, Value};

use s2d_core::dimension;
use s2d_core::entity::{Arc, Circle, DimensionKind, Face3d, Line, LwPolyline, LwVertex, MText, Point};
use s2d_core::geometry::{self, Shapes};
use s2d_core::lineweights;
use s2d_core::tables::{DimValue, Layer};
use s2d_core::text::RichText;
use s2d_core::transform::Similarity;
use s2d_core::{Entity, EntityKind, Handle};

use crate::builders;
use crate::doc::Doc;
use crate::i18n::subst;

/// Editar más entidades que esto pregunta al usuario (`ConfirmAbove`)
pub const CONFIRM_ABOVE: usize = 50;
/// list_entities: cuántas cuando el modelo no dice, y el máximo (`DefaultListLimit`, `MaxListLimit`)
const DEFAULT_LIST: usize = 200;
const MAX_LIST: usize = 1000;
/// Sin selección, los dibujos de hasta tantas entidades van enteros en el contexto (`SmallDrawing`)
const SMALL_DRAWING: usize = 100;
/// El máximo de entidades, y de caracteres JSON, en el contexto (`MaxContextEntities`, `MaxContextChars`)
const MAX_CONTEXT_ENTITIES: usize = 200;
const MAX_CONTEXT_CHARS: usize = 100_000;
/// check_dimensions: el máximo de problemas listados (`MaxProblems`)
const MAX_PROBLEMS: usize = 40;
/// view_drawing: el lado más largo de la imagen, en píxeles
pub const VIEW_PIXELS: u32 = 1400;

/// Lo que hizo una herramienta: su resultado JSON y, para view_drawing, la imagen para la próxima ronda.
pub struct Outcome {
    pub result: Value,
    pub image: Option<Vec<u8>>,
}

impl Outcome {
    fn of(result: Value) -> Outcome {
        Outcome { result, image: None }
    }
}

/// Las herramientas que tiene esta versión, como las toma la API: `[{name, description, input_schema}]`.
pub fn schemas() -> Value {
    let lw = json!({"type": "integer", "enum": [-1, -2, -3, 0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211], "description": "Line width in hundredths of mm (35 = 0.35 mm), or -1 by layer, -2 by block, -3 default."});
    let num = || json!({"type": "number"});
    let point = |d: &str| json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": d});
    let ids = json!({"type": "array", "items": {"type": "string"}, "description": "Entity ids. Default: the user's current selection."});
    let all = json!({"type": "boolean", "description": "true: every entity of the current sheet (ignored if ids are given). Use it when the user means the whole drawing."});
    let entity = json!({"type": "object", "properties": {
        "entity": {"type": "string", "enum": ["LINE", "CIRCLE", "ARC", "POINT", "LWPOLYLINE", "MTEXT", "3DFACE", "DIMENSION_LINEAR", "DIMENSION_ALIGNED", "DIMENSION_RADIUS", "DIMENSION_DIAMETER", "DIMENSION_ANG3PT"]},
        "p": {"type": "array", "items": {"type": "number"}, "description": "Coordinates as x,y pairs. LINE: [x1,y1,x2,y2]. CIRCLE, ARC: center [x,y]. POINT: [x,y]. LWPOLYLINE: [x1,y1,x2,y2,...]. 3DFACE: x,y,z of its 4 corners [x1,y1,z1,...,x4,y4,z4] (repeat the third corner for a triangle). DIMENSION_LINEAR, DIMENSION_ALIGNED: the two measured points [x1,y1,x2,y2]. DIMENSION_RADIUS, DIMENSION_DIAMETER: center of the circle or arc [x,y]. DIMENSION_ANG3PT: vertex, a point on the first side, a point on the second side [xv,yv,x1,y1,x2,y2]."},
        "at": point("DIMENSION_LINEAR, DIMENSION_ALIGNED: any point the dimension line passes through. DIMENSION_ANG3PT: a point the dimension arc passes through, between the two sides."),
        "orientation": {"type": "string", "enum": ["auto", "horizontal", "vertical"], "description": "DIMENSION_LINEAR: what to measure. horizontal = X distance, vertical = Y distance, auto (default) = chosen from where 'at' is."},
        "rotation": {"type": "number", "description": "MTEXT: angle of the text in degrees. DIMENSION_LINEAR: measure along this angle in degrees instead of 'orientation'."},
        "radius": {"type": "number", "exclusiveMinimum": 0, "description": "DIMENSION_RADIUS, DIMENSION_DIAMETER: radius of the circle or arc being measured."},
        "direction": {"type": "number", "description": "DIMENSION_RADIUS, DIMENSION_DIAMETER: direction of the leader from the center, in degrees. Default 45."},
        "text": {"type": "string", "description": "MTEXT: the text, with \\n for a new line. Dimensions: replaces the measured text, <> stands for the measurement, e.g. 'R<> typ.'."},
        "height": {"type": "number", "exclusiveMinimum": 0, "description": "MTEXT: text height. Default: the drawing setting TextHeight."},
        "align": {"type": "string", "enum": ["left", "center", "right"], "description": "MTEXT: where p is along the bottom of the text. Default left."},
        "fparam": {"type": "array", "items": {"type": "number"}, "description": "CIRCLE: [radius]. ARC: [radius, start angle, end angle] in degrees, counterclockwise from +X. Not used by LINE, POINT, LWPOLYLINE (use bulges)."},
        "closed": {"type": "boolean", "description": "LWPOLYLINE only: close the polyline."},
        "bulges": {"type": "array", "items": {"type": "number"}, "description": "LWPOLYLINE only: one per vertex, for the segment that starts there. 0 straight, otherwise an arc: tan(included angle / 4), positive counterclockwise (1 = half circle). Missing values are 0."},
        "layer": {"type": "string", "description": "Existing layer name. Default: current layer."},
        "color": {"type": "integer", "description": "AutoCAD color index: 0 = by block, 1 red, 2 yellow, 3 green, 4 cyan, 5 blue, 6 magenta, 7 white/black, 256 = by layer."},
        "linetype": {"type": "string"},
        "linewidth": lw
    }, "required": ["entity", "p"]});
    let style = |mut props: Value| {
        props["layer"] = json!({"type": "string", "description": "Existing layer name. Default: current layer."});
        props["color"] = json!({"type": "integer"});
        props["linewidth"] = lw.clone();
        props
    };
    let pts = json!({"type": "array", "items": {"type": "number"}, "minItems": 4, "description": "Points as x,y pairs. The first one is where the arrow points."});
    let tool = |name: &str, description: &str, properties: Value, required: Value| json!({"name": name, "description": description, "input_schema": {"type": "object", "properties": properties, "required": required}});
    let targets = |mut props: Value| {
        props["ids"] = ids.clone();
        props["all"] = all.clone();
        props
    };
    json!([
        tool("drawing_info", "Summary of the open drawing: file, sheets, current layer and style, layer names, number of entities of each type, extents [x0, y0, x1, y1], the current selection (count and up to 50 ids) and whether undo is possible. Call it first when you need to know what the drawing contains or what the user selected.", json!({}), json!([])),
        tool("list_layers", "List the layers with their color, line type, visibility, number of entities, and which one is current.", json!({}), json!([])),
        tool("list_entities", "List entities of the current sheet as JSON (same format accepted by add_entities, plus an id). All filters are optional. Returns at most 'limit' entities and the total count that matched.", json!({
            "layer": {"type": "string"}, "entity": {"type": "string", "description": "Entity type, e.g. LINE, CIRCLE, INSERT."},
            "bbox": {"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4, "description": "[x0, y0, x1, y1]: only entities whose extents overlap this box."},
            "limit": {"type": "integer", "minimum": 0, "maximum": 1000, "description": "Default 200."}}), json!([])),
        tool("get_entity", "Get one entity by id, as JSON.", json!({"id": {"type": "string"}}), json!(["id"])),
        tool("add_entities", "Create entities in the current sheet. Coordinates are in drawing units. Entities not given a layer, color, line type or width use the current ones. All entities are validated first: if one is wrong, nothing is created. Returns the ids of the created entities.", json!({
            "entities": {"type": "array", "minItems": 1, "items": entity},
            "frame": {"type": "object", "description": "Local coordinates: p and at of these entities are relative to origin, with X along angle (degrees, counterclockwise). Use it for parts that are tilted or repeated: no trigonometry needed. Arc angles and dimension directions follow it.", "properties": {"origin": point(""), "angle": num()}}}), json!(["entities"])),
        tool("delete_entities", "Delete entities. The user is asked to confirm first; if they decline, nothing is deleted and the result says so.", json!({"ids": {"type": "array", "items": {"type": "string"}, "minItems": 1}}), json!(["ids"])),
        tool("move_entities", "Move entities by a displacement. Without ids, moves the user's current selection.", targets(json!({"dx": num(), "dy": num()})), json!(["dx", "dy"])),
        tool("copy_entities", "Copy entities displaced by dx, dy into the current sheet. Without ids, copies the user's current selection. Returns the ids of the copies.", targets(json!({"dx": num(), "dy": num()})), json!(["dx", "dy"])),
        tool("rotate_entities", "Rotate entities around a base point. Without ids, rotates the user's current selection.", targets(json!({"angle": {"type": "number", "description": "Degrees, counterclockwise."}, "base": point("Center of rotation, default [0, 0].")})), json!(["angle"])),
        tool("scale_entities", "Scale entities uniformly from a base point. Without ids, scales the user's current selection.", targets(json!({"factor": {"type": "number", "exclusiveMinimum": 0}, "base": point("Fixed point, default [0, 0].")})), json!(["factor"])),
        tool("mirror_entities", "Mirror entities about a line through 'base' with direction 'angle'. With keep = true the originals stay and mirrored copies are created. Without ids, mirrors the user's current selection.", targets(json!({"base": point("A point of the mirror line, default [0, 0]."), "angle": {"type": "number", "description": "Direction of the mirror line in degrees, default 90 (vertical)."}, "keep": {"type": "boolean"}})), json!([])),
        tool("set_properties", "Change properties of entities: layer, color, line type, line width, and by type: text and height (MTEXT; its format codes are read), rotation around the base point (MTEXT, INSERT), radius (CIRCLE, ARC), start and end angles (ARC) and scale (INSERT). Entities without a property keep it. Without ids, changes the user's current selection.", targets(json!({
            "layer": {"type": "string"}, "color": {"type": "integer"}, "linetype": {"type": "string"}, "linewidth": lw,
            "text": {"type": "string"}, "height": {"type": "number", "exclusiveMinimum": 0}, "rotation": {"type": "number", "description": "Degrees, counterclockwise."},
            "radius": {"type": "number", "exclusiveMinimum": 0}, "start": {"type": "number", "description": "ARC start angle, degrees."}, "end": {"type": "number", "description": "ARC end angle, degrees."},
            "scalex": num(), "scaley": num()})), json!([])),
        tool("add_leader", "Add a leader (callout): an arrow at the first point, a line through the others and an optional note after the last one. With text, a short horizontal landing and an MTEXT are added; the text is a separate entity linked to the leader. Arrow and text sizes come from the current dimension style.", style(json!({"p": pts, "text": {"type": "string"}, "curved": {"type": "boolean", "description": "A smooth curve through the points instead of straight segments."}})), json!(["p"])),
        tool("add_multileader", "Add a multileader (MLEADER): like a leader, but the text is part of the entity. The text goes after the last point, on the side the last segment points to.", style(json!({"p": pts, "text": {"type": "string"}, "curved": {"type": "boolean"}})), json!(["p"])),
        tool("add_multiline", "Add a multiline (MLINE): parallel lines along a path, e.g. walls. The STANDARD style is two lines 1 unit apart, multiplied by scale.", style(json!({
            "p": {"type": "array", "items": {"type": "number"}, "minItems": 4, "description": "Path points as x,y pairs."}, "closed": {"type": "boolean"},
            "scale": {"type": "number", "exclusiveMinimum": 0, "description": "Distance between the outer lines for STANDARD. Default: the drawing setting MLineScale."},
            "justification": {"type": "string", "enum": ["top", "zero", "bottom"], "description": "Where the path is: on the top line, the middle or the bottom line."}})), json!(["p"])),
        tool("drawing_settings", "Get or change the drawing settings. Call without arguments to read them. ShowLineWidths shows line widths on screen (the LWT button). CurrentLineWidth is the width of new entities.", json!({
            "Units": {"type": "integer", "description": "0 none, 1 inches, 2 feet, 4 mm, 5 cm, 6 m."}, "Metric": {"type": "boolean"},
            "TextHeight": {"type": "number", "exclusiveMinimum": 0}, "LinetypeScale": {"type": "number", "exclusiveMinimum": 0}, "ShowLineWidths": {"type": "boolean"},
            "FilletRadius": {"type": "number", "minimum": 0}, "ChamferDistance1": {"type": "number", "minimum": 0}, "ChamferDistance2": {"type": "number", "minimum": 0},
            "MLineStyle": {"type": "string"}, "MLineScale": {"type": "number", "exclusiveMinimum": 0}, "MLineJustification": {"type": "integer", "enum": [0, 1, 2], "description": "0 top, 1 zero, 2 bottom."},
            "CurrentLineWidth": lw}), json!([])),
        tool("dimension_style", "Change a dimension style; the dimensions that use it are rebuilt. It is not undone with the rest of the script: to go back, set the old values again. Sizes on the drawing are the style's size times DIMSCALE. Any other DIM variable of the style is accepted too.", json!({
            "name": {"type": "string", "description": "Style name. Default: the current style."},
            "DIMSCALE": {"type": "number", "exclusiveMinimum": 0, "description": "Overall scale: multiplies all the sizes (text, arrows, gaps)."},
            "DIMTXT": {"type": "number", "exclusiveMinimum": 0, "description": "Text height."}, "DIMASZ": {"type": "number", "minimum": 0, "description": "Arrow size."},
            "DIMDEC": {"type": "integer", "minimum": 0, "description": "Decimals of the measurement."},
            "DIMDSEP": {"type": "integer", "enum": [44, 46], "description": "Decimal separator, as an ASCII code: 44 comma, 46 point."}}), json!([])),
        tool("view_drawing", "See the drawing: the next round gets an image of this area, with the colors of the screen on black. Use it with continue to check your work, or to look at a sketch-like drawing you must understand.", json!({"area": {"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4, "description": "[x0, y0, x1, y1] in drawing units. Default: the whole drawing."}}), json!([])),
        tool("check_dimensions", "Look for dimension lines that cross the geometry and dimension texts that touch geometry, other texts or each other. Crossing a boundary around the object, like the edge of a lot, can be normal: judge each problem. Use it with continue after adding dimensions.", json!({"ids": {"type": "array", "items": {"type": "string"}, "description": "Dimensions to check. Default: all the dimensions of the sheet."}}), json!([])),
        tool("add_table", "Add a table: a grid of lines with one text per cell, grouped as a block insert. Columns fit their longest text; numbers are right aligned. Text height: the drawing setting TextHeight.", json!({
            "rows": {"type": "array", "minItems": 1, "items": {"type": "array", "items": {"type": ["string", "number", "null"]}}, "description": "Rows of cells, the first row usually the headers."},
            "at": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "Top left corner, default [0, 0]."}}), json!(["rows"])),
        tool("add_image", "Add a raster image (PNG, JPG, BMP...) from a file on the user's computer. It keeps its proportions.", json!({
            "file": {"type": "string", "description": "Full path of the image file."},
            "at": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "Lower left corner, default [0, 0]."},
            "width": {"type": "number", "exclusiveMinimum": 0, "description": "Width in drawing units. Default: the width in pixels."},
            "rotation": {"type": "number", "description": "Degrees, counterclockwise, around the lower left corner."},
            "layer": {"type": "string"}, "color": {"type": "integer"}}), json!(["file"])),
        tool("plot_pens", "Get or change the plot pens: the width in mm each color index prints with (like an AutoCAD .ctb). Colors without a pen print with the entity's own width. Call without arguments to read them.", json!({
            "pens": {"type": "object", "additionalProperties": {"type": "number", "minimum": 0, "maximum": 10}, "description": "Color index (1 to 255, as a string key) -> width in mm, e.g. {\"1\": 0.25, \"7\": 0.35}. 0 removes that pen."},
            "clear": {"type": "boolean", "description": "Remove all pens first."},
            "file": {"type": "string", "description": "Full path of an AutoCAD .ctb file to load."}}), json!([])),
        tool("import_svg", "Import an SVG file as a block (lines, polylines, circles, ellipses and curves; no text). Optionally insert it.", json!({
            "file": {"type": "string", "description": "Full path of the SVG file."}, "name": {"type": "string", "description": "Block name. Default: the file name."},
            "at": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "If given, insert the block here: [x, y]."},
            "scale": {"type": "number", "exclusiveMinimum": 0}}), json!(["file"])),
        tool("set_layer", "Create or change a layer: color, line type, line width, visibility, or make it current.", json!({
            "name": {"type": "string"}, "create": {"type": "boolean", "description": "Create the layer if it does not exist."}, "color": {"type": "integer"}, "linetype": {"type": "string"}, "linewidth": lw,
            "visible": {"type": "boolean"}, "frozen": {"type": "boolean"}, "locked": {"type": "boolean"}, "printable": {"type": "boolean"}, "current": {"type": "boolean"}}), json!(["name"]))
    ])
}


// ============================================================ ids y resultados

/// El id de una entidad: su handle en hexadecimal, como en el DXF
pub fn id(h: Handle) -> String {
    format!("{:X}", h.0)
}

fn handle_of(v: &Value) -> Option<Handle> {
    match v {
        Value::String(s) => u64::from_str_radix(s.trim(), 16).ok().map(Handle),
        // un número que el modelo escribió sin comillas: los dígitos son los mismos
        Value::Number(n) => u64::from_str_radix(&n.to_string(), 16).ok().map(Handle),
        _ => None,
    }
}

/// Un resultado como `Cmd.NewResult`
fn ok() -> Value {
    json!({"ok": true, "created": [], "modified": [], "deleted": []})
}

fn fail(r: &mut Value, error: impl Into<String>) {
    r["ok"] = json!(false);
    r["error"] = json!(error.into());
}

fn error(e: impl Into<String>) -> Value {
    json!({"ok": false, "error": e.into()})
}

fn push(r: &mut Value, key: &str, h: Handle) {
    if let Some(a) = r[key].as_array_mut() {
        a.push(json!(id(h)));
    }
}

/// Números redondeados a lo que necesita un dibujo, para que el JSON quede corto
fn r6(x: f64) -> f64 {
    let y = (x * 1e6).round() / 1e6;
    if y == 0.0 { 0.0 } else { y }
}

fn xy(p: DVec2) -> [f64; 2] {
    [r6(p.x), r6(p.y)]
}

/// Una línea de lo que hizo una herramienta, para el usuario (`Cmd.Summary`)
pub fn summary(r: &Value) -> String {
    use crate::i18n::tr;
    if r["ok"] != json!(true) {
        return format!("{}: {}", tr("Error"), r["error"].as_str().unwrap_or(""));
    }
    let mut parts = vec![];
    let n = |k: &str| r[k].as_array().map_or(0, |a| a.len());
    for (k, word) in [("created", "created"), ("modified", "modified"), ("deleted", "deleted")] {
        if n(k) > 0 {
            parts.push(format!("{} {}", n(k), tr(word)));
        }
    }
    if n("notfound") > 0 {
        let list: Vec<&str> = r["notfound"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        parts.push(format!("{} {} ({})", n("notfound"), tr("not found"), list.join(", ")));
    }
    if n("locked") > 0 {
        parts.push(format!("{} {}", n("locked"), tr("on locked layers")));
    }
    if let Some(c) = r["count"].as_u64() {
        parts.push(format!("{c} {}", tr("entities")));
    }
    if let Some(m) = r["message"].as_str() {
        parts.push(m.to_string());
    }
    if parts.is_empty() {
        parts.push("OK".into());
    }
    parts.join(", ")
}

// ============================================================ lectura del dibujo

fn units_name(u: i32) -> &'static str {
    const NAMES: [&str; 25] = [
        "unitless", "inches", "feet", "miles", "millimeters", "centimeters", "meters", "kilometers", "microinches", "mils", "yards", "angstroms", "nanometers", "microns",
        "decimeters", "decameters", "hectometers", "gigameters", "astronomical units", "light years", "parsecs", "US survey feet", "US survey inches", "US survey yards",
        "US survey miles",
    ];
    usize::try_from(u).ok().and_then(|i| NAMES.get(i)).copied().unwrap_or("unitless")
}

/// La caja alrededor de lo que dibujan las formas
fn shapes_box(s: &Shapes) -> Option<(DVec2, DVec2)> {
    let pts = s
        .strokes
        .iter()
        .flat_map(|st| st.points.iter())
        .chain(s.fills.iter().flat_map(|f| f.triangles.iter().flatten()))
        .chain(s.dots.iter().map(|d| &d.at))
        .chain(s.pictures.iter().flat_map(|p| p.corners.iter()))
        .filter(|p| p.is_finite() && p.abs().max_element() < 1e9);
    pts.fold(None, |b: Option<(DVec2, DVec2)>, p| Some(b.map_or((*p, *p), |(lo, hi)| (lo.min(*p), hi.max(*p)))))
}

/// Los límites de una entidad (`Limits`)
pub fn entity_box(doc: &Doc, e: &Entity) -> Option<(DVec2, DVec2)> {
    shapes_box(&geometry::entity_shapes(&doc.drawing, e))
}

fn dim_kind_name(k: DimensionKind) -> &'static str {
    match k {
        DimensionKind::Linear => "DIMENSION_LINEAR",
        DimensionKind::Aligned => "DIMENSION_ALIGNED",
        DimensionKind::Angular3Point => "DIMENSION_ANG3PT",
        DimensionKind::Radius => "DIMENSION_RADIUS",
        DimensionKind::Diameter => "DIMENSION_DIAMETER",
        DimensionKind::Ordinate => "DIMENSION_ORDINATE",
        DimensionKind::Arc => "DIMENSION_ARC",
        DimensionKind::LargeRadial => "DIMENSION_LARGE_RADIAL",
    }
}

/// Una entidad como la lee el modelo (`Cmd.EntityToCmdJson`): lo que toma add_entities, más su id. Los tipos que no
/// puede hacer vienen con lo que importa de ellos y sus límites.
pub fn entity_json(doc: &Doc, e: &Entity) -> Value {
    let mut j = Map::new();
    j.insert("id".into(), json!(id(e.handle)));
    let gender = match &e.kind {
        EntityKind::Dimension(d) => dim_kind_name(d.kind),
        k => k.gender(),
    };
    j.insert("entity".into(), json!(gender));
    j.insert("layer".into(), json!(e.layer));
    j.insert("color".into(), json!(e.color));
    j.insert("linetype".into(), json!(e.line_type));
    j.insert("linewidth".into(), json!(e.line_width));
    let flat = |ps: &[DVec2]| ps.iter().flat_map(|p| xy(*p)).collect::<Vec<f64>>();
    match &e.kind {
        EntityKind::Line(l) => {
            j.insert("p".into(), json!(flat(&[l.start.truncate(), l.end.truncate()])));
        }
        EntityKind::Circle(c) => {
            j.insert("p".into(), json!(xy(c.center.truncate())));
            j.insert("fparam".into(), json!([r6(c.radius)]));
        }
        EntityKind::Arc(a) => {
            j.insert("p".into(), json!(xy(a.center.truncate())));
            j.insert("fparam".into(), json!([r6(a.radius), r6(a.start_angle.to_degrees()), r6(a.end_angle.to_degrees())]));
        }
        EntityKind::Point(p) => {
            j.insert("p".into(), json!(xy(p.at.truncate())));
        }
        EntityKind::LwPolyline(pl) => {
            j.insert("p".into(), json!(flat(&pl.vertices.iter().map(|v| v.at).collect::<Vec<_>>())));
            j.insert("closed".into(), json!(pl.closed));
            if pl.vertices.iter().any(|v| v.bulge != 0.0) {
                j.insert("bulges".into(), json!(pl.vertices.iter().map(|v| r6(v.bulge)).collect::<Vec<_>>()));
            }
        }
        EntityKind::MText(t) => {
            j.insert("p".into(), json!(xy(t.at.truncate())));
            j.insert("text".into(), json!(t.content.plain()));
            j.insert("height".into(), json!(r6(t.content.height)));
            j.insert("rotation".into(), json!(r6(t.content.rotation.to_degrees())));
            j.insert("attachment".into(), json!(t.content.attachment()));
        }
        EntityKind::Face3d(f) => {
            j.insert("p".into(), json!(f.corners.iter().flat_map(|c| [r6(c.x), r6(c.y), r6(c.z)]).collect::<Vec<_>>()));
        }
        EntityKind::Dimension(d) => {
            // los puntos de definición (10 a 16) y lo que mide
            j.insert("p".into(), json!(flat(&d.points[..7].iter().map(|p| p.truncate()).collect::<Vec<_>>())));
            j.insert("measure".into(), json!(r6(d.measure)));
            j.insert("style".into(), json!(d.style));
            if !d.text_override.is_empty() {
                j.insert("text".into(), json!(d.text_override));
            }
        }
        EntityKind::Insert(i) => {
            j.insert("block".into(), json!(i.block));
            j.insert("p".into(), json!(xy(i.at.truncate())));
            j.insert("scale".into(), json!([r6(i.scale.x), r6(i.scale.y)]));
            j.insert("rotation".into(), json!(r6(i.rotation.to_degrees())));
            let attribs: Map<String, Value> = i
                .attribs
                .iter()
                .filter_map(|a| match &a.kind {
                    EntityKind::Attrib(t) => Some((t.tag.clone(), json!(t.text))),
                    _ => None,
                })
                .collect();
            if !attribs.is_empty() {
                j.insert("attribs".into(), Value::Object(attribs));
            }
        }
        _ => {}
    }
    if !matches!(e.kind, EntityKind::Line(_) | EntityKind::Circle(_) | EntityKind::Arc(_) | EntityKind::Point(_) | EntityKind::LwPolyline(_)) {
        if let Some((lo, hi)) = entity_box(doc, e) {
            j.insert("bbox".into(), json!([r6(lo.x), r6(lo.y), r6(hi.x), r6(hi.y)]));
        }
    }
    Value::Object(j)
}

fn dimstyle_json(doc: &Doc, name: &str) -> Value {
    let Some(st) = find_dimstyle(doc, name).and_then(|k| doc.drawing.dim_styles.get(&k)) else { return Value::Null };
    let v = |k: &str| match st.get(k) {
        Some(DimValue::Int(i)) => json!(i),
        Some(DimValue::Float(f)) => json!(r6(f)),
        Some(DimValue::Text(t)) => json!(t),
        None => Value::Null,
    };
    json!({"name": st.name, "DIMSCALE": v("dimscale"), "DIMTXT": v("dimtxt"), "DIMASZ": v("dimasz"), "DIMDEC": v("dimdec"), "DIMDSEP": v("dimdsep")})
}

fn find_dimstyle(doc: &Doc, name: &str) -> Option<String> {
    doc.drawing.dim_styles.iter().find(|(k, s)| k.eq_ignore_ascii_case(name) || s.name.eq_ignore_ascii_case(name)).map(|(k, _)| k.clone())
}

fn settings_json(doc: &Doc) -> Value {
    let s = &doc.drawing.settings;
    json!({
        "Units": s.units, "Metric": s.metric, "TextHeight": r6(s.text_height), "LinetypeScale": r6(s.line_type_scale), "ShowLineWidths": s.show_line_widths,
        "FilletRadius": r6(s.fillet_radius), "ChamferDistance1": r6(s.chamfer_distance1), "ChamferDistance2": r6(s.chamfer_distance2),
        "MLineStyle": s.mline_style, "MLineScale": r6(s.mline_scale), "MLineJustification": s.mline_justification, "CurrentLineWidth": s.current_line_width
    })
}

/// drawing_info (`Cmd.DoInfo`)
fn info(doc: &mut Doc) -> Value {
    let mut r = ok();
    let block = doc.sheet_block();
    let d = &doc.drawing;
    r["file"] = json!(doc.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default());
    r["sheet"] = json!(d.sheets.get(doc.sheet).map(|s| s.name.clone()));
    r["sheets"] = json!(d.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
    r["units"] = json!(units_name(d.settings.units));
    let st = &d.settings;
    r["current"] = json!({
        "layer": doc.current_layer(), "linetype": st.current_line_type, "textstyle": st.current_text_style,
        "dimstyle": builders::dim_style(doc), "color": st.current_color, "linewidth": st.current_line_width
    });
    r["dimstyle"] = dimstyle_json(doc, &builders::dim_style(doc));
    r["settings"] = settings_json(doc);
    r["layer_names"] = json!(d.layers.values().map(|l| l.name.clone()).collect::<Vec<_>>());
    let mut types: BTreeMap<&str, usize> = BTreeMap::new();
    let mut count = 0;
    if let Some(b) = d.blocks.get(&block) {
        for e in b.entities.values() {
            count += 1;
            *types.entry(e.kind.gender()).or_default() += 1;
        }
    }
    r["entity_count"] = json!(count);
    r["by_type"] = json!(types);
    let sel: Vec<String> = doc.selection.iter().take(50).map(|h| id(*h)).collect();
    r["selection"] = json!({"count": doc.selection.len(), "ids": sel});
    r["can_undo"] = json!(doc.can_undo());
    r["can_redo"] = json!(doc.can_redo());
    if let Some((lo, hi)) = doc.bounds(&block) {
        r["extents"] = json!([r6(lo.x), r6(lo.y), r6(hi.x), r6(hi.y)]);
    }
    r
}

/// El resumen del dibujo que acompaña a cada pedido (`AssistantBridge.ContextJson`): drawing_info, y las entidades que
/// eligió el usuario o, sin selección, todas las de un dibujo chico.
pub fn context(doc: &mut Doc) -> Value {
    let mut r = info(doc);
    let block = doc.sheet_block();
    let Some(b) = doc.drawing.blocks.get(&block) else { return r };
    let (from, source): (&str, Vec<&Entity>) = if !doc.selection.is_empty() {
        ("selection", b.entities.values().filter(|e| doc.selection.contains(&e.handle)).collect())
    } else if b.entities.len() <= SMALL_DRAWING {
        ("drawing", b.entities.values().collect())
    } else {
        return r;
    };
    let total = source.len();
    let (mut list, mut chars) = (vec![], 0);
    for e in source {
        if list.len() >= MAX_CONTEXT_ENTITIES || chars > MAX_CONTEXT_CHARS {
            break;
        }
        let j = entity_json(doc, e);
        chars += j.to_string().len();
        list.push(j);
    }
    r["entities_from"] = json!(from);
    if total > list.len() {
        r["entities_omitted"] = json!(total - list.len());
    }
    r["entities"] = Value::Array(list);
    r
}

fn layers(doc: &Doc) -> Value {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    if let Some(b) = doc.drawing.blocks.get(&doc.sheet_block()) {
        for e in b.entities.values() {
            *count.entry(e.layer.as_str()).or_default() += 1;
        }
    }
    let current = doc.current_layer();
    let list: Vec<Value> = doc
        .drawing
        .layers
        .values()
        .map(|l| {
            json!({"name": l.name, "color": l.color, "linetype": l.line_type, "linewidth": l.line_width, "visible": l.visible, "frozen": l.frozen,
                   "locked": l.locked, "printable": l.printable, "entities": count.get(l.name.as_str()).copied().unwrap_or(0), "current": l.name == current})
        })
        .collect();
    let mut r = ok();
    r["layers"] = Value::Array(list);
    r
}

fn floats(v: &Value) -> Option<Vec<f64>> {
    v.as_array()?.iter().map(Value::as_f64).collect()
}

fn list_entities(doc: &Doc, input: &Value) -> Value {
    let mut r = ok();
    let bbox = match &input["bbox"] {
        Value::Null => None,
        v => match floats(v) {
            Some(b) if b.len() == 4 => Some(b),
            _ => {
                fail(&mut r, "bbox must be [x0, y0, x1, y1]");
                return r;
            }
        },
    };
    let limit = input["limit"].as_u64().map_or(DEFAULT_LIST, |l| l as usize).min(MAX_LIST);
    let layer = input["layer"].as_str();
    let kind = input["entity"].as_str().map(str::to_uppercase);
    let mut list = vec![];
    let mut count = 0;
    if let Some(b) = doc.drawing.blocks.get(&doc.sheet_block()) {
        for e in b.entities.values() {
            if layer.is_some_and(|l| l != e.layer) {
                continue;
            }
            if let Some(k) = &kind {
                let name = match &e.kind {
                    EntityKind::Dimension(d) => dim_kind_name(d.kind),
                    k => k.gender(),
                };
                if name != k && !(k == "DIMENSION" && name.starts_with("DIMENSION")) {
                    continue;
                }
            }
            if let Some(bx) = &bbox {
                let Some((lo, hi)) = entity_box(doc, e) else { continue };
                if hi.x < bx[0] || lo.x > bx[2] || hi.y < bx[1] || lo.y > bx[3] {
                    continue;
                }
            }
            count += 1;
            if list.len() < limit {
                list.push(entity_json(doc, e));
            }
        }
    }
    r["entities"] = Value::Array(list);
    r["count"] = json!(count);
    r
}

fn find(doc: &Doc, v: &Value) -> Option<Entity> {
    let h = handle_of(v)?;
    doc.drawing.blocks.get(&doc.sheet_block())?.entities.get(&h).cloned()
}

// ============================================================ sobre qué actúan las herramientas de edición

/// Las entidades con que trabajar (`Cmd.Targets`): las de los ids, o todas con all, o la selección. Las de capas
/// bloqueadas se omiten (y se listan en "locked") salvo que sólo se lean. Vacío y el error en `r` si no hay ninguna.
fn targets(doc: &Doc, input: &Value, r: &mut Value, read_only: bool) -> Vec<Entity> {
    let block = doc.sheet_block();
    let Some(b) = doc.drawing.blocks.get(&block) else { return vec![] };
    let mut out: Vec<Entity> = vec![];
    if let Some(ids) = input["ids"].as_array() {
        let mut missing = vec![];
        for v in ids {
            match handle_of(v).and_then(|h| b.entities.get(&h)) {
                Some(e) => out.push(e.clone()),
                None => missing.push(v.as_str().map_or_else(|| v.to_string(), String::from)),
            }
        }
        r["notfound"] = json!(missing);
    } else if input["all"].as_bool() == Some(true) {
        out = b.entities.values().cloned().collect();
    } else {
        out = b.entities.values().filter(|e| doc.selection.contains(&e.handle)).cloned().collect();
    }
    let mut locked = vec![];
    if !read_only {
        out.retain(|e| {
            let l = doc.drawing.layers.get(&e.layer).is_some_and(|l| l.locked);
            if l {
                locked.push(id(e.handle));
            }
            !l
        });
        if !locked.is_empty() {
            r["locked"] = json!(locked);
        }
    }
    if out.is_empty() {
        fail(r, if locked.is_empty() { "No entities to work on" } else { "All the entities are on locked layers" });
    }
    out
}

/// Cuántas entidades tocaría una herramienta
fn target_count(doc: &Doc, input: &Value) -> usize {
    if let Some(ids) = input["ids"].as_array() {
        ids.len()
    } else if input["all"].as_bool() == Some(true) {
        doc.drawing.blocks.get(&doc.sheet_block()).map_or(0, |b| b.entities.len())
    } else {
        doc.selection.len()
    }
}

/// Qué preguntar al usuario antes de ejecutar un paso, si algo (`ConfirmationQuestion`)
pub fn question(doc: &Doc, tool: &str, input: &Value) -> Option<String> {
    let n = target_count(doc, input);
    match tool {
        "delete_entities" if input["ids"].is_array() => Some(subst("The assistant wants to delete &1 entities. Allow it?", &[&n])),
        "move_entities" | "copy_entities" | "rotate_entities" | "scale_entities" | "mirror_entities" | "set_properties" if n > CONFIRM_ABOVE => {
            Some(subst("The assistant wants to change &1 entities. Allow it?", &[&n]))
        }
        _ => None,
    }
}

// ============================================================ ejecutar una herramienta

/// Ejecuta un paso (`AssistantBridge.RunTool`). `allowed`: la respuesta del usuario a `question`, si se hizo una.
pub fn run(doc: &mut Doc, tool: &str, input: &Value, allowed: bool) -> Outcome {
    let empty = json!({});
    let input = match input {
        Value::Null => &empty,
        Value::Object(_) => input,
        _ => return Outcome::of(error(format!("The input of {tool} must be an object"))),
    };
    if !schemas().as_array().is_some_and(|a| a.iter().any(|t| t["name"] == tool)) {
        return Outcome::of(error(format!("Unknown tool {tool}")));
    }
    if tool == "delete_entities" && !input["ids"].as_array().is_some_and(|a| !a.is_empty()) {
        return Outcome::of(error("delete_entities needs ids"));
    }
    if let Some(q) = question(doc, tool, input) {
        if !allowed {
            return Outcome::of(error(format!("The user declined: {q} Nothing was changed. Ask the user how to continue.")));
        }
    }
    let r = match tool {
        "drawing_info" => info(doc),
        "list_layers" => layers(doc),
        "list_entities" => list_entities(doc, input),
        "get_entity" => match find(doc, &input["id"]) {
            Some(e) => {
                let mut r = ok();
                r["entity"] = entity_json(doc, &e);
                r
            }
            None => error(format!("No entity {}", input["id"].as_str().unwrap_or(""))),
        },
        "add_entities" => add_entities(doc, input),
        "delete_entities" => {
            let mut r = ok();
            let t = targets(doc, &json!({"ids": input["ids"]}), &mut r, false);
            if !t.is_empty() {
                for e in &t {
                    push(&mut r, "deleted", e.handle);
                }
                let hs: Vec<Handle> = t.iter().map(|e| e.handle).collect();
                doc.edit("Delete entities", vec![], hs, vec![]);
            }
            r
        }
        "move_entities" | "copy_entities" | "rotate_entities" | "scale_entities" | "mirror_entities" => transform(doc, tool, input),
        "set_properties" => set_properties(doc, input),
        "add_leader" | "add_multileader" | "add_multiline" => add_path(doc, tool, input),
        "drawing_settings" => drawing_settings(doc, input),
        "dimension_style" => dimension_style(doc, input),
        "set_layer" => set_layer(doc, input),
        "import_svg" => import_svg(doc, input),
        "add_table" => add_table(doc, input),
        "add_image" => add_image(doc, input),
        "plot_pens" => plot_pens(doc, input),
        "check_dimensions" => check_dimensions(doc, input),
        "view_drawing" => return view_drawing(doc, input),
        _ => error(format!("Unknown tool {tool}")),
    };
    Outcome::of(r)
}

fn number(input: &Value, key: &str, default: f64, r: &mut Value) -> Option<f64> {
    match &input[key] {
        Value::Null => Some(default),
        Value::Number(n) => n.as_f64(),
        _ => {
            fail(r, format!("{key} must be a number"));
            None
        }
    }
}

fn point_arg(input: &Value, key: &str, r: &mut Value) -> Option<DVec2> {
    match &input[key] {
        Value::Null => Some(DVec2::ZERO),
        v => match floats(v) {
            Some(f) if f.len() >= 2 => Some(DVec2::new(f[0], f[1])),
            _ => {
                fail(r, format!("{key} must be [x, y]"));
                None
            }
        },
    }
}

/// move, copy, rotate, scale, mirror: sobre los objetivos, como los hacen los comandos del usuario (cotas con sus
/// bloques, textos reflejados que siguen legibles)
fn transform(doc: &mut Doc, tool: &str, input: &Value) -> Value {
    let mut r = ok();
    let t = targets(doc, input, &mut r, false);
    if t.is_empty() {
        return r;
    }
    let (sim, copy, name) = match tool {
        "move_entities" | "copy_entities" => {
            let (Some(dx), Some(dy)) = (number(input, "dx", 0.0, &mut r), number(input, "dy", 0.0, &mut r)) else { return r };
            (Similarity::translation(DVec2::new(dx, dy)), tool == "copy_entities", if tool == "copy_entities" { "Copy entities" } else { "Move entities" })
        }
        "rotate_entities" => {
            if input["angle"].is_null() {
                fail(&mut r, "ROTATE needs angle");
                return r;
            }
            let (Some(a), Some(base)) = (number(input, "angle", 0.0, &mut r), point_arg(input, "base", &mut r)) else { return r };
            (Similarity::rotation(base, a.to_radians()), false, "Rotate")
        }
        "scale_entities" => {
            let (Some(f), Some(base)) = (number(input, "factor", 0.0, &mut r), point_arg(input, "base", &mut r)) else { return r };
            if f <= 0.0 {
                fail(&mut r, "SCALE needs factor > 0");
                return r;
            }
            (Similarity::scaling(base, f), false, "Scale")
        }
        _ => {
            let (Some(a), Some(base)) = (number(input, "angle", 90.0, &mut r), point_arg(input, "base", &mut r)) else { return r };
            (Similarity::mirror(base, a.to_radians()), input["keep"].as_bool() == Some(true), "Mirror")
        }
    };
    // las herramientas trabajan sobre la selección: la de ellas por un momento, la del usuario de vuelta después
    let user = std::mem::replace(&mut doc.selection, t.iter().map(|e| e.handle).collect());
    doc.transform_selection(name, &sim, copy);
    if copy {
        for h in &doc.selection {
            push(&mut r, "created", *h);
        }
    } else {
        for e in &t {
            push(&mut r, "modified", e.handle);
        }
    }
    let block = doc.sheet_block();
    doc.selection = user.into_iter().filter(|h| doc.drawing.blocks.get(&block).is_some_and(|b| b.entities.contains_key(h))).collect();
    r
}

fn layer_named(doc: &Doc, name: &str) -> Option<String> {
    if doc.drawing.layers.contains_key(name) {
        return Some(name.to_string());
    }
    doc.drawing.layers.iter().find(|(k, l)| k.eq_ignore_ascii_case(name) || l.name.eq_ignore_ascii_case(name)).map(|(k, _)| k.clone())
}

fn line_type_named(doc: &Doc, name: &str) -> Option<String> {
    let up = name.to_uppercase();
    if up == "BYLAYER" || up == "BYBLOCK" {
        return Some(up);
    }
    doc.drawing.line_types.iter().find(|(k, l)| k.eq_ignore_ascii_case(name) || l.name.eq_ignore_ascii_case(name)).map(|(k, _)| k.clone())
}

/// Capa, color, tipo de línea y ancho de la entrada sobre una entidad nueva (`ApplyStyle`); el error si una capa o tipo
/// de línea no existe
fn apply_style(doc: &Doc, e: &mut Entity, input: &Value) -> Result<(), String> {
    if let Some(l) = input["layer"].as_str() {
        e.layer = layer_named(doc, l).ok_or(format!("Unknown layer {l}"))?;
    }
    if let Some(c) = input["color"].as_i64() {
        e.color = c.clamp(0, 256) as i32;
    }
    if let Some(t) = input["linetype"].as_str() {
        e.line_type = line_type_named(doc, t).ok_or(format!("Unknown line type {t}"))?;
    }
    if let Some(w) = input["linewidth"].as_i64() {
        e.line_width = lineweights::snap(w as i32);
    }
    Ok(())
}

// ============================================================ add_entities

/// Una especificación en coordenadas locales llevada a las del dibujo (`ApplyFrame`)
fn apply_frame(c: &mut Value, frame: &Value) {
    let angle = frame["angle"].as_f64().unwrap_or(0.0);
    let origin = floats(&frame["origin"]).filter(|o| o.len() >= 2).map_or(DVec2::ZERO, |o| DVec2::new(o[0], o[1]));
    let (s, co) = angle.to_radians().sin_cos();
    let map = |f: Vec<f64>| -> Vec<f64> { f.chunks(2).filter(|p| p.len() == 2).flat_map(|p| [origin.x + p[0] * co - p[1] * s, origin.y + p[0] * s + p[1] * co]).collect() };
    let entity = c["entity"].as_str().unwrap_or("").to_string();
    // las esquinas de una cara 3D son x, y, z
    if entity == "3DFACE" {
        if let Some(f) = floats(&c["p"]) {
            let out: Vec<f64> = f.chunks(3).filter(|p| p.len() == 3).flat_map(|p| [origin.x + p[0] * co - p[1] * s, origin.y + p[0] * s + p[1] * co, p[2]]).collect();
            c["p"] = json!(out);
        }
    } else if let Some(f) = floats(&c["p"]) {
        c["p"] = json!(map(f));
    }
    if let Some(f) = floats(&c["at"]) {
        c["at"] = json!(map(f));
    }
    if angle == 0.0 {
        return;
    }
    if entity == "ARC" {
        if let Some(mut f) = floats(&c["fparam"]).filter(|f| f.len() >= 3) {
            f[1] += angle;
            f[2] += angle;
            c["fparam"] = json!(f);
        }
    }
    if let Some(d) = c["direction"].as_f64() {
        c["direction"] = json!(d + angle);
    }
    if let Some(d) = c["rotation"].as_f64() {
        c["rotation"] = json!(d + angle);
    } else if entity == "MTEXT" {
        c["rotation"] = json!(angle);
    }
    // horizontal y vertical son los ejes locales: en el dibujo, una medida girada
    if entity == "DIMENSION_LINEAR" {
        match c["orientation"].as_str().map(str::to_lowercase).as_deref() {
            Some("horizontal") => c["rotation"] = json!(angle),
            Some("vertical") => c["rotation"] = json!(angle + 90.0),
            _ => {}
        }
    }
}

/// El ángulo automático de una cota lineal: horizontal o vertical según dónde está su línea (`AutoRotation`), en grados
fn auto_rotation(p: &[f64], at: DVec2) -> f64 {
    let (x1, x2, y1, y2) = (p[0].min(p[2]), p[0].max(p[2]), p[1].min(p[3]), p[1].max(p[3]));
    if (at.x < x1 || at.x > x2) && (at.y >= y1 && at.y <= y2) {
        return 90.0;
    }
    if (at.y < y1 || at.y > y2) && (at.x >= x1 && at.x <= x2) {
        return 0.0;
    }
    if (p[0] - p[2]).abs() >= (p[1] - p[3]).abs() { 0.0 } else { 90.0 }
}

/// El tipo de entidad que describe una especificación, o por qué no se puede hacer (`NormalizeEntities`,
/// `NormalizeText`, `NormalizeDimension`)
fn entity_kind(doc: &Doc, c: &Value) -> Result<EntityKind, String> {
    let gender = c["entity"].as_str().unwrap_or("").to_uppercase();
    let p = floats(&c["p"]).ok_or(format!("{gender}: p must be an array of numbers"))?;
    let need = |n: usize, what: &str| if p.len() < n { Err(format!("{gender}: p needs {what}")) } else { Ok(()) };
    let pt = |i: usize| DVec2::new(p[2 * i], p[2 * i + 1]);
    let fparam = floats(&c["fparam"]).unwrap_or_default();
    Ok(match gender.as_str() {
        "LINE" => {
            need(4, "the two points [x1, y1, x2, y2]")?;
            EntityKind::Line(Line { start: pt(0).extend(0.0), end: pt(1).extend(0.0) })
        }
        "POINT" => {
            need(2, "the point [x, y]")?;
            EntityKind::Point(Point { at: pt(0).extend(0.0), thickness: 1.0 })
        }
        "CIRCLE" | "ARC" => {
            need(2, "the center [x, y]")?;
            let r = fparam.first().copied().unwrap_or(0.0);
            if r <= 0.0 {
                return Err(format!("{gender}: fparam needs the radius (> 0)"));
            }
            if gender == "CIRCLE" {
                EntityKind::Circle(Circle { center: pt(0).extend(0.0), radius: r })
            } else {
                if fparam.len() < 3 {
                    return Err("ARC: fparam needs [radius, start angle, end angle]".into());
                }
                EntityKind::Arc(Arc { center: pt(0).extend(0.0), radius: r, start_angle: fparam[1].to_radians(), end_angle: fparam[2].to_radians() })
            }
        }
        "LWPOLYLINE" => {
            need(4, "at least two points")?;
            let closed = c["closed"].as_bool() == Some(true);
            let mut pts: Vec<DVec2> = (0..p.len() / 2).map(pt).collect();
            // cerrada: un primer punto repetido al final no es un vértice
            if closed && pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length() <= 1e-12 {
                pts.pop();
            }
            let bulges = floats(&c["bulges"]).unwrap_or_default();
            let vertices = pts.iter().enumerate().map(|(i, &at)| LwVertex { at, bulge: bulges.get(i).copied().unwrap_or(0.0), ..Default::default() }).collect();
            EntityKind::LwPolyline(LwPolyline { vertices, closed, elevation: 0.0, constant_width: 0.0 })
        }
        "3DFACE" => {
            if p.len() < 9 {
                return Err("3DFACE: p needs x,y,z of 3 or 4 corners".into());
            }
            let q = |i: usize| DVec3::new(p[3 * i], p[3 * i + 1], p[3 * i + 2]);
            let fourth = if p.len() >= 12 { q(3) } else { q(2) };
            EntityKind::Face3d(Face3d { corners: [q(0), q(1), q(2), fourth], invisible_edges: 0 })
        }
        "MTEXT" => {
            need(2, "the point [x, y]")?;
            let text = c["text"].as_str().filter(|t| !t.is_empty()).ok_or("MTEXT needs text")?;
            let st = &doc.drawing.settings;
            let height = c["height"].as_f64().filter(|h| *h > 0.0).unwrap_or(if st.text_height > 0.0 { st.text_height } else { 2.5 });
            let style = if st.current_text_style.is_empty() { "standard".to_string() } else { st.current_text_style.to_lowercase() };
            let mut content = RichText { height, rotation: c["rotation"].as_f64().unwrap_or(0.0).to_radians(), style, ..RichText::new() };
            // 7, 8 y 9: abajo a la izquierda, al centro y a la derecha
            content.set_attachment(match c["align"].as_str().map(str::to_lowercase).as_deref() {
                Some("center") => 8,
                Some("right") => 9,
                _ => 7,
            });
            content.load(&text.replace("\r\n", "\n").replace('\n', "\\P"), false);
            EntityKind::MText(MText { at: pt(0).extend(0.0), content })
        }
        g if g.starts_with("DIMENSION_") => {
            let kind = match g {
                "DIMENSION_LINEAR" => DimensionKind::Linear,
                "DIMENSION_ALIGNED" => DimensionKind::Aligned,
                "DIMENSION_RADIUS" => DimensionKind::Radius,
                "DIMENSION_DIAMETER" => DimensionKind::Diameter,
                "DIMENSION_ANG3PT" => DimensionKind::Angular3Point,
                _ => return Err(format!("Unknown dimension type {g}")),
            };
            let mut d = dimension::new_dimension(kind, &builders::dim_style(doc));
            let at = floats(&c["at"]).filter(|a| a.len() >= 2).map(|a| DVec2::new(a[0], a[1]));
            let set = |d: &mut s2d_core::entity::Dimension, k: usize, q: DVec2| d.points[k] = q.extend(0.0);
            match kind {
                DimensionKind::Linear | DimensionKind::Aligned => {
                    need(4, "the two measured points [x1, y1, x2, y2]")?;
                    let at = at.ok_or(format!("{g}: at needs a point [x, y] of the dimension line"))?;
                    if (pt(0) - pt(1)).length() <= 1e-12 {
                        return Err(format!("{g}: the two points are the same"));
                    }
                    set(&mut d, 3, pt(0));
                    set(&mut d, 4, pt(1));
                    set(&mut d, 0, at);
                    if kind == DimensionKind::Linear {
                        let deg = match (c["rotation"].as_f64(), c["orientation"].as_str().map(str::to_lowercase).as_deref()) {
                            (Some(r), _) => r,
                            (None, Some("horizontal")) => 0.0,
                            (None, Some("vertical")) => 90.0,
                            _ => auto_rotation(&p, at),
                        };
                        d.rotation = deg.to_radians();
                    }
                }
                DimensionKind::Radius | DimensionKind::Diameter => {
                    need(2, "the center [x, y]")?;
                    let r = c["radius"].as_f64().unwrap_or(0.0);
                    if r <= 0.0 {
                        return Err(format!("{g}: radius must be greater than 0"));
                    }
                    let u = DVec2::from_angle(c["direction"].as_f64().unwrap_or(45.0).to_radians());
                    set(&mut d, 5, pt(0) + r * u);
                    set(&mut d, 0, if kind == DimensionKind::Radius { pt(0) } else { pt(0) - r * u });
                }
                _ => {
                    need(6, "the vertex and a point on each side [xv, yv, x1, y1, x2, y2]")?;
                    let at = at.ok_or(format!("{g}: at needs a point [x, y] of the dimension arc"))?;
                    set(&mut d, 5, pt(0));
                    set(&mut d, 3, pt(1));
                    set(&mut d, 4, pt(2));
                    set(&mut d, 0, at);
                }
            }
            if let Some(t) = c["text"].as_str() {
                d.text_override = t.to_string();
            }
            EntityKind::Dimension(d)
        }
        "" => return Err("Each entity needs its type in entity".into()),
        _ => return Err(format!("Unknown entity type {gender}")),
    })
}

/// add_entities (`NormalizeEntities` y luego `Cmd.DoAdd`): todo se revisa primero, luego se agrega como un comando
fn add_entities(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let Some(list) = input["entities"].as_array().filter(|l| !l.is_empty()) else {
        fail(&mut r, "entities must be an array of entity objects");
        return r;
    };
    let mut made = vec![];
    for (i, c) in list.iter().enumerate() {
        if !c.is_object() {
            fail(&mut r, "entities must be an array of entity objects");
            return r;
        }
        let mut c = c.clone();
        if let Some(g) = c["entity"].as_str() {
            c["entity"] = json!(g.to_uppercase());
        }
        if input["frame"].is_object() {
            apply_frame(&mut c, &input["frame"]);
        }
        let kind = match entity_kind(doc, &c) {
            Ok(k) => k,
            Err(e) => {
                fail(&mut r, format!("entities[{i}]: {e}"));
                return r;
            }
        };
        let mut e = doc.new_entity(Handle(0), kind);
        if let Err(e) = apply_style(doc, &mut e, &c) {
            fail(&mut r, format!("entities[{i}]: {e}"));
            return r;
        }
        made.push(e);
    }
    let mut blocks = vec![];
    for e in &mut made {
        e.handle = doc.drawing.new_handle();
        if matches!(e.kind, EntityKind::Dimension(_)) {
            if let Some(b) = dimension::new_block(&mut doc.drawing, e) {
                // en el dibujo ya, para que el bloque de la próxima cota tome otro nombre (el comando
                // lo pone otra vez, deshacer lo quita)
                doc.drawing.blocks.insert(b.name.clone(), b.clone());
                blocks.push(b);
            }
        }
        push(&mut r, "created", e.handle);
    }
    doc.edit_with_blocks("Add entities", vec![], vec![], made, blocks);
    r
}

/// add_leader, add_multileader, add_multiline (`Cmd.DoLeader`, `DoMLeader`, `DoMLine`)
fn add_path(doc: &mut Doc, tool: &str, input: &Value) -> Value {
    let mut r = ok();
    let p = floats(&input["p"]).unwrap_or_default();
    if p.len() < 4 {
        fail(&mut r, "p must have at least 2 points as x,y pairs");
        return r;
    }
    let pts: Vec<DVec2> = p.chunks(2).filter(|c| c.len() == 2).map(|c| DVec2::new(c[0], c[1])).collect();
    let curved = input["curved"].as_bool() == Some(true);
    let text = input["text"].as_str().unwrap_or("").trim().to_string();
    let mut added = match tool {
        "add_leader" => builders::leader_entities(doc, &pts, curved, &text),
        "add_multileader" => match builders::multileader(doc, &pts, curved, &text) {
            Some(m) => {
                let h = doc.drawing.new_handle();
                vec![doc.new_entity(h, EntityKind::MultiLeader(m))]
            }
            None => vec![],
        },
        _ => {
            let closed = input["closed"].as_bool() == Some(true);
            if closed && pts.len() < 3 {
                fail(&mut r, "A closed multiline needs at least 3 points");
                return r;
            }
            let mut b = builders::Build::new(crate::tools::Tool::MLine, Some(doc));
            if !input["scale"].is_null() {
                match input["scale"].as_f64() {
                    Some(s) if s > 0.0 => b.scale = s,
                    _ => {
                        fail(&mut r, "scale must be > 0");
                        return r;
                    }
                }
            }
            if let Some(j) = input["justification"].as_str() {
                b.justification = match j.to_lowercase().as_str() {
                    "top" | "0" => 0,
                    "zero" | "center" | "1" => 1,
                    "bottom" | "2" => 2,
                    _ => {
                        fail(&mut r, "justification must be top, zero or bottom");
                        return r;
                    }
                };
            }
            match builders::mline(doc, &pts, &b, closed) {
                Some(m) => {
                    let h = doc.drawing.new_handle();
                    vec![doc.new_entity(h, EntityKind::MLine(m))]
                }
                None => vec![],
            }
        }
    };
    if added.is_empty() {
        fail(&mut r, "p must have at least 2 points as x,y pairs");
        return r;
    }
    for e in &mut added {
        if let Err(err) = apply_style(doc, e, input) {
            fail(&mut r, err);
            return r;
        }
        push(&mut r, "created", e.handle);
    }
    let name = match tool {
        "add_leader" => "Add leader",
        "add_multileader" => "Add multileader",
        _ => "Add multiline",
    };
    doc.edit(name, vec![], vec![], added);
    r
}

// ============================================================ set_properties y las tablas del dibujo

/// set_properties (`Cmd.DoSet`)
fn set_properties(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let t = targets(doc, input, &mut r, false);
    if t.is_empty() {
        return r;
    }
    let keys = ["layer", "color", "linetype", "linewidth", "text", "height", "rotation", "radius", "start", "end", "scalex", "scaley"];
    if !keys.iter().any(|k| !input[*k].is_null()) {
        fail(&mut r, "SET needs a property: layer, color, linetype, linewidth, text, height, rotation, radius, start, end, scalex or scaley");
        return r;
    }
    if !input["text"].is_null() && !input["text"].is_string() {
        fail(&mut r, "text must be a string");
        return r;
    }
    let mut v = |k: &str, d: f64| number(input, k, d, &mut r);
    let (Some(height), Some(rotation), Some(radius), Some(start), Some(end), Some(sx), Some(sy)) =
        (v("height", 1.0), v("rotation", 0.0), v("radius", 1.0), v("start", 0.0), v("end", 0.0), v("scalex", 1.0), v("scaley", 1.0))
    else {
        return r;
    };
    if height <= 0.0 || radius <= 0.0 {
        fail(&mut r, "height and radius must be greater than 0");
        return r;
    }
    if sx == 0.0 || sy == 0.0 {
        fail(&mut r, "scalex and scaley can't be 0");
        return r;
    }
    let has = |k: &str| !input[k].is_null();
    let mut changed = vec![];
    for mut e in t {
        if let Err(err) = apply_style(doc, &mut e, input) {
            fail(&mut r, err);
            return r;
        }
        match &mut e.kind {
            EntityKind::MText(m) => {
                if let Some(text) = input["text"].as_str() {
                    m.content.load(&text.replace('\n', "\\P"), false);
                }
                if has("height") {
                    m.content.height = height;
                }
                if has("rotation") {
                    m.content.rotation = rotation.to_radians();
                }
            }
            EntityKind::Circle(c) if has("radius") => c.radius = radius,
            EntityKind::Arc(a) => {
                if has("radius") {
                    a.radius = radius;
                }
                if has("start") {
                    a.start_angle = start.to_radians();
                }
                if has("end") {
                    a.end_angle = end.to_radians();
                }
            }
            EntityKind::Insert(i) => {
                let base = i.at.truncate();
                let turn = if has("rotation") { rotation.to_radians() - i.rotation } else { 0.0 };
                if has("scalex") || has("scaley") {
                    // en los ejes del bloque: cambia la escala, el lugar queda
                    let (kx, ky) = (if has("scalex") { sx / i.scale.x } else { 1.0 }, if has("scaley") { sy / i.scale.y } else { 1.0 });
                    i.scale.x *= kx;
                    i.scale.y *= ky;
                    let (rot, back) = (DVec2::from_angle(i.rotation), DVec2::from_angle(-i.rotation));
                    let place = |q: DVec3| -> DVec3 {
                        let local = back.rotate(q.truncate() - base) * DVec2::new(kx, ky);
                        (base + rot.rotate(local)).extend(q.z)
                    };
                    for a in &mut i.attribs {
                        if let EntityKind::Attrib(t) = &mut a.kind {
                            t.at = place(t.at);
                            t.align_at = t.align_at.map(place);
                            t.height *= ky.abs();
                        }
                    }
                }
                if turn != 0.0 {
                    s2d_core::transform::transform(&mut e, &Similarity::rotation(base, turn));
                }
            }
            _ => {}
        }
        push(&mut r, "modified", e.handle);
        changed.push(e);
    }
    // una cota cuya capa cambió: sus partes la siguen cuando se construye de nuevo
    doc.edit("Change properties", changed, vec![], vec![]);
    r
}

/// drawing_settings (`Cmd.DoSettings`): no se deshace
fn drawing_settings(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    const NAMES: [&str; 12] = ["Units", "Metric", "TextHeight", "LinetypeScale", "ShowLineWidths", "FilletRadius", "ChamferDistance1", "ChamferDistance2", "MLineStyle", "MLineScale", "MLineJustification", "CurrentLineWidth"];
    let args = input.as_object().cloned().unwrap_or_default();
    for k in args.keys() {
        if !NAMES.iter().any(|n| n.eq_ignore_ascii_case(k)) {
            fail(&mut r, format!("Unknown setting {k}"));
            return r;
        }
    }
    let mut redraw = false;
    for (k, v) in &args {
        let name = NAMES.iter().find(|n| n.eq_ignore_ascii_case(k)).copied().unwrap_or("");
        let s = &mut doc.drawing.settings;
        let f = v.as_f64();
        let bad = match name {
            "Units" => v.as_i64().map(|x| s.units = x as i32).is_none(),
            "Metric" => v.as_bool().map(|x| s.metric = x).is_none(),
            "TextHeight" => f.filter(|x| *x > 0.0).map(|x| s.text_height = x).is_none(),
            "LinetypeScale" => f.filter(|x| *x > 0.0).map(|x| s.line_type_scale = x).is_none(),
            "ShowLineWidths" => v.as_bool().map(|x| s.show_line_widths = x).is_none(),
            "FilletRadius" => f.filter(|x| *x >= 0.0).map(|x| s.fillet_radius = x).is_none(),
            "ChamferDistance1" => f.filter(|x| *x >= 0.0).map(|x| s.chamfer_distance1 = x).is_none(),
            "ChamferDistance2" => f.filter(|x| *x >= 0.0).map(|x| s.chamfer_distance2 = x).is_none(),
            "MLineStyle" => v.as_str().map(|x| s.mline_style = x.to_string()).is_none(),
            "MLineScale" => f.filter(|x| *x > 0.0).map(|x| s.mline_scale = x).is_none(),
            "MLineJustification" => v.as_i64().filter(|x| (0..=2).contains(x)).map(|x| s.mline_justification = x as i32).is_none(),
            _ => v.as_i64().map(|x| s.current_line_width = lineweights::snap(x as i32)).is_none(),
        };
        if bad {
            fail(&mut r, format!("Bad value for {name}: {v}"));
            return r;
        }
        redraw |= matches!(name, "LinetypeScale" | "ShowLineWidths");
        r["changed"] = json!(true);
    }
    if !args.is_empty() {
        doc.saved = false;
    }
    if redraw {
        doc.redraw_all();
    }
    r["settings"] = settings_json(doc);
    r
}

/// dimension_style (`Cmd.DoDimStyle`): el estilo cambia (no se deshace), sus cotas se construyen de nuevo
fn dimension_style(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let name = input["name"].as_str().map_or_else(|| builders::dim_style(doc), String::from);
    let Some(key) = find_dimstyle(doc, &name) else {
        fail(&mut r, format!("Unknown dimension style {name}"));
        return r;
    };
    let args = input.as_object().cloned().unwrap_or_default();
    let known = |k: &str| s2d_core::tables::DimStyle::VARS.iter().any(|(n, _)| n.eq_ignore_ascii_case(k));
    for (k, v) in &args {
        if k == "name" {
            continue;
        }
        if !known(k) {
            fail(&mut r, format!("Unknown dimension variable {k}"));
            return r;
        }
        if matches!(k.to_lowercase().as_str(), "dimscale" | "dimtxt") && v.as_f64().is_none_or(|x| x <= 0.0) {
            fail(&mut r, format!("{} must be greater than 0", k.to_uppercase()));
            return r;
        }
    }
    let mut changes = vec![];
    if let Some(st) = doc.drawing.dim_styles.get_mut(&key) {
        for (k, v) in &args {
            if k == "name" {
                continue;
            }
            let text = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            if st.set_text(k, &text) {
                changes.push(format!("{} = {text}", k.to_uppercase()));
            }
        }
    }
    if !changes.is_empty() {
        let style = doc.drawing.dim_styles[&key].name.clone();
        let dims = doc.dimensions(Some(&style));
        doc.rebuild_dimensions("Dimension style", dims);
        doc.saved = false;
        r["changed"] = json!(true);
        r["message"] = json!(format!("{style}: {}", changes.join(", ")));
    }
    r["dimstyle"] = dimstyle_json(doc, &key);
    r
}

/// Una tabla de líneas y textos como un insert de bloque (`add_table`).
fn add_table(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let Some(rows) = input["rows"].as_array().filter(|a| !a.is_empty()) else {
        fail(&mut r, "rows must be an array of rows, each an array of cell texts");
        return r;
    };
    let cell = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let cells: Vec<Vec<String>> = rows.iter().map(|row| row.as_array().map_or_else(|| vec![cell(row)], |a| a.iter().map(cell).collect())).collect();
    let Some(at) = point_arg(input, "at", &mut r) else { return r };
    let Some((insert, block)) = crate::clipboard::make_table(doc, &cells, at) else {
        fail(&mut r, "The table is empty");
        return r;
    };
    r["block"] = json!(block.name);
    push(&mut r, "created", insert.handle);
    r["changed"] = json!(true);
    doc.edit_with_blocks("Add table", vec![], vec![], vec![insert], vec![block]);
    r
}

/// Una imagen raster de un archivo (`add_image`), tan ancha como se pide, conservando sus proporciones.
fn add_image(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let Some(path) = input["file"].as_str().map(std::path::Path::new).filter(|p| p.is_file()) else {
        fail(&mut r, "file must be an existing image file");
        return r;
    };
    let Ok((w, h)) = image::image_dimensions(path) else {
        fail(&mut r, format!("Could not read the image {}", path.display()));
        return r;
    };
    let Some(at) = point_arg(input, "at", &mut r) else { return r };
    let Some(width) = number(input, "width", w as f64, &mut r) else { return r };
    let Some(rotation) = number(input, "rotation", 0.0, &mut r) else { return r };
    if width <= 0.0 {
        fail(&mut r, "width must be > 0");
        return r;
    }
    let step = width / w as f64;
    let (c, s) = (rotation.to_radians().cos(), rotation.to_radians().sin());
    let kind = EntityKind::Image(s2d_core::entity::Image {
        at: at.extend(0.0),
        u: glam::DVec3::new(c * step, s * step, 0.0),
        v: glam::DVec3::new(-s * step, c * step, 0.0),
        width_px: w as i32,
        height_px: h as i32,
        path: path.to_string_lossy().to_string(),
        flags: 1,
    });
    let mut e = doc.new_entity(Handle(0), kind);
    if let Err(m) = apply_style(doc, &mut e, input) {
        fail(&mut r, m);
        return r;
    }
    e.handle = doc.drawing.new_handle();
    push(&mut r, "created", e.handle);
    doc.edit("Add image", vec![], vec![], vec![e]);
    r
}

/// Las plumas de trazado, leídas o cambiadas (`plot_pens`).
fn plot_pens(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let mut changed = false;
    if input["clear"].as_bool() == Some(true) {
        doc.drawing.plot_pens = vec![];
        doc.drawing.plot_pens_file.clear();
        changed = true;
    }
    if let Some(f) = input["file"].as_str().filter(|f| !f.is_empty()) {
        match std::fs::read(f).map_err(|e| e.to_string()).and_then(|d| s2d_core::plot_pens::load_ctb(&d)) {
            Ok(p) => {
                doc.drawing.plot_pens = p;
                doc.drawing.plot_pens_file = f.to_string();
                changed = true;
            }
            Err(e) => {
                fail(&mut r, format!("Could not read {f}: {e}"));
                return r;
            }
        }
    }
    if let Some(m) = input["pens"].as_object() {
        let mut set = Vec::new();
        for (k, v) in m {
            let Some(i) = k.parse::<usize>().ok().filter(|i| (1..=255).contains(i)) else {
                fail(&mut r, format!("Pen colors go from 1 to 255, not {k}"));
                return r;
            };
            let Some(w) = v.as_f64().filter(|w| (0.0..=10.0).contains(w)) else {
                fail(&mut r, "Pen widths are in mm, between 0 and 10");
                return r;
            };
            set.push((i, w));
        }
        if doc.drawing.plot_pens.len() < 256 {
            doc.drawing.plot_pens.resize(256, 0.0);
        }
        for (i, w) in set {
            doc.drawing.plot_pens[i] = w;
        }
        changed = true;
    }
    if changed {
        doc.saved = false;
        doc.redraw_all();
        r["changed"] = json!(true);
    }
    let pens: Map<String, Value> = doc.drawing.plot_pens.iter().enumerate().skip(1).filter(|(_, w)| **w > 0.0).map(|(i, w)| (i.to_string(), json!(w))).collect();
    r["pens"] = Value::Object(pens);
    r["file"] = json!(doc.drawing.plot_pens_file);
    r
}

/// Un archivo SVG como bloque del dibujo (`import_svg`), insertado en `at` cuando se da.
fn import_svg(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let Some(path) = input["file"].as_str().map(std::path::Path::new).filter(|p| p.is_file()) else {
        fail(&mut r, "file must be an existing SVG file");
        return r;
    };
    let stem = input["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| path.file_stem().map_or("svg".into(), |s| s.to_string_lossy().to_string()), String::from);
    let name = s2d_core::library::free_name(&doc.drawing, &stem);
    let file = match s2d_dxf::svg::load(path) {
        Ok(f) => f,
        Err(e) => {
            fail(&mut r, format!("Could not import {}: {e}", path.display()));
            return r;
        }
    };
    if let Err(e) = s2d_core::library::add_block(&mut doc.drawing, &file, &name) {
        fail(&mut r, format!("Could not import {}: {e}", path.display()));
        return r;
    }
    doc.saved = false;
    r["block"] = json!(name);
    r["changed"] = json!(true);
    if input["at"].is_null() {
        return r;
    }
    let Some(at) = point_arg(input, "at", &mut r) else { return r };
    let Some(scale) = number(input, "scale", 1.0, &mut r).filter(|s| *s > 0.0) else {
        fail(&mut r, "scale must be a number above 0");
        return r;
    };
    let kind = EntityKind::Insert(s2d_core::entity::Insert {
        block: name,
        at: at.extend(0.0),
        scale: glam::DVec3::splat(scale),
        rotation: 0.0,
        attribs: vec![],
        columns: 1,
        rows: 1,
        column_spacing: 0.0,
        row_spacing: 0.0,
    });
    let mut e = doc.new_entity(Handle(0), kind);
    e.handle = doc.drawing.new_handle();
    push(&mut r, "created", e.handle);
    doc.edit("Import SVG", vec![], vec![], vec![e]);
    r
}

/// set_layer (`Cmd.DoLayer`): no se deshace
fn set_layer(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let Some(name) = input["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) else {
        fail(&mut r, "LAYER needs name");
        return r;
    };
    let lt = match input["linetype"].as_str() {
        Some(t) => match line_type_named(doc, t).filter(|t| t != "BYLAYER" && t != "BYBLOCK") {
            Some(t) => Some(t),
            None => {
                fail(&mut r, format!("Unknown line type {t}"));
                return r;
            }
        },
        None => None,
    };
    let key = match layer_named(doc, name) {
        Some(k) => k,
        None if input["create"].as_bool() == Some(true) => {
            let handle = doc.drawing.new_handle();
            let continuous = line_type_named(doc, "CONTINUOUS").unwrap_or("CONTINUOUS".into());
            let l = Layer { handle, name: name.to_string(), color: 7, line_type: continuous, line_width: lineweights::BY_DEFAULT, visible: true, frozen: false, locked: false, printable: true };
            doc.drawing.layers.insert(name.to_string(), l);
            r["created_layer"] = json!(name);
            name.to_string()
        }
        None => {
            fail(&mut r, format!("Unknown layer {name} (use create: true)"));
            return r;
        }
    };
    let current = input["current"].as_bool() == Some(true);
    if let Some(l) = doc.drawing.layers.get_mut(&key) {
        if let Some(c) = input["color"].as_i64() {
            l.color = c.clamp(1, 255) as i32;
        }
        if let Some(t) = lt {
            l.line_type = t;
        }
        if let Some(w) = input["linewidth"].as_i64() {
            l.line_width = lineweights::snap(w as i32);
        }
        // una capa no puede ser PorCapa ni PorBloque
        if l.line_width == lineweights::BY_LAYER || l.line_width == lineweights::BY_BLOCK {
            l.line_width = lineweights::BY_DEFAULT;
        }
        for (k, f) in [("visible", &mut l.visible), ("frozen", &mut l.frozen), ("locked", &mut l.locked), ("printable", &mut l.printable)] {
            if let Some(b) = input[k].as_bool() {
                *f = b;
            }
        }
        let l = l.clone();
        r["layer"] = json!({"name": l.name, "color": l.color, "linetype": l.line_type, "linewidth": l.line_width, "visible": l.visible, "frozen": l.frozen, "locked": l.locked, "printable": l.printable});
    }
    if current {
        doc.drawing.settings.current_layer = key.clone();
    }
    // lo que ya no se puede seleccionar sale de la selección (`DropUnselectable`)
    let sel: Vec<Handle> = doc.selection.iter().copied().filter(|h| doc.selectable(h)).collect();
    doc.selection = sel.into_iter().collect();
    doc.saved = false;
    doc.redraw_all();
    r["changed"] = json!(true);
    r
}

// ============================================================ check_dimensions (`AssistantTools.CheckDimensions`)

/// Centros tan cercanos son los del mismo círculo (`SameCenter`)
const SAME_CENTER: f64 = 1e-6;

type Seg = (DVec2, DVec2);

fn segments(s: &Shapes) -> Vec<Seg> {
    s.strokes.iter().flat_map(|st| st.points.windows(2).map(|w| (w[0], w[1]))).filter(|(a, b)| a.is_finite() && b.is_finite()).collect()
}

fn boxes_overlap(a: (DVec2, DVec2), b: (DVec2, DVec2)) -> bool {
    a.0.x <= b.1.x && a.1.x >= b.0.x && a.0.y <= b.1.y && a.1.y >= b.0.y
}

/// Dónde se cruzan dos segmentos, si lo hacen
fn cross(a: Seg, b: Seg) -> Option<DVec2> {
    let (r, s) = (a.1 - a.0, b.1 - b.0);
    let den = r.perp_dot(s);
    if den.abs() < 1e-15 {
        return None;
    }
    let q = b.0 - a.0;
    let (t, u) = (q.perp_dot(s) / den, q.perp_dot(r) / den);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a.0 + r * t)
}

/// Un punto donde un segmento entra en la caja, si alguno lo hace
fn in_box(segs: &[Seg], bx: (DVec2, DVec2)) -> Option<DVec2> {
    let inside = |p: DVec2| p.x >= bx.0.x && p.x <= bx.1.x && p.y >= bx.0.y && p.y <= bx.1.y;
    let (lo, hi) = bx;
    let edges = [(lo, DVec2::new(hi.x, lo.y)), (DVec2::new(hi.x, lo.y), hi), (hi, DVec2::new(lo.x, hi.y)), (DVec2::new(lo.x, hi.y), lo)];
    for s in segs {
        if inside(s.0) {
            return Some(s.0);
        }
        if inside(s.1) {
            return Some(s.1);
        }
        if let Some(p) = edges.iter().find_map(|e| cross(*s, *e)) {
            return Some(p);
        }
    }
    None
}

fn check_dimensions(doc: &mut Doc, input: &Value) -> Value {
    let mut r = ok();
    let block = doc.sheet_block();
    let dims: Vec<Entity> = if input["ids"].is_array() {
        let t = targets(doc, input, &mut r, true);
        if t.is_empty() {
            return r;
        }
        t.into_iter().filter(|e| matches!(e.kind, EntityKind::Dimension(_))).collect()
    } else {
        doc.drawing.blocks.get(&block).map_or(vec![], |b| b.entities.values().filter(|e| matches!(e.kind, EntityKind::Dimension(_))).cloned().collect())
    };
    let drw = &doc.drawing;
    let visible = |e: &Entity| e.visible && drw.layers.get(&e.layer).is_none_or(|l| l.visible && !l.frozen);
    // las partes de cada cota: sus líneas, las cajas de sus textos, su caja
    struct Dim {
        h: Handle,
        lines: Vec<Seg>,
        texts: Vec<(DVec2, DVec2)>,
        bx: (DVec2, DVec2),
        center: Option<DVec2>,
    }
    let mut ds = vec![];
    for e in &dims {
        let EntityKind::Dimension(d) = &e.kind else { continue };
        let (mut lines, mut texts) = (vec![], vec![]);
        if let Some(b) = drw.blocks.get(&d.block) {
            for part in b.entities.values() {
                let s = geometry::entity_shapes(drw, part);
                match part.kind {
                    EntityKind::Line(_) => lines.extend(segments(&s)),
                    EntityKind::MText(_) => texts.extend(shapes_box(&s)),
                    _ => {}
                }
            }
        }
        let Some(bx) = shapes_box(&geometry::entity_shapes(drw, e)) else { continue };
        let p = |k: usize| d.points[k].truncate();
        let center = match d.kind {
            DimensionKind::Radius => Some(p(0)),
            DimensionKind::Diameter => Some((p(0) + p(5)) / 2.0),
            _ => None,
        };
        ds.push(Dim { h: e.handle, lines, texts, bx, center });
    }
    // el resto de la hoja, una vez: su caja, sus segmentos, si es un texto
    let mut others = vec![];
    if let Some(b) = drw.blocks.get(&block) {
        let near = ds.iter().map(|d| d.bx).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        for e in b.entities.values() {
            if matches!(e.kind, EntityKind::Dimension(_)) || !visible(e) {
                continue;
            }
            let s = geometry::entity_shapes(drw, e);
            let Some(bx) = shapes_box(&s) else { continue };
            if near.is_none_or(|n| !boxes_overlap(n, bx)) {
                continue;
            }
            let text = matches!(e.kind, EntityKind::MText(_) | EntityKind::Attdef(_) | EntityKind::Attrib(_));
            let center = match &e.kind {
                EntityKind::Circle(c) => Some(c.center.truncate()),
                EntityKind::Arc(a) => Some(a.center.truncate()),
                _ => None,
            };
            others.push((e.clone(), bx, if text { vec![] } else { segments(&s) }, text, center));
        }
    }
    let mut problems: Vec<Value> = vec![];
    let mut total = 0;
    let add = |problems: &mut Vec<Value>, kind: &str, dim: Handle, with: &Entity, at: DVec2| {
        if problems.len() < MAX_PROBLEMS {
            let with_type = match &with.kind {
                EntityKind::Dimension(d) => dim_kind_name(d.kind),
                k => k.gender(),
            };
            problems.push(json!({"kind": kind, "dimension": id(dim), "with": id(with.handle), "with_type": with_type, "layer": with.layer, "at": xy(at)}));
        }
    };
    for d in &ds {
        for (e, bx, segs, text, center) in &others {
            if !boxes_overlap(d.bx, *bx) {
                continue;
            }
            // la línea de un radio o diámetro cruza su círculo y los concéntricos: así se dibujan
            let own = d.center.zip(*center).is_some_and(|(a, b)| (a - b).abs().max_element() < SAME_CENTER);
            let hit = d.texts.iter().find_map(|tb| {
                if *text {
                    boxes_overlap(*tb, *bx).then(|| ("dimension_text_over_text", tb.0))
                } else {
                    in_box(segs, *tb).map(|p| ("dimension_text_over_geometry", p))
                }
            });
            let hit = hit.or_else(|| {
                if own {
                    None
                } else if *text {
                    in_box(&d.lines, *bx).map(|p| ("dimension_line_over_text", p))
                } else {
                    d.lines.iter().find_map(|l| segs.iter().find_map(|s| cross(*l, *s))).map(|p| ("dimension_line_crosses_geometry", p))
                }
            });
            if let Some((kind, at)) = hit {
                total += 1;
                add(&mut problems, kind, d.h, e, at);
            }
        }
    }
    // los textos de las cotas unos sobre otros
    let texts: Vec<(Handle, (DVec2, DVec2))> = ds.iter().flat_map(|d| d.texts.iter().map(move |t| (d.h, *t))).collect();
    let by_handle: BTreeMap<Handle, &Entity> = dims.iter().map(|e| (e.handle, e)).collect();
    for i in 0..texts.len() {
        for j in i + 1..texts.len() {
            if texts[i].0 != texts[j].0 && boxes_overlap(texts[i].1, texts[j].1) {
                total += 1;
                add(&mut problems, "dimension_texts_overlap", texts[i].0, by_handle[&texts[j].0], texts[i].1 .0);
            }
        }
    }
    r["dimensions_checked"] = json!(ds.len());
    r["problem_count"] = json!(total);
    r["problems"] = Value::Array(problems);
    r["message"] = json!(format!("{} dimensions checked, {total} problems", ds.len()));
    r
}

// ============================================================ view_drawing (`AssistantTools.View`)

fn view_drawing(doc: &mut Doc, input: &Value) -> Outcome {
    let mut r = ok();
    let block = doc.sheet_block();
    let area = match floats(&input["area"]) {
        Some(a) if a.len() == 4 => Some((DVec2::new(a[0].min(a[2]), a[1].min(a[3])), DVec2::new(a[0].max(a[2]), a[1].max(a[3])))),
        Some(_) => {
            fail(&mut r, "area must be [x0, y0, x1, y1]");
            return Outcome::of(r);
        }
        None => doc.bounds(&block),
    };
    let Some((lo, hi)) = area else {
        fail(&mut r, "The drawing is empty");
        return Outcome::of(r);
    };
    let size = (hi - lo).max(DVec2::splat(1e-9));
    // un margen del 3%
    let (lo, hi) = (lo - size * 0.03, hi + size * 0.03);
    let png = render(doc, &block, lo, hi);
    let ppu = VIEW_PIXELS as f64 / (hi - lo).max_element();
    r["area"] = json!([r6(lo.x), r6(lo.y), r6(hi.x), r6(hi.y)]);
    r["pixels_per_unit"] = json!(r6(ppu));
    r["message"] = json!("The image comes with the next round");
    Outcome { result: r, image: png }
}

/// Lo que dibuja la hoja en esta zona, como la muestra la pantalla sobre negro, como un PNG no mayor que `VIEW_PIXELS`
pub fn render(doc: &mut Doc, block: &str, lo: DVec2, hi: DVec2) -> Option<Vec<u8>> {
    let size = (hi - lo).max(DVec2::splat(1e-12));
    let ppu = VIEW_PIXELS as f64 / size.max_element();
    let (w, h) = (((size.x * ppu).round() as u32).max(1), ((size.y * ppu).round() as u32).max(1));
    let mut img = image::RgbImage::new(w, h);
    let px = |p: DVec2| DVec2::new((p.x - lo.x) * ppu, (hi.y - p.y) * ppu);
    let chunks = doc.chunks(block);
    for c in chunks.chunks.iter().filter(|c| c.touches(lo, hi)) {
        for f in &c.shapes.fills {
            for t in &f.triangles {
                fill_triangle(&mut img, [px(t[0]), px(t[1]), px(t[2])], f.rgb);
            }
        }
        for s in &c.shapes.strokes {
            for seg in s.points.windows(2) {
                line(&mut img, px(seg[0]), px(seg[1]), s.rgb);
            }
        }
        for d in &c.shapes.dots {
            let q = px(d.at);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    put(&mut img, q.x as i64 + dx, q.y as i64 + dy, d.rgb);
                }
            }
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn put(img: &mut image::RgbImage, x: i64, y: i64, rgb: [u8; 3]) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, image::Rgb(rgb));
    }
}

/// Una línea de un píxel, recortada primero a la imagen (un rayo llega lejos)
fn line(img: &mut image::RgbImage, a: DVec2, b: DVec2, rgb: [u8; 3]) {
    let (w, h) = (img.width() as f64, img.height() as f64);
    // Liang-Barsky
    let d = b - a;
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-d.x, a.x + 1.0), (d.x, w - a.x), (-d.y, a.y + 1.0), (d.y, h - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    if t0 > t1 || !t0.is_finite() || !t1.is_finite() {
        return;
    }
    let (a, b) = (a + d * t0, a + d * t1);
    let n = (b - a).abs().max_element().ceil().max(1.0) as i64;
    for i in 0..=n {
        let p = a + (b - a) * (i as f64 / n as f64);
        put(img, p.x.floor() as i64, p.y.floor() as i64, rgb);
    }
}

fn fill_triangle(img: &mut image::RgbImage, t: [DVec2; 3], rgb: [u8; 3]) {
    let lo = t[0].min(t[1]).min(t[2]).max(DVec2::ZERO);
    let hi = t[0].max(t[1]).max(t[2]).min(DVec2::new(img.width() as f64 - 1.0, img.height() as f64 - 1.0));
    if !(lo.x <= hi.x && lo.y <= hi.y) {
        return;
    }
    let area = (t[1] - t[0]).perp_dot(t[2] - t[0]);
    if area.abs() < 1e-12 {
        return;
    }
    for y in lo.y.floor() as i64..=hi.y.ceil() as i64 {
        for x in lo.x.floor() as i64..=hi.x.ceil() as i64 {
            let p = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
            let e = |a: DVec2, b: DVec2| (b - a).perp_dot(p - a) * area.signum();
            if e(t[0], t[1]) >= 0.0 && e(t[1], t[2]) >= 0.0 && e(t[2], t[0]) >= 0.0 {
                put(img, x, y, rgb);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2d_core::Drawing;

    fn doc() -> Doc {
        Doc::new(Drawing::blank(), None)
    }

    fn entities(doc: &Doc) -> Vec<Entity> {
        doc.drawing.blocks[&doc.sheet_block()].entities.values().cloned().collect()
    }

    fn run_ok(doc: &mut Doc, tool: &str, input: Value) -> Value {
        let r = run(doc, tool, &input, true).result;
        assert_eq!(r["ok"], json!(true), "{tool}: {r}");
        r
    }

    /// El ejemplo de Gambas: un rectángulo y un círculo, como un comando; lo que el modelo lee de vuelta es lo que escribió
    #[test]
    fn add_entities_makes_them_and_reads_them_back() {
        let mut d = doc();
        let r = run_ok(&mut d, "add_entities", json!({"entities": [
            {"entity": "LWPOLYLINE", "p": [0, 0, 200, 0, 200, 100, 0, 100], "closed": true},
            {"entity": "circle", "p": [100, 50], "fparam": [30], "color": 1},
            {"entity": "ARC", "p": [0, 0], "fparam": [10, 0, 90]},
            {"entity": "MTEXT", "p": [5, 5], "text": "Hola\nmundo", "height": 3, "align": "center"}
        ]}));
        assert_eq!(r["created"].as_array().unwrap().len(), 4);
        assert!(d.can_undo());
        let e = entities(&d);
        let j = entity_json(&d, &e[0]);
        assert_eq!(j["p"], json!([0.0, 0.0, 200.0, 0.0, 200.0, 100.0, 0.0, 100.0]));
        assert_eq!(j["closed"], json!(true));
        assert_eq!(entity_json(&d, &e[1])["color"], json!(1));
        assert_eq!(entity_json(&d, &e[2])["fparam"], json!([10.0, 0.0, 90.0]));
        let t = entity_json(&d, &e[3]);
        assert_eq!((t["text"].as_str(), t["attachment"].as_i64()), (Some("Hola\nmundo"), Some(8)));
        // un paso de deshacer los quita todos
        d.undo();
        assert!(entities(&d).is_empty());
    }

    #[test]
    fn import_svg_makes_a_block_and_inserts_it() {
        let dir = std::env::temp_dir().join(format!("s2d-svg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plan.svg");
        std::fs::write(&file, r#"<svg viewBox="0 0 10 10"><rect x="0" y="0" width="10" height="5"/></svg>"#).unwrap();
        let mut d = doc();
        let r = run_ok(&mut d, "import_svg", json!({"file": file.to_str().unwrap(), "at": [100, 50], "scale": 2}));
        assert_eq!(r["block"], json!("plan"));
        assert!(d.drawing.blocks.contains_key("plan"));
        let e = entities(&d);
        assert!(matches!(&e[0].kind, EntityKind::Insert(i) if i.block == "plan" && i.scale.x == 2.0));
        // el nombre está libre la segunda vez
        let r = run_ok(&mut d, "import_svg", json!({"file": file.to_str().unwrap()}));
        assert_eq!(r["block"], json!("plan1"));
        assert!(!run(&mut d, "import_svg", &json!({"file": "/nonexistent.svg"}), true).result["ok"].as_bool().unwrap());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn table_image_and_pens() {
        let mut d = doc();
        let r = run_ok(&mut d, "add_table", json!({"rows": [["Item", "Qty"], ["Bolt", 12], ["Nut", null]], "at": [10, 100]}));
        assert!(r["block"].as_str().unwrap().starts_with("TABLE"));
        assert!(matches!(&entities(&d)[0].kind, EntityKind::Insert(i) if i.block == r["block"].as_str().unwrap()));
        assert!(!run(&mut d, "add_table", &json!({"rows": []}), true).result["ok"].as_bool().unwrap());
        d.undo();
        assert!(entities(&d).is_empty());
        // una imagen conserva sus proporciones
        let dir = std::env::temp_dir().join(format!("s2d-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.png");
        image::RgbaImage::from_pixel(40, 20, image::Rgba([1, 2, 3, 255])).save(&f).unwrap();
        run_ok(&mut d, "add_image", json!({"file": f.to_str().unwrap(), "at": [5, 5], "width": 80, "rotation": 90}));
        let EntityKind::Image(im) = &entities(&d)[0].kind else { panic!() };
        assert_eq!((im.width_px, im.height_px), (40, 20));
        assert!((im.u.length() - 2.0).abs() < 1e-9 && im.u.x.abs() < 1e-9 && (im.u.y - 2.0).abs() < 1e-9);
        std::fs::remove_dir_all(dir).ok();
        // las plumas
        let r = run_ok(&mut d, "plot_pens", json!({"pens": {"1": 0.25, "7": 0.5}}));
        assert_eq!(r["pens"], json!({"1": 0.25, "7": 0.5}));
        assert_eq!(run_ok(&mut d, "plot_pens", json!({"pens": {"7": 0}}))["pens"], json!({"1": 0.25}));
        assert!(!run(&mut d, "plot_pens", &json!({"pens": {"300": 1}}), true).result["ok"].as_bool().unwrap());
        assert_eq!(run_ok(&mut d, "plot_pens", json!({"clear": true}))["pens"], json!({}));
    }

    #[test]
    fn a_wrong_entity_adds_nothing() {
        let mut d = doc();
        let r = run(&mut d, "add_entities", &json!({"entities": [{"entity": "LINE", "p": [0, 0, 1, 1]}, {"entity": "CIRCLE", "p": [0, 0]}]}), true).result;
        assert_eq!(r["ok"], json!(false));
        assert!(r["error"].as_str().unwrap().contains("entities[1]"), "{r}");
        assert!(entities(&d).is_empty());
        let r = run(&mut d, "add_entities", &json!({"entities": [{"entity": "LINE", "p": [0, 0, 1, 1], "layer": "NOPE"}]}), true).result;
        assert!(r["error"].as_str().unwrap().contains("Unknown layer NOPE"));
        let r = run(&mut d, "add_table", &json!({}), true).result;
        assert!(r["error"].as_str().unwrap().contains("rows must be"));
    }

    /// El marco: coordenadas locales giradas y movidas, arcos y textos con ellas
    #[test]
    fn frames_move_and_turn_the_entities() {
        let mut d = doc();
        run_ok(&mut d, "add_entities", json!({"frame": {"origin": [10, 0], "angle": 90}, "entities": [
            {"entity": "LINE", "p": [0, 0, 5, 0]},
            {"entity": "ARC", "p": [0, 0], "fparam": [1, 0, 90]},
            {"entity": "MTEXT", "p": [0, 0], "text": "x"}
        ]}));
        let e = entities(&d);
        let EntityKind::Line(l) = &e[0].kind else { panic!() };
        assert!((l.end - DVec3::new(10.0, 5.0, 0.0)).length() < 1e-9, "{l:?}");
        let EntityKind::Arc(a) = &e[1].kind else { panic!() };
        assert!((a.start_angle.to_degrees() - 90.0).abs() < 1e-9 && (a.end_angle.to_degrees() - 180.0).abs() < 1e-9);
        let EntityKind::MText(t) = &e[2].kind else { panic!() };
        assert!((t.content.rotation.to_degrees() - 90.0).abs() < 1e-9);
    }

    /// Cotas desde los puntos medidos y dónde va la línea, construidas con sus bloques
    #[test]
    fn dimensions_are_built() {
        let mut d = doc();
        run_ok(&mut d, "add_entities", json!({"entities": [
            {"entity": "DIMENSION_LINEAR", "p": [0, 0, 100, 0], "at": [50, -10]},
            {"entity": "DIMENSION_LINEAR", "p": [0, 0, 100, 40], "at": [120, 20]},
            {"entity": "DIMENSION_ALIGNED", "p": [0, 0, 30, 40], "at": [0, 10], "text": "<> typ."},
            {"entity": "DIMENSION_RADIUS", "p": [0, 0], "radius": 10},
            {"entity": "DIMENSION_DIAMETER", "p": [0, 0], "radius": 10, "direction": 0},
            {"entity": "DIMENSION_ANG3PT", "p": [0, 0, 10, 0, 0, 10], "at": [5, 5]}
        ]}));
        let e = entities(&d);
        let dims: Vec<&s2d_core::entity::Dimension> = e.iter().map(|x| match &x.kind {
            EntityKind::Dimension(d) => d,
            _ => panic!(),
        }).collect();
        assert!(dims.iter().all(|x| x.block.starts_with("*D") && d.drawing.blocks.contains_key(&x.block)));
        let m: Vec<f64> = dims.iter().map(|x| x.measure).collect();
        assert!((m[0] - 100.0).abs() < 1e-9, "{m:?}");
        // en a la derecha: vertical, la distancia en Y
        assert!((m[1] - 40.0).abs() < 1e-6, "{m:?}");
        assert!((m[2] - 50.0).abs() < 1e-9 && dims[2].text_override == "<> typ.");
        assert!((m[3] - 10.0).abs() < 1e-9 && (m[4] - 20.0).abs() < 1e-9, "{m:?}");
        assert!((m[5] - 90.0).abs() < 1e-9, "{m:?}");
        assert_eq!(entity_json(&d, &e[5])["measure"], json!(90.0));
        d.undo();
        assert!(entities(&d).is_empty());
    }

    #[test]
    fn editing_tools_act_on_ids_all_or_the_selection() {
        let mut d = doc();
        let r = run_ok(&mut d, "add_entities", json!({"entities": [{"entity": "LINE", "p": [0, 0, 10, 0]}, {"entity": "CIRCLE", "p": [0, 0], "fparam": [5]}]}));
        let (a, b) = (r["created"][0].clone(), r["created"][1].clone());
        run_ok(&mut d, "move_entities", json!({"ids": [a], "dx": 1, "dy": 2}));
        let EntityKind::Line(l) = &entities(&d)[0].kind else { panic!() };
        assert_eq!(l.start, DVec3::new(1.0, 2.0, 0.0));
        // sin ids: la selección, que sigue siendo del usuario
        d.selection = [handle_of(&b).unwrap()].into();
        let r = run_ok(&mut d, "copy_entities", json!({"dx": 100, "dy": 0}));
        assert_eq!(r["created"].as_array().unwrap().len(), 1);
        assert_eq!(d.selection, [handle_of(&b).unwrap()].into());
        run_ok(&mut d, "rotate_entities", json!({"all": true, "angle": 90}));
        let EntityKind::Circle(c) = &entities(&d)[2].kind else { panic!() };
        assert!((c.center - DVec3::new(0.0, 100.0, 0.0)).length() < 1e-9);
        run_ok(&mut d, "set_properties", json!({"ids": [b], "radius": 7, "color": 3}));
        let e = &entities(&d)[1];
        assert!(matches!(&e.kind, EntityKind::Circle(c) if c.radius == 7.0) && e.color == 3);
        let r = run(&mut d, "move_entities", &json!({"ids": ["FFFFFF"], "dx": 1, "dy": 1}), true).result;
        assert_eq!(r["notfound"], json!(["FFFFFF"]));
        assert_eq!(r["error"], json!("No entities to work on"));
        run_ok(&mut d, "mirror_entities", json!({"ids": [a], "keep": true}));
        assert_eq!(entities(&d).len(), 4);
    }

    /// Borrar pregunta; rechazado, nada se va. Cambiar muchas también pregunta.
    #[test]
    fn deleting_and_big_changes_need_the_users_yes() {
        let mut d = doc();
        let lines: Vec<Value> = (0..60).map(|i| json!({"entity": "LINE", "p": [i, 0, i, 1]})).collect();
        let r = run_ok(&mut d, "add_entities", json!({"entities": lines}));
        let ids = r["created"].clone();
        let one = json!({"ids": [ids[0].clone()]});
        assert!(question(&d, "delete_entities", &one).is_some());
        assert!(question(&d, "move_entities", &json!({"all": true, "dx": 1, "dy": 0})).is_some());
        assert!(question(&d, "move_entities", &json!({"ids": [ids[0].clone()], "dx": 1, "dy": 0})).is_none());
        let r = run(&mut d, "delete_entities", &one, false).result;
        assert!(r["error"].as_str().unwrap().starts_with("The user declined"));
        assert_eq!(entities(&d).len(), 60);
        run_ok(&mut d, "delete_entities", one);
        assert_eq!(entities(&d).len(), 59);
        // all no se toma para borrar
        let r = run(&mut d, "delete_entities", &json!({"all": true}), true).result;
        assert_eq!(r["error"], json!("delete_entities needs ids"));
    }

    #[test]
    fn the_context_has_the_selection_or_a_small_drawing() {
        let mut d = doc();
        let r = run_ok(&mut d, "add_entities", json!({"entities": [{"entity": "LINE", "p": [0, 0, 10, 0]}, {"entity": "POINT", "p": [3, 4]}]}));
        let c = context(&mut d);
        assert_eq!(c["entities_from"], json!("drawing"));
        assert_eq!(c["entities"].as_array().unwrap().len(), 2);
        assert_eq!(c["extents"], json!([0.0, 0.0, 10.0, 4.0]));
        assert_eq!(c["by_type"], json!({"LINE": 1, "POINT": 1}));
        d.selection = [handle_of(&r["created"][1]).unwrap()].into();
        let c = context(&mut d);
        assert_eq!((c["entities_from"].as_str(), c["entities"][0]["entity"].as_str()), (Some("selection"), Some("POINT")));
        assert_eq!(c["selection"]["count"], json!(1));
        // list_entities por caja
        let r = run_ok(&mut d, "list_entities", json!({"bbox": [2, 3, 5, 5]}));
        assert_eq!(r["count"], json!(1));
    }

    #[test]
    fn layers_settings_and_dimension_styles() {
        let mut d = doc();
        let r = run(&mut d, "set_layer", &json!({"name": "WALLS", "color": 3}), true).result;
        assert!(r["error"].as_str().unwrap().contains("create: true"));
        run_ok(&mut d, "set_layer", json!({"name": "WALLS", "create": true, "color": 3, "current": true}));
        assert_eq!(d.current_layer(), "WALLS");
        let r = run_ok(&mut d, "add_entities", json!({"entities": [{"entity": "LINE", "p": [0, 0, 10, 0]}]}));
        assert_eq!(entities(&d)[0].layer, "WALLS");
        let _ = r;
        let r = run_ok(&mut d, "drawing_settings", json!({"TextHeight": 5, "units": 4}));
        assert_eq!((r["settings"]["TextHeight"].as_f64(), r["settings"]["Units"].as_i64()), (Some(5.0), Some(4)));
        assert_eq!(run(&mut d, "drawing_settings", &json!({"Nope": 1}), true).result["ok"], json!(false));
        run_ok(&mut d, "add_entities", json!({"entities": [{"entity": "DIMENSION_LINEAR", "p": [0, 0, 100, 0], "at": [50, -10]}]}));
        let r = run_ok(&mut d, "dimension_style", json!({"DIMSCALE": 10, "DIMDEC": 0}));
        assert_eq!(r["dimstyle"]["DIMSCALE"], json!(10.0));
        let r = run_ok(&mut d, "list_layers", json!({}));
        assert!(r["layers"].as_array().unwrap().iter().any(|l| l["name"] == "WALLS" && l["entities"] == 2 && l["current"] == true));
    }

    #[test]
    fn leaders_and_multilines() {
        let mut d = doc();
        let r = run_ok(&mut d, "add_leader", json!({"p": [0, 0, 10, 10], "text": "Nota"}));
        assert_eq!(r["created"].as_array().unwrap().len(), 2);
        run_ok(&mut d, "add_multileader", json!({"p": [0, 0, -10, 10], "text": "Otra"}));
        run_ok(&mut d, "add_multiline", json!({"p": [0, 0, 100, 0, 100, 50], "scale": 0.2, "justification": "zero"}));
        let kinds: Vec<&str> = entities(&d).iter().map(|e| e.kind.gender()).collect();
        assert_eq!(kinds, ["MTEXT", "LEADER", "MULTILEADER", "MLINE"]);
    }

    /// Una cota que atraviesa una línea es un problema; una despejada no lo es
    #[test]
    fn check_dimensions_finds_crossings() {
        let mut d = doc();
        run_ok(&mut d, "add_entities", json!({"entities": [
            {"entity": "LINE", "p": [50, -20, 50, 20]},
            {"entity": "DIMENSION_LINEAR", "p": [0, 0, 100, 0], "at": [50, -10]},
            {"entity": "DIMENSION_LINEAR", "p": [0, 100, 30, 100], "at": [15, 110]}
        ]}));
        let r = run_ok(&mut d, "check_dimensions", json!({}));
        assert_eq!(r["dimensions_checked"], json!(2));
        let kinds: Vec<&str> = r["problems"].as_array().unwrap().iter().filter_map(|p| p["kind"].as_str()).collect();
        assert!(kinds.contains(&"dimension_line_crosses_geometry") || kinds.contains(&"dimension_text_over_geometry"), "{r}");
        assert!(r["problems"].as_array().unwrap().iter().all(|p| p["dimension"] == json!(id(entities(&d)[1].handle))), "{r}");
    }

    /// La vista: un PNG de la zona, su lado más largo `VIEW_PIXELS`, las líneas en sus colores sobre negro
    #[test]
    fn view_drawing_draws_a_png() {
        let mut d = doc();
        run_ok(&mut d, "add_entities", json!({"entities": [{"entity": "LINE", "p": [0, 0, 200, 100], "color": 1}, {"entity": "LINE", "p": [0, 0, 1e12, 0]}]}));
        let o = run(&mut d, "view_drawing", &json!({"area": [0, 0, 200, 100]}), true);
        assert_eq!(o.result["ok"], json!(true));
        let img = image::load_from_memory(&o.image.unwrap()).unwrap().to_rgb8();
        assert_eq!(img.width(), VIEW_PIXELS);
        assert_eq!(img.height(), 700);
        assert!(img.pixels().any(|p| p.0 == [255, 0, 0]));
        assert!(img.pixels().filter(|p| p.0 == [0, 0, 0]).count() > (img.width() * img.height()) as usize * 9 / 10);
    }
}
