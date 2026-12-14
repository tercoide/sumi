//! What the assistant can do to a design (`AssistantBridge`): the tools' schemas, the design's summary that goes
//! with each request, the questions asked before deleting, and each tool run on the current Model. Names, schemas
//! and results follow Gambas sumi-e where it had them. The tools here are those of the Models; `ai_design` has the
//! rest of the design and `ai_app` what belongs to the window.

use glam::{DMat4, DVec3};
use se_core::draw::{self, Shape, Spec};
use se_core::edit as ed;
use se_core::material::Alter;
use se_core::Design;

use crate::ai_design::{self, Env};
use serde_json::{json, Map, Value};
use sumi_cad::history::History;
use sumi_cad::xform;
use sumi_file::Entity;
use sumi_geom::meshbool::Op;
use sumi_geom::solids::{Plane, Solid};

/// Editing more entities than this asks first (`ConfirmAbove`).
const CONFIRM_ABOVE: usize = 50;
const LIST_LIMIT: usize = 200;
/// The context holds all the entities of a Model this small when nothing is selected.
const SMALL: usize = 100;
const CONTEXT_ENTITIES: usize = 200;

/// What the tools work on.
pub struct Session<'a> {
    pub d: &'a mut Design,
    pub hist: &'a mut History,
    pub selection: &'a mut Vec<usize>,
    pub plane: &'a mut Plane,
    /// The scene on view.
    pub scene: &'a mut usize,
    pub env: &'a Env,
}

/// A tool: name, description, inputs, required.
pub type ToolSpec = (&'static str, &'static str, &'static str, &'static str);

/// The tools: name, description, inputs as `name:type:description` joined by `;` (s string, n number, i integer,
/// b boolean, p [x, y, z], a array, o object, ids), and the required ones.
const TOOLS: &[ToolSpec] = &[
    ("drawing_info", "The design: Models, layers, counts and extents of the current Model.", "", ""),
    ("list_layers", "The layers, with their color and state.", "", ""),
    ("list_entities", "The entities of the current Model, with their data.", "layer:s;entity:s:A type, as LINE or MESH;bbox:a:[x0, y0, z0, x1, y1, z1], those that overlap it;limit:i", ""),
    ("get_entity", "One entity's data.", "id:s", "id"),
    ("add_entities", "Create entities: LINE, POINT, CIRCLE, ARC, ELLIPSE, LWPOLYLINE, POLYLINE, 3DFACE, RECTANGLE (two opposite corners), POLYGON (center; props radius, sides), SPLINE, RAY, MESH (a face by its corners), NURBS (a test patch at a point), TEXT (3D text), DIMENSION_HORIZONTAL, DIMENSION_VERTICAL, SPHERE, TORUS, CAPSULE, TUBE, CILINDER, PARALLELEPIPED, DIMENSION_LINEAR, DIMENSION_ALIGNED, DIMENSION_RADIUS, DIMENSION_DIAMETER.", "entities:a:[{entity, pts, props, closed, layer, color, linetype, linewidth, extrusion}];divide:b:True, a curve drawn on a mesh face divides it", "entities"),
    ("move_entities", "Move entities.", "ids:ids:Default, the selection;all:b;dx:n;dy:n;dz:n", ""),
    ("copy_entities", "Copy entities; returns the copies' ids.", "ids:ids:Default, the selection;all:b;dx:n;dy:n;dz:n", ""),
    ("rotate_entities", "Turn around an axis through base.", "ids:ids;all:b;angle:n:Degrees;base:p;axis:p:Default the drawing plane normal", "angle,base"),
    ("scale_entities", "Scale uniformly about base.", "ids:ids;all:b;factor:n;base:p", "factor,base"),
    ("mirror_entities", "Mirror across the plane through base with that normal.", "ids:ids;all:b;base:p;normal:p;keep:b:True keeps the originals", "base,normal"),
    ("array_entities", "Rectangular array of copies.", "ids:ids;nx:i;ny:i;nz:i;dx:n:Meters between items along X;dy:n:Along Y, up;dz:n:Along Z", ""),
    ("array_polar", "Copies around an axis.", "ids:ids;n:i:Items, the original included;angle:n:Degrees between items, default 360 / n;base:p;axis:p;rotate:b:False keeps their orientation", "n,base"),
    ("set_properties", "Layer, color, line type, width, visibility or material of entities.", "ids:ids;all:b;layer:s;color:i:AutoCAD index, 256 by layer;linetype:s;linewidth:i;visible:b;material:s", ""),
    ("set_layer", "Create or change a layer.", "name:s;create:b;color:i;visible:b;frozen:b;locked:b;current:b", "name"),
    ("delete_entities", "Delete entities. The user is asked first.", "ids:ids", "ids"),
    ("boolean_union", "Two or more closed solids become the first.", "ids:ids;keep:b:True, the others stay", "ids"),
    ("boolean_subtract", "Take the volume of tools away from each of ids.", "ids:ids;tools:ids;keep:b:True, the tools stay", "ids,tools"),
    ("boolean_intersect", "What the solids share stays in the first.", "ids:ids;keep:b", "ids"),
    ("offset_entities", "Offset curves, or grow (negative: shrink) meshes.", "ids:ids;distance:n:Meters;shell:b:True, a mesh becomes hollow with that wall", "distance"),
    ("shell_solid", "Hollow one solid to a wall, leaving out the faces nearest the open points.", "ids:ids;thickness:n;outward:b;open:a:Points [[x, y, z], ...]", "thickness"),
    ("push_pull_face", "Move the face of a mesh nearest at along its outward normal.", "ids:ids:One MESH;at:p;distance:n", "at,distance"),
    ("fillet_edge", "Round an edge of a mesh.", "ids:ids:One MESH;radius:n;a:p;b:p;at:p:Instead of a and b, a point near the edge", "radius"),
    ("chamfer_edge", "Bevel an edge of a mesh.", "ids:ids:One MESH;distance:n;a:p;b:p;at:p", "distance"),
    ("revolve_profile", "Turn existing profiles around an axis into solids.", "ids:ids;base:p;axis:p;angle:n:Degrees, default 360", "base"),
    ("sweep_profile", "Move existing profiles along a path into solids.", "ids:ids;path:s", "path"),
    ("cut_entities", "Cut with a plane.", "ids:ids;base:p;normal:p;keep:s:both (default), front or back", "base,normal"),
    ("stretch_entities", "Cut at base and move what is beyond along axis.", "ids:ids;base:p;axis:p;distance:n", "base,axis,distance"),
    ("weld_meshes", "Join meshes and merge near vertices.", "ids:ids;distance:n:Meters, default 0.001;join:b", ""),
    ("subdivide_mesh", "Round meshes (Catmull-Clark).", "ids:ids;levels:i:1 to 5", ""),
    ("paint_faces", "Give the faces of meshes a finish of the design or the library; empty removes it.", "ids:ids;finish:s;at:a:Points [[x, y, z], ...], only the faces nearest them", "finish"),
    ("explode_entities", "A mesh into its faces, a polyline into its lines.", "ids:ids", ""),
    ("loop_cut", "Cut the row of four-sided faces that crosses an edge of a mesh.", "ids:ids:One MESH;a:p;b:p;at:p:Instead of a and b, a point near the edge;cuts:i;t:n:Where along the edge for one cut, 0 to 1", ""),
    ("divide_entities", "Divide mesh faces by curves drawn on them, or with at cut a free curve there.", "ids:ids:The curves;at:p;keep:b", ""),
    ("break_entities", "Remove what is between two points of a curve.", "ids:ids:One curve;at:a:[[x, y, z], [x, y, z]]", "at"),
    ("array_path", "Copies along a line, polyline or spline.", "ids:ids;path:s;n:i:Items, the original included;distance:n:Default spread over the path;base:p;align:b", "path,n"),
    ("transform_asset", "Turn, stretch, mirror or move a placed asset on its own axes (one of those per call).", "ids:ids;rotate:s:x, y or z;angle:n;scale:p;mirror:s:x, y or z;keep:b;move:p", ""),
    ("fit_nurbs", "A NURBS surface fitted to faces of a mesh.", "ids:ids:One MESH;at:a:Points, the faces nearest them, default all;density:i:Default 8;replace:b", ""),
    ("control_points", "The control points of a NURBS surface.", "ids:ids:One NURBS surface", ""),
    ("set_control_point", "Move a control point of a NURBS surface.", "ids:ids:One NURBS surface;index:i;to:p", "index,to"),
    ("measure_angle", "The angle at the middle point.", "points:a:[a, vertex, b]", "points"),
    ("measure_area", "The area of the faces of meshes.", "ids:ids;at:a:Points, only the faces nearest them", ""),
    ("select_entities", "Select entities so the user sees them, by ids or by a box.", "ids:ids;box:a:[[x, y, z], [x, y, z]];crossing:b:True, also what the box cuts;mode:s:new, add or remove;none:b", ""),
    ("set_drawing_plane", "XZ (ground), XY or YZ: what is added next is drawn in it. Set it back to XZ when done.", "plane:s", "plane"),
    ("measure_distance", "Length along points.", "points:a:[[x, y, z], ...]", "points"),
    ("undo", "Take back the last change.", "", ""),
    ("redo", "Do it again.", "", ""),
];

