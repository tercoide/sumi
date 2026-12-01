//! More commands (`Cmd`): LAYER, SUPPORT, STAIRS, LIFTS, TERRAIN, STRUCTURE (the model, without the calculation),
//! BATHROOM.

use glam::DVec3;
use serde_json::{json, Value};
use sumi_file::data::ElementData;

use super::App;

fn ok() -> Value {
    json!({"ok": true, "created": [], "modified": [], "deleted": []})
}

fn fail(msg: impl Into<String>) -> Value {
    json!({"ok": false, "error": msg.into(), "created": [], "modified": [], "deleted": []})
}

impl App {
    pub(super) fn cmd_more(&mut self, name: &str, args: &Value) -> Option<Value> {
        Some(match name {
            "PAINT" => self.m_paint(args),
            "CUT" => self.m_cut(args),
            "OFFSET" => self.m_offset(args),
            "STRETCH" => self.m_stretch(args),
            "FILLET" | "CHAMFER" => self.m_fillet(name == "CHAMFER", args),
            "NURBSFIT" => self.m_nurbsfit(args),
            "FIXTUREMODEL" => self.m_fixture_model(args),
            "DISTANCE" | "ANGLE" | "AREA" => self.m_measure(name, args),
            "PLANE" => self.m_plane(args),
            "PUSHPULL" => self.m_pushpull(args),
            "DIVIDE" | "BREAK" => self.m_divide(name == "BREAK", args),
            "REVOLVE" | "SWEEP" => self.m_sweep(name, args),
            "LAYER" => self.m_layer(args),
            "SUPPORT" => self.m_support(args),
            "STAIRS" => self.m_stairs(),
            "LIFTS" => self.m_lifts(),
            "TERRAIN" => self.m_terrain_edit(args),
            "STRUCTURE" => self.m_structure(args),
            "BATHROOM" => self.m_bathroom(args),
            "TRACE" => self.m_trace(args),
            "GRILLAGE" => self.m_grillage(args),
            _ => return None,
        })
    }

    /// `PUSHPULL` (`DoPushPull`)
    fn m_pushpull(&mut self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let id = args["id"].as_str().map(String::from).or_else(|| args["ids"].get(0).and_then(Value::as_str).map(String::from))
            .or_else(|| self.selection.first().and_then(|&i| d.entities().get(i)).map(|e| e.id.clone()));
        let Some(id) = id else { return fail("PUSHPULL needs id (or a selected MESH)") };
        let Some(i) = d.entities().iter().position(|e| e.id == id) else { return fail(format!("Unknown id {id}")) };
        if d.entities()[i].entity != "MESH" {
            return fail("PUSHPULL works on a MESH");
        }
        let (Some(at), Some(dist)) = (point_of(&args["at"]), args["distance"].as_f64()) else {
            return fail("PUSHPULL needs at (a point on the face) and distance");
        };
        let (faces, looks) = mesh_of(&d.entities()[i]);
        let Some(f) = sumi_geom::imprint::face_near(&faces, at) else { return fail("The mesh has no faces") };
        let mut m = sumi_geom::imprint::Mesh::new(&faces, &looks);
        if let Err(why) = m.push_pull(f, dist) {
            return fail(why);
        }
        let n = self.save_mesh(i, &mut m);
        let mut r = ok();
        r["modified"] = json!([id]);
        r["faces"] = json!(n);
        r
    }

    /// Writes an edited mesh back into the entity at i, one undo step; its number of faces
    fn save_mesh(&mut self, i: usize, m: &mut sumi_geom::imprint::Mesh) -> usize {
        let d = self.doc.as_mut().unwrap();
        let e = d.entities()[i].clone();
        let x = mesh_with(&e, m);
        let n = x.extra["faces"].as_array().map_or(0, |a| a.len());
        let step = vec![crate::tools::Change::Set { at: i, old: Box::new(e), new: Box::new(x) }];
        crate::tools::apply(d, &step);
        self.history.push(step);
        self.mark_all();
        n
    }

    /// `DIVIDE`, `BREAK` (`DoDivideBreak`) on curves lying on mesh faces, one undo step
    fn m_divide(&mut self, brk: bool, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let mut ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if ids.is_empty() {
            ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
        }
        if ids.is_empty() {
            return fail("Give ids: the curves on the faces");
        }
        let through = args["through"].as_bool() == Some(true);
        let keep = args["keep"].as_bool() == Some(true);
        let side = point_of(&args["side"]);
        if !args["at"].is_null() {
            return self.cut_curves(brk, &ids, &args["at"]);
        }
        let (mut skipped, mut reasons) = (Vec::<String>::new(), Vec::<String>::new());
        let k0 = self.history.len();
        let (mut modified, mut deleted) = (Vec::<String>::new(), Vec::<String>::new());
        for id in ids {
            let d = self.doc.as_ref().unwrap();
            let Some(ci) = d.entities().iter().position(|e| e.id == id) else { skipped.push(id.clone()); reasons.push(format!("Unknown id {id}")); continue };
            let (curve, closed) = match curve_points(&d.entities()[ci]) {
                Some(c) => c,
                None => {
                    skipped.push(id.clone());
                    reasons.push(format!("A {} is not a curve", d.entities()[ci].entity));
                    continue;
                }
            };
            // the face is looked for again each time (an earlier curve may have changed the faces)
            let meshes: Vec<(usize, Vec<Vec<DVec3>>)> = d.entities().iter().enumerate().filter(|(_, e)| e.entity == "MESH").map(|(i, e)| (i, mesh_of(e).0)).collect();
            let Some((mi, f)) = sumi_geom::imprint::find_face(meshes.iter().map(|(i, f)| (*i, f.as_slice())), &curve, closed) else {
                skipped.push(id.clone());
                reasons.push(format!("The curve is not on a face of a mesh{}", if brk { "; give at (two points) to break it" } else { "; give at (a point) to cut it" }));
                continue;
            };
            if brk && !closed && side.is_none() {
                skipped.push(id.clone());
                reasons.push("Breaking a face with a line needs side: a point on the piece to remove".into());
                continue;
            }
            let (faces, looks) = mesh_of(&d.entities()[mi]);
            let mut m = sumi_geom::imprint::Mesh::new(&faces, &looks);
            let done = m.imprint(f, &curve, closed).and_then(|new| {
                if !brk {
                    return Ok(());
                }
                if closed {
                    if through { m.through(new[1], new[0]) } else {
                        m.remove(new[0]);
                        Ok(())
                    }
                } else {
                    match m.side_of(&new, side.unwrap()) {
                        Some(k) => {
                            m.remove(k);
                            Ok(())
                        }
                        None => Err("side is not on either piece of the face".into()),
                    }
                }
            });
            if let Err(why) = done {
                skipped.push(id.clone());
                reasons.push(why);
                continue;
            }
            let mid = d.entities()[mi].id.clone();
            self.save_mesh(mi, &mut m);
            if !modified.contains(&mid) {
                modified.push(mid);
            }
            if !keep {
                let r = self.cmd("DELETE", &json!({"ids": [id]}));
                if r["ok"] == json!(true) {
                    deleted.push(id);
                }
            }
        }
        if self.history.len() > k0 {
            self.history.merge_from(k0);
        }
        let mut r = ok();
        r["skipped"] = json!(skipped);
        r["reasons"] = json!(reasons);
        r["modified"] = json!(modified);
        r["deleted"] = json!(deleted);
        if modified.is_empty() {
            r["ok"] = json!(false);
            r["error"] = json!(reasons.first().cloned().unwrap_or_default());
        }
        r
    }

