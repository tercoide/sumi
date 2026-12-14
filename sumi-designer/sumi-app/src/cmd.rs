//! Commands (`Cmd.module`): what the assistant and a script run on the design, with JSON arguments and replies as
//! Gambas gives them (`ok`, `created`, `modified`, `deleted`, `error` and each command's own).

use glam::{DMat4, DVec3};
use serde_json::{json, Map, Value};
use sumi_file::data::ElementData;
use sumi_file::Entity;

use super::App;
use crate::tools::Change;

/// The commands this program runs, with a line of help each (`Cmd.List`)
pub const LIST: &[(&str, &str)] = &[
    ("INFO", "The design: models, layers, levels, floors, sections, installations, entities by type, the selection"),
    ("LAYERS", "The layers"),
    ("ENTITIES", "The entities: layer, entity (type), bbox [x0, z0, x1, z1] in plan, limit"),
    ("GET", "One entity by id, with its named properties"),
    ("ADD", "Adds entity or entities ({entity, pts, props, layer}), one undo step"),
    ("DELETE", "Deletes ids, one undo step"),
    ("MOVE", "Moves ids by delta [dx, dy, dz]"),
    ("COPY", "Copies ids by delta [dx, dy, dz]"),
    ("ROTATE", "Turns ids by angle (degrees) around the vertical through center [x, y, z]"),
    ("SCALE", "Scales ids by factor from center"),
    ("MIRROR", "Mirrors ids about the vertical plane through p1 and p2 (copy=true keeps the originals)"),
    ("SET", "Sets props {name: value}, layer or color of ids"),
    ("UNDO", "Undoes the last step"),
    ("REDO", "Redoes it"),
    ("ELECTRICAL", "Boxes, conduits, what each apartment lacks, tube totals, the low-current systems"),
    ("PLUMBING", "Fixtures, ducts, pipes, what is missing, the consumption"),
    ("HVAC", "Units, outdoor units with their indoor ones, lines, air ducts, what is missing"),
    ("LOADS", "Each room's loads and missing typical outlets; place=room puts them"),
    ("QUANTITIES", "The bill of materials of the building or a level"),
    ("ROOM", "Rooms: list, or name with create, use, area, add / remove ids, rename, delete"),
    ("PIPE", "One pipe: from, to, system, diameter"),
    ("PIPES", "Every pipe the plumbing still needs"),
    ("CONDUIT", "One conduit or HVAC line: from, to, system, tube, diameter"),
    ("LEVEL", "A level: name, create, elevation, height, current, rename, delete"),
    ("FLOOR", "A floor: name, create, kind, storeys, height, elevation, above, rename, delete, explode"),
    ("WALLTYPE", "A wall type: name, create, kind, material, thickness, finisha, finishb, color, rename, delete"),
    ("CORETYPE", "A wall core: name, create, kind, material, thickness, mass, r, rename, delete"),
    ("FLOORTYPE", "A floor type: name, create, top, bottom, rename, delete"),
    ("OPENINGTYPE", "An opening type: name, create, kind, width, height, sill, material, u, mass, rename, delete"),
    ("OPENING", "An opening of a wall: id, type, at, sill, index, remove"),
    ("SECTION", "A section: name, create, shape, b, h, tw, tf, points, material, current, rename, delete"),
    ("MATERIAL", "A material: name, create, category, density, conductivity, specificheat, texture, color, e, g, strength"),
    ("COAT", "A coat: name, create, kind, material, thickness, texture, color, rename, delete"),
    ("FINISH", "A finish: name, create, layers, rename, delete"),
    ("DESTINATION", "A destination: name, create, p, rename, delete"),
    ("WIRING", "The power wiring: circuits, boards, feeders, dwellings, building, cable; build, fit"),
    ("CIRCUIT", "A circuit: name, create, kind, board, add, remove, breaker, section, delete"),
    ("LAYER", "A layer: name, create, color, visible, frozen, locked, current"),
    ("SUPPORT", "Nodes' restraints: ids, at or level; kind (free, pinned, fixed) or ux..rz"),
    ("STAIRS", "The stairs and their problems"),
    ("LIFTS", "The lifts and their problems"),
    ("TERRAIN", "The terrain and the earthworks"),
    ("STRUCTURE", "The structural model: levels, materials, sections, nodes, members, slabs, footings"),
    ("BATHROOM", "A bathroom in a row against a wall: wall and along, or at; side, bidet, area"),
    ("TRACE", "The shortest way through the networks from ids (from) to to (ids, board, main) or all they reach; view"),
    ("GRILLAGE", "A ribbed or waffle slab on four columns: ids or pts, type, direction, count or spacing, width, height, thickness, material"),
    ("ARRAY", "Copies ids in rows: nx, ny, nz along X, Y (up), Z, spaced dx, dy, dz; one undo step"),
    ("ARRAYPOLAR", "Copies ids around the axis through base (axis, default the plane's normal): n items, angle between them (default 360/n), rotate"),
    ("STRETCH", "Cuts ids at the plane through base square to the direction (to, or axis and distance): what is beyond moves and the cut is extruded; negative removes a strip"),
    ("PAINT", "Gives faces of meshes a finish: ids, finish (empty removes it), at (the face nearest each point; default all faces) or faces [[id, index], ...]; one undo step"),
    ("PLANE", "The drawing plane: plane XZ (the ground), XY or YZ"),
    ("REVOLVE", "Turns profiles (ids) around an axis: base, to or axis (default the plane's normal), angle (360), segments; a MESH each"),
    ("SWEEP", "Moves profiles (ids) along path (an id): base, align (yes); a MESH each"),
    ("PUSHPULL", "Moves a face of a MESH (id; the face nearest at) distance m along its outward normal: stretching, or with new walls"),
    ("DIVIDE", "Imprints curves (ids) on the mesh face they lie on: a closed one inside it, an open one from edge to edge; keep leaves the curve"),
    ("BREAK", "As DIVIDE, then removes the inside (closed; through: a hole to the other side) or the side holding side=x,y,z"),
    ("DISTANCE", "The length of each segment between points, the total and the delta; changes nothing"),
    ("ANGLE", "The angle at the vertex of three points, or between the faces of two ids nearest the points at; changes nothing"),
    ("AREA", "The surface of each id (or the face nearest its point in at), and the total; changes nothing"),
    ("VIEW", "A view of anything: ids and filters (types, levels, rooms, parts, where), ghost, title, mode; close"),
    ("ARRAYPATH", "Copies ids along path (an id: line, polyline, circle, arc): n items, distance apart (default spread over it), base, align"),
    ("CUT", "Cuts ids by the plane through base with normal: meshes (capped), lines, polylines; keep both, front or back, or side=x,y,z"),
    ("OFFSET", "A copy of ids grown by distance (negative shrinks): meshes, flat lines and polylines (circles become polylines); shell hollows a MESH; side for curves"),
    ("FILLET", "Rounds an edge of a MESH (id): radius, and the edge a and b, or at (the nearest edge), or corner (its three edges and a sphere)"),
    ("CHAMFER", "Bevels an edge of a MESH as FILLET, with distance"),
    ("NURBSFIT", "A NURBS surface fitted to the faces of a MESH (id): all, or those nearest at; density (8), density_v, degree (3), replace"),
    ("FIXTUREMODEL", "Real models for fixtures and HVAC units: kind=toilet file=PATH (every toilet; file=none back to the standard shape), or ids=... file=PATH (those fixtures; file=kind back to their kind's, none = standard); scale for files not in meters; alone lists them. The file is copied into the project's assets folder and the fixtures take its real size"),
    ("LIST", "These commands"),
];

/// The commands that change or copy the entities they are given (`ids`): refused on locked ones. A level's change
/// (LEVEL) still moves what is locked on it: it is the building's, not the element's
const EDITS: &[&str] = &[
    "DELETE", "MOVE", "ROTATE", "SCALE", "MIRROR", "SET", "STRETCH", "FILLET", "CHAMFER", "BREAK", "DIVIDE", "PAINT", "PUSHPULL", "FIXTUREMODEL",
    "COPY", "ARRAY", "ARRAYPOLAR", "ARRAYPATH", "OFFSET", "CUT", "NURBSFIT",
];

fn ok() -> Value {
    json!({"ok": true, "created": [], "modified": [], "deleted": []})
}

fn fail(msg: impl Into<String>) -> Value {
    json!({"ok": false, "error": msg.into(), "created": [], "modified": [], "deleted": []})
}

fn ids_of(args: &Value) -> Vec<String> {
    match &args["ids"] {
        Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|n| n.to_string()))).collect(),
        Value::String(s) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        _ => args["id"].as_str().map(|s| vec![s.to_string()]).unwrap_or_default(),
    }
}

fn vec3(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    Some(DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(0.0)))
}

/// An entity as the commands give it: its file JSON plus its named properties (`EntityToCmdJson`)
pub fn entity_json(e: &Entity) -> Value {
    let mut j = serde_json::to_value(e).unwrap_or(Value::Null);
    let props = crate::props::all(e);
    if !props.is_empty() {
        j["props"] = Value::Object(props);
    }
    j
}

impl App {
    /// Runs a command; its reply
    pub fn cmd(&mut self, name: &str, args: &Value) -> Value {
        if self.doc.is_none() {
            return fail("No design open");
        }
        let name = name.to_uppercase();
        // what is locked is not changed by any command (the selection never holds it)
        if EDITS.contains(&name.as_str()) {
            let ids = ids_of(args);
            if let Some(d) = &self.doc {
                let locked: Vec<&str> = d.entities().iter().enumerate().filter(|(i, e)| ids.contains(&e.id) && self.entity_locked(*i)).map(|(_, e)| e.id.as_str()).collect();
                if !locked.is_empty() {
                    return fail(format!("Locked, not changed: {} (unlock its part in Parts)", locked.join(", ")));
                }
            }
        }
        match name.as_str() {
            "INFO" => self.cmd_info(),
            "LAYERS" => self.cmd_layers(),
            "ENTITIES" => self.cmd_entities(args),
            "GET" => self.cmd_get(args),
            "ADD" => self.cmd_add(args),
            "DELETE" => self.cmd_delete(args),
            "MOVE" | "COPY" | "ROTATE" | "SCALE" | "MIRROR" => self.cmd_transform(&name, args),
            "SET" => self.cmd_set(args),
            "UNDO" | "REDO" => {
                let d = self.doc.as_mut().unwrap();
                let done = if name == "UNDO" { self.history.undo(d) } else { self.history.redo(d) };
                self.selection.clear();
                self.mark_all();
                if done { ok() } else { fail(format!("Nothing to {}", name.to_lowercase())) }
            }
            "ELECTRICAL" => self.cmd_electrical(args),
            "PLUMBING" => self.cmd_plumbing(args),
            "HVAC" => self.cmd_hvac(),
            "LOADS" => self.cmd_loads(args),
            "QUANTITIES" => self.cmd_quantities(args),
            "ROOM" => self.cmd_room(args),
            "PIPE" => self.cmd_pipe(args),
            "PIPES" => {
                let d = self.doc.as_mut().unwrap();
                let (new, skipped) = crate::tools::connect_plumbing(d);
                let ids: Vec<String> = new.iter().map(|e| e.id.clone()).collect();
                if !new.is_empty() {
                    crate::tools::append(d, &mut self.history, new);
                    self.mark_all();
                }
                let mut r = ok();
                r["created"] = json!(ids);
                r["skipped"] = json!(skipped);
                r
            }
            "CONDUIT" => self.cmd_conduit(args),
            "WALLTYPE" | "CORETYPE" | "FLOORTYPE" | "OPENINGTYPE" | "OPENING" | "SECTION" | "MATERIAL" | "COAT" | "FINISH" | "DESTINATION" | "LEVEL" | "FLOOR" | "WIRING" | "CIRCUIT" => {
                self.cmd_table(&name, args).unwrap_or_else(|| fail("?"))
            }
            "ARRAY" | "ARRAYPOLAR" | "ARRAYPATH" => self.cmd_array(&name, args),
            "STRETCH" => self.cmd_more("STRETCH", args).unwrap_or_else(|| fail("?")),
            "VIEW" => {
                let out = self.ai_run("special_view", args);
                let mut r = serde_json::from_str::<Value>(&out).unwrap_or(json!({}));
                r["ok"] = json!(true);
                r["message"] = json!(out);
                r
            }
            "FIXTUREMODEL" | "NURBSFIT" | "FILLET" | "CHAMFER" | "OFFSET" | "CUT" | "DISTANCE" | "ANGLE" | "AREA" | "PAINT" | "PLANE" | "REVOLVE" | "SWEEP" | "PUSHPULL" | "DIVIDE" | "BREAK" | "LAYER" | "SUPPORT" | "STAIRS" | "LIFTS" | "TERRAIN" | "STRUCTURE" | "BATHROOM" | "TRACE" | "GRILLAGE" => self.cmd_more(&name, args).unwrap_or_else(|| fail("?")),
            "LIST" => json!({"ok": true, "commands": LIST.iter().map(|(n, h)| json!({"name": n, "help": h})).collect::<Vec<_>>()}),
            _ => fail(format!("Unknown command {name}")),
        }
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        self.doc.as_ref()?.entities().iter().position(|e| e.id == id)
    }