/// The schemas in the API's form.
pub fn schemas() -> Value {
    let list = TOOLS.iter().chain(ai_design::TOOLS).chain(crate::app::ai_app::TOOLS).map(|(name, description, inputs, required)| {
        let mut props = Map::new();
        for item in inputs.split(';').filter(|s| !s.is_empty()) {
            let mut w = item.splitn(3, ':');
            let (key, kind) = (w.next().unwrap_or(""), w.next().unwrap_or("s"));
            let mut p = match kind {
                "n" => json!({"type": "number"}),
                "i" => json!({"type": "integer"}),
                "b" => json!({"type": "boolean"}),
                "p" => json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3}),
                "a" => json!({"type": "array"}),
                "o" => json!({"type": "object"}),
                "ids" => json!({"type": "array", "items": {"type": "string"}}),
                _ => json!({"type": "string"}),
            };
            if let Some(d) = w.next() {
                p["description"] = json!(d);
            }
            props.insert(key.into(), p);
        }
        let required: Vec<&str> = required.split(',').filter(|s| !s.is_empty()).collect();
        json!({"name": name, "description": description, "input_schema": {"type": "object", "properties": props, "required": required}})
    });
    list.collect()
}

pub(crate) fn round(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

fn entity_box(e: &Entity) -> (DVec3, DVec3) {
    match e.extra.get("faces").and_then(Value::as_array) {
        Some(f) => {
            let all: Vec<f64> = f.iter().filter_map(Value::as_array).flatten().filter_map(Value::as_f64).collect();
            box_of(all.as_chunks::<3>().0)
        }
        None => box_of(e.pts.as_chunks::<3>().0),
    }
}

/// The faces of mesh `i` nearest the points of `at`; all of them without points.
fn faces_at(d: &Design, i: usize, at: &Value) -> Vec<usize> {
    let (faces, _) = sumi_geom::imprint::mesh_of(&d.entities()[i]);
    let points: Vec<DVec3> = at.as_array().into_iter().flatten().filter_map(point).collect();
    if points.is_empty() {
        return (0..faces.len()).collect();
    }
    let mut found: Vec<usize> = points.iter().filter_map(|&p| sumi_geom::imprint::face_near(&faces, p)).collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// An entity as the model reads it.
fn data(e: &Entity) -> Value {
    let mut j = json!({"id": e.id, "entity": e.entity, "layer": e.layer, "color": e.color});
    let faces = e.extra.get("faces").and_then(Value::as_array);
    if let Some(f) = faces.filter(|_| e.entity == "MESH") {
        let all: Vec<f64> = f.iter().filter_map(Value::as_array).flatten().filter_map(Value::as_f64).collect();
        let (lo, hi) = box_of(all.as_chunks::<3>().0);
        j["faces"] = json!(f.len());
        j["bbox"] = json!([lo.x, lo.y, lo.z, hi.x, hi.y, hi.z].map(round));
    } else if e.pts.len() > 90 {
        let (lo, hi) = box_of(e.pts.as_chunks::<3>().0);
        j["points"] = json!(e.pts.len() / 3);
        j["bbox"] = json!([lo.x, lo.y, lo.z, hi.x, hi.y, hi.z].map(round));
    } else {
        j["pts"] = json!(e.pts.iter().map(|x| round(*x)).collect::<Vec<_>>());
    }
    if let Some(f) = e.fparam.as_ref().filter(|f| !f.is_empty()) {
        j["fparam"] = json!(f.iter().map(|x| round(*x)).collect::<Vec<_>>());
    }
    if let Some(s) = e.sparam.as_ref().filter(|s| !s.is_empty()) {
        j["sparam"] = json!(s);
    }
    if e.entity == "POLYLINE" {
        j["closed"] = json!(e.iparam(0) != 0);
    }
    if let Some(m) = e.props.as_ref().and_then(|p| p.get("material")) {
        j["material"] = m.clone();
    }
    if !e.visible {
        j["visible"] = json!(false);
    }
    j
}

fn box_of(pts: &[[f64; 3]]) -> (DVec3, DVec3) {
    let (lo, hi) = pts.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
    if pts.is_empty() {
        (DVec3::ZERO, DVec3::ZERO)
    } else {
        (lo, hi)
    }
}

fn extents(ents: &[Entity]) -> Option<[f64; 6]> {
    let mut all: Vec<f64> = Vec::new();
    for e in ents {
        match e.extra.get("faces").and_then(Value::as_array) {
            Some(f) => all.extend(f.iter().filter_map(Value::as_array).flatten().filter_map(Value::as_f64)),
            None => all.extend(&e.pts),
        }
    }
    let pts = all.as_chunks::<3>().0;
    let (lo, hi) = box_of(pts);
    (!pts.is_empty()).then(|| [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z].map(round))
}

/// The summary that goes with each request (`ContextJson`).
pub fn context(d: &Design, selection: &[usize], plane: Plane) -> Value {
    let ents = d.entities();
    let mut counts = std::collections::BTreeMap::new();
    for e in ents {
        *counts.entry(e.entity.as_str()).or_insert(0) += 1;
    }
    let current = d.model_index().map(|i| d.project.models[i].name.clone());
    let normal = plane.normal();
    let mut j = json!({
        "models": d.project.models.iter().filter(|m| !m.is_auxiliar).map(|m| &m.name).collect::<Vec<_>>(),
        "model": current,
        "layers": d.layer_names(),
        "current_layer": d.project.current.layer,
        "counts": counts,
        "extents3d": extents(ents),
        "drawing_plane": plane.name(),
        "drawing_plane_normal": [normal.x, normal.y, normal.z],
        "selection": selection.iter().filter_map(|&i| ents.get(i)).map(|e| &e.id).collect::<Vec<_>>(),
    });
    let (from, list): (&str, Vec<&Entity>) = if !selection.is_empty() {
        ("selection", selection.iter().filter_map(|&i| ents.get(i)).collect())
    } else if ents.len() <= SMALL {
        ("model", ents.iter().collect())
    } else {
        ("", Vec::new())
    };
    j["scenes"] = d.scenes.scenes.iter().map(|s| json!(s.name)).collect();
    j["environments"] = d.scenes.environments.iter().map(|e| json!(e.name)).collect();
    j["textures"] = json!(d.texture_names());
    j["materials"] = d.project.materials.iter().map(|m| json!(m.name)).collect();
    j["finishes"] = json!(d.finish_names());
    j["sounds"] = d.scenes.sounds.iter().map(|s| json!(s.name)).collect();
    if !list.is_empty() {
        j["entities_from"] = json!(from);
        j["entities"] = list.iter().take(CONTEXT_ENTITIES).map(|e| data(e)).collect();
        if list.len() > CONTEXT_ENTITIES {
            j["entities_omitted"] = json!(list.len() - CONTEXT_ENTITIES);
        }
    }
    j
}

pub(crate) fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

/// The entities a tool acts on: `ids`, `all`, else the selection.
fn which(d: &Design, selection: &[usize], input: &Value) -> Result<Vec<usize>, String> {
    let ids = strings(&input["ids"]);
    let found: Vec<usize> = if !ids.is_empty() {
        ids.iter().map(|id| index(d, id)).collect::<Result<_, _>>()?
    } else if input["all"] == json!(true) {
        (0..d.entities().len()).collect()
    } else {
        selection.to_vec()
    };
    if found.is_empty() {
        return Err("No entities: give ids or all, or ask the user to select them".into());
    }
    Ok(found)
}

pub(crate) fn index(d: &Design, id: &str) -> Result<usize, String> {
    d.entities().iter().position(|e| e.id.eq_ignore_ascii_case(id)).ok_or_else(|| format!("No entity {id}"))
}

fn one(d: &Design, selection: &[usize], input: &Value) -> Result<usize, String> {
    Ok(which(d, selection, input)?[0])
}

/// What the user must allow before a step runs.
pub fn question(d: &Design, selection: &[usize], tool: &str, input: &Value) -> Option<String> {
    let n = || which(d, selection, input).map(|w| w.len()).unwrap_or(0);
    match tool {
        "delete_entities" => Some(format!("The assistant wants to delete {} entities. Allow it?", strings(&input["ids"]).len())),
        "move_entities" | "rotate_entities" | "scale_entities" | "mirror_entities" | "set_properties" | "cut_entities" | "stretch_entities" if n() > CONFIRM_ABOVE => {
            Some(format!("The assistant wants to change {} entities ({tool}). Allow it?", n()))
        }
        _ => ai_design::question(tool, input),
    }
}

pub(crate) fn point(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    (a.len() == 3).then_some(())?;
    Some(DVec3::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?))
}

fn need_point(input: &Value, key: &str) -> Result<DVec3, String> {
    point(&input[key]).ok_or_else(|| format!("{key} must be [x, y, z]"))
}

pub(crate) fn need(input: &Value, key: &str) -> Result<f64, String> {
    input[key].as_f64().ok_or_else(|| format!("{key} must be a number"))
}

/// The points of an entity to add: `pts` as triplets, or `p` as x, y pairs.
fn points(s: &Value) -> Vec<DVec3> {
    let nums = |k: &str| s[k].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>());
    if let Some(v) = nums("pts") {
        v.as_chunks::<3>().0.iter().map(|p| DVec3::from_array(*p)).collect()
    } else {
        nums("p").unwrap_or_default().as_chunks::<2>().0.iter().map(|p| DVec3::new(p[0], p[1], 0.0)).collect()
    }
}