    /// DIVIDE / BREAK with at: free LINEs and POLYLINEs cut at a point, or with what is between two points removed
    fn cut_curves(&mut self, brk: bool, ids: &[String], at: &Value) -> Value {
        let pts: Vec<DVec3> = at.as_array().map(|a| a.iter().flat_map(|v| v.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| v.as_f64().into_iter().collect::<Vec<_>>())).collect::<Vec<_>>()).unwrap_or_default().chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect();
        if pts.len() < if brk { 2 } else { 1 } {
            return fail(if brk { "at must be two points" } else { "at must be a point [x, y, z]" });
        }
        let d = self.doc.as_mut().unwrap();
        let (mut step, mut new) = (Vec::new(), Vec::new());
        let (mut modified, mut skipped, mut reasons) = (Vec::<String>::new(), Vec::<String>::new(), Vec::<String>::new());
        for id in ids {
            let Some(i) = d.entities().iter().position(|e| &e.id == id) else { continue };
            let e = d.entities()[i].clone();
            let closed = matches!(e.drawing(), Some(sumi_file::drawing::Drawing::Polyline { closed: true })) && e.pts.len() > 6;
            let chain: Vec<DVec3> = e.points().map(DVec3::from).collect();
            if !matches!(e.entity.as_str(), "LINE" | "POLYLINE") || chain.len() < 2 {
                skipped.push(id.clone());
                reasons.push(format!("A {} can't be {}", e.entity, if brk { "broken" } else { "divided" }));
                continue;
            }
            let cut = if brk { sumi_geom::curvecut::break_between(&chain, closed, pts[0], pts[1]) } else { sumi_geom::curvecut::divide_at(&chain, closed, pts[0]) };
            let (a1, a2) = match cut {
                Ok(x) => x,
                Err(why) => {
                    skipped.push(id.clone());
                    reasons.push(why);
                    continue;
                }
            };
            let set = |x: &mut sumi_file::Entity, a: &[DVec3]| {
                let a: Vec<DVec3> = if x.entity == "LINE" { vec![a[0], a[a.len() - 1]] } else { a.to_vec() };
                x.pts = a.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
                if x.entity == "POLYLINE" {
                    x.set_drawing(&sumi_file::drawing::Drawing::Polyline { closed: false });
                }
            };
            let mut x = e.clone();
            set(&mut x, &a1);
            step.push(crate::tools::Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(x.clone()) });
            modified.push(id.clone());
            if let Some(a2) = a2 {
                let mut y = x.clone();
                y.id = d.new_id();
                set(&mut y, &a2);
                new.push(y);
            }
        }
        if step.is_empty() {
            return fail(reasons.first().cloned().unwrap_or_else(|| "Nothing to cut".into()));
        }
        let k0 = self.history.len();
        crate::tools::apply(d, &step);
        self.history.push(step);
        let created: Vec<String> = new.iter().map(|e| e.id.clone()).collect();
        if !new.is_empty() {
            crate::tools::append(d, &mut self.history, new);
        }
        self.history.merge_from(k0);
        self.mark_all();
        let mut r = ok();
        r["modified"] = json!(modified);
        r["created"] = json!(created);
        r["skipped"] = json!(skipped);
        r["reasons"] = json!(reasons);
        r
    }

    /// `DISTANCE`, `ANGLE`, `AREA` (`Measure`): they change nothing
    fn m_measure(&mut self, name: &str, args: &Value) -> Value {
        use sumi_geom::imprint::{face_near, face_normal, planes_angle, polygon_area};
        let list = |k: &str| -> Vec<DVec3> {
            args[k].as_array().map(|a| a.iter().flat_map(|v| v.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| v.as_f64().into_iter().collect::<Vec<_>>())).collect::<Vec<_>>()).unwrap_or_default().chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect()
        };
        let d = self.doc.as_ref().unwrap();
        let mut ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let mut r = ok();
        match name {
            "DISTANCE" => {
                let p = list("points");
                if p.len() < 2 {
                    return fail("points: two or more [x, y, z]");
                }
                let seg: Vec<f64> = p.windows(2).map(|w| w[0].distance(w[1])).collect();
                let total: f64 = seg.iter().sum();
                let dl = p[p.len() - 1] - p[0];
                r["segments"] = json!(seg);
                r["total"] = json!(total);
                r["delta"] = json!([dl.x, dl.y, dl.z]);
                r["message"] = json!(format!("Total length = {total:.3}"));
            }
            "ANGLE" if !args["ids"].is_null() => {
                if ids.len() != 2 {
                    return fail("ANGLE between faces needs two ids");
                }
                let at = list("at");
                if at.len() < 2 {
                    return fail("at: two points");
                }
                let face = |id: &str, p: DVec3| d.entities().iter().find(|e| e.id == id).and_then(|e| {
                    let (faces, _) = mesh_of(e);
                    face_near(&faces, p).map(|k| faces[k].clone())
                });
                let (Some(f1), Some(f2)) = (face(&ids[0], at[0]), face(&ids[1], at[1])) else { return fail("Both entities must have faces") };
                let (Some(n1), Some(n2)) = (face_normal(&f1), face_normal(&f2)) else { return fail("A face has no plane") };
                let a = planes_angle(n1, n2).unwrap_or(0.0);
                r["angle"] = json!(a);
                r["other"] = json!(180.0 - a);
                r["message"] = json!(format!("Angle = {a:.3}° ({:.3}°)", 180.0 - a));
            }
            "ANGLE" => {
                let p = list("points");
                if p.len() != 3 {
                    return fail("ANGLE needs three points: a, vertex, b");
                }
                let (Some(u), Some(v)) = ((p[0] - p[1]).try_normalize(), (p[2] - p[1]).try_normalize()) else { return fail("The points must differ from the vertex") };
                let a = u.dot(v).clamp(-1.0, 1.0).acos().to_degrees();
                r["angle"] = json!(a);
                r["message"] = json!(format!("Angle = {a:.3}°"));
            }
            _ => {
                if ids.is_empty() {
                    ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
                }
                if ids.is_empty() {
                    return fail("AREA needs ids (or a selection)");
                }
                let at = list("at");
                if !args["at"].is_null() && at.len() != ids.len() {
                    return fail("AREA needs one point in at for each id");
                }
                let (mut items, mut skipped, mut total) = (Vec::new(), Vec::new(), 0.0);
                for (i, id) in ids.iter().enumerate() {
                    let Some(k) = d.entities().iter().position(|e| &e.id == id) else { skipped.push(id.clone()); continue };
                    let e = &d.entities()[k];
                    let closed = matches!(e.drawing(), Some(sumi_file::drawing::Drawing::Polyline { closed: true })) && e.pts.len() >= 9;
                    let poly = || -> f64 {
                        let p: Vec<DVec3> = sumi_geom::sweep::profile_points(e).map(|x| x.0).unwrap_or_default();
                        polygon_area(&p)
                    };
                    let (faces, _) = mesh_of(e);
                    let a = if !at.is_empty() {
                        if closed { poly() } else { face_near(&faces, at[i]).map(|f| polygon_area(&faces[f])).unwrap_or(-1.0) }
                    } else if !faces.is_empty() {
                        faces.iter().map(|f| polygon_area(f)).sum()
                    } else if let Some(it) = d.items.iter().find(|it| it.entity == k).filter(|it| !it.geo.own().is_empty()) {
                        it.geo.own().chunks_exact(3).map(|t| {
                            let q: Vec<DVec3> = t.iter().map(|v| DVec3::new(v.pos[0] as f64, v.pos[1] as f64, v.pos[2] as f64)).collect();
                            polygon_area(&q)
                        }).sum()
                    } else if closed || matches!(e.drawing(), Some(sumi_file::drawing::Drawing::Circle { .. })) {
                        poly()
                    } else {
                        -1.0
                    };
                    if a < 0.0 {
                        skipped.push(id.clone());
                        continue;
                    }
                    items.push(json!({"id": id, "area": a}));
                    total += a;
                }
                if items.is_empty() {
                    let mut f = fail("No surface to measure");
                    f["skipped"] = json!(skipped);
                    return f;
                }
                r["area"] = json!(total);
                r["items"] = json!(items);
                r["skipped"] = json!(skipped);
                r["message"] = json!(format!("Area = {total:.3}"));
            }
        }
        r
    }

    /// `FIXTUREMODEL`: a real product model in place of a fixture kind's standard shape, or of some fixtures' (the
    /// fixture stays the same element: kind, wall, pipes, consumption); copied into the project, so the team gets it
    fn m_fixture_model(&mut self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let dir = d.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf());
        let file = args["file"].as_str().map(String::from);
        let scale = args["scale"].as_f64().unwrap_or(1.0);
        if scale <= 0.0 {
            return fail("scale must be over 0");
        }
        // the file brought into the project's assets folder: its path there
        let bring = |src: &str| -> Result<String, String> {
            let Some(dir) = &dir else { return Err("Save the project first: its models are kept in its folder".into()) };
            let path = std::path::PathBuf::from(src);
            let path = if path.is_absolute() { path } else { dir.join(&path) };
            sumi_geom::model3d::load(&path)?;
            if path.starts_with(dir) {
                return Ok(path.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"));
            }
            let files = sumi_file::pack::model_files(&path, "assets");
            for (rel, from) in &files {
                let to = dir.join(rel);
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                std::fs::copy(from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
            }
            Ok(format!("assets/{}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()))
        };
        let kind = args["kind"].as_str().map(String::from);
        let ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let mut r = ok();
        match (kind, ids.is_empty(), file) {
            (Some(k), _, Some(f)) => {
                let d = self.doc.as_mut().unwrap();
                let table = d.project.extra.entry("fixture_models").or_insert(json!({}));
                if f == "none" {
                    table.as_object_mut().map(|m| m.remove(&k));
                } else {
                    let rel = match bring(&f) {
                        Ok(r) => r,
                        Err(why) => return fail(why),
                    };
                    let d = self.doc.as_mut().unwrap();
                    d.project.extra.entry("fixture_models").or_insert(json!({}))[&k] = json!({"file": rel, "scale": scale});
                    r["file"] = json!(rel);
                }
                // back to the standard shape: the kind's own sizes
                if f == "none" {
                    let d = self.doc.as_mut().unwrap();
                    for e in d.entities_mut().iter_mut().filter(|e| e.entity == "PLUMBFIX" && e.extra.get("model").is_none()) {
                        if let Some(ElementData::PlumbFix(mut x)) = e.element() {
                            if x.kind == k {
                                let v = sumi_geom::fixtures::kind_values(&k);
                                (x.width, x.depth, x.height) = (v.0, v.1, v.2);
                                e.set_element(&ElementData::PlumbFix(x));
                            }
                        }
                    }
                }
            }
            (None, false, Some(f)) => {
                let val = match f.as_str() {
                    "kind" => Value::Null,
                    "none" => json!("none"),
                    _ => match bring(&f) {
                        Ok(rel) => {
                            r["file"] = json!(rel);
                            json!({"file": rel, "scale": scale})
                        }
                        Err(why) => return fail(why),
                    },
                };
                let d = self.doc.as_mut().unwrap();
                let mut step = Vec::new();
                for (i, e) in d.entities().iter().enumerate() {
                    if !ids.contains(&e.id) || e.entity != "PLUMBFIX" {
                        continue;
                    }
                    let mut x = e.clone();
                    if val.is_null() {
                        x.extra.remove("model");
                    } else {
                        x.extra.insert("model".into(), val.clone());
                    }
                    if val == json!("none") || val.is_null() {
                        if let Some(ElementData::PlumbFix(mut f)) = x.element() {
                            let v = sumi_geom::fixtures::kind_values(&f.kind);
                            (f.width, f.depth, f.height) = (v.0, v.1, v.2);
                            x.set_element(&ElementData::PlumbFix(f));
                        }
                    }
                    step.push(crate::tools::Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(x) });
                }
                if step.is_empty() {
                    return fail("ids must be fixtures (PLUMBFIX)");
                }
                r["modified"] = json!(ids);
                crate::tools::apply(d, &step);
                self.history.push(step);
            }
            (_, _, None) => {}
            _ => return fail("FIXTUREMODEL needs kind or ids, with file"),
        }
        let d = self.doc.as_mut().unwrap();
        d.dirty = true;
        d.rebuild_all();
        self.mark_all();
        // the list: each kind's model, and the fixtures with their own
        let d = self.doc.as_ref().unwrap();
        let mut ctx = sumi_geom::Ctx::new(&d.project);
        ctx.project_dir = d.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf());
        let kinds: Vec<Value> = ctx
            .fixture_models
            .iter()
            .map(|(k, (f, sc))| {
                let size = ctx.project_dir.as_ref().and_then(|dd| sumi_geom::model3d::load(&dd.join(f)).ok()).map(|m| (m.size() * *sc).to_array());
                json!({"kind": k, "file": f, "scale": sc, "size": size, "fixtures": d.entities().iter().filter(|e| e.entity == "PLUMBFIX" && matches!(e.element(), Some(ElementData::PlumbFix(x)) if x.kind == *k)).count()})
            })
            .collect();
        let own: Vec<Value> = d.entities().iter().filter(|e| e.entity == "PLUMBFIX").filter_map(|e| e.extra.get("model").map(|m| json!({"id": e.id, "model": m}))).collect();
        r["kinds"] = json!(kinds);
        r["fixtures"] = json!(own);
        r
    }

    /// `NURBSFIT` (`DoNurbsFit`, `NurbsFit`): a NURBSSURFACE fitted to faces of a MESH (with replace, those faces go,
    /// or the mesh if all); one undo step
    fn m_nurbsfit(&mut self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let id = args["ids"].get(0).and_then(Value::as_str).map(String::from).or_else(|| args["id"].as_str().map(String::from))
            .or_else(|| self.selection.first().and_then(|&i| d.entities().get(i)).map(|e| e.id.clone()));
        let Some(i) = id.and_then(|id| d.entities().iter().position(|e| e.id == id)) else { return fail("NURBSFIT works on the faces of a MESH") };
        let e = d.entities()[i].clone();
        let (faces, looks) = mesh_of(&e);
        if e.entity != "MESH" || faces.is_empty() {
            return fail("NURBSFIT works on the faces of a MESH");
        }
        let nu = args["density"].as_f64().unwrap_or(8.0) as usize;
        let nv = args["density_v"].as_f64().map(|v| v as usize).unwrap_or(nu);
        let deg = args["degree"].as_f64().unwrap_or(3.0) as usize;
        let at: Vec<DVec3> = args["at"].as_array().map(|a| a.iter().flat_map(|v| v.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| v.as_f64().into_iter().collect::<Vec<_>>())).collect::<Vec<_>>()).unwrap_or_default().chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect();
        let picked: Vec<usize> = if at.is_empty() {
            (0..faces.len()).collect()
        } else {
            let mut v = Vec::new();
            for p in &at {
                if let Some(k) = sumi_geom::imprint::face_near(&faces, *p) {
                    if !v.contains(&k) {
                        v.push(k);
                    }
                }
            }
            v
        };
        let chosen: Vec<Vec<DVec3>> = picked.iter().map(|&k| faces[k].clone()).collect();
        let (ns, max, rms) = match sumi_geom::nurbs::fit(&chosen, nu, nv, deg) {
            Ok(x) => x,
            Err(why) => return fail(why),
        };
        let first = [ns.control_points[0], ns.control_points[1], ns.control_points[2]];
        let message = format!("NURBS surface {} x {}, max deviation {max:.3}", ns.count_u, ns.count_v);
        let mut c = json!({"entity": "NURBSSURFACE", "layer": e.layer, "color": e.color, "pts": first, "nurbs": ns});
        if let Some(t) = e.extra.get("texture") {
            c["texture"] = t.clone();
        }
        let k0 = self.history.len();
        let mut r = self.cmd("ADD", &json!({"entity": c}));
        if r["ok"] != json!(true) {
            return r;
        }
        if args["replace"].as_bool() == Some(true) {
            if picked.len() >= faces.len() {
                let x = self.cmd("DELETE", &json!({"ids": [e.id]}));
                r["deleted"] = x["deleted"].clone();
            } else {
                let mut x = e.clone();
                let keep: Vec<usize> = (0..faces.len()).filter(|k| !picked.contains(k)).collect();
                x.extra.insert("faces".into(), json!(keep.iter().map(|&k| faces[k].iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
                for (key, pick) in [("face_finishes", 0), ("face_textures", 1)] {
                    let names: Vec<String> = keep.iter().map(|&k| looks.get(k).map(|l| if pick == 0 { l.0.clone() } else { l.1.clone() }).unwrap_or_default()).collect();
                    if names.iter().any(|s| !s.is_empty()) {
                        x.extra.insert(key.into(), json!(names));
                    } else {
                        x.extra.remove(key);
                    }
                }
                let d = self.doc.as_mut().unwrap();
                let step = vec![crate::tools::Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(x) }];
                crate::tools::apply(d, &step);
                self.history.push(step);
                r["modified"] = json!([e.id]);
            }
        }
        self.history.merge_from(k0);
        self.mark_all();
        r["max_deviation"] = json!(max);
        r["rms_deviation"] = json!(rms);
        r["message"] = json!(message);
        r
    }

    /// `FILLET`, `CHAMFER` (`DoFillet`, `MeshFillet`): one edge or corner of a MESH, one undo step
    fn m_fillet(&mut self, chamfer: bool, args: &Value) -> Value {
        let (word, size_key) = if chamfer { ("CHAMFER", "distance") } else { ("FILLET", "radius") };
        let d = self.doc.as_ref().unwrap();
        let id = args["id"].as_str().map(String::from).or_else(|| args["ids"].get(0).and_then(Value::as_str).map(String::from));
        let i = match id {
            Some(id) => match d.entities().iter().position(|e| e.id == id) {
                Some(i) => Some(i),
                None => return fail(format!("No entity {id}")),
            },
            None => self.selection.iter().copied().find(|&i| d.entities().get(i).is_some_and(|e| e.entity == "MESH")),
        };
        let Some(i) = i.filter(|&i| d.entities()[i].entity == "MESH") else { return fail(format!("{word} needs a MESH: id, or select one")) };
        let size = args[size_key].as_f64().unwrap_or(0.0);
        if size <= 0.0 {
            return fail(format!("{word} needs {size_key} > 0"));
        }
        let e = &d.entities()[i];
        let (faces, looks) = mesh_of(e);
        let mut f = sumi_geom::fillet::Fillet::new(&faces, chamfer);
        let mut r = ok();
        let res = if let Some(c) = point_of(&args["corner"]) {
            r["corner"] = json!([c.x, c.y, c.z]);
            f.corner_fillet(c, size, chamfer)
        } else {
            let edge = if let Some(at) = point_of(&args["at"]) {
                match f.nearest_edge(at) {
                    Some(e) => e,
                    None => return fail("The mesh has no edge between two faces"),
                }
            } else {
                match (point_of(&args["a"]), point_of(&args["b"])) {
                    (Some(a), Some(b)) => [a, b],
                    _ => return fail(format!("{word} needs the edge: a and b, at, or corner")),
                }
            };
            r["edge"] = json!([[edge[0].x, edge[0].y, edge[0].z], [edge[1].x, edge[1].y, edge[1].z]]);
            f.edge_fillet(edge[0], edge[1], size, chamfer)
        };
        if let Err(why) = res {
            return fail(why);
        }
        // the faces in place keep their looks; the new ones take none
        let out = f.faces();
        let mut x = e.clone();
        x.extra.insert("faces".into(), json!(out.iter().map(|q| q.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
        for (k, pick) in [("face_finishes", 0), ("face_textures", 1)] {
            let names: Vec<String> = (0..out.len()).map(|j| looks.get(j).map(|l| if pick == 0 { l.0.clone() } else { l.1.clone() }).unwrap_or_default()).collect();
            if names.iter().any(|s| !s.is_empty()) {
                x.extra.insert(k.into(), json!(names));
            } else {
                x.extra.remove(k);
            }
        }
        let n = out.len();
        let d = self.doc.as_mut().unwrap();
        let step = vec![crate::tools::Change::Set { at: i, old: Box::new(d.entities()[i].clone()), new: Box::new(x.clone()) }];
        crate::tools::apply(d, &step);
        self.history.push(step);
        self.mark_all();
        r["modified"] = json!([x.id]);
        r["faces"] = json!(n);
        r
    }

    /// `STRETCH` (`DoStretch`, `MeshStretch`): meshes and polylines cut and extruded; lines, nodes and structural
    /// members move their points beyond; anything else moves whole if all beyond, else can't; one undo step
    fn m_stretch(&mut self, args: &Value) -> Value {
        use sumi_geom::stretch::Stretch;
        let d = self.doc.as_ref().unwrap();
        let mut ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if ids.is_empty() {
            ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
        }
        if ids.is_empty() {
            return fail("STRETCH needs ids (or a selection)");
        }
        let Some(base) = point_of(&args["base"]) else { return fail("STRETCH needs base: a point [x, y, z] of the cut plane") };
        let (axis, dist) = match (point_of(&args["to"]), point_of(&args["axis"]), args["distance"].as_f64()) {
            (Some(to), _, _) => (to - base, (to - base).length()),
            (None, Some(a), Some(dd)) => (a, dd),
            _ => return fail("STRETCH needs to, or axis and distance"),
        };
        if axis.try_normalize().is_none() || dist == 0.0 {
            return fail("STRETCH needs a direction and a distance that are not zero");
        }
        let (mut done, mut skipped, mut reasons) = (Vec::new(), Vec::<String>::new(), Vec::<String>::new());
        for id in &ids {
            let Some(i) = d.entities().iter().position(|e| &e.id == id) else { continue };
            let e = &d.entities()[i];
            let mut st = Stretch::new(base, axis, dist).unwrap();
            let mut x = e.clone();
            let r: Result<bool, String> = match e.entity.as_str() {
                "MESH" => {
                    let (faces, looks) = mesh_of(e);
                    st.mesh(&faces).map(|o| {
                        o.map(|(f, src)| {
                            x.extra.insert("faces".into(), json!(f.iter().map(|q| q.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
                            for (k, pick) in [("face_finishes", 0), ("face_textures", 1)] {
                                let names: Vec<String> = src.iter().map(|s| s.and_then(|k| looks.get(k)).map(|l| if pick == 0 { l.0.clone() } else { l.1.clone() }).unwrap_or_default()).collect();
                                if names.iter().any(|s| !s.is_empty()) {
                                    x.extra.insert(k.into(), json!(names));
                                } else {
                                    x.extra.remove(k);
                                }
                            }
                        })
                        .is_some()
                    })
                }
                "POLYLINE" => {
                    let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
                    let closed = matches!(e.drawing(), Some(sumi_file::drawing::Drawing::Polyline { closed: true }));
                    st.polyline(&p, closed).map(|o| {
                        o.map(|q| x.pts = q.iter().flat_map(|p| [p.x, p.y, p.z]).collect()).is_some()
                    })
                }
                g => {
                    let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
                    let beyond = p.iter().filter(|q| st.moves(**q)).count();
                    let inside = p.iter().filter(|q| st.inside(**q)).count();
                    if beyond == 0 && inside == 0 {
                        Ok(false)
                    } else if inside > 0 {
                        Err("A point is inside the strip that would be removed".into())
                    } else if matches!(g, "LINE" | "NODE" | "COLUMN" | "BEAM" | "SLAB" | "FOOTING") {
                        // the points beyond; a slab cut has to stay flat
                        let flat_ok = g != "SLAB" || beyond == p.len() || p.len() < 3 || (p[1] - p[0]).cross(p[2] - p[0]).try_normalize().is_none_or(|n| n.dot(axis.normalize()).abs() <= 1e-6);
                        if !flat_ok {
                            Err("A slab can only be stretched along its own plane".into())
                        } else {
                            let v = st.shift();
                            x.pts = p.iter().flat_map(|q| { let r = if st.moves(*q) { *q + v } else { *q }; [r.x, r.y, r.z] }).collect();
                            Ok(true)
                        }
                    } else if beyond < p.len() {
                        Err(format!("A {g} crossed by the plane can't be stretched"))
                    } else {
                        let v = st.shift();
                        x.pts = p.iter().flat_map(|q| { let r = *q + v; [r.x, r.y, r.z] }).collect();
                        Ok(true)
                    }
                }
            };
            match r {
                Ok(true) => done.push((i, x)),
                Ok(false) => {}
                Err(why) => {
                    skipped.push(id.clone());
                    reasons.push(why);
                }
            }
        }
        if done.is_empty() {
            let mut r = fail(reasons.first().cloned().unwrap_or_else(|| "Nothing is beyond the cut plane".into()));
            r["skipped"] = json!(skipped);
            r["reasons"] = json!(reasons);
            return r;
        }
        let d = self.doc.as_mut().unwrap();
        let modified: Vec<String> = done.iter().map(|(_, x)| x.id.clone()).collect();
        let step: Vec<_> = done.into_iter().map(|(i, x)| crate::tools::Change::Set { at: i, old: Box::new(d.entities()[i].clone()), new: Box::new(x) }).collect();
        crate::tools::apply(d, &step);
        self.history.push(step);
        self.mark_all();
        let mut r = ok();
        r["modified"] = json!(modified);
        r["skipped"] = json!(skipped);
        r["reasons"] = json!(reasons);
        r
    }

    /// `OFFSET` (`DoOffset`, `MeshOffset`): a copy grown or shrunk, or with shell the MESH made hollow in place; what
    /// can't be is skipped with its reason; one undo step
    fn m_offset(&mut self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let mut ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if ids.is_empty() {
            ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
        }
        if ids.is_empty() {
            return fail("OFFSET needs ids (or a selection)");
        }
        let Some(dist) = args["distance"].as_f64() else { return fail("OFFSET needs distance") };
        if dist == 0.0 {
            return fail("The distance must not be zero");
        }
        let shell = args["shell"].as_bool() == Some(true);
        let side = point_of(&args["side"]);
        let (mut done, mut skipped, mut reasons) = (Vec::new(), Vec::<String>::new(), Vec::<String>::new());
        for id in &ids {
            let Some(i) = d.entities().iter().position(|e| &e.id == id) else { continue };
            let e = &d.entities()[i];
            let mut x = e.clone();
            let res: Result<(), String> = match e.entity.as_str() {
                "MESH" => {
                    let (faces, looks) = mesh_of(e);
                    let strip: sumi_geom::imprint::Look = (String::new(), e.extra.get("texture").and_then(Value::as_str).unwrap_or("").to_string());
                    sumi_geom::offset::offset_mesh(&faces, &looks, dist, shell, &strip).map(|(f, l)| {
                        x.extra.insert("faces".into(), json!(f.iter().map(|q| q.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
                        for (k, pick) in [("face_finishes", 0), ("face_textures", 1)] {
                            let names: Vec<String> = l.iter().map(|lk| if pick == 0 { lk.0.clone() } else { lk.1.clone() }).collect();
                            if names.iter().any(|s| !s.is_empty()) {
                                x.extra.insert(k.into(), json!(names));
                            } else {
                                x.extra.remove(k);
                            }
                        }
                    })
                }
                _ if shell && matches!(e.entity.as_str(), "LINE" | "POLYLINE" | "CIRCLE" | "ARC" | "RECTANGLE" | "POLYGON") => Err("Only a MESH can be made a shell".into()),
                "LINE" | "POLYLINE" | "CIRCLE" | "ARC" | "RECTANGLE" | "POLYGON" => {
                    // a curve becomes the polyline of its points (the original stays)
                    let (p, closed) = if e.entity == "LINE" {
                        (e.points().map(DVec3::from).collect::<Vec<_>>(), false)
                    } else {
                        sumi_geom::sweep::profile_points(e).unwrap_or_default()
                    };
                    let ext = e.extrusion.map(DVec3::from).filter(|_| e.entity != "LINE");
                    match sumi_geom::offset::curve_plane(&p, ext, self.plane.normal()) {
                        None => Err("The curve is not flat".into()),
                        Some(n) => sumi_geom::offset::offset_curve(&p, closed, n, dist, side).map(|q| {
                            x.pts = q.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
                            if e.entity != "LINE" {
                                x.entity = "POLYLINE".into();
                                x.fparam = None;
                                x.sparam = None;
                                x.iparam = None;
                                x.set_drawing(&sumi_file::drawing::Drawing::Polyline { closed });
                            }
                        }),
                    }
                }
                g => Err(format!("A {g} can't be offset")),
            };
            match res {
                Ok(()) => done.push((i, x)),
                Err(why) => {
                    skipped.push(id.clone());
                    reasons.push(why);
                }
            }
        }
        if done.is_empty() {
            let mut r = fail(reasons.first().cloned().unwrap_or_default());
            r["skipped"] = json!(skipped);
            r["reasons"] = json!(reasons);
            return r;
        }
        let d = self.doc.as_mut().unwrap();
        let mut r = ok();
        if shell {
            let step: Vec<_> = done.into_iter().map(|(i, x)| crate::tools::Change::Set { at: i, old: Box::new(d.entities()[i].clone()), new: Box::new(x) }).collect();
            r["modified"] = json!(step.iter().map(|c| match c { crate::tools::Change::Set { new, .. } => new.id.clone(), _ => String::new() }).collect::<Vec<_>>());
            crate::tools::apply(d, &step);
            self.history.push(step);
        } else {
            let new: Vec<sumi_file::Entity> = done.into_iter().map(|(_, mut x)| { x.id = d.new_id(); x }).collect();
            r["created"] = json!(new.iter().map(|e| e.id.clone()).collect::<Vec<_>>());
            crate::tools::append(d, &mut self.history, new);
        }
        self.mark_all();
        r["skipped"] = json!(skipped);
        r["reasons"] = json!(reasons);
        r
    }

    /// `CUT` (`DoCut`, `MeshCut`): what the plane crosses is cut; with both kept, a copy takes the front; what is
    /// wholly on the side removed goes; one undo step
    fn m_cut(&mut self, args: &Value) -> Value {
        use sumi_geom::meshcut::Plane;
        let d = self.doc.as_ref().unwrap();
        let mut ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if ids.is_empty() {
            ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
        }
        if ids.is_empty() {
            return fail("CUT needs ids (or a selection)");
        }
        let (Some(base), Some(normal)) = (point_of(&args["base"]), point_of(&args["normal"])) else {
            return fail("CUT needs base and normal: a point of the plane and its normal [x, y, z]");
        };
        let Some(normal) = normal.try_normalize() else { return fail("The normal must not be zero") };
        let keep: i32 = if let Some(sp) = point_of(&args["side"]) {
            let k = (sp - base).dot(normal);
            if k == 0.0 {
                return fail("The side point is on the plane");
            }
            k.signum() as i32
        } else {
            match args["keep"].as_str().unwrap_or("both").to_lowercase().as_str() {
                "both" => 0,
                "front" => 1,
                "back" => -1,
                _ => return fail("keep must be both, front or back"),
            }
        };
        let probe = Plane::new(base, normal, 1).unwrap();
        let (mut cut, mut delete, mut skipped, mut reasons) = (Vec::new(), Vec::new(), Vec::<String>::new(), Vec::<String>::new());
        for id in &ids {
            let Some(i) = d.entities().iter().position(|e| &e.id == id) else { continue };
            let e = &d.entities()[i];
            let (faces, _) = mesh_of(e);
            let pts: Vec<DVec3> = if faces.is_empty() { e.points().map(DVec3::from).collect() } else { faces.concat() };
            let side = probe.side_of(&pts);
            if side == 0 {
                if matches!(e.entity.as_str(), "MESH" | "LINE" | "POLYLINE") {
                    cut.push(i);
                } else {
                    skipped.push(id.clone());
                    reasons.push(format!("A {} crossed by the plane can't be cut", e.entity));
                }
            } else if keep != 0 && side == -keep {
                delete.push(id.clone());
            }
        }
        if cut.is_empty() && delete.is_empty() {
            let mut r = fail(reasons.first().cloned().unwrap_or_else(|| "The plane does not cut anything".into()));
            r["skipped"] = json!(skipped);
            r["reasons"] = json!(reasons);
            return r;
        }
        // each entity cut to one side: the entity's new form and the new pieces
        let one = |e: &sumi_file::Entity, side: i32, open: &mut bool| -> (sumi_file::Entity, Vec<sumi_file::Entity>) {
            let pl = Plane::new(base, normal, side).unwrap();
            let mut x = e.clone();
            let mut more = Vec::new();
            match e.entity.as_str() {
                "MESH" => {
                    let (faces, looks) = mesh_of(e);
                    let cap: sumi_geom::imprint::Look = (String::new(), e.extra.get("texture").and_then(Value::as_str).unwrap_or("").to_string());
                    let (f, l, op) = sumi_geom::meshcut::cut_mesh(&pl, &faces, &looks, &cap);
                    *open |= op;
                    let mut m = sumi_geom::imprint::Mesh::new(&f, &l);
                    let mut y = mesh_with(e, &mut m);
                    // the faces as cut, not re-oriented
                    y.extra.insert("faces".into(), json!(f.iter().map(|q| q.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
                    x = y;
                }
                "LINE" => {
                    let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
                    let q = pl.cut_line(p[0], p[1]);
                    x.pts = q.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
                }
                _ => {
                    let p: Vec<DVec3> = e.points().map(DVec3::from).collect();
                    let closed = matches!(e.drawing(), Some(sumi_file::drawing::Drawing::Polyline { closed: true }));
                    let runs = pl.cut_polyline(&p, closed);
                    for (k, r) in runs.iter().enumerate() {
                        let mut y = e.clone();
                        y.pts = r.iter().flat_map(|p| [p.x, p.y, p.z]).collect();
                        y.set_drawing(&sumi_file::drawing::Drawing::Polyline { closed: false });
                        if k == 0 { x = y } else { more.push(y) }
                    }
                }
            }
            (x, more)
        };
        let d = self.doc.as_mut().unwrap();
        let k0 = self.history.len();
        let (mut step, mut new, mut modified, mut open) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for &i in &cut {
            let e = d.entities()[i].clone();
            let mut op = false;
            if keep == 0 {
                // both sides: the original keeps the back, a copy the front
                let (mut front, more) = one(&e, 1, &mut op);
                front.id = d.new_id();
                new.push(front);
                for mut m in more {
                    m.id = d.new_id();
                    new.push(m);
                }
            }
            let (x, more) = one(&e, if keep == 0 { -1 } else { keep }, &mut op);
            for mut m in more {
                m.id = d.new_id();
                new.push(m);
            }
            if op {
                open.push(e.id.clone());
            }
            modified.push(e.id.clone());
            step.push(crate::tools::Change::Set { at: i, old: Box::new(e), new: Box::new(x) });
        }
        crate::tools::apply(d, &step);
        self.history.push(step);
        let created: Vec<String> = new.iter().map(|e| e.id.clone()).collect();
        if !new.is_empty() {
            crate::tools::append(d, &mut self.history, new);
        }
        let mut r = if delete.is_empty() { ok() } else { self.cmd("DELETE", &json!({"ids": delete})) };
        self.history.merge_from(k0);
        self.mark_all();
        r["created"] = json!(created);
        r["modified"] = json!(modified);
        r["skipped"] = json!(skipped);
        r["reasons"] = json!(reasons);
        r["open"] = json!(open);
        r
    }

    /// `PLANE` (`DoPlane`)
    fn m_plane(&mut self, args: &Value) -> Value {
        let mut r = ok();
        if let Some(p) = args.get("plane").filter(|v| !v.is_null()) {
            let Some(pl) = p.as_str().and_then(sumi_geom::solids::Plane::parse) else {
                return fail("plane must be XY, XZ (the ground, the default) or YZ");
            };
            self.plane = pl;
            r["changed"] = json!(true);
        }
        r["plane"] = json!(self.plane.name());
        r["normal"] = json!(self.plane.normal().to_array());
        r["message"] = json!(format!("Drawing plane {}", self.plane.name()));
        r
    }

    /// `REVOLVE`, `SWEEP` (`MeshSweep`): a MESH per profile, on its layer and in its colour, one undo step
    fn m_sweep(&mut self, name: &str, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let mut ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if ids.is_empty() {
            ids = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
        }
        let pt = |k: &str| -> Option<DVec3> {
            let a: Vec<f64> = args[k].as_array()?.iter().flat_map(|v| v.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| v.as_f64().into_iter().collect::<Vec<_>>())).collect();
            (a.len() >= 3).then(|| DVec3::new(a[0], a[1], a[2]))
        };
        let path = if name == "SWEEP" {
            let Some(pid) = args["path"].as_str().map(String::from).or_else(|| args["path"].as_f64().map(|f| format!("{f}"))) else {
                return fail("SWEEP needs path: the id of a line, polyline or spline");
            };
            let Some(pe) = d.entities().iter().find(|e| e.id == pid) else { return fail(format!("No entity {pid}")) };
            ids.retain(|i| *i != pid);
            if ids.is_empty() {
                return fail("SWEEP needs a profile besides the path");
            }
            match sumi_geom::sweep::profile_points(pe) {
                Ok(p) => Some(p),
                Err(why) => return fail(why),
            }
        } else {
            None
        };
        if ids.is_empty() {
            return fail(format!("{name} needs ids (or a selection)"));
        }
        let base = pt("base");
        if name == "REVOLVE" && base.is_none() {
            return fail("REVOLVE needs base: a point of the axis");
        }
        let axis = match (pt("to"), pt("axis")) {
            (Some(to), _) => to - base.unwrap_or_default(),
            (None, Some(a)) => a,
            _ => self.plane.normal(),
        };
        let angle = args["angle"].as_f64().unwrap_or(360.0);
        let segs = args["segments"].as_f64().unwrap_or(0.0);
        if segs < 0.0 || segs.fract() != 0.0 {
            return fail("segments must be an integer >= 1 (or none: from the curve tolerance)");
        }
        let align = args["align"].as_bool().unwrap_or(true);
        // all first, so nothing is left half done
        let mut out: Vec<(Vec<Vec<DVec3>>, String, i64)> = Vec::new();
        let mut closed = Vec::new();
        for id in &ids {
            let Some(e) = d.entities().iter().find(|e| &e.id == id) else { return fail(format!("Unknown id {id}")) };
            let made = sumi_geom::sweep::profile_points(e).and_then(|(prof, c)| match &path {
                Some((pp, pc)) => sumi_geom::sweep::sweep(&prof, c, pp, *pc, base, align),
                None => sumi_geom::sweep::revolve(&prof, c, base.unwrap(), axis, angle, segs as usize),
            });
            match made {
                Ok((faces, solid)) => {
                    out.push((faces, e.layer.clone(), e.color));
                    closed.push(solid);
                }
                Err(why) => return fail(format!("{id}: {why}")),
            }
        }
        let ents: Vec<Value> = out
            .into_iter()
            .map(|(faces, layer, color)| json!({"entity": "MESH", "layer": layer, "color": color, "faces": faces.iter().map(|f| f.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()}))
            .collect();
        let mut r = self.cmd("ADD", &json!({"entities": ents}));
        r["closed"] = json!(closed);
        r
    }

    /// `PAINT` (`DoPaint`): faces of meshes take a finish (from the library if the design lacks it)
    fn m_paint(&mut self, args: &Value) -> Value {
        let finish = args["finish"].as_str().unwrap_or("").to_string();
        if !finish.is_empty() && !self.doc.as_ref().unwrap().project.finishes.iter().any(|f| f.name == finish) {
            // `Coats.FindFinish`: a library one comes in with its coats
            let Some(lib) = super::materials::library().finishes.into_iter().find(|f| f.name == finish) else {
                return fail(format!("Unknown finish {finish}"));
            };
            let r = self.cmd("FINISH", &json!({"name": finish, "create": true, "layers": lib.layers}));
            if r["ok"] != json!(true) {
                return r;
            }
        }
        let d = self.doc.as_ref().unwrap();
        let faces_of = |e: &sumi_file::Entity| -> Vec<Vec<DVec3>> {
            e.extra.get("faces").and_then(Value::as_array).map(|a| a.iter().map(|f| f.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default().chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect()).collect()).unwrap_or_default()
        };
        // which faces: (entity index, face index)
        let mut want: Vec<(usize, usize)> = Vec::new();
        let mut skipped: Vec<String> = Vec::new();
        if let Some(list) = args["faces"].as_array() {
            for v in list {
                let (Some(id), Some(k)) = (v.get(0).and_then(|x| x.as_str().map(String::from).or_else(|| x.as_f64().map(|f| format!("{f}")))), v.get(1).and_then(Value::as_u64)) else {
                    return fail("faces must be a list of [id, index]");
                };
                let Some(i) = d.entities().iter().position(|e| e.id == id) else { return fail(format!("Unknown id {id}")) };
                let e = &d.entities()[i];
                if e.entity != "MESH" || k as usize >= faces_of(e).len() {
                    return fail(format!("{id} has no face {k}"));
                }
                if !want.contains(&(i, k as usize)) {
                    want.push((i, k as usize));
                }
            }
        } else {
            let ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if ids.is_empty() {
                return fail("PAINT needs ids or faces");
            }
            // [[x, y, z], ...] as Gambas takes it, or the numbers in a row
            let at: Vec<DVec3> = args["at"].as_array().map(|a| a.iter().flat_map(|v| v.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| v.as_f64().into_iter().collect::<Vec<_>>())).collect::<Vec<_>>()).unwrap_or_default().chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect();
            if ids.len() > 1 && !at.is_empty() && at.len() != ids.len() {
                return fail("PAINT with several ids needs one point in at for each id");
            }
            for (n, id) in ids.iter().enumerate() {
                let Some(i) = d.entities().iter().position(|e| &e.id == id) else { return fail(format!("Unknown id {id}")) };
                let e = &d.entities()[i];
                let faces = faces_of(e);
                if e.entity != "MESH" || faces.is_empty() {
                    skipped.push(id.clone());
                    continue;
                }
                if at.is_empty() {
                    want.extend((0..faces.len()).map(|k| (i, k)));
                } else {
                    for (j, p) in at.iter().enumerate() {
                        if ids.len() > 1 && j != n {
                            continue;
                        }
                        if let Some(k) = sumi_geom::imprint::face_near(&faces, *p) {
                            if !want.contains(&(i, k)) {
                                want.push((i, k));
                            }
                        }
                    }
                }
            }
        }
        let mut r = ok();
        if !skipped.is_empty() {
            r["skipped"] = json!(skipped);
            r["reasons"] = json!(["Only the faces of meshes can have a finish (for now)"]);
        }
        r["faces"] = json!(want.len());
        if want.is_empty() {
            return r;
        }
        let d = self.doc.as_mut().unwrap();
        let mut step = Vec::new();
        let mut touched: Vec<usize> = want.iter().map(|w| w.0).collect();
        touched.dedup();
        touched.sort();
        touched.dedup();
        let mut modified = Vec::new();
        for i in touched {
            let e = &d.entities()[i];
            let n = faces_of(e).len();
            let mut names: Vec<String> = (0..n).map(|k| e.extra.get("face_finishes").and_then(|a| a.get(k)).and_then(Value::as_str).unwrap_or("").to_string()).collect();
            for &(_, k) in want.iter().filter(|w| w.0 == i) {
                names[k] = finish.clone();
            }
            let mut x = e.clone();
            if names.iter().any(|s| !s.is_empty()) {
                x.extra.insert("face_finishes".into(), json!(names));
            } else {
                x.extra.remove("face_finishes");
            }
            modified.push(e.id.clone());
            step.push(crate::tools::Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(x) });
        }
        crate::tools::apply(d, &step);
        self.history.push(step);
        self.mark_all();
        r["modified"] = json!(modified);
        r
    }

    fn m_layer(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let Some(name) = args["name"].as_str() else { return fail("LAYER needs name") };
        if !d.project.layers.iter().any(|l| l.name == name) {
            if args["create"].as_bool() != Some(true) {
                return fail(format!("Unknown layer {name}"));
            }
            let l: sumi_file::model::Layer = serde_json::from_value(json!({"Name": name, "Visible": true})).unwrap_or_default();
            d.project.layers.push(sumi_file::model::Layer { name: name.into(), visible: true, ..l });
        }
        let l = d.project.layers.iter_mut().find(|l| l.name == name).unwrap();
        if let Some(c) = args["color"].as_i64() {
            l.colour = c;
        }
        if let Some(v) = args["visible"].as_bool() {
            l.visible = v;
        }
        if let Some(v) = args["frozen"].as_bool() {
            l.frozen = v;
        }
        if let Some(v) = args["locked"].as_bool() {
            l.locked = v;
        }
        // kept in the layer's own JSON, as Gambas writes it
        if let Some(t) = args["linetype"].as_str() {
            l.extra.insert("LineType".into(), json!(t));
        }
        if let Some(w) = args["linewidth"].as_f64() {
            l.extra.insert("LineWt".into(), json!(w as i64));
        }
        let out = json!({"name": l.name, "color": l.colour, "visible": l.visible, "frozen": l.frozen, "locked": l.locked});
        if args["current"].as_bool() == Some(true) {
            d.project.current.layer = name.into();
        }
        d.dirty = true;
        d.revision += 1;
        self.mark_all();
        let mut r = ok();
        r["layer"] = out;
        r
    }

    /// `SUPPORT`: nodes' restraints, by ids (a member: its first node), points or level; one undo step
    fn m_support(&mut self, args: &Value) -> Value {
        let d = self.doc.as_mut().unwrap();
        let ents = d.entities();
        let mut which: Vec<usize> = Vec::new();
        let node_of = |id: &str| -> Option<usize> {
            let e = ents.iter().find(|e| e.id == id)?;
            match e.element()? {
                ElementData::Node(_) => ents.iter().position(|x| x.id == id),
                ElementData::Member(m) => ents.iter().position(|x| x.id == m.node_i),
                _ => None,
            }
        };
        if let Some(a) = args["ids"].as_array() {
            for v in a {
                match v.as_str().and_then(node_of) {
                    Some(i) => which.push(i),
                    None => return fail(format!("{v} is not a node, column or beam")),
                }
            }
        }
        let points: Vec<DVec3> = match &args["at"] {
            Value::Array(a) if a.first().is_some_and(Value::is_number) => a.as_slice().chunks(3).filter_map(|q| Some(DVec3::new(q.first()?.as_f64()?, q.get(1)?.as_f64()?, q.get(2)?.as_f64()?))).collect(),
            Value::Array(a) => a.iter().filter_map(|q| { let q = q.as_array()?; Some(DVec3::new(q.first()?.as_f64()?, q.get(1)?.as_f64()?, q.get(2)?.as_f64()?)) }).collect(),
            _ => vec![],
        };
        for p in points {
            match ents.iter().position(|e| e.entity == "NODE" && e.points().next().is_some_and(|q| DVec3::from(q).distance(p) < 0.005)) {
                Some(i) => which.push(i),
                None => return fail(format!("No node at {p:?}")),
            }
        }
        if let Some(l) = args["level"].as_str() {
            which.extend(ents.iter().enumerate().filter(|(_, e)| matches!(e.element(), Some(ElementData::Node(n)) if n.level == l)).map(|(i, _)| i));
        }
        which.sort_unstable();
        which.dedup();
        if which.is_empty() {
            return fail("SUPPORT needs ids, at or level");
        }
        let kind = args["kind"].as_str();
        let mut step = Vec::new();
        for &i in &which {
            let e = &d.entities()[i];
            let Some(ElementData::Node(mut n)) = e.element() else { continue };
            match kind {
                Some("free") => n.set_restraints([0; 6]),
                Some("pinned") => n.set_restraints([1, 1, 1, 0, 0, 0]),
                Some("fixed") => n.set_restraints([1; 6]),
                Some(k) => return fail(format!("kind is free, pinned or fixed, not {k}")),
                None => {}
            }
            for (k, key) in ["ux", "uy", "uz", "rx", "ry", "rz"].iter().enumerate() {
                if let Some(b) = args[*key].as_bool() {
                    let mut r = n.restraints();
                    r[k] = b as i64;
                    n.set_restraints(r);
                }
            }
            let mut x = e.clone();
            x.set_element(&ElementData::Node(n));
            step.push(crate::tools::Change::Set { at: i, old: Box::new(e.clone()), new: Box::new(x) });
        }
        let ids: Vec<String> = which.iter().map(|&i| d.entities()[i].id.clone()).collect();
        crate::tools::apply(d, &step);
        self.history.push(step);
        self.mark_all();
        let mut r = ok();
        r["modified"] = json!(ids);
        r
    }

    fn m_stairs(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        let list: Vec<Value> = d
            .entities()
            .iter()
            .filter_map(|e| match e.element() {
                Some(ElementData::Stair(s)) => {
                    let p = e.points().next().map(DVec3::from).unwrap_or_default();
                    Some(json!({"id": e.id, "shape": s.shape, "bottom": s.bottom, "top": s.top, "height": s.height, "risers": sumi_geom::holes::stair_count(&s),
                        "riser": s.riser, "tread": s.tread, "blondel": s.blondel, "width": s.width, "headroom": s.headroom,
                        "volume": sumi_geom::stairs::volume(p, &s), "material": s.material, "problem": s.problem}))
                }
                _ => None,
            })
            .collect();
        let problems = list.iter().filter(|s| s["problem"].as_str().is_some_and(|x| !x.is_empty())).count();
        json!({"ok": true, "stairs": list, "problems": problems})
    }

    fn m_lifts(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        let list: Vec<Value> = d
            .entities()
            .iter()
            .filter_map(|e| match e.element() {
                Some(ElementData::Lift(l)) => Some(json!({"id": e.id, "bottom": l.bottom, "top": l.top, "machine": l.machine, "shaft": [l.width, l.depth],
                    "car": [l.car_width, l.car_depth], "door": [l.door_width, l.door_height], "pit": l.pit, "overhead": l.overhead,
                    "persons": l.persons, "power": l.power, "phases": l.phases, "problem": l.problem,
                    "walls": d.entities().iter().filter(|w| matches!(w.element(), Some(ElementData::ShearWall(s)) if s.lift == e.id)).count()})),
                _ => None,
            })
            .collect();
        let problems = list.iter().filter(|s| s["problem"].as_str().is_some_and(|x| !x.is_empty())).count();
        json!({"ok": true, "lifts": list, "problems": problems})
    }

    /// `TERRAIN` (`DoTerrain`): adds survey points (points, import of a CSV or .asc, a grid, contour lines), removes
    /// some or clears them, changes its values, creating it if needed; one undo step; then the report
    fn m_terrain_edit(&mut self, args: &Value) -> Value {
        use sumi_geom::survey;
        let d = self.doc.as_ref().unwrap();
        let mut new: Vec<DVec3> = Vec::new();
        let mut extra = serde_json::Map::new();
        if let Some(list) = args.get("points").filter(|v| !v.is_null()) {
            let Some(a) = list.as_array() else { return fail("points must be a list of [x, elevation, z]") };
            for v in a {
                let q: Vec<f64> = v.as_array().map(|x| x.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                if q.len() < 3 {
                    return fail("points must be a list of [x, elevation, z]");
                }
                new.push(DVec3::new(q[0], q[1], q[2]));
            }
        }
        let origin: Option<(f64, f64)> = match args.get("origin").filter(|v| !v.is_null()) {
            None => None,
            Some(v) => match v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()) {
                Some(o) if o.len() >= 2 => Some((o[0], o[1])),
                _ => return fail("origin must be [E, N] (or [x, z] with grid)"),
            },
        };
        if let Some(file) = args["import"].as_str().filter(|s| !s.is_empty()) {
            let Ok(text) = std::fs::read_to_string(file) else { return fail(format!("No file {file}")) };
            let (e0, n0) = origin.unwrap_or((0.0, 0.0));
            let got = if file.to_lowercase().ends_with(".asc") {
                survey::parse_asc(&text, e0, n0).map(|p| (p, None))
            } else {
                survey::parse_csv(&text, args["order"].as_str().unwrap_or("ENZ"), e0, n0).map(|(p, k)| (p, Some(k)))
            };
            match got {
                Ok((p, k)) => {
                    if let Some(k) = k {
                        extra.insert("skipped_rows".into(), json!(k));
                    }
                    if p.is_empty() {
                        return fail(format!("No points in {file}"));
                    }
                    extra.insert("imported".into(), json!(p.len()));
                    new.extend(p);
                }
                Err(why) => return fail(why),
            }
        }
        if let Some(g) = args.get("grid").filter(|v| !v.is_null()) {
            let (Some(rows), Some(sp)) = (g.as_array(), args["spacing"].as_f64()) else { return fail("grid needs rows of elevations, spacing and origin [x, z]") };
            let rows: Vec<Vec<f64>> = rows.iter().map(|r| r.as_array().map(|x| x.iter().filter_map(Value::as_f64).collect()).unwrap_or_default()).collect();
            let (x0, z0) = origin.unwrap_or((0.0, 0.0));
            match survey::from_grid(&rows, x0, z0, sp) {
                Ok(p) => new.extend(p),
                Err(why) => return fail(why),
            }
        }
        if let Some(c) = args.get("contours").filter(|v| !v.is_null()) {
            let ids: Vec<String> = match c {
                Value::Array(a) => a.iter().map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).collect(),
                Value::String(s) if s == "selection" => self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect(),
                _ => return fail("contours must be a list of ids, or selection"),
            };
            let (mut curves, mut skip) = (Vec::new(), Vec::new());
            for id in ids {
                let Some(e) = d.entities().iter().find(|e| e.id == id) else { return fail(format!("Unknown entity {id}")) };
                if !matches!(e.entity.as_str(), "LINE" | "POLYLINE" | "LWPOLYLINE") || e.pts.len() < 6 {
                    skip.push(format!("{} {}", e.entity, e.id));
                    continue;
                }
                curves.push(e.points().map(DVec3::from).collect::<Vec<_>>());
            }
            let every = if args["grid"].is_null() { args["spacing"].as_f64().unwrap_or(1.0) } else { 1.0 };
            let p = survey::from_curves(&curves, args["elevation"].as_f64(), every);
            if p.is_empty() {
                return fail("No contour lines among them: use LINE or POLYLINE");
            }
            new.extend(p);
            extra.insert("skipped".into(), json!(skip));
        }
        // what changes
        let mut props = serde_json::Map::new();
        if let Some(v) = args.get("platform").filter(|v| !v.is_null()) {
            if v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("auto")) {
                props.insert("auto".into(), json!(true));
            } else {
                let Some(f) = v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())) else { return fail("platform must be a number or auto") };
                props.insert("auto".into(), json!(false));
                props.insert("platform".into(), json!(f));
            }
        }
        if let Some(b) = args["auto"].as_bool() {
            props.insert("auto".into(), json!(b));
        }
        for k in ["margin", "site_margin", "contour"] {
            if let Some(f) = args[k].as_f64() {
                if f < 0.0 {
                    return fail(format!("{k} can't be negative"));
                }
                props.insert(k.into(), json!(f));
            }
        }
        if let Some(f) = args["swell"].as_f64() {
            if f < 1.0 {
                return fail("swell must be 1 or more: the loose volume over the volume in the ground");
            }
            props.insert("swell".into(), json!(f));
        }
        if let Some(p) = args.get("plot").filter(|v| !v.is_null()) {
            let mut plot = p.as_str().map(String::from).unwrap_or_else(|| p.to_string());
            if plot == "selection" {
                plot = self.selection.iter().filter_map(|&i| d.entities().get(i)).filter(|e| matches!(e.entity.as_str(), "POLYLINE" | "LWPOLYLINE")).map(|e| e.id.clone()).last().unwrap_or_default();
            }
            if plot != "none" && !d.entities().iter().any(|e| e.id == plot && matches!(e.entity.as_str(), "POLYLINE" | "LWPOLYLINE") && e.pts.len() >= 9) {
                return fail("plot must be the id of a closed POLYLINE, or none");
            }
            props.insert("plot".into(), json!(plot));
        }
        let mut remove: Vec<usize> = match args.get("remove").filter(|v| !v.is_null()) {
            None => vec![],
            Some(v) => match v.as_array() {
                Some(a) => a.iter().filter_map(Value::as_u64).map(|x| x as usize).collect(),
                None => return fail("remove must be a list of point indices"),
            },
        };
        let clear = args["clear"].as_bool() == Some(true);
        let change = !new.is_empty() || !props.is_empty() || !remove.is_empty() || clear;
        let existing = d.entities().iter().position(|e| e.entity == "TERRAIN");
        let mut created = Vec::new();
        let mut modified = Vec::new();
        match existing {
            None if change || args["create"].as_bool() == Some(true) => {
                if !remove.is_empty() {
                    return fail("There is no terrain to remove points from");
                }
                let r = self.cmd("ADD", &json!({"entity": {"entity": "TERRAIN", "pts": new.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>(), "props": props}}));
                if r["ok"] != json!(true) {
                    return r;
                }
                created = r["created"].as_array().cloned().unwrap_or_default();
            }
            Some(i) if change => {
                let d = self.doc.as_mut().unwrap();
                let old = d.entities()[i].clone();
                let n = old.pts.len() / 3;
                remove.sort_unstable_by(|a, b| b.cmp(a));
                if let Some(&bad) = remove.iter().find(|&&k| k >= n) {
                    return fail(format!("No point {bad}: the terrain has {n}"));
                }
                let mut e = old.clone();
                let mut pts: Vec<[f64; 3]> = if clear { vec![] } else { e.points().collect() };
                for k in &remove {
                    if *k < pts.len() {
                        pts.remove(*k);
                    }
                }
                pts.extend(new.iter().map(|p| [p.x, p.y, p.z]));
                e.pts = pts.iter().flatten().copied().collect();
                for (k, v) in &props {
                    if let Err(why) = crate::props::set(&mut e, k, v, false) {
                        return fail(why);
                    }
                }
                let _ = crate::props::set(&mut e, "points", &json!(pts.len()), true);
                let step = vec![crate::tools::Change::Set { at: i, old: Box::new(old), new: Box::new(e.clone()) }];
                crate::tools::apply(d, &step);
                self.history.push(step);
                self.mark_all();
                modified.push(e.id);
            }
            _ => {}
        }
        let mut r = self.m_terrain();
        r["created"] = json!(created);
        r["modified"] = json!(modified);
        for (k, v) in extra {
            r[k] = v;
        }
        r
    }

    fn m_terrain(&self) -> Value {
        let d = self.doc.as_ref().unwrap();
        let Some(r) = d.earthworks() else { return json!({"ok": true, "terrain": Value::Null}) };
        json!({"ok": true, "terrain": r.terrain, "points": r.points, "triangles": r.triangles, "area": r.area, "lowest": r.lowest, "highest": r.highest,
            "plot": r.plot, "auto": r.auto, "platform": r.platform, "margin": r.margin, "site_margin": r.site_margin, "swell": r.swell,
            "work_area": r.work_area, "footprint": r.footprint, "cut": r.cut, "fill": r.fill, "basement": r.basement, "pits": r.pits,
            "trenches": r.trenches, "backfill": r.backfill, "surplus": r.surplus, "haul": r.haul,
            "pit_list": r.pit_list.iter().map(|p| json!({"footing": p.footing, "trench": p.trench, "bottom": p.bottom, "volume": p.volume})).collect::<Vec<_>>(),
            "warnings": r.warnings})
    }

    /// `STRUCTURE` (the model's part, the calculation is not in this version): levels, materials, sections with their
    /// properties, nodes, members, slabs, footings
    fn m_structure(&self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let p = &d.project;
        let limit = args["limit"].as_u64().unwrap_or(1000) as usize;
        let ctx = sumi_geom::Ctx::new(p);
        let ents = d.entities();
        let pos = |id: &str| ents.iter().find(|e| e.id == id).and_then(|e| e.points().next()).map(DVec3::from);
        let (mut nodes, mut members, mut slabs, mut footings) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        // what the limit left out, said (a cut list read as the whole made the assistant miss members), and the
        // members of each section counted over all of them
        let (mut nodes_omitted, mut members_omitted) = (0usize, 0usize);
        let mut section_users: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for e in ents {
            if let Some(ElementData::Member(m)) = e.element() {
                *section_users.entry(m.section.to_string()).or_default() += 1;
            }
            match e.element() {
                Some(ElementData::Node(_)) if nodes.len() >= limit => nodes_omitted += 1,
                Some(ElementData::Member(_)) if members.len() >= limit => members_omitted += 1,
                Some(ElementData::Node(n)) => {
                    nodes.push(json!({"id": e.id, "position": e.pts, "level": n.level, "label": n.label, "restraints": n.restraints()}));
                }
                Some(ElementData::Member(m)) => {
                    let (a, b) = (pos(&m.node_i), pos(&m.node_j));
                    let axes = match (a, b) {
                        (Some(a), Some(b)) => sumi_geom::elements::member_axes(a, b, m.rotation).map(|x| x.map(|v| [v.x, v.y, v.z])),
                        _ => None,
                    };
                    let physics = crate::structure::member_physics(p, &ctx, &m);
                    members.push(json!({"id": e.id, "type": e.entity, "nodes": [m.node_i, m.node_j], "section": m.section, "material": m.material, "rotation": m.rotation,
                        "releaseI": m.release_i != 0, "releaseJ": m.release_j != 0, "length": a.zip(b).map(|(a, b)| a.distance(b)), "axes": axes, "physics": physics}));
                }
                Some(ElementData::Slab(s)) => {
                    slabs.push(json!({"id": e.id, "nodes": [s.node1, s.node2, s.node3, s.node4], "props": crate::props::all(e)}));
                }
                Some(ElementData::Footing(f)) => {
                    footings.push(json!({"id": e.id, "node": f.node, "props": crate::props::all(e), "area": f.b * f.l, "volume": f.b * f.l * f.h}));
                }
                _ => {}
            }
        }
        let sections: Vec<Value> = p
            .sections
            .iter()
            .map(|s| {
                let (a, ix, iy, j) = super::tabs::section_props(&ctx, s);
                json!({"name": s.name, "shape": s.shape, "b": s.b, "h": s.h, "tw": s.tw, "tf": s.tf, "area": a, "Ix": ix, "Iy": iy, "J": j,
                    "members": section_users.get(s.name.as_str()).copied().unwrap_or(0)})
            })
            .collect();
        let mut r = json!({"ok": true,
            "levels": p.levels.iter().map(|l| json!({"name": l.name, "elevation": l.elevation, "height": l.height})).collect::<Vec<_>>(),
            "materials": p.materials.iter().map(|m| json!({"name": m.name, "category": m.category, "density": m.density, "e": m.e, "g": m.g, "strength": m.strength})).collect::<Vec<_>>(),
            "sections": sections, "nodes": nodes, "members": members, "slabs": slabs, "footings": footings});
        if nodes_omitted > 0 {
            r["nodes_omitted"] = json!(nodes_omitted);
        }
        if members_omitted > 0 {
            r["members_omitted"] = json!(members_omitted);
        }
        if nodes_omitted + members_omitted > 0 {
            r["note"] = json!(format!("Only the first {limit} nodes and members: ask again with a larger limit for all of them"));
        }
        if args["analytical"].as_bool() == Some(true) {
            r["analytical"] = json!("The calculation model is not in this version yet");
        }
        r
    }

    /// `BATHROOM`: toilet, bidet (if asked), basin and shower in a row against a wall; the other way if they don't fit
    fn m_bathroom(&mut self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let (wall, along) = match (args["wall"].as_str(), args["at"].as_array()) {
            (Some(w), _) => (w.to_string(), args["along"].as_f64().unwrap_or(0.2)),
            (None, Some(a)) => {
                let p = DVec3::new(a.first().and_then(Value::as_f64).unwrap_or(0.0), a.get(1).and_then(Value::as_f64).unwrap_or(0.0), a.get(2).and_then(Value::as_f64).unwrap_or(0.0));
                // the nearest wall to the point, and where along it
                let best = d
                    .entities()
                    .iter()
                    .filter(|e| e.entity == "WALL")
                    .filter_map(|e| {
                        let (o, u, l) = crate::tools::wall_frame(e)?;
                        let q = glam::DVec2::new(p.x - o.x, p.z - o.z);
                        let s = q.dot(u);
                        ((-0.02..=l + 0.02).contains(&s) && (p.y - o.y).abs() < 3.0).then(|| (u.perp_dot(q).abs(), e.id.clone(), s.clamp(0.0, l)))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                match best {
                    Some(b) => (b.1, b.2),
                    None => return fail("No wall near that point"),
                }
            }
            _ => return fail("BATHROOM needs wall and along, or at"),
        };
        let side = args["side"].as_str().unwrap_or("A").to_string();
        let bidet = args["bidet"].as_bool().unwrap_or_else(|| d.project.plumbing.as_ref().and_then(|p| p["bidet"].as_bool()).unwrap_or(false));
        let mut kinds = vec!["toilet", "basin", "shower"];
        if bidet {
            kinds.insert(1, "bidet");
        }
        let area = args["area"].as_str().unwrap_or("").to_string();
        let mut why = String::new();
        for dir in [1.0, -1.0] {
            let mut s = along;
            let mut ents = Vec::new();
            for k in &kinds {
                let w = sumi_geom::fixtures::kind_values(k).0;
                let mut props = json!({"kind": k, "wall": wall, "side": side, "along": ((s + dir * w / 2.0) * 1e4).round() / 1e4});
                if !area.is_empty() {
                    props["area"] = json!(area);
                }
                ents.push(json!({"entity": "PLUMBFIX", "props": props}));
                s += dir * (w + 0.15);
            }
            let r = self.cmd("ADD", &json!({"entities": ents}));
            if r["ok"] != json!(true) {
                return r;
            }
            // the syncs judged them: a problem means it doesn't fit this way
            let d = self.doc.as_ref().unwrap();
            let bad: Vec<String> = r["created"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|id| {
                    let e = d.entities().iter().find(|e| Some(e.id.as_str()) == id.as_str())?;
                    let p = crate::props::get(e, "problem")?.as_str()?.to_string();
                    (!p.is_empty()).then(|| format!("{}: {p}", crate::props::get(e, "kind").and_then(|k| k.as_str().map(String::from)).unwrap_or_default()))
                })
                .collect();
            if bad.is_empty() {
                return r;
            }
            if !why.is_empty() {
                why.push_str(" | the other way: ");
            }
            why.push_str(&bad.join("; "));
            self.cmd("UNDO", &json!({}));
        }
        fail(format!("The bathroom doesn't fit there: {why}"))
    }

    /// `TRACE`: the shortest way through the networks (conduits, HVAC lines, pipes, air ducts, the structure node to
    /// node) from each of `from` to the nearest of `to` (ids, board, main) or all it reaches (`Views.Trace`)
    fn m_trace(&mut self, args: &Value) -> Value {
        let list = |v: &Value| -> Vec<String> {
            match v {
                Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                Value::String(s) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                _ => vec![],
            }
        };
        let from = list(&args["from"]);
        if from.is_empty() {
            return fail("TRACE needs from: one or more ids");
        }
        let mut to = list(&args["to"]).join(",");
        if to.is_empty() {
            to = "reach".into();
        }
        if ["board", "main", "reach"].contains(&to.to_lowercase().as_str()) {
            to = to.to_lowercase();
        }
        let system = args["system"].as_str().unwrap_or("").to_lowercase();
        let d = self.doc.as_ref().unwrap();
        let ents = d.entities();
        // the graph: every link with FromId / ToId, members between their nodes, a footing under its node
        let mut g: std::collections::HashMap<String, Vec<(String, f64, String)>> = Default::default();
        for e in ents {
            let Some(el) = e.element() else { continue };
            let j = el.to_json();
            let (a, b) = match (j.get("FromId").and_then(Value::as_str), j.get("ToId").and_then(Value::as_str)) {
                (Some(a), Some(b)) => (a.to_string(), b.to_string()),
                _ => match &el {
                    ElementData::Member(m) => (m.node_i.clone(), m.node_j.clone()),
                    ElementData::Footing(f) => (f.node.clone(), e.id.clone()),
                    _ => continue,
                },
            };
            if a.is_empty() || b.is_empty() {
                continue;
            }
            if !system.is_empty() && crate::props::get(e, "system").and_then(|v| v.as_str().map(str::to_lowercase)).as_deref() != Some(system.as_str()) {
                continue;
            }
            let len = j.get("Length").and_then(Value::as_f64).filter(|l| *l > 0.0).unwrap_or_else(|| {
                let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
                if q.len() < 2 { 0.0 } else { q[0].distance(q[q.len() - 1]) }
            });
            g.entry(a.clone()).or_default().push((b.clone(), len, e.id.clone()));
            g.entry(b).or_default().push((a, len, e.id.clone()));
        }
        let spread = |starts: &[String]| {
            let mut dist: std::collections::HashMap<String, f64> = Default::default();
            let mut via: std::collections::HashMap<String, String> = Default::default();
            let mut prev: std::collections::HashMap<String, String> = Default::default();
            let mut open: Vec<String> = Vec::new();
            for s in starts {
                dist.insert(s.clone(), 0.0);
                open.push(s.clone());
            }
            while !open.is_empty() {
                let (k, _) = open.iter().enumerate().fold((0, f64::MAX), |b, (k, s)| if dist[s] < b.1 { (k, dist[s]) } else { b });
                let id = open.remove(k);
                let base = dist[&id];
                for (n, l, v) in g.get(&id).cloned().unwrap_or_default() {
                    let f = base + l;
                    match dist.get(&n) {
                        Some(&x) if x <= f + 1e-9 => continue,
                        Some(_) => {}
                        None => open.push(n.clone()),
                    }
                    dist.insert(n.clone(), f);
                    via.insert(n.clone(), v);
                    prev.insert(n, id.clone());
                }
            }
            (dist, via, prev)
        };
        let length_of = |id: &str| -> f64 {
            ents.iter().find(|e| e.id == id).map(|e| {
                crate::props::get(e, "length").and_then(|v| v.as_f64()).filter(|l| *l > 0.0).unwrap_or_else(|| {
                    let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
                    if q.len() < 2 { 0.0 } else { q[0].distance(q[q.len() - 1]) }
                })
            }).unwrap_or(0.0)
        };
        // a group per destination
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        let mut unreached: Vec<String> = Vec::new();
        let targets = if to == "board" || to == "main" { super::wiring::boards_of(&d.project, ents, &from, to == "main") } else { vec![Some(to.clone()); from.len()] };
        for (id, key) in from.iter().zip(targets) {
            let Some(key) = key else {
                unreached.push(id.clone());
                continue;
            };
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(g) => g.1.push(id.clone()),
                None => groups.push((key, vec![id.clone()])),
            }
        }
        let (mut ids, mut paths, mut links): (Vec<String>, Vec<Value>, std::collections::HashSet<String>) = Default::default();
        let mut total = 0.0;
        let note = |x: &str, ids: &mut Vec<String>| {
            if !ids.iter().any(|i| i == x) {
                ids.push(x.to_string());
            }
        };
        for (key, group) in groups {
            if key == "reach" {
                let (dist, via, _) = spread(&group);
                for at in dist.keys() {
                    note(at, &mut ids);
                    if let Some(v) = via.get(at) {
                        note(v, &mut ids);
                        if links.insert(v.clone()) {
                            total += length_of(v);
                        }
                    }
                }
                continue;
            }
            let ts: Vec<String> = key.split(',').map(String::from).collect();
            let (dist, via, prev) = spread(&ts);
            for id in group {
                let Some(&dd) = dist.get(&id) else {
                    unreached.push(id);
                    continue;
                };
                let mut path = vec![id.clone()];
                let mut at = id.clone();
                while let Some(p) = prev.get(&at) {
                    let v = via[&at].clone();
                    if links.insert(v.clone()) {
                        total += length_of(&v);
                    }
                    path.push(v);
                    at = p.clone();
                    path.push(at.clone());
                }
                for x in &path {
                    note(x, &mut ids);
                }
                paths.push(json!({"from": id, "to": at, "length": (dd * 1e3).round() / 1e3, "ids": path}));
            }
        }
        let mut message = format!("{} elements along {:.1} m", ids.len(), total);
        if !unreached.is_empty() {
            message += &format!("; {} not reached", unreached.len());
        }
        let mut r = json!({"ok": true, "ids": ids, "paths": paths, "length": (total * 1e3).round() / 1e3, "unreached": unreached, "message": message});
        if args["view"].as_bool() == Some(true) {
            let shown = self.ai_view_ids(&r["ids"], args);
            r["shown"] = json!(shown);
        }
        r
    }

    /// `GRILLAGE` (`Grillage.Build`): a ribbed or waffle slab on four columns or corners, as loose BEAMs (ribs of a
    /// section N<b>x<h> <material>, created if missing) and a SLAB whose grid falls on them, in one ADD
    fn m_grillage(&mut self, args: &Value) -> Value {
        let d = self.doc.as_ref().unwrap();
        let ents = d.entities();
        let mut mat = String::new();
        // the corners: pts, or the heads of four columns (ids or the selection)
        let mut c: Vec<DVec3> = Vec::new();
        if let Some(a) = args["pts"].as_array() {
            let f: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
            if f.len() != 12 {
                return fail("pts must be the four corners: x,y,z x 4");
            }
            c = f.chunks(3).map(|q| DVec3::new(q[0], q[1], q[2])).collect();
        } else {
            let ids: Vec<String> = match args["ids"].as_array() {
                Some(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
                None => self.selection.iter().filter_map(|&i| ents.get(i)).filter(|e| e.entity == "COLUMN").map(|e| e.id.clone()).collect(),
            };
            if ids.len() != 4 {
                return fail(format!("Select four columns ({} given)", ids.len()));
            }
            for id in &ids {
                let Some(e) = ents.iter().find(|e| e.id == *id) else { return fail(format!("Unknown entity {id}")) };
                let Some(ElementData::Member(m)) = e.element().filter(|_| e.entity == "COLUMN") else { return fail(format!("{id} is not a COLUMN")) };
                let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
                c.push(if q[1].y >= q[0].y { q[1] } else { q[0] });
                if mat.is_empty() {
                    mat = m.material.clone();
                }
            }
        }
        if c.iter().any(|q| (q.y - c[0].y).abs() > 0.005) {
            return fail(format!("The four corners must be at the same height (they are at {:.2} and others)", c[0].y));
        }
        // in order around them, by the angle in plan
        let (cx, cz) = (c.iter().map(|q| q.x).sum::<f64>() / 4.0, c.iter().map(|q| q.z).sum::<f64>() / 4.0);
        c.sort_by(|a, b| (a.z - cz).atan2(a.x - cx).total_cmp(&(b.z - cz).atan2(b.x - cx)));
        let mut sign = 0.0;
        for k in 0..4 {
            let (a, b, q) = (c[k], c[(k + 1) % 4], c[(k + 2) % 4]);
            let cr = (b.x - a.x) * (q.z - b.z) - (b.z - a.z) * (q.x - b.x);
            if cr.abs() < 1e-9 || (sign != 0.0 && cr.signum() != sign) {
                return fail("The four corners don't make a convex panel");
            }
            sign = cr.signum();
        }
        let ty = args["type"].as_str().unwrap_or("one").to_lowercase();
        if !["one", "central", "waffle"].contains(&ty.as_str()) {
            return fail("type is one, central or waffle");
        }
        let dir = args["direction"].as_str().unwrap_or("x").to_lowercase();
        if dir != "x" && dir != "z" {
            return fail("direction is x or z");
        }
        if let Some(m) = args["material"].as_str().filter(|m| !m.is_empty()) {
            mat = m.into();
        }
        if mat.is_empty() {
            mat = "H21".into();
        }
        if !d.project.materials.iter().any(|m| m.name == mat) && !super::materials::library().materials.iter().any(|m| m.name == mat) {
            return fail(format!("Unknown material {mat}"));
        }
        let (b, h, t) = (args["width"].as_f64().unwrap_or(0.0), args["height"].as_f64().unwrap_or(0.0), args["thickness"].as_f64().unwrap_or(0.0));
        if b <= 0.0 {
            return fail("width (of the ribs) must be over 0");
        }
        if t <= 0.0 {
            return fail("thickness (of the compression layer) must be over 0");
        }
        if h <= t {
            return fail("height (of the ribs, the whole depth with the layer) must be over the thickness");
        }
        let count = args["count"].as_i64().unwrap_or(0);
        let spacing = args["spacing"].as_f64().unwrap_or(0.0);
        if ty != "central" && count < 1 && spacing <= 0.0 {
            return fail("Give count (ribs) or spacing (m)");
        }
        let l1 = c[0].distance(c[1]).max(c[3].distance(c[2]));
        let l2 = c[0].distance(c[3]).max(c[1].distance(c[2]));
        let fdx = (c[1].x - c[0].x + c[2].x - c[3].x).abs();
        let fdz = (c[1].z - c[0].z + c[2].z - c[3].z).abs();
        let along1 = (fdx >= fdz) == (dir == "x");
        let (g, ba, bb) = if ty == "waffle" {
            (if count > 0 { l1.max(l2) / (count + 1) as f64 } else { spacing }, true, true)
        } else {
            let fl = if along1 { l2 } else { l1 };
            let ndiv = if ty == "central" {
                2 * ((fl - 1e-9).ceil() as i64).max(1)
            } else if count > 0 {
                count + 1
            } else {
                ((fl / spacing - 1e-9).ceil() as i64).max(2)
            };
            (fl / ndiv as f64, along1, !along1)
        };
        let n = [((l1 / g - 1e-9).ceil() as usize).max(1), ((l2 / g - 1e-9).ceil() as usize).max(1)];
        if (ba && n[1] < 2) || (bb && n[0] < 2) {
            return fail("The spacing is too large for this panel: no rib fits");
        }
        let cm = |f: f64| {
            let v = (f * 1000.0).round() / 10.0;
            if v == v.trunc() { format!("{}", v as i64) } else { format!("{v}") }
        };
        // only geometry: the material goes on each rib
        let sec = format!("N{}x{}", cm(b), cm(h));
        let gp = |i: usize, j: usize| {
            let (s, t) = (i as f64 / n[0] as f64, j as f64 / n[1] as f64);
            c[0] * ((1.0 - s) * (1.0 - t)) + c[1] * (s * (1.0 - t)) + c[2] * (s * t) + c[3] * ((1.0 - s) * t)
        };
        let mut list: Vec<Value> = Vec::new();
        let mut rib = 0;
        let mut add_rib = |p: DVec3, q: DVec3, list: &mut Vec<Value>| {
            rib += 1;
            list.push(json!({"entity": "BEAM", "pts": [p.x, p.y, p.z, q.x, q.y, q.z], "props": {"section": sec, "material": mat, "hang": true, "label": format!("N{rib}")}}));
        };
        if ba {
            for k in 1..n[1] {
                if ty == "central" && k != n[1] / 2 {
                    continue;
                }
                add_rib(gp(0, k), gp(n[0], k), &mut list);
            }
        }
        if bb {
            for k in 1..n[0] {
                if ty == "central" && k != n[0] / 2 {
                    continue;
                }
                add_rib(gp(k, 0), gp(k, n[1]), &mut list);
            }
        }
        let ribs = list.len();
        let props = json!({"material": mat, "thickness": t, "grid": g, "lightened": 1.0, "hang": true});
        list.push(json!({"entity": "SLAB", "pts": [c[0].x, c[0].y, c[0].z, c[1].x, c[1].y, c[1].z, c[2].x, c[2].y, c[2].z, c[3].x, c[3].y, c[3].z], "props": props}));
        // its section, if missing
        if !d.project.sections.iter().any(|s| s.name == sec) {
            let r = self.cmd("SECTION", &json!({"name": sec, "create": true, "shape": "rect", "b": b, "h": h}));
            if r["ok"] != json!(true) {
                return r;
            }
        }
        let mut r = self.cmd("ADD", &json!({"entities": list}));
        if r["ok"] == json!(true) {
            r["section"] = json!(sec);
            r["grid"] = json!(g);
            r["count"] = json!(ribs);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TRACE on the base project as Gambas traces it: each box to its board (every path's ends and length), and all
    /// the main board reaches (the same set and length)
    #[test]
    fn trace_as_gambas() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check");
        let (Ok(text), Ok(steps)) = (std::fs::read_to_string(dir.join("trace-gambas.txt")), std::fs::read_to_string(dir.join("trace-steps.json"))) else { return };
        let steps: Value = serde_json::from_str(&steps).unwrap();
        let f = crate::app::test_base_project();
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut app = App::with_renderer(None);
        app.doc = Some(crate::doc::Doc::from_project(p));
        for (k, line) in text.lines().enumerate() {
            let g: Value = serde_json::from_str(line).unwrap();
            let r = app.cmd("TRACE", &steps[k + 1]["args"]);
            assert!((r["length"].as_f64().unwrap() - g["length"].as_f64().unwrap()).abs() < 0.005, "length {} / gambas {}", r["length"], g["length"]);
            let mut a: Vec<String> = r["ids"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            let mut b: Vec<String> = g["ids"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            a.sort();
            b.sort();
            assert_eq!(a, b, "step {k}");
            let key = |v: &Value| -> Vec<(String, String, i64)> {
                let mut x: Vec<(String, String, i64)> = v["paths"].as_array().unwrap().iter().map(|p| (p["from"].as_str().unwrap().into(), p["to"].as_str().unwrap().into(), (p["length"].as_f64().unwrap() * 200.0).round() as i64)).collect();
                x.sort();
                x
            };
            assert_eq!(key(&r), key(&g), "step {k}");
            assert_eq!(r["unreached"], g["unreached"]);
        }
    }
}

/// A point given as [x, y, z] or [[x, y, z]]
fn point_of(v: &Value) -> Option<DVec3> {
    let a: Vec<f64> = v.as_array()?.iter().flat_map(|v| v.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| v.as_f64().into_iter().collect::<Vec<_>>())).collect();
    (a.len() >= 3).then(|| DVec3::new(a[0], a[1], a[2]))
}

/// A MESH's faces and each face's look (finish, texture)
fn mesh_of(e: &sumi_file::Entity) -> (Vec<Vec<DVec3>>, Vec<sumi_geom::imprint::Look>) {
    let faces: Vec<Vec<DVec3>> = e.extra.get("faces").and_then(Value::as_array).map(|a| a.iter().map(|f| f.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default().chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect()).collect()).unwrap_or_default();
    let name = |k: &str, i: usize| e.extra.get(k).and_then(|a| a.get(i)).and_then(Value::as_str).unwrap_or("").to_string();
    let looks = (0..faces.len()).map(|i| (name("face_finishes", i), name("face_textures", i))).collect();
    (faces, looks)
}

/// The entity with the mesh's faces and looks
fn mesh_with(e: &sumi_file::Entity, m: &mut sumi_geom::imprint::Mesh) -> sumi_file::Entity {
    let (faces, looks) = m.faces();
    let mut x = e.clone();
    x.extra.insert("faces".into(), json!(faces.iter().map(|f| f.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
    for (k, pick) in [("face_finishes", 0), ("face_textures", 1)] {
        let names: Vec<String> = looks.iter().map(|l| if pick == 0 { l.0.clone() } else { l.1.clone() }).collect();
        if names.iter().any(|s| !s.is_empty()) {
            x.extra.insert(k.into(), json!(names));
        } else {
            x.extra.remove(k);
        }
    }
    x
}

/// A curve's points (a LINE, or a POLYLINE, or what becomes one) and whether it is closed (`CurvePoints`)
fn curve_points(e: &sumi_file::Entity) -> Option<(Vec<DVec3>, bool)> {
    if e.entity == "LINE" {
        let p: Vec<DVec3> = e.points().take(2).map(DVec3::from).collect();
        return (p.len() == 2).then_some((p, false));
    }
    let (mut a, mut closed) = sumi_geom::sweep::profile_points(e).ok()?;
    if e.entity == "SPLINE" {
        return None;
    }
    closed = closed && a.len() > 2;
    if a.len() > 3 && (a[0] - a[a.len() - 1]).length() < 1e-4 {
        a.pop();
        closed = true;
    }
    Some((a, closed))
}


#[cfg(test)]
mod sweep_tests {
    use super::*;

    /// REVOLVE and SWEEP make the MESHes Gambas makes (the same faces within 5 mm)
    #[test]
    fn sweep_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/sweep-gambas.designer-proj");
        let f = crate::app::test_base_project();
        let (Ok((gp, _)), Ok((p, _))) = (sumi_file::load(&g), sumi_file::load(&f)) else { return };
        eprintln!("sweep: comparing with {}", g.display());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [
            {"entity": "POLYLINE", "pts": [41,0,0, 41.5,0,0, 41.5,1,0, 41,1,0], "props": {"closed": true}},
            {"entity": "POLYLINE", "pts": [40,0,5, 40.5,0.3,5, 40.4,1,5, 40,1.2,5]},
            {"entity": "CIRCLE", "pts": [50,0,0], "props": {"radius": 0.1}},
            {"entity": "POLYLINE", "pts": [50,0,0, 53,0,0, 53,0,4]}]}));
        let id: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let mut made = Vec::new();
        for (cmd, a) in [
            ("REVOLVE", json!({"ids": [id[0]], "base": [40,0,0], "angle": 360})),
            ("REVOLVE", json!({"ids": [id[1]], "base": [40,0,5], "angle": 360})),
            ("REVOLVE", json!({"ids": [id[0]], "base": [40,0,0], "angle": 90, "segments": 4})),
            ("SWEEP", json!({"ids": [id[2]], "path": id[3]})),
        ] {
            let r = app.cmd(cmd, &a);
            assert_eq!(r["closed"], json!([true]), "{cmd} {r}");
            made.push(r["created"][0].as_str().unwrap().to_string());
        }
        let faces = |e: &sumi_file::Entity| -> Vec<Vec<f64>> { e.extra["faces"].as_array().unwrap().iter().map(|f| f.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()).collect() };
        for (m, t) in made.iter().zip(["41AF", "41B0", "41B1", "41B2"]) {
            let a = app.doc_ref().entities().iter().find(|e| &e.id == m).unwrap();
            let b = gp.models[0].entities.iter().find(|e| e.id == t).unwrap();
            let (fa, fb) = (faces(a), faces(b));
            assert_eq!(fa.len(), fb.len(), "{t}");
            for (x, y) in fa.iter().zip(&fb) {
                assert_eq!(x.len(), y.len(), "{t}");
                assert!(x.iter().zip(y).all(|(u, v)| (u - v).abs() < 0.005), "{t}: {x:?} / {y:?}");
            }
        }
    }
}

#[cfg(test)]
mod imprint_tests {
    use super::*;

    /// PUSHPULL, DIVIDE and BREAK through make the faces Gambas makes (within 5 mm)
    #[test]
    fn imprint_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/imprint-gambas.designer-proj");
        let f = crate::app::test_base_project();
        let (Ok((gp, _)), Ok((p, _))) = (sumi_file::load(&g), sumi_file::load(&f)) else { return };
        eprintln!("imprint: comparing with {}", g.display());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [
            {"entity": "PARALLELEPIPED", "pts": [60,0,0, 62,0,0, 62,0,2, 60,0,2]},
            {"entity": "POLYLINE", "pts": [60.5,1.5,0.5, 61.5,1.5,0.5, 61.5,1.5,1.5, 60.5,1.5,1.5], "props": {"closed": true}},
            {"entity": "LINE", "pts": [60,0.4,2, 62,0.4,2]},
            {"entity": "PARALLELEPIPED", "pts": [70,0,0, 72,0,0, 72,0,2, 70,0,2]},
            {"entity": "CIRCLE", "pts": [71,1,1], "props": {"radius": 0.3}}]}));
        let id: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        for (cmd, a) in [
            ("PUSHPULL", json!({"id": id[0], "at": [61,1,1], "distance": 0.5})),
            ("DIVIDE", json!({"ids": [id[1]]})),
            ("PUSHPULL", json!({"id": id[0], "at": [61,1.5,1], "distance": 0.3})),
            ("DIVIDE", json!({"ids": [id[2]]})),
            ("BREAK", json!({"ids": [id[4]], "through": true})),
        ] {
            let r = app.cmd(cmd, &a);
            assert_eq!(r["ok"], json!(true), "{cmd} {r}");
        }
        let faces = |e: &sumi_file::Entity| -> Vec<Vec<f64>> { e.extra["faces"].as_array().unwrap().iter().map(|f| f.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()).collect() };
        for (m, t) in [(&id[0], "41AB"), (&id[3], "41B6")] {
            let a = app.doc_ref().entities().iter().find(|e| &e.id == m).unwrap();
            let b = gp.models[0].entities.iter().find(|e| e.id == t).unwrap();
            let (fa, fb) = (faces(a), faces(b));
            assert_eq!(fa.iter().map(|f| f.len() / 3).collect::<Vec<_>>(), fb.iter().map(|f| f.len() / 3).collect::<Vec<_>>(), "{t}");
            for (x, y) in fa.iter().zip(&fb) {
                assert!(x.iter().zip(y).all(|(u, v)| (u - v).abs() < 0.005), "{t}: {x:?} / {y:?}");
            }
        }
    }
}

#[cfg(test)]
mod cut_tests {
    use super::*;

    /// DIVIDE and BREAK with at cut free curves as Gambas does
    #[test]
    fn cuts_as_gambas() {
        let f = crate::app::test_base_project();
        let Ok((p, _)) = sumi_file::load(&f) else { return };
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [
            {"entity": "POLYLINE", "pts": [80,0,0, 82,0,0, 82,0,2]},
            {"entity": "LINE", "pts": [80,0,5, 84,0,5]},
            {"entity": "POLYLINE", "pts": [80,0,10, 81,0,10, 81,0,11, 80,0,11], "props": {"closed": true}},
            {"entity": "POLYLINE", "pts": [90,0,10, 91,0,10, 91,0,11, 90,0,11], "props": {"closed": true}}]}));
        let id: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let a = app.cmd("DIVIDE", &json!({"ids": [id[0]], "at": [82.0, 0, 1.0]}));
        let b = app.cmd("BREAK", &json!({"ids": [id[1]], "at": [[81, 0, 5], [82.5, 0, 5]]}));
        app.cmd("DIVIDE", &json!({"ids": [id[2]], "at": [80.5, 0, 10]}));
        app.cmd("BREAK", &json!({"ids": [id[3]], "at": [[90.5, 0, 10], [91, 0, 10.5]]}));
        fn pts_of(app: &App, i: &str) -> Vec<f64> {
            app.doc_ref().entities().iter().find(|e| e.id == i).unwrap().pts.clone()
        }
        let pts = |i: &str| pts_of(&app, i);
        assert_eq!(pts(&id[0]), vec![80.0, 0.0, 0.0, 82.0, 0.0, 0.0, 82.0, 0.0, 1.0]);
        assert_eq!(pts(a["created"][0].as_str().unwrap()), vec![82.0, 0.0, 1.0, 82.0, 0.0, 2.0]);
        assert_eq!(pts(&id[1]), vec![80.0, 0.0, 5.0, 81.0, 0.0, 5.0]);
        assert_eq!(pts(b["created"][0].as_str().unwrap()), vec![82.5, 0.0, 5.0, 84.0, 0.0, 5.0]);
        assert_eq!(pts(&id[2]), vec![80.5, 0.0, 10.0, 81.0, 0.0, 10.0, 81.0, 0.0, 11.0, 80.0, 0.0, 11.0, 80.0, 0.0, 10.0, 80.5, 0.0, 10.0]);
        assert_eq!(pts(&id[3]), vec![91.0, 0.0, 10.5, 91.0, 0.0, 11.0, 90.0, 0.0, 11.0, 90.0, 0.0, 10.0, 90.5, 0.0, 10.0]);
        // one undo step each: undoing the last restores the closed square
        app.cmd("UNDO", &json!({}));
        assert_eq!(pts_of(&app, &id[3]).len(), 12);
    }
}

#[cfg(test)]
mod terrain_tests {
    use super::*;

    /// TERRAIN replaces its points from a CSV and changes its values; the report is Gambas'
    #[test]
    fn terrain_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check");
        let f = crate::app::test_base_project();
        let (Ok((p, _)), true) = (sumi_file::load(&f), g.join("survey.csv").exists()) else { return };
        eprintln!("terrain: comparing with Gambas' report");
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let csv = g.join("survey.csv").display().to_string();
        let r = app.cmd("TERRAIN", &json!({"clear": true, "import": csv, "order": "PENZ", "origin": [1000, 2000], "platform": -0.2, "margin": 0.4, "swell": 1.3}));
        let near = |r: &Value, k: &str, v: f64| assert!((r[k].as_f64().unwrap_or(f64::NAN) - v).abs() < 0.005, "{k}: {} / {v}", r[k]);
        assert_eq!((r["imported"].clone(), r["skipped_rows"].clone(), r["points"].clone()), (json!(99), json!(1), json!(99)), "{r}");
        for (k, v) in [("cut", 8.21097519646407), ("fill", 5.17435119646407), ("pits", 27.3497790351629), ("surplus", 6.924624), ("haul", 9.0020112), ("platform", -0.2), ("area", 320.0)] {
            near(&r, k, v);
        }
        let r = app.cmd("TERRAIN", &json!({"remove": [0, 5]}));
        assert_eq!(r["points"], json!(97));
        near(&r, "area", 318.0);
    }
}

#[cfg(test)]
mod measure_tests {
    use super::*;

    /// AREA, ANGLE and DISTANCE give Gambas' numbers
    #[test]
    fn measures_as_gambas() {
        let f = crate::app::test_base_project();
        let Ok((p, _)) = sumi_file::load(&f) else { return };
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [
            {"entity": "PARALLELEPIPED", "pts": [60,0,0, 62,0,0, 62,0,2, 60,0,2]},
            {"entity": "POLYLINE", "pts": [70,0,0, 73,0,0, 73,0,2, 70,0,2], "props": {"closed": true}},
            {"entity": "CIRCLE", "pts": [80,0,0], "props": {"radius": 1.5}},
            {"entity": "PARALLELEPIPED", "pts": [90,0,0, 92,0,0, 91,0,2], "props": {"dx": 0.5}}]}));
        let id: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let mut bad = Vec::new();
        for (args, key, want) in [
            (json!({"ids": ["4066"]}), "area", 4.8),
            (json!({"ids": ["4068"]}), "area", 1.38),
            (json!({"ids": ["4096"]}), "area", 5.8),
            (json!({"ids": ["40A1"]}), "area", 115.71268),
            (json!({"ids": ["40BC"]}), "area", 80.0480000000001),
            (json!({"ids": ["40D3"]}), "area", 21.4311986914311),
            (json!({"ids": [id[0], id[1], id[2]]}), "area", 29.0624403489853),
            (json!({"ids": [id[0]], "at": [[61, 1, 1]]}), "area", 4.0),
        ] {
            let r = app.cmd("AREA", &args);
            let got = r[key].as_f64().unwrap_or(f64::NAN);
            if (got - want).abs() > 0.005 {
                bad.push(format!("AREA {args}: {got} / {want}"));
            }
        }
        let r = app.cmd("ANGLE", &json!({"ids": [id[0], id[3]], "at": [[61, 0.5, 0], [91, 0.5, 1.5]]}));
        assert!((r["angle"].as_f64().unwrap() - 65.9051574478893).abs() < 1e-6, "{r}");
        let r = app.cmd("DISTANCE", &json!({"points": [[0,0,0],[3,4,0],[3,4,12]]}));
        assert_eq!((r["total"].clone(), r["segments"].clone()), (json!(17.0), json!([5.0, 12.0])));
        let r = app.cmd("ANGLE", &json!({"points": [[1,0,0],[0,0,0],[0,1,1]]}));
        assert!((r["angle"].as_f64().unwrap() - 90.0).abs() < 1e-9);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}


#[cfg(test)]
mod cut_plane_tests {
    use super::*;

    /// CUT gives Gambas' faces and points (a box both ways, a ring's capped halves, a polyline, a line, keep front)
    #[test]
    fn cut_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/cut3-gambas.designer-proj");
        let f = crate::app::test_base_project();
        let (Ok((gp, _)), Ok((p, _))) = (sumi_file::load(&g), sumi_file::load(&f)) else { return };
        eprintln!("cut: comparing with {}", g.display());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [
            {"entity": "PARALLELEPIPED", "pts": [60,0,0, 62,0,0, 62,0,2, 60,0,2]},
            {"entity": "POLYLINE", "pts": [70.5,0,0, 71,0,0, 71,1,0, 70.5,1,0], "props": {"closed": true}},
            {"entity": "POLYLINE", "pts": [59,0.5,-1, 63,0.5,-1, 63,0.5,3, 59,0.5,3], "props": {"closed": true}},
            {"entity": "LINE", "pts": [59,0.2,1, 63,0.8,1]},
            {"entity": "PARALLELEPIPED", "pts": [60,0,10, 61,0,10, 61,0,11, 60,0,11]}]}));
        let id: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let ring = app.cmd("REVOLVE", &json!({"ids": [id[1]], "base": [70,0,0], "angle": 360, "segments": 8}))["created"][0].as_str().unwrap().to_string();
        let a = app.cmd("CUT", &json!({"ids": [id[0], id[2], id[3]], "base": [61,0.5,1], "normal": [1,0.6,0.2]}));
        let b = app.cmd("CUT", &json!({"ids": [ring], "base": [70,0.5,0], "normal": [0.1,1,0]}));
        let c = app.cmd("CUT", &json!({"ids": [id[4]], "base": [60,0,10.5], "normal": [0,0,1], "keep": "front"}));
        assert_eq!((a["created"].as_array().unwrap().len(), b["created"].as_array().unwrap().len(), c["modified"].clone()), (3, 1, json!([id[4]])));
        let pairs = [
            (id[0].clone(), "41AB"), (id[2].clone(), "41B5"), (id[3].clone(), "41B6"), (id[4].clone(), "41B7"), (ring.clone(), "41C0"),
            (a["created"][0].as_str().unwrap().into(), "41C1"), (a["created"][1].as_str().unwrap().into(), "41C2"), (a["created"][2].as_str().unwrap().into(), "41C3"),
            (b["created"][0].as_str().unwrap().into(), "41C4"),
        ];
        let flat = |e: &sumi_file::Entity| -> Vec<Vec<f64>> {
            match e.extra.get("faces").and_then(Value::as_array) {
                Some(f) => f.iter().map(|q| q.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()).collect(),
                None => vec![e.pts.clone()],
            }
        };
        // a cap with holes: the same area over the same corners
        let key = |f: &Vec<f64>| { let mut v: Vec<(i64, i64, i64)> = f.chunks(3).map(|q| ((q[0] * 1e3).round() as i64, (q[1] * 1e3).round() as i64, (q[2] * 1e3).round() as i64)).collect(); v.sort(); v };
        for (m, t) in pairs {
            let x = app.doc_ref().entities().iter().find(|e| e.id == m).unwrap();
            let y = gp.models[0].entities.iter().find(|e| e.id == t).unwrap();
            let (mut fx, mut fy) = (flat(x), flat(y));
            if fx.iter().any(|f| f.len() == 9) {
                // the same corners (earcut's bridges may differ from Gambas' port: the same region, other diagonals)
                let corners = |v: &Vec<Vec<f64>>| { let mut c: Vec<_> = v.iter().filter(|f| f.len() == 9).flat_map(key).collect(); c.sort(); c.dedup(); c };
                assert_eq!(corners(&fx), corners(&fy), "{t}");
                let area = |v: &Vec<Vec<f64>>| -> f64 { v.iter().filter(|f| f.len() == 9).map(|f| { let p: Vec<DVec3> = f.chunks(3).map(|q| DVec3::new(q[0], q[1], q[2])).collect(); sumi_geom::imprint::polygon_area(&p) }).sum() };
                assert!((area(&fx) - area(&fy)).abs() < 1e-6, "{t}: cap area {} / {}", area(&fx), area(&fy));
                fx.retain(|f| f.len() != 9);
                fy.retain(|f| f.len() != 9);
            }
            assert_eq!(fx.iter().map(Vec::len).collect::<Vec<_>>(), fy.iter().map(Vec::len).collect::<Vec<_>>(), "{t}");
            for (u, v) in fx.iter().zip(&fy) {
                assert!(u.iter().zip(v).all(|(a, b)| (a - b).abs() < 0.005), "{t}: {u:?} / {v:?}");
            }
        }
    }
}