    fn cmd_info(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        let p = &d.project;
        let ents = d.entities();
        let mut by_type: Map<String, Value> = Map::new();
        let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        for e in ents {
            *by_type.entry(e.entity.clone()).or_insert(json!(0)) = json!(by_type.get(&e.entity).and_then(Value::as_i64).unwrap_or(0) + 1);
            for q in e.points() {
                lo = lo.min(DVec3::from(q));
                hi = hi.max(DVec3::from(q));
            }
        }
        let sel: Vec<&str> = self.selection.iter().take(50).filter_map(|&i| ents.get(i).map(|e| e.id.as_str())).collect();
        let count = |g: &str| ents.iter().filter(|e| e.entity == g && !e.id.contains('~')).count();
        json!({
            "ok": true,
            "file": d.path.as_ref().map(|x| x.display().to_string()).unwrap_or_default(),
            "units": "meters",
            "up_axis": "Y",
            "layer_names": p.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>(),
            "levels": p.levels.iter().map(|l| json!({"name": l.name, "elevation": l.elevation, "height": l.height})).collect::<Vec<_>>(),
            "floors": p.floors.iter().map(|f| json!({"name": f.name, "kind": f.kind, "levels": f.levels})).collect::<Vec<_>>(),
            "section_names": p.sections.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
            "current": {"level": p.current.level, "section": p.current.section, "beam_section": p.current.beam_section, "column_material": p.current.column_material, "beam_material": p.current.beam_material},
            "installations": {
                "rooms": p.rooms.len(),
                "boxes": count("ELECBOX"), "conduits": count("CONDUIT"),
                "fixtures": count("PLUMBFIX"), "ducts": count("DUCT"), "pipes": count("PIPE"), "air_ducts": count("AIRDUCT"),
                "circuits": crate::app::wiring::circuits_of(p).len(),
            },
            "entity_count": ents.len(),
            "by_type": by_type,
            "extents3d": if lo.x <= hi.x { json!([lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]) } else { Value::Null },
            "selection": {"count": self.selection.len(), "ids": sel},
            "can_undo": self.history.can_undo(),
            "can_redo": self.history.can_redo(),
        })
    }

    fn cmd_layers(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        json!({"ok": true, "layers": d.project.layers.iter().map(|l| json!({"name": l.name, "color": l.colour, "visible": l.visible, "locked": l.locked})).collect::<Vec<_>>()})
    }

    fn cmd_entities(&self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let limit = args["limit"].as_u64().unwrap_or(1000) as usize;
        let bbox: Option<Vec<f64>> = args["bbox"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect());
        if bbox.as_ref().is_some_and(|b| b.len() != 4) {
            return fail("bbox must be [x0, z0, x1, z1]");
        }
        let mut list = Vec::new();
        let mut n = 0;
        for e in d.entities() {
            if args["layer"].as_str().is_some_and(|l| e.layer != l) || args["entity"].as_str().is_some_and(|g| !e.entity.eq_ignore_ascii_case(g)) {
                continue;
            }
            if let Some(b) = &bbox {
                let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
                for q in e.points() {
                    lo = (lo.0.min(q[0]), lo.1.min(q[2]));
                    hi = (hi.0.max(q[0]), hi.1.max(q[2]));
                }
                if hi.0 < b[0] || lo.0 > b[2] || hi.1 < b[1] || lo.1 > b[3] {
                    continue;
                }
            }
            n += 1;
            if list.len() < limit {
                list.push(entity_json(e));
            }
        }
        json!({"ok": true, "entities": list, "count": n})
    }

    fn cmd_get(&self, args: &Value) -> Value {
        let id = args["id"].as_str().map(String::from).or_else(|| ids_of(args).first().cloned()).unwrap_or_default();
        match self.index_of(&id) {
            Some(i) => json!({"ok": true, "entity": entity_json(&self.doc.as_ref().unwrap().entities()[i])}),
            None => fail(format!("No entity {id}")),
        }
    }