/// The entity a specification of `add_entities` describes.
fn make(spec: &Value, layer: &str, linetype: &str, plane: Plane) -> Result<Entity, String> {
    let kind = spec["entity"].as_str().unwrap_or("").to_uppercase();
    let pts = points(spec);
    if pts.is_empty() {
        return Err(format!("{kind}: pts is missing"));
    }
    let props = spec["props"].as_object().cloned().unwrap_or_default();
    let num = |k: &str, d: f64| props.get(k).and_then(Value::as_f64).or_else(|| spec[k].as_f64()).unwrap_or(d);
    let normal = point(&spec["extrusion"]).unwrap_or_else(|| plane.normal());
    let mut s = Spec { pts, normal, closed: spec["closed"] == json!(true) || props.get("closed") == Some(&json!(true)), ..Spec::default() };
    let shape = match kind.as_str() {
        "RAY" => Shape::Ray,
        "RECTANGLE" => Shape::Rectangle,
        "SPLINE" => Shape::Spline,
        "MESH" => Shape::Mesh,
        "NURBS" => Shape::Nurbs,
        "POLYGON" => {
            s.vals = vec![num("radius", 0.0), num("sides", 6.0)];
            Shape::Polygon
        }
        "DIMENSION_HORIZONTAL" => Shape::DimHorizontal,
        "DIMENSION_VERTICAL" => Shape::DimVertical,
        "LINE" => Shape::Line,
        "POINT" => Shape::Point,
        "LWPOLYLINE" | "POLYLINE" => Shape::Polyline,
        "3DFACE" => Shape::Face3d,
        "CIRCLE" => {
            s.vals = vec![num("radius", 0.0)];
            Shape::Circle
        }
        "ARC" => {
            s.vals = vec![num("radius", 0.0), num("start", num("startAngle", 0.0)), num("end", num("endAngle", 90.0))];
            Shape::Arc
        }
        "ELLIPSE" => {
            let major = s.pts.get(1).map_or(0.0, |p| p.distance(s.pts[0]));
            s.vals = vec![major * num("ratio", 0.5)];
            Shape::Ellipse
        }
        "TEXT" => {
            s.text = props.get("text").and_then(Value::as_str).or_else(|| spec["text"].as_str()).unwrap_or("").to_string();
            s.normal = point(&spec["extrusion"]).unwrap_or(DVec3::Z);
            s.vals = vec![num("angle", 0.0), num("height", 0.25), num("thickness", 0.0)];
            Shape::Text
        }
        "DIMENSION_LINEAR" | "DIMENSION_ALIGNED" | "DIMENSION_RADIUS" | "DIMENSION_DIAMETER" => match kind.as_str() {
            "DIMENSION_LINEAR" => Shape::DimLinear,
            "DIMENSION_ALIGNED" => Shape::DimAligned,
            "DIMENSION_RADIUS" => Shape::DimRadius,
            _ => Shape::DimDiameter,
        },
        "SPHERE" | "TORUS" | "CAPSULE" | "TUBE" | "CILINDER" | "PARALLELEPIPED" => return solid(&kind, &s.pts, &props, plane, layer, linetype),
        _ => return Err(format!("add_entities can't make a {kind}")),
    };
    draw::make(shape, &s, layer, linetype).ok_or_else(|| format!("{kind}: those points and values make nothing"))
}