#[cfg(test)]
mod offset_tests {
    use super::*;

    /// OFFSET gives Gambas' faces and points: a box grown and shrunk, closed and open polylines, a circle, a frustum shell
    #[test]
    fn offset_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/off-gambas.designer-proj");
        let f = crate::app::test_base_project();
        let (Ok((gp, _)), Ok((p, _))) = (sumi_file::load(&g), sumi_file::load(&f)) else { return };
        eprintln!("offset: comparing with {}", g.display());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [
            {"entity": "PARALLELEPIPED", "pts": [60,0,0, 62,0,0, 62,0,2, 60,0,2]},
            {"entity": "POLYLINE", "pts": [70,0,0, 73,0,0, 73,0,2, 71,0,3, 70,0,2], "props": {"closed": true}},
            {"entity": "POLYLINE", "pts": [80,0,0, 83,0,0, 84,0,2]},
            {"entity": "CIRCLE", "pts": [90,0,0], "props": {"radius": 1}},
            {"entity": "PARALLELEPIPED", "pts": [60,0,10, 62,0,10, 62,0,12], "props": {"dy": 1.5, "topScale": 0.5}}]}));
        let id: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let a = app.cmd("OFFSET", &json!({"ids": [id[0], id[1], id[2], id[3]], "distance": 0.2}));
        let b = app.cmd("OFFSET", &json!({"ids": [id[2]], "distance": 0.3, "side": [81,0,-2]}));
        let c = app.cmd("OFFSET", &json!({"ids": [id[4]], "distance": -0.1, "shell": true}));
        let e = app.cmd("OFFSET", &json!({"ids": [id[0]], "distance": -0.15}));
        assert_eq!(c["modified"], json!([id[4]]));
        let s = |v: &Value, k: usize| v["created"][k].as_str().unwrap().to_string();
        let pairs = [(s(&a, 0), "41BE"), (s(&a, 1), "41BF"), (s(&a, 2), "41C0"), (s(&a, 3), "41C1"), (s(&b, 0), "41C2"), (id[4].clone(), "41B7"), (s(&e, 0), "41C4")];
        let flat = |e: &sumi_file::Entity| -> Vec<Vec<f64>> {
            match e.extra.get("faces").and_then(Value::as_array) {
                Some(f) => f.iter().map(|q| q.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()).collect(),
                None => vec![e.pts.clone()],
            }
        };
        for (m, t) in pairs {
            let x = app.doc_ref().entities().iter().find(|e| e.id == m).unwrap();
            let y = gp.models[0].entities.iter().find(|e| e.id == t).unwrap();
            assert_eq!(x.entity, y.entity, "{t}");
            let (fx, fy) = (flat(x), flat(y));
            assert_eq!(fx.iter().map(Vec::len).collect::<Vec<_>>(), fy.iter().map(Vec::len).collect::<Vec<_>>(), "{t}");
            for (u, v) in fx.iter().zip(&fy) {
                assert!(u.iter().zip(v).all(|(a, b)| (a - b).abs() < 0.005), "{t}: {u:?} / {v:?}");
            }
        }
    }
}