    /// `ADD`: every entity validated first, then all added in one undo step
    fn cmd_add(&mut self, args: &Value) -> Value {
        let mut list: Vec<Value> = Vec::new();
        if args["entity"].is_object() {
            list.push(args["entity"].clone());
        }
        if let Some(a) = args["entities"].as_array() {
            list.extend(a.iter().cloned());
        }
        if list.is_empty() {
            return fail("ADD needs entity or entities");
        }
        // "p": x, y pairs at z = 0 for 2D entities (dimensions use it), x, y, z for 3D ones; made "pts" here
        for c in &mut list {
            if c["pts"].is_null() {
                if let Some(a) = c["p"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()) {
                    let g = c["entity"].as_str().unwrap_or("").to_uppercase();
                    let pts: Vec<f64> = if sumi_geom::elements::is_reference(&g) { a.chunks(2).flat_map(|q| [q[0], q.get(1).copied().unwrap_or(0.0), 0.0]).collect() } else { a };
                    c["pts"] = json!(pts);
                }
            }
            if let Some(o) = c.as_object_mut() {
                o.remove("p");
            }
        }
        let mut new: Vec<Entity> = Vec::new();
        for c in &list {
            let Some(g) = c["entity"].as_str().map(str::to_uppercase) else { return fail("Each entity needs its type (entity)") };
            let props = c["props"].as_object().cloned().unwrap_or_default();
            // the points: pts (x, y, z triplets), or p (x, y pairs at z = 0... for 3D entities x, y, z)
            let pts: Vec<f64> = c["pts"].as_array().or_else(|| c["p"].as_array()).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            let d = self.doc.as_mut().unwrap();
            // special cases that need a way or a place found
            match g.as_str() {
                "CONDUIT" | "PIPE" => {
                    let (Some(a), Some(b)) = (props.get("from").and_then(Value::as_str), props.get("to").and_then(Value::as_str)) else {
                        return fail(format!("A {g} needs from and to"));
                    };
                    let (Some(ia), Some(ib)) = (d.entities().iter().position(|e| e.id == a), d.entities().iter().position(|e| e.id == b)) else {
                        return fail(format!("Unknown from or to: {a}, {b}"));
                    };
                    let num = |k: &str, dflt: f64| props.get(k).and_then(Value::as_f64).unwrap_or(dflt);
                    let txt = |k: &str, dflt: &str| props.get(k).and_then(Value::as_str).unwrap_or(dflt).to_string();
                    let r = if g == "PIPE" {
                        crate::tools::pipe(d, ia, ib, &txt("system", "cold"), num("diameter", 0.0))
                    } else {
                        crate::tools::conduit(d, ia, ib, &txt("system", "power"), &txt("tube", "pvc"), num("diameter", 20.0))
                    };
                    match r {
                        Ok(v) => new.extend(v),
                        Err(e) => return fail(e),
                    }
                    continue;
                }
                "ELECBOX" | "PLUMBFIX" if pts.len() >= 3 && props.get(if g == "ELECBOX" { "host" } else { "wall" }).and_then(Value::as_str).is_none_or(str::is_empty) => {
                    // no host: the wall nearest the point (as the tools do)
                    let p = DVec3::new(pts[0], pts[1], pts[2]);
                    let level = d.levels.iter().rposition(|l| l.elevation <= p.y + 0.01).unwrap_or(0);
                    let kind = props.get("kind").and_then(Value::as_str).unwrap_or(if g == "ELECBOX" { "outlet" } else { "toilet" }).to_string();
                    let r = if g == "ELECBOX" {
                        let sys = props.get("system").and_then(Value::as_str).unwrap_or("power").to_string();
                        crate::tools::elec_box(d, level, p, &kind, &sys)
                    } else {
                        crate::tools::fixture(d, level, p, &kind)
                    };
                    let mut v = match r {
                        Ok(v) => v,
                        Err(e) => return fail(e),
                    };
                    for e in &mut v {
                        for (k, val) in &props {
                            if matches!(k.as_str(), "kind" | "system" | "host" | "wall") {
                                continue;
                            }
                            if let Err(why) = crate::props::set(e, k, val, false) {
                                return fail(why);
                            }
                        }
                    }
                    new.extend(v);
                    continue;
                }
                _ => {}
            }
            // an Asset placed: a mesh one by its matrix (3DAsset), a block flat (INSERT), as Gambas' ADD
            if g == "3DASSET" || g == "INSERT" {
                match placed_asset(&d.project, c, &g, &pts, &props) {
                    Ok(mut j) => {
                        j["id"] = json!(d.new_id());
                        if j["layer"].is_null() {
                            j["layer"] = json!(d.project.current.layer.clone());
                        }
                        match serde_json::from_value::<Entity>(j) {
                            Ok(e) => new.push(e),
                            Err(e) => return fail(format!("Can't create {g}: {e}")),
                        }
                    }
                    Err(why) => return fail(why),
                }
                continue;
            }
            // any other: its type, points and properties (the defaults for those not given)
            // sumi-e's solids: built from their values, then a plain MESH of faces (nothing else is kept)
            let pts_in: Vec<DVec3> = c["pts"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default().chunks_exact(3).map(|q| DVec3::new(q[0], q[1], q[2])).collect();
            if let Some(solid) = sumi_geom::solids::Solid::from_json(&g, &pts_in, &props, self.plane) {
                let faces = solid.faces();
                if faces.is_empty() {
                    return fail(format!("{g}: no solid with these values"));
                }
                let mut j = json!({"entity": "MESH", "id": d.new_id(), "pts": c["pts"].clone(),
                    "faces": faces.iter().map(|f| f.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()});
                j["layer"] = if c["layer"].is_null() { json!(d.project.current.layer.clone()) } else { c["layer"].clone() };
                match serde_json::from_value::<Entity>(j) {
                    Ok(e) => new.push(e),
                    Err(e) => return fail(format!("Can't create {g}: {e}")),
                }
                continue;
            }
            let Some(el) = sumi_file::data::ElementData::new(&g) else {
                let drawing = ["LINE", "POLYLINE", "LWPOLYLINE", "CIRCLE", "ARC", "ELLIPSE", "SPLINE", "POINT", "TEXT", "RECTANGLE", "POLYGON", "3DFACE", "MESH", "NURBSSURFACE", "DIMENSION_LINEAR", "DIMENSION_ALIGNED"];
                if !sumi_file::entity::is_2d_class(&g) && !drawing.contains(&g.as_str()) {
                    return fail(format!("Unknown entity type {g}"));
                }
                // a drawing entity: as given
                let mut j = c.clone();
                j["entity"] = json!(g);
                j["id"] = json!(d.new_id());
                if j["layer"].is_null() {
                    j["layer"] = json!(d.project.current.layer.clone());
                }
                if let Some(o) = j.as_object_mut() {
                    o.remove("props");
                }
                match serde_json::from_value::<Entity>(j) {
                    Ok(mut e) => {
                        // a drawing entity's values by name (text, height, radius, closed...): its typed data
                        if let Some(mut dr) = e.drawing() {
                            for (k, v) in &props {
                                if let Err(x) = dr.set(k, v) {
                                    return fail(format!("{g}: {x}"));
                                }
                            }
                            e.set_drawing(&dr);
                        }
                        new.push(e)
                    }
                    Err(e) => return fail(format!("Can't create {g}: {e}")),
                }
                continue;
            };
            // a low-current device without its system: the one its kind belongs to (`LowCurrent.SystemOfKind`)
            let mut props = props;
            if g == "ELECBOX" && !props.contains_key("system") {
                if let Some(k) = props.get("kind").and_then(Value::as_str) {
                    let power = ["outlet", "special", "single", "switch", "light", "junction", "secondary", "main", "storey", "meter"];
                    if !power.contains(&k) {
                        if let Some(s) = crate::checks::LOW_SYSTEMS.iter().find(|s| crate::tools::low_kinds(s).contains(&k)) {
                            props.insert("system".into(), json!(s));
                        }
                    }
                }
            }
            let layer = c["layer"].as_str().map(String::from).unwrap_or_else(|| crate::tools::default_layer(&g).to_string());
            let points: Vec<DVec3> = pts.chunks(3).filter(|q| q.len() == 3).map(|q| DVec3::new(q[0], q[1], q[2])).collect();
            let mut e = crate::tools::base_entity(&g, &layer, d.new_id(), &points);
            e.set_element(&el);
            crate::props::apply_defaults(&mut e, &props);
            for (k, v) in &props {
                if let Err(why) = crate::props::set(&mut e, k, v, false) {
                    return fail(why);
                }
            }
            if let Some(why) = add_problem(d, &e, &g, &props) {
                return fail(why);
            }
            new.push(e);
        }
        let ids: Vec<String> = new.iter().filter(|e| e.entity != "NODE" || list.iter().any(|c| c["entity"].as_str() == Some("NODE"))).map(|e| e.id.clone()).collect();
        let d = self.doc.as_mut().unwrap();
        bring_member_materials(d, &new);
        let idx = crate::tools::append(d, &mut self.history, new);
        self.selection = idx;
        let mut r = ok();
        r["created"] = json!(ids);
        // what the syncs said of them
        let warn: Vec<String> = ids
            .iter()
            .filter_map(|id| {
                let e = d.entities().iter().find(|e| e.id == *id)?;
                let p = crate::props::get(e, "problem")?.as_str()?.to_string();
                (!p.is_empty()).then(|| format!("{id}: {p}"))
            })
            .collect();
        if !warn.is_empty() {
            r["warnings"] = json!(warn);
        }
        self.mark_all();
        r
    }

    fn cmd_delete(&mut self, args: &Value) -> Value {
        let ids = ids_of(args);
        if ids.is_empty() {
            return fail("DELETE needs ids");
        }
        let d = self.doc.as_mut().unwrap();
        let which: Vec<usize> = d.entities().iter().enumerate().filter(|(_, e)| ids.contains(&e.id)).map(|(i, _)| i).collect();
        if which.len() != ids.len() {
            let missing: Vec<&String> = ids.iter().filter(|id| !d.entities().iter().any(|e| &e.id == *id)).collect();
            return fail(format!("No entity {}", missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
        }
        crate::tools::delete(d, &mut self.history, which);
        self.selection.clear();
        self.mark_all();
        let mut r = ok();
        r["deleted"] = json!(ids);
        r
    }

    /// `MOVE`, `COPY`, `ROTATE`, `SCALE`, `MIRROR`: the entities' points through one transform, one undo step
    fn cmd_transform(&mut self, name: &str, args: &Value) -> Value {
        let mut ids = ids_of(args);
        if ids.is_empty() {
            // Gambas' `Targets`: the selection
            if let Some(d) = &self.doc {
                ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
            }
        }
        if ids.is_empty() {
            return fail(format!("{name} needs ids"));
        }
        // Gambas' names (the assistant's): dx, dy, dz; base; axis; normal; keep
        let f = |k: &str| args[k].as_f64();
        let delta = vec3(&args["delta"]).or_else(|| (f("dx").is_some() || f("dy").is_some() || f("dz").is_some()).then(|| DVec3::new(f("dx").unwrap_or(0.0), f("dy").unwrap_or(0.0), f("dz").unwrap_or(0.0))));
        let base = vec3(&args["base"]).or_else(|| vec3(&args["center"])).unwrap_or(DVec3::ZERO);
        let axis = vec3(&args["axis"]).and_then(|a| a.try_normalize()).unwrap_or(self.plane.normal());
        // an internal matrix (the arrays' copies), column major
        let given: Option<DMat4> = args["matrix"].as_array().filter(|a| a.len() == 16).map(|a| {
            let f: Vec<f64> = a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect();
            DMat4::from_cols_slice(&f)
        });
        let m = match name {
            _ if given.is_some() => given.unwrap(),
            "MOVE" | "COPY" => match delta {
                Some(v) => DMat4::from_translation(v),
                None => return fail(format!("{name} needs dx, dy, dz")),
            },
            "ROTATE" => {
                if args["angle"].is_null() {
                    return fail("ROTATE needs angle");
                }
                // counterclockwise looking from the axis' tip
                let a = args["angle"].as_f64().unwrap_or(0.0).to_radians();
                DMat4::from_translation(base) * DMat4::from_axis_angle(axis, a) * DMat4::from_translation(-base)
            }
            "SCALE" => {
                let f = args["factor"].as_f64().unwrap_or(0.0);
                if f <= 0.0 {
                    return fail("factor must be over 0");
                }
                DMat4::from_translation(base) * DMat4::from_scale(DVec3::splat(f)) * DMat4::from_translation(-base)
            }
            _ => {
                // the plane through base with that normal; or the vertical plane through p1 and p2
                let (a, n) = match (vec3(&args["normal"]), vec3(&args["p1"]), vec3(&args["p2"])) {
                    (Some(n), _, _) => (base, n),
                    (None, Some(a), Some(b)) => (a, DVec3::new(-(b.z - a.z), 0.0, b.x - a.x)),
                    _ => return fail("MIRROR needs normal (and base)"),
                };
                let Some(n) = n.try_normalize() else { return fail("The mirror plane has no direction") };
                let r = glam::DMat3::IDENTITY - 2.0 * glam::DMat3::from_cols(n * n.x, n * n.y, n * n.z);
                DMat4::from_translation(a) * DMat4::from_mat3(r) * DMat4::from_translation(-a)
            }
        };
        let copy = name == "COPY" || (name == "MIRROR" && (args["copy"].as_bool().unwrap_or(false) || args["keep"].as_bool().unwrap_or(false)));
        let d = self.doc.as_mut().unwrap();
        let which: Vec<usize> = d.entities().iter().enumerate().filter(|(_, e)| ids.contains(&e.id)).map(|(i, _)| i).collect();
        if which.is_empty() {
            return fail(format!("No entity {}", ids.join(", ")));
        }
        // each class as Gambas transforms it (sumi_cad::xform, shared with sumi-e): a mesh's faces, a 3DAsset's
        // matrix, a circle's radius...; what refuses (an INSERT) is listed as skipped
        let mut skipped = Vec::new();
        let mut kept = Vec::new();
        let mut moved: Vec<Entity> = Vec::new();
        for &i in &which {
            let mut e = d.entities()[i].clone();
            if sumi_cad::xform::transform(&mut e, &m) {
                kept.push(i);
                moved.push(e);
            } else {
                skipped.push(e.id.clone());
            }
        }
        let which = kept;
        // an attached Asset moved along with its host isn't moved again by following it
        if !copy {
            let together: Vec<String> = moved.iter().map(|e| e.id.clone()).collect();
            sumi_geom::hosting::moved_together(&mut moved, &together);
        }
        let mut r = ok();
        if !skipped.is_empty() {
            r["skipped"] = json!(skipped);
        }
        if copy {
            let mut new = Vec::new();
            for mut e in moved {
                e.id = d.new_id();
                // a copy is its own: links to nodes and hosts are found again
                if let Some(mut el) = e.element() {
                    let mut j = el.to_json();
                    for k in ["NodeI", "NodeJ", "Node1", "Node2", "Node3", "Node4", "Node", "Sign"] {
                        j.remove(k);
                    }
                    if let Some(x) = sumi_file::data::ElementData::from_json(&e.entity, &j) {
                        el = x;
                    }
                    e.set_element(&el);
                }
                new.push(e);
            }
            let created: Vec<String> = new.iter().map(|e| e.id.clone()).collect();
            let idx = crate::tools::append(d, &mut self.history, new);
            self.selection = idx;
            r["created"] = json!(created);
        } else {
            let step: Vec<Change> = which.iter().zip(moved).map(|(&i, e)| Change::Set { at: i, old: Box::new(d.entities()[i].clone()), new: Box::new(e) }).collect();
            crate::tools::apply(d, &step);
            self.history.push(step);
            r["modified"] = json!(ids);
        }
        self.mark_all();
        r
    }

    fn cmd_set(&mut self, args: &Value) -> Value {
        let mut ids = ids_of(args);
        if ids.is_empty() {
            if let Some(d) = &self.doc {
                ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
            }
        }
        if ids.is_empty() {
            return fail("SET needs ids");
        }
        let props = args["props"].as_object().cloned();
        if props.is_none() && args["layer"].is_null() && args["color"].is_null() && args["linetype"].is_null() && args["linewidth"].is_null() {
            return fail("SET needs layer, color, linetype, linewidth or props");
        }
        let d = self.doc.as_mut().unwrap();
        if let Some(l) = args["layer"].as_str() {
            if !d.project.layers.iter().any(|x| x.name == l) {
                return fail(format!("Unknown layer {l}"));
            }
        }
        let which: Vec<usize> = d.entities().iter().enumerate().filter(|(_, e)| ids.contains(&e.id)).map(|(i, _)| i).collect();
        if which.is_empty() {
            return fail(format!("No entity {}", ids.join(", ")));
        }
        // validated first: nothing half done
        let mut out = Vec::new();
        for &i in &which {
            let mut e = d.entities()[i].clone();
            if let Some(l) = args["layer"].as_str() {
                e.layer = l.to_string();
            }
            if let Some(c) = args["color"].as_i64() {
                e.color = c;
            }
            if let Some(t) = args["linetype"].as_str() {
                e.linetype = t.to_string();
            }
            if let Some(w) = args["linewidth"].as_f64() {
                e.linewidth = w as i64;
            }
            if let Some(ps) = &props {
                for (k, v) in ps {
                    if !crate::props::has(&e.entity, k) {
                        if which.iter().all(|&j| !crate::props::has(&d.entities()[j].entity, k)) {
                            return fail(format!("None of the entities has the property {k}"));
                        }
                        continue;
                    }
                    if let Err(why) = crate::props::set(&mut e, k, v, false) {
                        return fail(format!("{}: {why}", e.id));
                    }
                }
                if let Some(why) = add_problem(d, &e, &e.entity.clone(), ps) {
                    return fail(format!("{}: {why}", e.id));
                }
            }
            out.push((i, e));
        }
        bring_member_materials(d, &out.iter().map(|(_, e)| e.clone()).collect::<Vec<_>>());
        let step: Vec<Change> = out.into_iter().map(|(i, e)| Change::Set { at: i, old: Box::new(d.entities()[i].clone()), new: Box::new(e) }).collect();
        crate::tools::apply(d, &step);
        self.history.push(step);
        self.mark_all();
        let mut r = ok();
        r["modified"] = json!(ids);
        r
    }

    fn cmd_electrical(&self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let (p, ents) = (&d.project, d.entities());
        let system = args["system"].as_str().unwrap_or("");
        let level = args["level"].as_str().unwrap_or("");
        let level_of = |e: &Entity| {
            let y = e.points().next().map(|q| q[1]).unwrap_or(0.0);
            d.levels.iter().rev().find(|l| l.elevation <= y + 0.01).or(d.levels.first()).map(|l| l.name.clone()).unwrap_or_default()
        };
        let mut boxes = Vec::new();
        let mut conduits = Vec::new();
        let mut totals: Vec<(String, f64, usize, f64, i64, i64, i64)> = Vec::new();
        for e in ents {
            match e.element() {
                Some(ElementData::ElecBox(b)) => {
                    let s = if b.system.is_empty() { "power" } else { b.system.as_str() };
                    if (!system.is_empty() && s != system) || (!level.is_empty() && level_of(e) != level) {
                        continue;
                    }
                    boxes.push(json!({"id": e.id, "kind": b.kind, "system": s, "host": b.host, "side": b.side, "along": b.along, "height": b.height, "area": b.area, "level": level_of(e), "device": b.device, "power": b.power, "problem": b.problem}));
                }
                Some(ElementData::Conduit(c)) => {
                    if !system.is_empty() && c.system != system {
                        continue;
                    }
                    conduits.push(json!({"id": e.id, "from": c.from_id, "to": c.to_id, "system": c.system, "tube": c.tube, "diameter": c.diameter, "length": c.length, "curves": c.curves, "connectors": c.connectors, "couplings": c.couplings, "wires": c.wires, "fill": c.fill, "problem": c.problem}));
                    match totals.iter_mut().find(|t| t.0 == c.tube && t.1 == c.diameter) {
                        Some(t) => {
                            t.2 += 1;
                            t.3 += c.length;
                            t.4 += c.curves;
                            t.5 += c.connectors;
                            t.6 += c.couplings;
                        }
                        None => totals.push((c.tube.clone(), c.diameter, 1, c.length, c.curves, c.connectors, c.couplings)),
                    }
                }
                _ => {}
            }
        }
        let areas: Vec<Value> = crate::checks::electrical(p, ents).into_iter().map(|(a, l, m)| json!({"area": a, "level": l, "missing": m, "ready": m.is_empty()})).collect();
        let systems: Vec<Value> = crate::checks::low_report(ents)
            .into_iter()
            .map(|x| json!({"system": x.system, "title": crate::checks::low_title(&x.system), "devices": x.devices, "head": x.head, "has_head": x.has_head, "not_reached": x.not_reached, "missing": x.missing, "ready": x.missing.is_empty(), "conduits": x.conduits, "length": x.length}))
            .collect();
        json!({"ok": true, "boxes": boxes, "conduits": conduits, "areas": areas, "systems": systems,
            "tubes": totals.iter().map(|t| json!({"tube": t.0, "diameter": t.1, "conduits": t.2, "length": (t.3 * 1e4).round() / 1e4, "curves": t.4, "connectors": t.5, "couplings": t.6})).collect::<Vec<_>>()})
    }

    fn cmd_plumbing(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        // the system's setup and the consumption table
        let setup = d.project.plumbing.get_or_insert_with(|| json!({"supply": "top", "hot_water": "individual", "sewage": "network", "distribution": "ceiling", "bidet": false}));
        let mut changed = false;
        for k in ["supply", "hot_water", "sewage", "distribution"] {
            let v = args[k].as_str().or_else(|| if k == "hot_water" { args["hotwater"].as_str() } else { None });
            if let Some(v) = v {
                setup[k] = json!(v);
                changed = true;
            }
        }
        if let Some(b) = args["bidet"].as_bool() {
            setup["bidet"] = json!(b);
            changed = true;
        }
        if let Some(u) = args["use"].as_str() {
            if let Some(rows) = setup["consumption"].as_array_mut() {
                let Some(r) = rows.iter_mut().find(|r| r["use"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(u))) else { return fail(format!("Unknown use {u}")) };
                if let Some(c) = args["count"].as_f64() {
                    r["count"] = json!(c);
                }
                if let Some(l) = args["liters"].as_f64() {
                    r["liters"] = json!(l);
                }
                changed = true;
            }
        }
        if changed {
            d.dirty = true;
            d.revision += 1;
        }
        let (p, ents) = (&d.project, d.entities());
        let pr = crate::pipes::PipeRouter::new(p, ents);
        let mut skipped = Vec::new();
        let plan = pr.plan(&mut skipped);
        let list = |g: &str| -> Vec<Value> { ents.iter().filter(|e| e.entity == g && !e.id.contains('~')).map(|e| { let mut j = Value::Object(crate::props::all(e)); j["id"] = json!(e.id); j }).collect() };
        let (top, bottom) = crate::checks::reserve(p);
        json!({"ok": true, "setup": p.plumbing, "fixtures": list("PLUMBFIX"), "ducts": list("DUCT"), "pipes": list("PIPE"),
            "missing": crate::checks::plumbing(p, ents), "reserve": {"top": top, "bottom": bottom},
            "pipes_missing": plan.iter().map(|c| format!("{} from {} to {}", crate::pipes::system_title(&c.system), c.from, c.to)).chain(skipped).collect::<Vec<_>>()})
    }

    fn cmd_hvac(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        let ents = d.entities();
        let units: Vec<Value> = ents
            .iter()
            .filter_map(|e| match e.element() {
                Some(ElementData::PlumbFix(f)) if crate::app::tabs::is_hvac_kind(&f.kind) => Some(json!({"id": e.id, "kind": f.kind, "wall": f.wall, "outdoor": f.outdoor, "power": f.power, "cooling": f.cooling, "heating": f.heating, "phases": f.phases, "problem": f.problem})),
                _ => None,
            })
            .collect();
        let lines: Vec<Value> = ents
            .iter()
            .filter_map(|e| match e.element() {
                Some(ElementData::Conduit(c)) if matches!(c.system.as_str(), "refrigerant" | "condensate" | "heating") => Some(json!({"id": e.id, "system": c.system, "from": c.from_id, "to": c.to_id, "tube": c.tube, "diameter": c.diameter, "length": c.length})),
                _ => None,
            })
            .collect();
        let air: Vec<Value> = ents
            .iter()
            .filter_map(|e| match e.element() {
                Some(ElementData::AirDuct(a)) => Some(json!({"id": e.id, "system": a.system, "shape": a.shape, "width": a.width, "height": a.height, "length": a.length, "area": a.area, "elbows": a.elbows, "cuts": a.cuts, "problem": a.problem})),
                _ => None,
            })
            .collect();
        json!({"ok": true, "units": units, "lines": lines, "air_ducts": air, "missing": crate::checks::hvac(ents)})
    }

    fn cmd_loads(&mut self, args: &Value) -> Value {
        if let Some(room) = args["place"].as_str() {
            let d = self.doc.as_mut().unwrap();
            let (new, skipped) = crate::loads::place(d, room);
            let ids: Vec<String> = new.iter().map(|e| e.id.clone()).collect();
            if !new.is_empty() {
                crate::tools::append(d, &mut self.history, new);
                if let Some(r) = d.project.rooms.iter_mut().find(|r| r.name == room) {
                    r.members.extend(ids.iter().cloned());
                }
                self.mark_all();
            }
            let mut r = ok();
            r["created"] = json!(ids);
            r["skipped"] = json!(skipped);
            return r;
        }
        if args["catalog"].as_bool().unwrap_or(false) {
            return json!({"ok": true, "catalog": crate::loads::CATALOG.iter().map(|c| json!({"device": c.0, "title": c.1, "kind": c.2, "power": c.3, "phases": c.4, "height": c.5})).collect::<Vec<_>>()});
        }
        let d = self.doc.as_ref().unwrap();
        let i = crate::loads::info(&d.project, d.entities());
        json!({"ok": true,
            "rooms": i.rooms.iter().filter(|r| args["room"].as_str().is_none_or(|x| x == r.room)).map(|r| json!({"room": r.room, "use": r.usage, "area": r.area, "copies": r.copies, "loads": r.loads.iter().map(|l| json!({"id": l.0, "what": l.1, "device": l.2, "power": l.3})).collect::<Vec<_>>(), "power": r.power, "power_with_copies": r.power_with_copies, "missing": r.missing})).collect::<Vec<_>>(),
            "areas": i.areas.iter().map(|(a, w)| (a.clone(), json!(w))).collect::<Map<String, Value>>(),
            "not_in_a_room": i.loose.iter().map(|l| json!({"id": l.0, "what": l.1, "device": l.2, "power": l.3})).collect::<Vec<_>>(),
            "not_in_a_room_power": i.loose_power, "power": i.power})
    }

    fn cmd_quantities(&self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let b = crate::app::quantities::build(d, args["level"].as_str().unwrap_or(""));
        serde_json::to_value(&b).map(|mut v| {
            v["ok"] = json!(true);
            v
        }).unwrap_or_else(|e| fail(e.to_string()))
    }

    fn cmd_room(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let Some(name) = args["name"].as_str() else {
            return json!({"ok": true, "rooms": d.project.rooms.iter().map(|r| json!({"name": r.name, "use": r.usage, "area": r.area, "members": r.members})).collect::<Vec<_>>()});
        };
        let exists = d.project.rooms.iter().any(|r| r.name == name);
        if args["create"].as_bool().unwrap_or(false) {
            if exists {
                return fail(format!("Room {name} already exists"));
            }
            let mut r: sumi_file::model::Room = serde_json::from_value(json!({"Name": name})).unwrap();
            r.usage = args["use"].as_str().unwrap_or("other").into();
            d.project.rooms.push(r);
        } else if !exists {
            return fail(format!("No room {name}"));
        }
        let sel: Vec<String> = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
        let list = |v: &Value| -> Vec<String> {
            if v.as_str() == Some("selection") {
                return sel.clone();
            }
            ids_of(&json!({"ids": v}))
        };
        if args["delete"].as_bool().unwrap_or(false) {
            d.project.rooms.retain(|r| r.name != name);
            d.dirty = true;
            d.revision += 1;
            return ok();
        }
        let (add, remove) = (list(&args["add"]), list(&args["remove"]));
        let r = d.project.rooms.iter_mut().find(|r| r.name == name).unwrap();
        if let Some(u) = args["use"].as_str() {
            r.usage = u.into();
        }
        if let Some(a) = args["area"].as_str() {
            r.area = if a == "none" { String::new() } else { a.into() };
        }
        for id in add {
            if !r.members.contains(&id) {
                r.members.push(id);
            }
        }
        r.members.retain(|m| !remove.contains(m));
        if let Some(n) = args["rename"].as_str() {
            r.name = n.into();
        }
        let out = json!({"name": r.name, "use": r.usage, "area": r.area, "members": r.members});
        d.dirty = true;
        d.revision += 1;
        let mut res = ok();
        res["room"] = out;
        res
    }

    /// `PIPE` (`DoPipe`): routed as Gambas does, or along `via` (its points between the two ends)
    fn cmd_pipe(&mut self, args: &Value) -> Value {
        let props = json!({"from": args["from"], "to": args["to"], "system": args["system"], "diameter": args["diameter"]});
        let r = self.cmd_add(&json!({"entity": {"entity": "PIPE", "props": props}}));
        self.given_path(r, args, "PIPE")
    }

    /// `CONDUIT` (`DoConduit`, `DoLine`): between two boxes, or an HVAC line between two units; routed, by `route`
    /// (auto, ceiling, floor, slab, shaft) or along `via`
    fn cmd_conduit(&mut self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let find = |k: &str| args[k].as_str().map(String::from).or_else(|| args[k].as_f64().map(|f| format!("{f}"))).and_then(|id| d.entities().iter().find(|e| e.id == id).cloned());
        let (Some(a), Some(b)) = (find("from"), find("to")) else {
            return fail("CONDUIT needs from and to: the ids of two ELECBOX (or, for an HVAC line, two units)");
        };
        let route = args["route"].as_str().unwrap_or("auto").to_lowercase();
        if !["auto", "ceiling", "floor", "slab", "shaft"].contains(&route.as_str()) {
            return fail("route is auto, ceiling, floor, slab or shaft");
        }
        let line = a.entity == "PLUMBFIX" || b.entity == "PLUMBFIX";
        let given = |k: &str| args[k].as_str().filter(|s| !s.is_empty()).map(str::to_lowercase);
        let (system, tube, diameter) = if line {
            let sys = given("system").filter(|s| ["refrigerant", "condensate", "heating"].contains(&s.as_str())).unwrap_or_else(|| "refrigerant".into());
            let tube = given("tube").unwrap_or_else(|| match sys.as_str() { "condensate" => "pvc", "heating" => "pex", _ => "copper" }.into());
            let dia = args["diameter"].as_f64().unwrap_or(if sys == "refrigerant" { 12.0 } else { 20.0 });
            (sys, tube, dia)
        } else {
            // a conduit's system is its boxes' (a shared one takes the other's); low currents their usual diameter
            let sys_of = |e: &sumi_file::Entity| crate::checks::system_of(e);
            let (sa, sb) = (sys_of(&a), sys_of(&b));
            let sys = if sa == "low" { sb } else { sa };
            let kind = |e: &sumi_file::Entity| match e.element() { Some(sumi_file::data::ElementData::ElecBox(x)) => x.kind, _ => String::new() };
            let trunk = |e: &sumi_file::Entity, s: &str| { let k = kind(e); k == "pass" || k == "storey" || k == crate::checks::head_kind(s) };
            let usual = if sys == "power" { 20.0 } else if trunk(&a, &sys_of(&a)) && trunk(&b, &sys_of(&b)) { 25.0 } else { 20.0 };
            (sys, given("tube").unwrap_or_else(|| "pvc".into()), args["diameter"].as_f64().unwrap_or(usual))
        };
        let props = json!({"from": a.id, "to": b.id, "system": system, "tube": tube, "diameter": diameter});
        let r = self.cmd_add(&json!({"entity": {"entity": "CONDUIT", "props": props}}));
        if line || args["via"].is_array() || route == "auto" {
            return self.given_path(r, args, "CONDUIT");
        }
        // a route asked for: found once, then kept as given
        let d = self.doc.as_ref().unwrap();
        let path = crate::route::Router::new(&d.project, d.entities()).route(&a, &b, &route);
        match path {
            Ok(p) => self.set_path(r, &p),
            Err(why) => {
                self.cmd("UNDO", &json!({}));
                fail(why)
            }
        }
    }

    /// After a PIPE's or CONDUIT's ADD: with `via`, its path is the ends and those points, not found again
    fn given_path(&mut self, r: Value, args: &Value, what: &str) -> Value {
        let Some(via) = args["via"].as_array() else { return r };
        let mut pts = Vec::new();
        for v in via {
            let q: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            if q.len() != 3 {
                self.cmd("UNDO", &json!({}));
                return fail("via must be a list of points [[x, y, z], ...]");
            }
            pts.push(DVec3::new(q[0], q[1], q[2]));
        }
        let _ = what;
        let d = self.doc.as_ref().unwrap();
        let Some(e) = r["created"].get(0).and_then(Value::as_str).and_then(|id| d.entities().iter().find(|e| e.id == id)) else { return r };
        let ends: Vec<DVec3> = e.points().map(DVec3::from).collect();
        let (Some(&p0), Some(&p1)) = (ends.first(), ends.last()) else { return r };
        let mut path = vec![p0];
        path.extend(pts);
        path.push(p1);
        self.set_path(r, &path)
    }

    /// The new conduit's or pipe's path, kept as given (auto off), in the same undo step
    fn set_path(&mut self, r: Value, path: &[DVec3]) -> Value {
        let d = self.doc.as_mut().unwrap();
        let Some(i) = r["created"].get(0).and_then(Value::as_str).and_then(|id| d.entities().iter().position(|e| e.id == id)) else { return r };
        let mut e = d.entities()[i].clone();
        e.pts = path.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
        match e.element() {
            Some(sumi_file::data::ElementData::Conduit(mut c)) => {
                c.auto = 0;
                crate::route::derive(&mut c, path);
                e.set_element(&sumi_file::data::ElementData::Conduit(c));
            }
            Some(sumi_file::data::ElementData::Pipe(mut c)) => {
                c.auto = 0;
                crate::pipes::derive(&mut c, path);
                e.set_element(&sumi_file::data::ElementData::Pipe(c));
            }
            _ => return r,
        }
        let k = self.history.len();
        let step = vec![crate::tools::Change::Set { at: i, old: Box::new(d.entities()[i].clone()), new: Box::new(e) }];
        crate::tools::apply(d, &step);
        self.history.push(step);
        self.history.merge_from(k - 1);
        self.mark_all();
        r
    }
}

impl App {
    /// `ARRAY`, `ARRAYPOLAR` (`EntityArray`): the original is the first item; the copies in one undo step
    fn cmd_array(&mut self, name: &str, args: &Value) -> Value {
        let mut ids = ids_of(args);
        if ids.is_empty() {
            if let Some(d) = &self.doc {
                ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
            }
        }
        if ids.is_empty() {
            return fail(format!("{name} needs ids"));
        }
        let mut mats: Vec<DMat4> = Vec::new();
        if name == "ARRAY" {
            let n = |k: &str| args[k].as_u64().unwrap_or(1).max(1) as usize;
            let f = |k: &str| args[k].as_f64().unwrap_or(0.0);
            let (nx, ny, nz) = (n("nx"), n("ny"), n("nz"));
            if nx * ny * nz > 100_000 {
                return fail("At most 100000 copies");
            }
            for i in 0..nx {
                for j in 0..ny {
                    for k in 0..nz {
                        if i + j + k > 0 {
                            mats.push(DMat4::from_translation(DVec3::new(i as f64 * f("dx"), j as f64 * f("dy"), k as f64 * f("dz"))));
                        }
                    }
                }
            }
        } else if name == "ARRAYPATH" {
            let d = self.doc.as_ref().unwrap();
            let Some(pid) = args["path"].as_str().map(String::from).or_else(|| args["path"].as_f64().map(|f| format!("{f}"))) else {
                return fail("ARRAYPATH needs path: the id of a line, polyline or spline");
            };
            let Some(pe) = d.entities().iter().find(|e| e.id == pid) else { return fail(format!("No entity {pid}")) };
            ids.retain(|i| *i != pid);
            if ids.is_empty() {
                return fail("ARRAYPATH has nothing to copy besides the path");
            }
            let (path, closed) = match sumi_geom::sweep::profile_points(pe) {
                Ok(p) => p,
                Err(why) => return fail(why),
            };
            let n = args["n"].as_u64().unwrap_or(0) as usize;
            if n < 2 {
                return fail("n must be an integer >= 2");
            }
            let dist = args["distance"].as_f64().unwrap_or(0.0);
            if dist < 0.0 {
                return fail("ARRAYPATH needs distance > 0 (or none: spread over the path)");
            }
            let base = vec3(&args["base"]).unwrap_or(path[0]);
            match path_matrices(&path, closed, n, dist, base, args["align"].as_bool().unwrap_or(false), self.plane.normal()) {
                Ok(m) => mats = m,
                Err(why) => return fail(why),
            }
        } else {
            let n = args["n"].as_u64().unwrap_or(0) as usize;
            if n < 2 {
                return fail("ARRAYPOLAR needs n: 2 or more items");
            }
            let step = args["angle"].as_f64().unwrap_or(360.0 / n as f64).to_radians();
            let c = match vec3(&args["base"]).or_else(|| vec3(&args["center"])) {
                Some(c) => c,
                None => return fail("ARRAYPOLAR needs base: a point of the axis"),
            };
            let axis = vec3(&args["axis"]).and_then(|a| a.try_normalize()).unwrap_or(self.plane.normal());
            let rotate = args["rotate"].as_bool().unwrap_or(true);
            for k in 1..n {
                let r = DMat4::from_axis_angle(axis, step * k as f64);
                mats.push(if rotate {
                    DMat4::from_translation(c) * r * DMat4::from_translation(-c)
                } else {
                    // each copy only moves as the selection's center (its box's) turns
                    let d = self.doc.as_ref().unwrap();
                    let pts: Vec<DVec3> = d.entities().iter().filter(|e| ids.contains(&e.id)).flat_map(|e| e.points().map(DVec3::from)).collect();
                    let (lo, hi) = pts.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
                    let mid = if pts.is_empty() { DVec3::ZERO } else { (lo + hi) / 2.0 };
                    let moved = (DMat4::from_translation(c) * r * DMat4::from_translation(-c)).transform_point3(mid);
                    DMat4::from_translation(moved - mid)
                });
            }
        }
        let k = self.history.len();
        let mut created: Vec<Value> = Vec::new();
        for m in mats {
            let r = self.cmd_transform("COPY", &json!({"ids": ids, "matrix": m.to_cols_array().to_vec()}));
            if r["ok"] != json!(true) {
                return r;
            }
            created.extend(r["created"].as_array().cloned().unwrap_or_default());
        }
        self.history.merge_from(k);
        let d = self.doc.as_ref().unwrap();
        let set: std::collections::HashSet<&str> = created.iter().filter_map(Value::as_str).collect();
        self.selection = d.entities().iter().enumerate().filter(|(_, e)| set.contains(e.id.as_str())).map(|(i, _)| i).collect();
        let mut r = ok();
        r["created"] = json!(created);
        r
    }
}

impl App {
    /// What was typed in the command line: a tool by its name, or a command with its arguments
    pub(super) fn typed(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        let (word, _) = line.split_once(' ').unwrap_or((line, ""));
        if super::typed::handles(line) {
            let r = self.run_text(line);
            self.status = if r["ok"] == json!(true) {
                let mut s = r.get("message").and_then(Value::as_str).map(String::from).unwrap_or_else(|| r.to_string());
                if s.len() > 300 {
                    s.truncate(300);
                    s.push('…');
                }
                s
            } else {
                r["error"].as_str().unwrap_or("").to_string()
            };
            return;
        }
        // a tool by its name, in either language
        let tools = [
            crate::tools::Tool::Select, crate::tools::Tool::Wall, crate::tools::Tool::Column, crate::tools::Tool::Beam, crate::tools::Tool::Slab,
            crate::tools::Tool::Move, crate::tools::Tool::Box, crate::tools::Tool::Fixture, crate::tools::Tool::Conduit, crate::tools::Tool::Pipe,
        ];
        use crate::tools::Kind::*;
        let kinds = [Node, Footing, ShearWall, StripFooting, Lift, Stair, Duct, AirDuct, Line, Polyline, Rectangle, Circle, Point, Copy, Rotate, Scale, Mirror, Ruler, Area, Protractor, Arc, Spline, Polygon];
        let all = tools.into_iter().chain(kinds.into_iter().map(crate::tools::Tool::Do));
        let want = line.to_lowercase();
        for tool in all {
            let l = tool.label();
            if l.to_lowercase() == want || sumi_i18n::t(l).to_lowercase() == want {
                self.tool = tool;
                self.tool_points.clear();
                self.status = sumi_i18n::t(tool.prompt(0)).to_string();
                return;
            }
        }
        self.status = sumi_i18n::tf("Unknown command or tool: {0}", &[&word]);
    }
}

/// The JSON of a placed Asset for ADD. A 3DAsset takes `sparam: [name]` (or `"Asset"`) and its 16 `fparam` by columns
/// (without them: at pts, unturned), its props (anchor, host, hostFace) as they come; an INSERT takes `"Asset"` and
/// props scaleX, scaleY, scaleZ, rotation.
fn placed_asset(p: &sumi_file::model::Project, c: &Value, g: &str, pts: &[f64], props: &serde_json::Map<String, Value>) -> Result<Value, String> {
    if pts.len() < 3 {
        return Err(format!("A {g} needs its point (pts)"));
    }
    let name = c["Asset"].as_str().or_else(|| c["sparam"][0].as_str()).unwrap_or("");
    if !p.assets.iter().any(|a| a.name == name) {
        return Err(format!("Unknown Asset {name}"));
    }
    let mut j = c.clone();
    if g == "INSERT" {
        let num = |k: &str, dflt: f64| props.get(k).and_then(Value::as_f64).unwrap_or(dflt);
        j["entity"] = json!(sumi_geom::asset3d::INSERT);
        j["Asset"] = json!(name);
        j["fparam"] = json!([num("scaleX", 1.0), num("scaleY", 1.0), num("scaleZ", 1.0), num("rotation", 0.0)]);
        if let Some(o) = j.as_object_mut() {
            o.remove("props");
        }
    } else {
        j["entity"] = json!(sumi_geom::asset3d::GENDER);
        j["sparam"] = json!([name]);
        if c["fparam"].as_array().is_none_or(|f| f.len() != 16) {
            j["fparam"] = json!(glam::DMat4::from_translation(DVec3::new(pts[0], pts[1], pts[2])).to_cols_array());
        }
        if let Some(o) = j.as_object_mut() {
            o.remove("Asset");
        }
    }
    Ok(j)
}

#[cfg(test)]
mod typed_tests {
    use super::*;

    /// Typed lines as Gambas reads them
    #[test]
    fn typed_lines() {
        let f = crate::app::test_base_project();
        let Ok((p, _)) = sumi_file::load(&f) else { return };
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let ok = |r: &Value| assert_eq!(r["ok"], json!(true), "{r}");
        // two segments, a line each, in XY at z = 0 (Gambas' p for 2D entities)
        let r = app.run_text("LINE 0,0 5,0 5,3 layer=0");
        ok(&r);
        assert_eq!(r["created"].as_array().unwrap().len(), 2);
        let l = r["created"][1].as_str().unwrap().to_string();
        assert_eq!(app.doc_ref().entities().iter().find(|e| e.id == l).unwrap().pts, vec![5.0, 0.0, 0.0, 5.0, 3.0, 0.0]);
        // @ is relative to the last point typed
        let r = app.run_text(&format!("MOVE @1,0,2 ids={l}"));
        ok(&r);
        assert_eq!(app.doc_ref().entities().iter().find(|e| e.id == l).unwrap().pts, vec![6.0, 0.0, 2.0, 6.0, 3.0, 2.0]);
        // a column up to the level above, a chain of beams, a slab by its diagonal
        let r = app.run_text("COLUMN 20,0,20 section=R30x30");
        ok(&r);
        let c = r["created"][0].as_str().unwrap().to_string();
        let top = app.doc_ref().entities().iter().find(|e| e.id == c).unwrap().pts[4];
        assert!((top - 3.0).abs() < 1e-9, "{top}");
        ok(&app.run_text("BEAM 20,3,20 25,3,20 @0,0,4"));
        let r = app.run_text("SLAB 20,3,20 25,3,24");
        ok(&r);
        // named properties through SET, names through the tables
        ok(&app.run_text(&format!("SET thickness=0.15 ids={}", r["created"][0].as_str().unwrap())));
        ok(&app.run_text("ROOM Typed create=yes use=kitchen"));
        let r = app.run_text("DISTANCE 0,0,0 3,4,0 3,4,12");
        assert_eq!(r["total"], json!(17.0));
        // wrong forms say how it is typed
        let r = app.run_text("CIRCLE 0,0");
        assert!(r["error"].as_str().unwrap().starts_with("Usage: CIRCLE x,y radius"), "{r}");
        assert!(super::super::typed::handles("PLANE XY") && !super::super::typed::handles("LINE"));
    }
}

/// The copies along a path (`EntityArray.Path`): the base goes to each point, `dist` apart (0: spread over it),
/// turned as the path's direction does with `align`
fn path_matrices(path: &[DVec3], closed: bool, n: usize, dist: f64, base: DVec3, align: bool, plane: DVec3) -> Result<Vec<DMat4>, String> {
    let len: f64 = path.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() + if closed { path[path.len() - 1].distance(path[0]) } else { 0.0 };
    if len <= 0.0 {
        return Err("The path has no length".into());
    }
    let dist = if dist <= 0.0 { len / if closed { n } else { n - 1 } as f64 } else { dist };
    if !closed && (n - 1) as f64 * dist > len * (1.0 + 1e-9) {
        return Err(format!("{n} items at {dist:.3} do not fit on the path ({len:.3} long)"));
    }
    let point_at = |mut s: f64| -> (DVec3, DVec3) {
        let m = if closed { path.len() } else { path.len() - 1 };
        for i in 0..m {
            let (a, b) = (path[i], path[(i + 1) % path.len()]);
            let seg = a.distance(b);
            if s < seg || i == m - 1 {
                let t = (s.clamp(0.0, seg)) / seg;
                return (a + (b - a) * t, (b - a).normalize_or_zero());
            }
            s -= seg;
        }
        (path[0], DVec3::X)
    };
    let (_, t0) = point_at(0.0);
    let mut out = Vec::new();
    for k in 1..n {
        let mut s = k as f64 * dist;
        if closed {
            s -= (s / len).floor() * len;
        }
        let (p, t) = point_at(s.min(len));
        let mut m = DMat4::from_translation(p);
        if align {
            let c = t0.cross(t);
            let (sn, cs) = (c.length(), t0.dot(t));
            let (axis, ang) = if sn > 1e-9 {
                (c / sn, sn.atan2(cs))
            } else if cs > 0.0 {
                (DVec3::Y, 0.0)
            } else {
                let a = t0.cross(plane.cross(t0)).try_normalize().or_else(|| t0.cross(DVec3::Y).try_normalize()).unwrap_or(DVec3::X);
                (a, std::f64::consts::PI)
            };
            if ang != 0.0 {
                m *= DMat4::from_axis_angle(axis, ang);
            }
        }
        out.push(m * DMat4::from_translation(-base));
    }
    Ok(out)
}

/// A member's material that is only in the library comes into the design (`Materials.Find`)
pub fn bring_member_materials(d: &mut crate::doc::Doc, ents: &[Entity]) {
    for e in ents {
        let Some(ElementData::Member(m)) = e.element() else { continue };
        if m.material.is_empty() || d.project.materials.iter().any(|x| x.name == m.material) {
            continue;
        }
        if let Some(x) = crate::app::materials::library().materials.into_iter().find(|x| x.name == m.material) {
            d.project.materials.push(x);
            d.dirty = true;
        }
    }
}

/// Why a new or changed element can't be so (part of each class's `Prepare` and `SetProblem`)
fn add_problem(d: &crate::doc::Doc, e: &Entity, g: &str, props: &Map<String, Value>) -> Option<String> {
    let p = &d.project;
    let has = |k: &str| props.keys().any(|x| x.eq_ignore_ascii_case(k));
    match e.element()? {
        ElementData::Member(m) => {
            if !p.sections.iter().any(|s| s.name == m.section) {
                return Some(format!("Unknown section {}", m.section));
            }
            // its own material (a section is only geometry): the design's or the library's
            let known = |n: &str| p.materials.iter().any(|x| x.name == n) || crate::app::materials::library().materials.iter().any(|x| x.name == n);
            (has("material") && !known(&m.material)).then(|| format!("Unknown material {}", m.material))
        }
        ElementData::Wall(w) => {
            if !p.wall_types.iter().any(|t| t.name == w.type_name) {
                return Some(format!("Unknown wall type {}", w.type_name));
            }
            if !["interior", "A", "B"].contains(&w.exterior.as_str()) && !w.exterior.is_empty() {
                return Some("exterior must be A, B or interior".into());
            }
            (e.points().count() < 2).then(|| "A WALL needs pts: its start and end".into())
        }
        ElementData::Slab(s) if !s.floor_type.is_empty() && s.floor_type != "none" && !p.floor_types.iter().any(|t| t["Name"].as_str() == Some(s.floor_type.as_str())) => {
            Some(format!("Unknown floor type {}", s.floor_type))
        }
        ElementData::ElecBox(b) => {
            let low = !b.system.is_empty() && b.system != "power";
            let kinds: &[&str] = if low { crate::tools::low_kinds(&b.system) } else { &["outlet", "special", "single", "switch", "light", "junction", "secondary", "main", "storey", "meter"] };
            if !kinds.contains(&b.kind.as_str()) {
                return Some(format!("Unknown kind {}: it is one of {}", b.kind, kinds.join(", ")));
            }
            None
        }
        _ => {
            let _ = g;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is locked is not moved, changed or copied by a command
    #[test]
    fn commands_leave_what_is_locked() {
        let base = crate::app::test_base_project();
        if !base.exists() {
            return;
        }
        let (mut p, _) = sumi_file::load(&base).unwrap();
        p.parts.get_or_insert_with(Default::default).locked.push("Structure/Columns".into());
        let mut app = crate::app::App::test_with(crate::doc::Doc::from_project(p));
        let col = app.doc_ref().entities().iter().find(|e| e.entity == "COLUMN").unwrap().clone();
        let n = app.doc_ref().entities().len();
        for (c, a) in [
            ("MOVE", serde_json::json!({"ids": [col.id], "from": [0, 0, 0], "to": [1, 0, 0]})),
            ("COPY", serde_json::json!({"ids": [col.id], "from": [0, 0, 0], "to": [1, 0, 0]})),
            ("DELETE", serde_json::json!({"ids": [col.id]})),
            ("SET", serde_json::json!({"ids": [col.id], "props": {"section": "V20x50"}})),
            ("ARRAY", serde_json::json!({"ids": [col.id], "rows": 2, "cols": 2})),
        ] {
            let r = app.cmd(c, &a);
            assert_eq!(r["ok"], serde_json::json!(false), "{c}: {r}");
            assert!(r["error"].as_str().unwrap().contains("Locked"), "{c}: {r}");
        }
        assert_eq!(app.doc_ref().entities().len(), n);
        assert_eq!(app.doc_ref().entities().iter().find(|e| e.id == col.id).unwrap(), &col);
    }

    fn base_app() -> Option<App> {
        let f = crate::app::test_base_project();
        let (p, _) = sumi_file::load(&f).ok()?;
        let mut app = App::with_renderer(None);
        app.doc = Some(crate::doc::Doc::from_project(p));
        Some(app)
    }

    /// The examples of the assistant's API (`ai-api.md`, Gambas' own): every step whose tool this version has runs
    /// without an error on the base project
    #[test]
    fn api_examples_run() {
        let Some(mut app) = base_app() else { return };
        let text = include_str!("../ai-api.md");
        let mut bad = Vec::new();
        let mut ran = 0;
        let mut from = 0;
        while let Some(k) = text[from..].find("{\"tool\":") {
            let at = from + k;
            from = at + 8;
            // a wall of the base project where the examples name one (as Gambas' smoke test does)
            let wall = app
                .doc
                .as_ref()
                .unwrap()
                .entities()
                .iter()
                .filter(|e| e.entity == "WALL" && !e.id.contains('~') && e.points().next().is_some_and(|q| q[1].abs() < 0.01))
                .max_by(|a, b| crate::tools::wall_frame(a).map(|f| f.2).unwrap_or(0.0).total_cmp(&crate::tools::wall_frame(b).map(|f| f.2).unwrap_or(0.0)))
                .map(|e| e.id.clone())
                .unwrap();
            let mut chunk = text[at..].replacen("WALL_ID", &wall, 4);
            // four columns heading at one height, where the examples name COL1..COL4
            if chunk[..chunk.find('\n').unwrap_or(chunk.len())].contains("COL1") {
                let d = app.doc.as_ref().unwrap();
                let heads: Vec<(String, i64)> = d.entities().iter().filter(|e| e.entity == "COLUMN" && !e.id.contains('~')).filter_map(|e| {
                    let q: Vec<f64> = e.points().map(|p| p[1]).collect();
                    Some((e.id.clone(), (q.iter().cloned().fold(f64::MIN, f64::max) * 100.0).round() as i64))
                }).collect();
                if let Some((_, y)) = heads.iter().find(|(_, y)| heads.iter().filter(|h| h.1 == *y).count() >= 4) {
                    let four: Vec<&String> = heads.iter().filter(|h| h.1 == *y).map(|h| &h.0).take(4).collect();
                    for (k, id) in four.iter().enumerate() {
                        chunk = chunk.replacen(&format!("COL{}", k + 1), id, 1);
                    }
                }
            }
            let Some(step) = serde_json::Deserializer::from_str(&chunk).into_iter::<Value>().next().and_then(Result::ok) else { continue };
            let tool = step["tool"].as_str().unwrap_or("");
            let Some(t) = crate::ai_tools::TOOLS.iter().find(|t| t.0 == tool) else { continue };
            if !LIST.iter().any(|c| c.0 == t.1) {
                continue;
            }
            let mut r = app.cmd(t.1, &step["input"]);
            if tool == "place_bathroom" && r["ok"] != json!(true) {
                // a wall where it fits (Gambas' test gives it a clear one)
                let walls: Vec<String> = app.doc.as_ref().unwrap().entities().iter().filter(|e| e.entity == "WALL" && !e.id.contains('~')).map(|e| e.id.clone()).collect();
                for w in walls {
                    let mut input = step["input"].clone();
                    input["wall"] = json!(w);
                    r = app.cmd(t.1, &input);
                    if r["ok"] == json!(true) {
                        break;
                    }
                }
            }
            ran += 1;
            if r["ok"] != json!(true) && !r["error"].as_str().unwrap_or("").contains("already exists") {
                bad.push(format!("{tool} {}: {}", step["input"].to_string().chars().take(120).collect::<String>(), r["error"]));
            }
        }
        eprintln!("api examples: {ran} ran");
        assert!(ran > 5 && bad.is_empty(), "{ran} ran\n{}", bad.join("\n"));
    }

    /// ADD, GET, SET, MOVE, DELETE and UNDO on the base project
    /// A section is only geometry; each column and beam has its own material, and the calculation joins the two
    /// (the user 2026-12-01)
    #[test]
    fn members_have_their_own_material() {
        let Some(mut app) = base_app() else { return };
        // the base project's members took their old sections' material on load
        assert!(app.doc_ref().entities().iter().filter(|e| e.entity == "COLUMN" || e.entity == "BEAM").all(|e| matches!(e.element(), Some(ElementData::Member(m)) if !m.material.is_empty())));
        assert!(app.doc_ref().project.sections.iter().all(|s| !s.extra.contains_key("Material")));
        let r = app.cmd("ADD", &json!({"entities": [{"entity": "BEAM", "pts": [30.0, 3.0, 0.0, 35.0, 3.0, 0.0], "props": {"section": "IPE200", "material": "F24"}},
            {"entity": "BEAM", "pts": [30.0, 3.0, 2.0, 35.0, 3.0, 2.0], "props": {"section": "IPE200", "material": "Pine"}}]}));
        assert_eq!(r["ok"], json!(true), "{r}");
        let (steel, pine) = (r["created"][0].as_str().unwrap().to_string(), r["created"][1].as_str().unwrap().to_string());
        assert!(app.doc_ref().project.materials.iter().any(|m| m.name == "Pine"), "a library material comes into the design");
        assert_eq!(app.cmd("GET", &json!({"id": pine}))["entity"]["props"]["material"], json!("Pine"));
        // one section, two materials: STRUCTURE gives each member's physics
        let s = app.cmd("STRUCTURE", &json!({}));
        let phys = |id: &str| s["members"].as_array().unwrap().iter().find(|m| m["id"] == json!(id)).unwrap()["physics"].clone();
        let (ps, pp) = (phys(&steel), phys(&pine));
        assert_eq!(ps["area"], pp["area"]);
        let mat = |n: &str| app.doc_ref().project.materials.iter().find(|m| m.name == n).unwrap().clone();
        let a = ps["area"].as_f64().unwrap();
        assert!((ps["EA"].as_f64().unwrap() - mat("F24").e * 1000.0 * a).abs() < 1e-6);
        assert!((pp["weight"].as_f64().unwrap() - a * mat("Pine").density * 0.00981).abs() < 1e-9);
        // an unknown material is refused; a material in use by a member can't be deleted
        assert_eq!(app.cmd("SET", &json!({"ids": [pine], "props": {"material": "Unobtainium"}}))["ok"], json!(false));
        assert_eq!(app.cmd("MATERIAL", &json!({"name": "Pine", "delete": true}))["ok"], json!(false));
        // SECTION has no material: it warns; MATERIAL current_column sets the new columns' one
        let r = app.cmd("SECTION", &json!({"name": "IPE200", "material": "F24"}));
        assert!(r["ok"] == json!(true) && r["warnings"].is_array(), "{r}");
        assert_eq!(app.cmd("MATERIAL", &json!({"name": "F24", "current_column": true}))["ok"], json!(true));
        assert_eq!(app.doc_ref().project.current.column_material, "F24");
    }

    #[test]
    fn edit_commands() {
        let Some(mut app) = base_app() else { return };
        let n = app.doc.as_ref().unwrap().entities().len();
        let r = app.cmd("ADD", &json!({"entity": {"entity": "WALL", "pts": [20.0, 0.0, 0.0, 24.0, 0.0, 0.0], "props": {"type": "Brick 18"}}}));
        assert_eq!(r["ok"], json!(true), "{r}");
        let id = r["created"][0].as_str().unwrap().to_string();
        let g = app.cmd("GET", &json!({"id": id}));
        assert_eq!(g["entity"]["props"]["type"], json!("Brick 18"), "{g}");
        let r = app.cmd("SET", &json!({"ids": [id], "props": {"height": 1.0}}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(app.cmd("GET", &json!({"id": id}))["entity"]["props"]["height"].as_f64(), Some(1.0));
        let r = app.cmd("SET", &json!({"ids": [id], "props": {"type": "No such type"}}));
        assert_eq!(r["ok"], json!(false));
        let r = app.cmd("MOVE", &json!({"ids": [id], "delta": [0.0, 0.0, 2.0]}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(app.cmd("GET", &json!({"id": id}))["entity"]["pts"][2].as_f64(), Some(2.0));
        assert_eq!(app.cmd("DELETE", &json!({"ids": [id]}))["ok"], json!(true));
        assert_eq!(app.doc.as_ref().unwrap().entities().len(), n);
        assert_eq!(app.cmd("UNDO", &json!({}))["ok"], json!(true));
        assert!(app.doc.as_ref().unwrap().entities().iter().any(|e| e.id == id));
        // a box by a wall finds its wall; a conduit joins two boxes
        let r = app.cmd("ELECTRICAL", &json!({}));
        assert_eq!(r["ok"], json!(true));
        // two commands merged into one step (an assistant's request) undo together
        let n0 = app.doc.as_ref().unwrap().entities().len();
        let k = app.history.len();
        app.cmd("ADD", &json!({"entity": {"entity": "NODE", "pts": [30.0, 0.0, 0.0]}}));
        app.cmd("ADD", &json!({"entity": {"entity": "NODE", "pts": [31.0, 0.0, 0.0]}}));
        app.history.merge_from(k);
        assert_eq!(app.doc.as_ref().unwrap().entities().len(), n0 + 2);
        app.cmd("UNDO", &json!({}));
        assert_eq!(app.doc.as_ref().unwrap().entities().len(), n0);
        // paint: a box's faces take a finish (a library one comes in), the face nearest a point another
        let r = app.cmd("ADD", &json!({"entity": {"entity": "PARALLELEPIPED", "pts": [60,0,0, 61,0,0, 61,0,1, 60,0,1]}}));
        let bid = r["created"][0].clone();
        let r = app.cmd("PAINT", &json!({"ids": [bid], "finish": "Painted"}));
        assert_eq!(r["faces"], json!(6), "{r}");
        assert!(app.doc_ref().project.finishes.iter().any(|f| f.name == "Painted" && !f.layers.is_empty()));
        let r = app.cmd("PAINT", &json!({"ids": [bid], "finish": "", "at": [60.5, 1.0, 0.5]}));
        assert_eq!(r["faces"], json!(1), "{r}");
        let e = app.doc_ref().entities().iter().find(|e| json!(e.id) == bid).unwrap();
        let ff: Vec<&str> = e.extra["face_finishes"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(ff.iter().filter(|s| s.is_empty()).count(), 1, "{ff:?}");
        // as Gambas: varnish on the top is the second face
        app.cmd("PAINT", &json!({"ids": [bid], "finish": "Painted"}));
        app.cmd("PAINT", &json!({"ids": [bid], "finish": "Varnished", "at": [[60.5, 1.0, 0.5]]}));
        let e = app.doc_ref().entities().iter().find(|e| json!(e.id) == bid).unwrap();
        assert_eq!(e.extra["face_finishes"], json!(["Painted", "Varnished", "Painted", "Painted", "Painted", "Painted"]));
        assert_eq!(app.cmd("PAINT", &json!({"ids": [bid], "finish": "Nothing like it"}))["ok"], json!(false));
        // the transforms with Gambas' arguments (the assistant's) give Gambas' points
        let r = app.cmd("ADD", &json!({"entity": {"entity": "LINE", "pts": [80,0,0, 82,1,0]}}));
        let lid = r["created"][0].clone();
        for (c, a) in [
            ("MOVE", json!({"ids": [lid], "dx": 1, "dz": 2})),
            ("ROTATE", json!({"ids": [lid], "angle": 30, "base": [80,0,0], "axis": [0,1,0]})),
            ("ROTATE", json!({"ids": [lid], "angle": 20, "base": [81,0,0], "axis": [1,0,1]})),
            ("SCALE", json!({"ids": [lid], "factor": 1.5, "base": [80,0,0]})),
        ] {
            assert_eq!(app.cmd(c, &a)["ok"], json!(true), "{c}");
        }
        let r = app.cmd("MIRROR", &json!({"ids": [lid], "base": [85,0,0], "normal": [1,0,0.3], "keep": true}));
        let near = |id: &Value, want: [f64; 6]| {
            let e = app.doc_ref().entities().iter().find(|e| json!(e.id) == *id).unwrap();
            assert!(e.pts.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5), "{:?} / {want:?}", e.pts);
        };
        near(&lid, [82.815594, -0.132782, 1.831521, 84.927331, 2.267855, 0.81786]);
        near(&r["created"][0], [85.815502, -0.132782, 2.731493, 84.610471, 2.267855, 0.722802]);
        // CONDUIT by a route, along via, and a low-current one with its system and usual diameter, as Gambas
        {
            let f = crate::app::test_base_project();
            let (p, _) = sumi_file::load(&f).unwrap();
            let mut b = App::test_with(crate::doc::Doc::from_project(p));
            let want = [
                (json!({"from": "4126", "to": "414F", "route": "ceiling"}), vec![4.0, 1.5, 4.3, 4.0, 2.5, 4.3, 4.0, 2.5, 3.14, 4.0, 0.3, 3.14], 0, "power", 4.36, 2),
                (json!({"from": "4126", "to": "4149", "via": [[4.08, 0.3, 1.0]]}), vec![4.0, 1.5, 4.3, 4.08, 0.3, 1.0, 4.0, 0.6, 1.3571], 0, "power", 3.9855, 1),
                (json!({"from": "413E", "to": "413F"}), vec![4.0, 1.5, 4.3, 4.0, 2.5, 4.3, 0.0, 2.5, 4.4, 0.0, 2.2, 4.4], 1, "alarm", 5.3012, 2),
            ];
            for (args, pts, auto, sys, len, curves) in want {
                let r = b.cmd("CONDUIT", &args);
                assert_eq!(r["ok"], json!(true), "{args} {r}");
                let id = r["created"][0].as_str().unwrap().to_string();
                let e = b.doc_ref().entities().iter().find(|e| e.id == id).unwrap();
                assert!(e.pts.len() == pts.len() && e.pts.iter().zip(&pts).all(|(a, b)| (a - b).abs() < 0.005), "{args}: {:?}", e.pts);
                let Some(sumi_file::data::ElementData::Conduit(c)) = e.element() else { panic!() };
                assert_eq!((c.auto, c.system.as_str(), c.diameter, c.curves), (auto, sys, 20.0, curves), "{args}");
                assert!((c.length - len).abs() < 0.005, "{args}: {}", c.length);
            }
        }
        // ARRAYPATH (aligned, or spaced from a base) and a non-turning ARRAYPOLAR, as Gambas
        {
            let r = app.cmd("ADD", &json!({"entities": [{"entity": "LINE", "pts": [60,0,0, 60.5,0,0.2]}, {"entity": "POLYLINE", "pts": [60,0,0, 66,0,0, 66,0,5]}]}));
            let (l, path) = (r["created"][0].clone(), r["created"][1].clone());
            let mut got = Vec::new();
            for (c, a) in [
                ("ARRAYPATH", json!({"ids": [l], "path": path, "n": 4, "align": true})),
                ("ARRAYPATH", json!({"ids": [l], "path": path, "n": 3, "distance": 2.5, "base": [60.25,0,0.1]})),
                ("ARRAYPOLAR", json!({"ids": [l], "n": 3, "base": [58,0,0], "rotate": false})),
            ] {
                let r = app.cmd(c, &a);
                for id in r["created"].as_array().unwrap() {
                    got.push(app.doc_ref().entities().iter().find(|e| json!(e.id) == *id).unwrap().pts.clone());
                }
            }
            let want = [
                [63.666667, 0.0, 0.0, 64.166667, 0.0, 0.2], [66.0, 0.0, 1.333333, 65.8, 0.0, 1.833333], [66.0, 0.0, 5.0, 65.8, 0.0, 5.5],
                [62.25, 0.0, -0.1, 62.75, 0.0, 0.1], [64.75, 0.0, -0.1, 65.25, 0.0, 0.1],
                [56.711603, 0.0, -2.098557, 57.211603, 0.0, -1.898557], [56.538397, 0.0, 1.798557, 57.038397, 0.0, 1.998557],
            ];
            assert_eq!(got.len(), want.len());
            for (g, w) in got.iter().zip(want) {
                assert!(g.iter().zip(w).all(|(a, b)| (a - b).abs() < 1e-5), "{g:?} / {w:?}");
            }
        }
        // drawing entities' values by name, through their typed data
        let r = app.cmd("ADD", &json!({"entity": {"entity": "TEXT", "pts": [0.0, 0.0, 90.0], "props": {"text": "A", "height": 0.2}}}));
        let tid = r["created"][0].clone();
        let r = app.cmd("SET", &json!({"ids": [tid], "props": {"text": "B", "height": 0.4}}));
        assert_eq!(r["ok"], json!(true), "{r}");
        let r = app.cmd("GET", &json!({"ids": [tid]}));
        assert!(r.to_string().contains("\"text\":\"B\""), "{r}");
        // arrays: a 3 x 2 of a node is 5 copies, a polar of 4 is 3, each one undo step
        let r = app.cmd("ADD", &json!({"entity": {"entity": "NODE", "pts": [40.0, 0.0, 0.0]}}));
        let nid = r["created"][0].clone();
        let r = app.cmd("ARRAY", &json!({"ids": [nid], "nx": 3, "nz": 2, "dx": 1.0, "dz": 1.0}));
        assert_eq!(r["created"].as_array().unwrap().len(), 5, "{r}");
        let r = app.cmd("ARRAYPOLAR", &json!({"ids": [nid], "n": 4, "center": [41.0, 0.0, 0.0]}));
        assert_eq!(r["created"].as_array().unwrap().len(), 3, "{r}");
        let n1 = app.doc.as_ref().unwrap().entities().len();
        app.cmd("UNDO", &json!({}));
        assert_eq!(app.doc.as_ref().unwrap().entities().len(), n1 - 3);
        for c in ["PLUMBING", "HVAC", "LOADS", "QUANTITIES", "INFO", "LAYERS", "ROOM"] {
            assert_eq!(app.cmd(c, &json!({}))["ok"], json!(true), "{c}");
        }
    }
}

#[cfg(test)]
mod solids_tests {
    use super::*;

    /// sumi-e's solids become the MESHes Gambas makes (same faces within 5 mm)
    #[test]
    fn solids_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/solid-gambas.designer-proj");
        let f = crate::app::test_base_project();
        let (Ok((gp, _)), Ok((p, _))) = (sumi_file::load(&g), sumi_file::load(&f)) else { return };
        eprintln!("solids: comparing with {}", g.display());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [{"entity": "PARALLELEPIPED", "pts": [20,0,0, 21,0,0, 21,0,1, 20,0,1], "props": {"dy": 0.5}}, {"entity": "CILINDER", "pts": [23,0,0], "props": {"radius": 0.3, "dy": 1}}, {"entity": "SPHERE", "pts": [26,0.5,0], "props": {"radius": 0.4}}, {"entity": "TORUS", "pts": [29,0.5,0]}]}));
        let mine: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let theirs = ["41AB", "41B4", "41C7", "42E8"];
        let faces = |e: &Entity| -> Vec<Vec<f64>> { e.extra["faces"].as_array().unwrap().iter().map(|f| f.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()).collect() };
        for (m, t) in mine.iter().zip(theirs) {
            let a = app.doc_ref().entities().iter().find(|e| &e.id == m).unwrap();
            let b = gp.models[0].entities.iter().find(|e| e.id == t).unwrap();
            assert_eq!(a.entity, "MESH");
            let (fa, fb) = (faces(a), faces(b));
            assert_eq!(fa.len(), fb.len(), "{t}");
            for (x, y) in fa.iter().zip(&fb) {
                assert_eq!(x.len(), y.len(), "{t}");
                for (u, v) in x.iter().zip(y) {
                    assert!((u - v).abs() < 0.005, "{t}: {x:?} / {y:?}");
                }
            }
        }
    }
}