/// A solid as a MESH.
fn solid(kind: &str, pts: &[DVec3], props: &Map<String, Value>, plane: Plane, layer: &str, linetype: &str) -> Result<Entity, String> {
    let faces = Solid::from_json(kind, pts, props, plane).map(|s| s.faces()).filter(|f| !f.is_empty()).ok_or_else(|| format!("{kind}: those points and values make no solid"))?;
    let flat = |p: &[DVec3]| p.iter().flat_map(|p| p.to_array()).collect::<Vec<_>>();
    let j = json!({"entity": "MESH", "layer": layer, "linetype": linetype, "color": 0, "linewidth": 1, "fparam": [], "iparam": [], "sparam": [],
        "pts": flat(pts), "faces": faces.iter().map(|f| flat(f)).collect::<Vec<_>>()});
    serde_json::from_value(j).map_err(|e| e.to_string())
}

fn add(t: &mut Session, input: &Value) -> Result<Value, String> {
    let list = input["entities"].as_array().filter(|a| !a.is_empty()).ok_or("entities is empty")?;
    let linetype = if t.d.project.current.linetype.is_empty() { "CONTINUOUS".to_string() } else { t.d.project.current.linetype.clone() };
    let (mut created, mut problems) = (Vec::new(), Vec::new());
    for spec in list {
        let layer = spec["layer"].as_str().map(String::from).unwrap_or_else(|| t.d.project.current.layer.clone());
        if !t.d.project.layers.iter().any(|l| l.name == layer) {
            problems.push(format!("No layer {layer}: create it with set_layer"));
            continue;
        }
        match make(spec, &layer, &linetype, *t.plane) {
            Err(e) => problems.push(e),
            Ok(mut e) => {
                e.color = spec["color"].as_i64().unwrap_or(e.color).clamp(0, 256);
                e.linewidth = spec["linewidth"].as_i64().unwrap_or(e.linewidth);
                if let Some(l) = spec["linetype"].as_str() {
                    e.linetype = l.into();
                }
                let added = draw::add(t.d, t.hist, e, input["divide"] == json!(true));
                if let draw::Added::Divided(at) = added {
                    created.push(t.d.entities()[at].id.clone());
                }
                if let draw::Added::Entity(at) = added {
                    created.push(t.d.entities()[at].id.clone());
                    if let Some(m) = spec["props"]["material"].as_str() {
                        let done = t.d.set_material_on(t.hist, &[at], m);
                        if done.done == 0 {
                            problems.push(format!("Material {m} was not given"));
                        }
                    }
                }
            }
        }
    }
    let ok = !created.is_empty();
    let mut r = json!({"ok": ok, "created": created});
    if !problems.is_empty() {
        r[if ok { "problems" } else { "error" }] = json!(problems.join("; "));
    }
    Ok(r)
}

fn ids_at(d: &Design, at: &[usize]) -> Vec<String> {
    at.iter().filter_map(|&i| d.entities().get(i)).map(|e| e.id.clone()).collect()
}

fn outcome(d: &Design, o: ed::Outcome) -> Value {
    json!({"ok": true, "created": ids_at(d, &o.created), "modified": o.modified.len(), "skipped": o.skipped})
}