#[cfg(test)]
mod stretch_tests {
    use super::*;

    /// STRETCH gives Gambas' faces and points: a box lengthened, a prism across slanted faces, a circle into a slot, a
    /// box shortened
    #[test]
    fn stretch_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/str-gambas.designer-proj");
        let f = crate::app::test_base_project();
        let (Ok((gp, _)), Ok((p, _))) = (sumi_file::load(&g), sumi_file::load(&f)) else { return };
        eprintln!("stretch: comparing with {}", g.display());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [
            {"entity": "PARALLELEPIPED", "pts": [60,0,0, 62,0,0, 62,0,2, 60,0,2]},
            {"entity": "PARALLELEPIPED", "pts": [70,0,0, 72,0,0, 72,1,0, 71,1.6,0, 70,1,0], "props": {"dx": 0, "dy": 0, "dz": 3}},
            {"entity": "POLYLINE", "pts": [81,0,0, 80.7071,0,-0.7071, 80,0,-1, 79.2929,0,-0.7071, 79,0,0, 79.2929,0,0.7071, 80,0,1, 80.7071,0,0.7071], "props": {"closed": true}},
            {"entity": "PARALLELEPIPED", "pts": [60,0,10, 64,0,10, 64,0,12, 60,0,12]}]}));
        let id: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        for (i, a) in [
            (0, json!({"base": [61,0,0], "to": [62,0,0]})),
            (1, json!({"base": [71.5,0,0], "axis": [1,0,0], "distance": 1.5})),
            (2, json!({"base": [80,0,0], "axis": [1,0,0], "distance": 2})),
            (3, json!({"base": [61,0,0], "axis": [1,0,0], "distance": -1.5})),
        ] {
            let mut a = a;
            a["ids"] = json!([id[i]]);
            let r = app.cmd("STRETCH", &a);
            assert_eq!(r["ok"], json!(true), "{r}");
        }
        let flat = |e: &sumi_file::Entity| -> Vec<Vec<f64>> {
            match e.extra.get("faces").and_then(Value::as_array) {
                Some(f) => f.iter().map(|q| q.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()).collect(),
                None => vec![e.pts.clone()],
            }
        };
        for (m, t) in id.iter().zip(["41AB", "41B4", "41BF", "41C0"]) {
            let x = app.doc_ref().entities().iter().find(|e| &e.id == m).unwrap();
            let y = gp.models[0].entities.iter().find(|e| e.id == t).unwrap();
            let (fx, fy) = (flat(x), flat(y));
            assert_eq!(fx.iter().map(Vec::len).collect::<Vec<_>>(), fy.iter().map(Vec::len).collect::<Vec<_>>(), "{t}");
            for (u, v) in fx.iter().zip(&fy) {
                assert!(u.iter().zip(v).all(|(a, b)| (a - b).abs() < 0.005), "{t}: {u:?} / {v:?}");
            }
        }
    }
}

#[cfg(test)]
mod fillet_tests {
    use super::*;

    /// FILLET and CHAMFER give Gambas' faces: an edge by its ends, an edge by a point, a rounded and a bevelled corner
    #[test]
    fn fillet_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/fil-gambas.designer-proj");
        let f = crate::app::test_base_project();
        let (Ok((gp, _)), Ok((p, _))) = (sumi_file::load(&g), sumi_file::load(&f)) else { return };
        eprintln!("fillet: comparing with {}", g.display());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let boxes: Vec<Value> = [60.0, 70.0, 80.0, 90.0].iter().map(|x| json!({"entity": "PARALLELEPIPED", "pts": [x, 0, 0, x + 2.0, 0, 0, x + 2.0, 0, 2, x, 0, 2]})).collect();
        let r = app.cmd("ADD", &json!({"entities": boxes}));
        let id: Vec<String> = r["created"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        for (c, a, n) in [
            ("FILLET", json!({"id": id[0], "radius": 0.3, "a": [60,1,0], "b": [62,1,0]}), 16),
            ("CHAMFER", json!({"id": id[1], "distance": 0.25, "at": [72,0.5,1.1]}), 7),
            ("FILLET", json!({"id": id[2], "radius": 0.2, "corner": [82,1,2]}), 94),
            ("CHAMFER", json!({"id": id[3], "distance": 0.3, "corner": [90,0,0]}), 10),
        ] {
            let r = app.cmd(c, &a);
            assert_eq!(r["faces"], json!(n), "{c} {r}");
        }
        for (m, t) in id.iter().zip(["41AB", "41B4", "41BD", "41C6"]) {
            let x = app.doc_ref().entities().iter().find(|e| &e.id == m).unwrap();
            let y = gp.models[0].entities.iter().find(|e| e.id == t).unwrap();
            let (fx, _) = mesh_of(x);
            let (fy, _) = mesh_of(y);
            assert_eq!(fx.iter().map(Vec::len).collect::<Vec<_>>(), fy.iter().map(Vec::len).collect::<Vec<_>>(), "{t}");
            for (u, v) in fx.iter().zip(&fy) {
                assert!(u.iter().zip(v).all(|(a, b)| a.distance(*b) < 0.005), "{t}: {u:?} / {v:?}");
            }
        }
    }
}