fn transform(t: &mut Session, input: &Value, m: DMat4, keep: bool) -> Result<Value, String> {
    let w = which(t.d, t.selection, input)?;
    let o = ed::transform(t.d, t.hist, &w, m, keep);
    Ok(outcome(t.d, o))
}

fn layer(t: &mut Session, input: &Value) -> Result<Value, String> {
    let name = input["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or("name is missing")?.to_string();
    let p = &mut t.d.project;
    let at = match p.layers.iter().position(|l| l.name.eq_ignore_ascii_case(&name)) {
        Some(i) => i,
        None if input["create"] == json!(true) => {
            let mut l = p.layers.first().cloned().ok_or("The design has no layers")?;
            l.id = format!("{:x}", 0x10000 + p.layers.len());
            l.name = name;
            (l.visible, l.frozen, l.locked) = (true, false, false);
            p.layers.push(l);
            p.layers.len() - 1
        }
        None => return Err(format!("No layer {name}: use create")),
    };
    if let Some(c) = input["color"].as_i64() {
        p.layers[at].colour = c;
    }
    if let Some(v) = input["visible"].as_bool() {
        p.layers[at].visible = v;
    }
    if let Some(v) = input["frozen"].as_bool() {
        p.layers[at].frozen = v;
    }
    if let Some(v) = input["locked"].as_bool() {
        p.layers[at].locked = v;
    }
    if input["current"] == json!(true) {
        p.current.layer = p.layers[at].name.clone();
    }
    let name = p.layers[at].name.clone();
    t.d.dirty = true;
    t.d.rebuild = true;
    Ok(json!({"ok": true, "layer": name}))
}

fn edge(input: &Value) -> Result<DVec3, String> {
    match (point(&input["a"]), point(&input["b"])) {
        (Some(a), Some(b)) => Ok((a + b) / 2.0),
        _ => need_point(input, "at"),
    }
}

fn run_tool(t: &mut Session, tool: &str, input: &Value) -> Result<Value, String> {
    let done = |message: String| Ok(json!({"ok": true, "message": message}));
    match tool {
        "drawing_info" => Ok(json!({"ok": true, "info": context(t.d, &[], *t.plane)})),
        "list_layers" => Ok(json!({"ok": true, "layers": t.d.project.layers.iter().map(|l| json!({"name": l.name, "color": l.colour, "visible": l.visible, "frozen": l.frozen, "locked": l.locked})).collect::<Vec<_>>()})),
        "list_entities" => {
            let same = |k: &str, v: &str| input[k].as_str().is_none_or(|w| w.eq_ignore_ascii_case(v));
            let area: Vec<f64> = input["bbox"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            let inside = |e: &Entity| {
                area.len() != 6 || {
                    let (lo, hi) = entity_box(e);
                    (0..3).all(|k| lo[k] <= area[k + 3].max(area[k]) && hi[k] >= area[k].min(area[k + 3]))
                }
            };
            let found: Vec<&Entity> = t.d.entities().iter().filter(|e| same("layer", &e.layer) && same("entity", &e.entity) && inside(e)).collect();
            let limit = input["limit"].as_u64().map_or(LIST_LIMIT, |n| n as usize).min(1000);
            Ok(json!({"ok": true, "total": found.len(), "entities": found.iter().take(limit).map(|e| data(e)).collect::<Vec<_>>()}))
        }
        "get_entity" => {
            let i = index(t.d, input["id"].as_str().unwrap_or(""))?;
            Ok(json!({"ok": true, "entity": data(&t.d.entities()[i])}))
        }
        "add_entities" => add(t, input),
        "move_entities" | "copy_entities" => {
            let w = which(t.d, t.selection, input)?;
            let delta = DVec3::new(input["dx"].as_f64().unwrap_or(0.0), input["dy"].as_f64().unwrap_or(0.0), input["dz"].as_f64().unwrap_or(0.0));
            let o = ed::translate(t.d, t.hist, &w, delta, tool == "copy_entities");
            Ok(outcome(t.d, o))
        }
        "rotate_entities" => {
            let axis = point(&input["axis"]).unwrap_or_else(|| t.plane.normal());
            let m = xform::rotation(need_point(input, "base")?, axis, need(input, "angle")?);
            transform(t, input, m, false)
        }
        "scale_entities" => {
            let f = need(input, "factor")?;
            if f <= 0.0 {
                return Err("factor must be positive".into());
            }
            let m = xform::scaling(need_point(input, "base")?, f);
            transform(t, input, m, false)
        }
        "mirror_entities" => {
            let m = xform::mirror(need_point(input, "base")?, need_point(input, "normal")?).ok_or("normal can't be zero")?;
            transform(t, input, m, input["keep"] == json!(true))
        }
        "array_entities" => {
            let w = which(t.d, t.selection, input)?;
            let n = |k: &str| input[k].as_u64().unwrap_or(1).clamp(1, 200) as u32;
            let s = |k: &str| input[k].as_f64().unwrap_or(0.0);
            let counts = [n("nx"), n("ny"), n("nz")];
            if counts.iter().product::<u32>() as usize * w.len() > 5000 {
                return Err("That is more than 5000 entities".into());
            }
            let ms = ed::rectangular(counts, DVec3::new(s("dx"), s("dy"), s("dz")));
            let o = ed::array(t.d, t.hist, &w, &ms);
            Ok(outcome(t.d, o))
        }
        "array_polar" => {
            let w = which(t.d, t.selection, input)?;
            let n = input["n"].as_u64().unwrap_or(0).clamp(0, 500) as u32;
            if n < 2 {
                return Err("n must be 2 or more".into());
            }
            let base = need_point(input, "base")?;
            let axis = point(&input["axis"]).unwrap_or_else(|| t.plane.normal());
            // the angle between items; the whole turn shared if not given
            let angle = input["angle"].as_f64().unwrap_or(360.0 / f64::from(n));
            let (lo, hi) = box_of(t.d.entities()[w[0]].pts.as_chunks::<3>().0);
            let ms = ed::polar(base, axis, n, angle, input["rotate"] != json!(false), (lo + hi) / 2.0);
            let o = ed::array(t.d, t.hist, &w, &ms);
            Ok(outcome(t.d, o))
        }
        "set_properties" => {
            let w = which(t.d, t.selection, input)?;
            let a = Alter {
                layer: input["layer"].as_str().map(String::from),
                linetype: input["linetype"].as_str().map(String::from),
                color: input["color"].as_i64(),
                linewidth: input["linewidth"].as_i64(),
                visible: input["visible"].as_bool(),
            };
            if let Some(l) = &a.layer {
                if !t.d.project.layers.iter().any(|x| &x.name == l) {
                    return Err(format!("No layer {l}: create it with set_layer"));
                }
            }
            let mut n = t.d.alter(t.hist, &w, &a);
            if let Some(m) = input["material"].as_str().or_else(|| input["props"]["material"].as_str()) {
                n = n.max(t.d.set_material_on(t.hist, &w, m).done);
            }
            done(format!("{n} changed"))
        }
        "set_layer" => layer(t, input),
        "delete_entities" => {
            let ids = strings(&input["ids"]);
            if ids.is_empty() {
                return Err("delete_entities needs ids".into());
            }
            let w: Vec<usize> = ids.iter().map(|id| index(t.d, id)).collect::<Result<_, _>>()?;
            let n = ed::delete(t.d, t.hist, &w);
            t.selection.clear();
            done(format!("{n} deleted"))
        }
        "boolean_union" | "boolean_subtract" | "boolean_intersect" => {
            let mut bodies = which(t.d, t.selection, input)?;
            let (op, tools) = match tool {
                "boolean_subtract" => (Op::Subtract, strings(&input["tools"]).iter().map(|id| index(t.d, id)).collect::<Result<Vec<_>, _>>()?),
                _ => {
                    let op = if tool == "boolean_union" { Op::Union } else { Op::Intersect };
                    (op, bodies.split_off(1))
                }
            };
            let ids = ids_at(t.d, &bodies);
            t.d.boolean(t.hist, &bodies, &tools, op, input["keep"] == json!(true))?;
            t.selection.clear();
            Ok(json!({"ok": true, "modified": ids}))
        }
        "offset_entities" => {
            let w = which(t.d, t.selection, input)?;
            let dist = need(input, "distance")?;
            let (meshes, curves): (Vec<usize>, Vec<usize>) = w.iter().partition(|&&i| t.d.entities()[i].entity == "MESH");
            let mut made = Vec::new();
            if !curves.is_empty() {
                made.extend(t.d.offset_curve(t.hist, &curves, dist)?);
            }
            if !meshes.is_empty() {
                made.extend(t.d.offset_mesh(t.hist, &meshes, dist, input["shell"] == json!(true))?);
            }
            Ok(json!({"ok": true, "created": ids_at(t.d, &made)}))
        }
        "shell_solid" => {
            let i = one(t.d, t.selection, input)?;
            let (faces, _) = sumi_geom::imprint::mesh_of(&t.d.entities()[i]);
            let mut open: Vec<usize> = input["open"].as_array().into_iter().flatten().filter_map(point).filter_map(|p| sumi_geom::imprint::face_near(&faces, p)).collect();
            open.sort_unstable();
            open.dedup();
            done(t.d.shell_mesh(t.hist, i, &open, need(input, "thickness")?, input["outward"] == json!(true))?)
        }
        "push_pull_face" => {
            let i = one(t.d, t.selection, input)?;
            done(t.d.push_pull(t.hist, i, need_point(input, "at")?, need(input, "distance")?)?)
        }
        "fillet_edge" | "chamfer_edge" => {
            let i = one(t.d, t.selection, input)?;
            let chamfer = tool == "chamfer_edge";
            let size = need(input, if chamfer { "distance" } else { "radius" })?;
            done(t.d.fillet(t.hist, i, edge(input)?, size, chamfer)?)
        }
        "revolve_profile" => {
            let w = which(t.d, t.selection, input)?;
            let axis = point(&input["axis"]).unwrap_or_else(|| t.plane.normal());
            let made = t.d.revolve(t.hist, &w, need_point(input, "base")?, axis, input["angle"].as_f64().unwrap_or(360.0))?;
            Ok(json!({"ok": true, "created": ids_at(t.d, &made)}))
        }
        "sweep_profile" => {
            let path = index(t.d, input["path"].as_str().unwrap_or(""))?;
            let w: Vec<usize> = which(t.d, t.selection, input)?.into_iter().filter(|&i| i != path).collect();
            let made = t.d.sweep(t.hist, &w, path)?;
            Ok(json!({"ok": true, "created": ids_at(t.d, &made)}))
        }
        "cut_entities" => {
            let w = which(t.d, t.selection, input)?;
            let keep = match input["keep"].as_str() {
                Some("front") => Some(1),
                Some("back") => Some(-1),
                _ => None,
            };
            done(t.d.trim(t.hist, &w, need_point(input, "base")?, need_point(input, "normal")?, keep)?)
        }
        "stretch_entities" => {
            let w = which(t.d, t.selection, input)?;
            let n = t.d.stretch(t.hist, &w, need_point(input, "base")?, need_point(input, "axis")?, need(input, "distance")?)?;
            done(format!("{n} stretched"))
        }
        "weld_meshes" => {
            let w = which(t.d, t.selection, input)?;
            let r = t.d.weld(t.hist, &w, input["distance"].as_f64().unwrap_or(0.001), input["join"] != json!(false))?;
            t.selection.clear();
            done(format!("{} vertices welded", r.welded))
        }
        "subdivide_mesh" => {
            let w = which(t.d, t.selection, input)?;
            let n = t.d.subdivide(t.hist, &w, input["levels"].as_u64().unwrap_or(1).clamp(1, 5) as usize)?;
            done(format!("{} subdivided", n.len()))
        }
        "paint_faces" => {
            let w = which(t.d, t.selection, input)?;
            let mut name = input["finish"].as_str().ok_or("finish is missing")?.to_string();
            if !name.is_empty() {
                let at = ai_design::finish_at(t, &name, false)?;
                name = t.d.project.finishes[at].name.clone();
            }
            if input["at"].is_array() {
                let faces: Vec<(usize, usize)> = w.iter().flat_map(|&i| faces_at(t.d, i, &input["at"]).into_iter().map(move |f| (i, f))).collect();
                let n = t.d.paint_faces(t.hist, &faces, &name);
                done(format!("{n} faces painted"))
            } else {
                let r = t.d.paint_on(t.hist, &w, &name);
                done(format!("{} faces painted", r.faces))
            }
        }
        "select_entities" => {
            if input["none"] == json!(true) {
                t.selection.clear();
                return done("0 selected".into());
            }
            let corners: Vec<DVec3> = input["box"].as_array().into_iter().flatten().filter_map(point).collect();
            let found = if let [a, b] = corners[..] {
                let (lo, hi) = (a.min(b), a.max(b));
                let crossing = input["crossing"] == json!(true);
                let fits = |e: &Entity| {
                    let (l, h) = entity_box(e);
                    if crossing {
                        l.cmple(hi).all() && h.cmpge(lo).all()
                    } else {
                        l.cmpge(lo - 1e-9).all() && h.cmple(hi + 1e-9).all()
                    }
                };
                t.d.entities().iter().enumerate().filter(|(_, e)| fits(e)).map(|(i, _)| i).collect()
            } else {
                which(t.d, &[], input)?
            };
            match input["mode"].as_str() {
                Some("add") => t.selection.extend(found.iter().filter(|i| !t.selection.contains(i)).copied().collect::<Vec<_>>()),
                Some("remove") => t.selection.retain(|i| !found.contains(i)),
                _ => *t.selection = found,
            }
            done(format!("{} selected", t.selection.len()))
        }
        "explode_entities" => {
            let w = which(t.d, t.selection, input)?;
            let (made, n) = t.d.explode(t.hist, &w)?;
            t.selection.clear();
            Ok(json!({"ok": true, "created": ids_at(t.d, &made), "modified": n}))
        }
        "loop_cut" => {
            let i = one(t.d, t.selection, input)?;
            let cuts = input["cuts"].as_u64().unwrap_or(1).clamp(1, 100) as usize;
            let at = input["t"].as_f64().unwrap_or(0.5);
            let (a, b) = match (point(&input["a"]), point(&input["b"])) {
                (Some(a), Some(b)) => (a, b),
                _ => t.d.loop_preview(i, need_point(input, "at")?, cuts, at).ok_or("No edge there to cut across")?.0,
            };
            t.d.loop_cut(t.hist, i, a, b, cuts, at)?;
            done("Cut".into())
        }
        "divide_entities" => {
            let w = which(t.d, t.selection, input)?;
            if input["at"].is_array() {
                return done(t.d.cut_curve(t.hist, w[0], need_point(input, "at")?, None)?);
            }
            // by id: the indices move as each curve is used up
            let mut meshes = 0;
            let mut problems = Vec::new();
            for id in ids_at(t.d, &w) {
                let i = index(t.d, &id)?;
                match draw::divide_by(t.d, t.hist, i, input["keep"] == json!(true)) {
                    Ok(_) => meshes += 1,
                    Err(e) => problems.push(e),
                }
            }
            t.selection.clear();
            if meshes == 0 {
                return Err(problems.join("; "));
            }
            done(format!("{meshes} faces divided"))
        }
        "break_entities" => {
            let i = one(t.d, t.selection, input)?;
            let p: Vec<DVec3> = input["at"].as_array().into_iter().flatten().filter_map(point).collect();
            let [a, b] = p[..] else { return Err("at is two points".into()) };
            done(t.d.cut_curve(t.hist, i, a, Some(b))?)
        }
        "array_path" => {
            let path = index(t.d, input["path"].as_str().unwrap_or(""))?;
            let w: Vec<usize> = which(t.d, t.selection, input)?.into_iter().filter(|&i| i != path).collect();
            let n = input["n"].as_u64().unwrap_or(0).clamp(0, 500) as u32;
            if n < 2 || w.is_empty() {
                return Err("Give what to copy, and n of 2 or more".into());
            }
            let (pts, closed) = sumi_geom::imprint::curve_points(&t.d.entities()[path]).ok_or("The path must be a line, a polyline or a spline")?;
            let ms = ed::along_path(&pts, closed, n, input["distance"].as_f64().unwrap_or(0.0), point(&input["base"]), input["align"] != json!(false))?;
            let o = ed::array(t.d, t.hist, &w, &ms);
            Ok(outcome(t.d, o))
        }
        "transform_asset" => {
            use se_core::own::{self, Own};
            let w = which(t.d, t.selection, input)?;
            let axis = |k: &str| input[k].as_str().and_then(own::axis);
            let what = if let Some(a) = axis("rotate") {
                Own::Rotate(a, need(input, "angle")?)
            } else if let Some(a) = axis("mirror") {
                Own::Mirror(a)
            } else if let Some(s) = point(&input["scale"]) {
                Own::Scale(s.to_array())
            } else {
                Own::Move(need_point(input, "move")?.to_array())
            };
            let o = t.d.own(t.hist, &w, what, input["keep"] == json!(true))?;
            Ok(outcome(t.d, o))
        }
        "fit_nurbs" => {
            let i = one(t.d, t.selection, input)?;
            let faces = faces_at(t.d, i, &input["at"]);
            let density = input["density"].as_u64().unwrap_or(8).clamp(4, 40) as usize;
            let (at, message) = t.d.nurbs_fit(t.hist, i, &faces, density, input["replace"] == json!(true))?;
            t.selection.clear();
            Ok(json!({"ok": true, "created": ids_at(t.d, &[at]), "message": message}))
        }
        "control_points" => {
            let i = one(t.d, t.selection, input)?;
            let (p, along) = se_core::nurbs::control_points(&t.d.entities()[i]);
            if p.is_empty() {
                return Err("That is not a NURBS surface".into());
            }
            Ok(json!({"ok": true, "per_row": along, "points": p.iter().map(|p| p.to_array().map(round)).collect::<Vec<_>>()}))
        }
        "set_control_point" => {
            let i = one(t.d, t.selection, input)?;
            let k = input["index"].as_u64().ok_or("index is missing")? as usize;
            t.d.move_control_point(t.hist, i, k, need_point(input, "to")?)?;
            done("Moved".into())
        }
        "measure_angle" => {
            let p: Vec<DVec3> = input["points"].as_array().into_iter().flatten().filter_map(point).collect();
            let [a, v, b] = p[..] else { return Err("points is [a, vertex, b]".into()) };
            let angle = se_core::measure::angle(a, v, b).ok_or("Two of the points are the same")?;
            Ok(json!({"ok": true, "degrees": round(angle)}))
        }
        "measure_area" => {
            let w = which(t.d, t.selection, input)?;
            let mut area = 0.0;
            for &i in &w {
                let (faces, _) = sumi_geom::imprint::mesh_of(&t.d.entities()[i]);
                area += faces_at(t.d, i, &input["at"]).iter().map(|&f| sumi_geom::imprint::polygon_area(&faces[f])).sum::<f64>();
            }
            Ok(json!({"ok": true, "area": round(area)}))
        }
        "set_drawing_plane" => {
            *t.plane = Plane::parse(input["plane"].as_str().unwrap_or("")).ok_or("plane is XZ, XY or YZ")?;
            done(format!("Drawing plane {}", t.plane.name()))
        }
        "measure_distance" => {
            let pts: Vec<DVec3> = input["points"].as_array().into_iter().flatten().filter_map(point).collect();
            if pts.len() < 2 {
                return Err("points needs two or more [x, y, z]".into());
            }
            Ok(json!({"ok": true, "length": round(se_core::measure::length(&pts)), "segments": se_core::measure::segments(&pts).into_iter().map(round).collect::<Vec<_>>()}))
        }
        "undo" => {
            if !t.hist.undo(t.d) {
                return Err("Nothing to undo".into());
            }
            t.selection.clear();
            done("Undone".into())
        }
        "redo" => {
            if !t.hist.redo(t.d) {
                return Err("Nothing to redo".into());
            }
            done("Done again".into())
        }
        _ => ai_design::run(t, tool, input).unwrap_or_else(|| Err(format!("No tool {tool} in this version"))),
    }
}

/// Runs one step: `{"ok": true, ...}`, or `{"ok": false, "error": ...}`.
pub fn run(t: &mut Session, tool: &str, input: &Value) -> Value {
    let r = run_tool(t, tool, input).unwrap_or_else(|e| json!({"ok": false, "error": e}));
    // indices move when entities go: what is selected stays inside
    let n = t.d.entities().len();
    t.selection.retain(|&i| i < n);
    r
}

/// A step's result in a line.
pub fn summary(r: &Value) -> String {
    if r["ok"] != json!(true) {
        return r["error"].as_str().unwrap_or("failed").to_string();
    }
    if let Some(m) = r["message"].as_str() {
        return m.to_string();
    }
    let mut parts = Vec::new();
    for (key, word) in [("created", "created"), ("entities", "listed"), ("layers", "layers"), ("scenes", "scenes"), ("assets", "assets"), ("people", "people")] {
        if let Some(a) = r[key].as_array().filter(|a| !a.is_empty()) {
            parts.push(format!("{} {word}", a.len()));
        }
    }
    if let Some(n) = r["modified"].as_u64().or_else(|| r["modified"].as_array().map(|a| a.len() as u64)).filter(|n| *n > 0) {
        parts.push(format!("{n} modified"));
    }
    if let Some(p) = r["problems"].as_str() {
        parts.push(p.to_string());
    }
    if parts.is_empty() {
        "done".into()
    } else {
        parts.join(", ")
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn design() -> Design {
        let empty = Path::new(env!("CARGO_MANIFEST_DIR")).join("../se-core/tests/data/empty.sumi-proj");
        Design::load(&empty, &sumi_file::library::defaults()).unwrap()
    }

    #[test]
    fn a_script_draws_edits_and_is_one_undo() {
        let mut d = design();
        let (mut hist, mut sel, mut plane) = (History::default(), Vec::new(), Plane::XZ);
        let (mut scene, env) = (0, Env::default());
        let mut t = Session { d: &mut d, hist: &mut hist, selection: &mut sel, plane: &mut plane, scene: &mut scene, env: &env };
        let n0 = t.d.entities().len();
        let r = run(&mut t, "set_layer", &json!({"name": "TABLE", "create": true, "current": true}));
        assert_eq!(r["ok"], true, "{r}");
        let r = run(
            &mut t,
            "add_entities",
            &json!({"entities": [
                {"entity": "PARALLELEPIPED", "pts": [0, 0, 0, 1, 0, 0, 1, 0, 1, 0, 0, 1], "props": {"dx": 0, "dy": 1, "dz": 0}},
                {"entity": "CILINDER", "pts": [0.5, 0, 0.5], "props": {"radius": 0.2, "dx": 0, "dy": 2, "dz": 0}},
                {"entity": "LINE", "pts": [0, 0, 0, 1, 0, 0]},
                {"entity": "TEXT", "pts": [0, 2, 0], "props": {"text": "Hi", "height": 0.2}},
                {"entity": "CIRCLE", "pts": [0, 0, 0]}
            ]}),
        );
        let ids = strings(&r["created"]);
        assert_eq!(ids.len(), 4, "{r}");
        assert!(r["problems"].as_str().unwrap().contains("CIRCLE"));
        assert_eq!(t.d.entities()[n0].layer, "TABLE");
        let r = run(&mut t, "boolean_subtract", &json!({"ids": [ids[0]], "tools": [ids[1]]}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(t.d.entities().len(), n0 + 3);
        let r = run(&mut t, "move_entities", &json!({"ids": [ids[2]], "dz": 3}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(context(t.d, &[], Plane::XZ)["entities_from"], "model");
        assert!(run(&mut t, "push_pull_face", &json!({"ids": ["nope"], "at": [0, 0, 0], "distance": 1}))["error"].as_str().unwrap().contains("nope"));
        assert!(question(t.d, t.selection, "delete_entities", &json!({"ids": [ids[2]]})).is_some());
        hist.merge_from(0);
        assert!(hist.undo(&mut d));
        assert_eq!(d.entities().len(), n0, "the whole request goes in one undo");
    }

    #[test]
    fn every_tool_has_a_schema_and_is_run() {
        let mut d = design();
        let (mut hist, mut sel, mut plane) = (History::default(), Vec::new(), Plane::XZ);
        let (mut scene, env) = (0, Env::default());
        let mut t = Session { d: &mut d, hist: &mut hist, selection: &mut sel, plane: &mut plane, scene: &mut scene, env: &env };
        let s = schemas();
        for tool in s.as_array().unwrap() {
            if crate::app::ai_app::TOOLS.iter().any(|x| Some(x.0) == tool["name"].as_str()) {
                continue;
            }
            let name = tool["name"].as_str().unwrap();
            let r = run(&mut t, name, &json!({}));
            assert!(!r["error"].as_str().unwrap_or("").starts_with("No tool"), "{name} is not run");
        }
    }
}