#[cfg(test)]
mod nurbs_tests {
    use super::*;

    /// NURBSFIT gives Gambas' control points, knots and deviations; the surface draws
    #[test]
    fn nurbsfit_as_gambas() {
        let g = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/nurbs-gambas.designer-proj");
        let f = crate::app::test_base_project();
        let (Ok((gp, _)), Ok((p, _))) = (sumi_file::load(&g), sumi_file::load(&f)) else { return };
        eprintln!("nurbs: comparing with {}", g.display());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        let r = app.cmd("ADD", &json!({"entities": [{"entity": "POLYLINE", "pts": [62,0,0, 61.8,0.6,0, 61.4,1.1,0, 60.9,1.4,0, 60.3,1.5,0]}]}));
        let pl = r["created"][0].clone();
        let m = app.cmd("REVOLVE", &json!({"ids": [pl], "base": [60,0,0], "angle": 90, "segments": 6}))["created"][0].clone();
        let r = app.cmd("NURBSFIT", &json!({"ids": [m], "density": 5, "density_v": 4}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert!((r["max_deviation"].as_f64().unwrap() - 0.032975302643543).abs() < 1e-6, "{r}");
        assert!((r["rms_deviation"].as_f64().unwrap() - 0.015711410777704).abs() < 1e-6, "{r}");
        let mine = app.doc_ref().entities().iter().find(|e| json!(e.id) == r["created"][0]).unwrap();
        let theirs = gp.models[0].entities.iter().find(|e| e.entity == "NURBSSURFACE").unwrap();
        let (a, b): (sumi_geom::nurbs::NurbsSurface, sumi_geom::nurbs::NurbsSurface) = (serde_json::from_value(mine.extra["nurbs"].clone()).unwrap(), serde_json::from_value(theirs.extra["nurbs"].clone()).unwrap());
        assert_eq!((a.count_u, a.count_v, &a.knots_u, &a.knots_v), (b.count_u, b.count_v, &b.knots_u, &b.knots_v));
        assert!(a.control_points.iter().zip(&b.control_points).all(|(x, y)| (x - y).abs() < 1e-6));
        assert!(!sumi_geom::elements::build(&sumi_geom::Ctx::new(&app.doc_ref().project), mine).tris.is_empty());
    }
}

#[cfg(test)]
mod fixture_model_tests {
    use super::*;

    fn obj_box(w: f64, h: f64, d: f64) -> String {
        let mut s = String::from("mtllib toilet.mtl\nusemtl white\n");
        for (x, y, z) in [(0.0, 0.0, 0.0), (w, 0.0, 0.0), (w, h, 0.0), (0.0, h, 0.0), (0.0, 0.0, d), (w, 0.0, d), (w, h, d), (0.0, h, d)] {
            s += &format!("v {x} {y} {z}\n");
        }
        s += "f 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 4 8 5 1\n";
        s
    }

    /// Real models for a kind and for one fixture: copied into the project, drawn, the fixtures at the model's size,
    /// packed with the project; back to the standard shape
    #[test]
    fn fixture_models() {
        let base = crate::app::test_base_project();
        let Ok((p, _)) = sumi_file::load(&base) else { return };
        let tmp = std::env::temp_dir().join(format!("sumi-models-{}", std::process::id()));
        let src = std::env::temp_dir().join(format!("sumi-catalog-{}", std::process::id()));
        std::fs::create_dir_all(&src).unwrap();
        // a toilet 0.36 wide, 0.80 tall, 0.68 deep in OBJ (its colour in the .mtl), a basin in glTF with an embedded buffer
        std::fs::write(src.join("toilet.obj"), obj_box(0.36, 0.80, 0.68)).unwrap();
        std::fs::write(src.join("toilet.mtl"), "newmtl white\nKd 0.9 0.9 0.9\n").unwrap();
        let pos: Vec<f32> = vec![0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.5, 0.9, 0.4];
        let bytes: Vec<u8> = pos.iter().flat_map(|f| f.to_le_bytes()).collect();
        let b64 = {
            const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut o = String::new();
            for c in bytes.chunks(3) {
                let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
                for k in 0..4 {
                    o.push(if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
                }
            }
            o
        };
        let gltf = json!({"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "material": 0}]}], "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 1]}}],
            "buffers": [{"byteLength": 36, "uri": format!("data:application/octet-stream;base64,{b64}")}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}], "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}]});
        std::fs::write(src.join("basin.gltf"), gltf.to_string()).unwrap();
        let mut doc = crate::doc::Doc::from_project(p);
        doc.path = Some(tmp.join("house.designer-proj"));
        let mut app = App::test_with(doc);
        let toilet = app.doc_ref().entities().iter().find(|e| matches!(e.element(), Some(ElementData::PlumbFix(f)) if f.kind == "toilet")).unwrap().id.clone();
        let r = app.cmd("FIXTUREMODEL", &json!({"kind": "toilet", "file": src.join("toilet.obj").display().to_string()}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert!(tmp.join("assets/toilet.obj").is_file() && tmp.join("assets/toilet.mtl").is_file());
        let fix = |app: &App| -> (sumi_file::data::PlumbFixData, usize) {
            let d = app.doc_ref();
            let i = d.entities().iter().position(|e| e.id == toilet).unwrap();
            let Some(ElementData::PlumbFix(f)) = d.entities()[i].element() else { panic!() };
            let n = d.items.iter().find(|it| it.entity == i).map_or(0, |it| it.geo.tris.len() / 3);
            (f, n)
        };
        let (f, n) = fix(&app);
        assert!((f.width - 0.36).abs() < 1e-6 && (f.height - 0.80).abs() < 1e-6 && (f.depth - 0.68).abs() < 1e-6, "{f:?}");
        assert_eq!(n, 12, "the box model's 12 triangles");
        // its own model for one fixture, then the standard shape for it
        let r = app.cmd("FIXTUREMODEL", &json!({"ids": [toilet], "file": src.join("basin.gltf").display().to_string()}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(fix(&app).1, 1);
        assert!((fix(&app).0.width - 0.5).abs() < 1e-6);
        // the packed project carries both models
        let files = sumi_file::pack::files(&app.doc_ref().project, Some(&tmp), &sumi_file::pack::Places::default());
        assert!(files.contains_key("assets/toilet.obj") && files.contains_key("assets/toilet.mtl") && files.contains_key("assets/basin.gltf"), "{:?}", files.keys());
        app.cmd("FIXTUREMODEL", &json!({"ids": [toilet], "file": "none"}));
        let (f, n) = fix(&app);
        assert!(n > 12 && (f.width - 0.4).abs() < 1e-6, "standard shape back: {n} {f:?}");
        let r = app.cmd("FIXTUREMODEL", &json!({}));
        assert_eq!(r["kinds"][0]["kind"], json!("toilet"), "{r}");
        let _ = std::fs::remove_file(tmp.join("assets/toilet.obj"));
        let _ = std::fs::remove_file(tmp.join("assets/toilet.mtl"));
        let _ = std::fs::remove_file(tmp.join("assets/basin.gltf"));
    }
}
