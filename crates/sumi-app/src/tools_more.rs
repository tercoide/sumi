//! The tools made of points in a plan and a command (`cad*` tools of Gambas): structural and installation elements,
//! drawing entities, the transforms and the measures. Each one collects its points and runs Cmd, so it gets ADD's
//! checks and the syncs.

use glam::{DVec2, DVec3};
use serde_json::json;
use sumi_i18n::{t, tf};

use super::App;
use crate::tools::{Kind, Tool};

impl App {
    /// A click of a `Do` tool at p, on the plan of `level`
    pub(super) fn do_click(&mut self, k: Kind, level: usize, p: DVec3) {
        self.tool_points.push(p);
        let n = k.points();
        if n == 0 {
            // until Enter: the ruler reports as it goes
            if k == Kind::Ruler && self.tool_points.len() >= 2 {
                let q = &self.tool_points;
                let last = q[q.len() - 2].distance(q[q.len() - 1]);
                let total: f64 = q.windows(2).map(|w| w[0].distance(w[1])).sum();
                self.status = tf("Distance {0} m, total {1} m", &[&format!("{last:.3}"), &format!("{total:.3}")]);
            }
            return;
        }
        if self.tool_points.len() < n {
            self.status = t(Tool::Do(k).prompt(self.tool_points.len())).to_string();
            return;
        }
        let pts = std::mem::take(&mut self.tool_points);
        self.do_run(k, level, &pts);
        // tools that go on from their last point
        match k {
            Kind::Line => self.tool_points = vec![pts[1]],
            Kind::Copy => self.tool_points = vec![pts[0]],
            _ => {}
        }
    }

    /// Enter: a multi-point tool ends
    pub(super) fn do_finish(&mut self) {
        let Tool::Do(k) = self.tool else { return };
        if k.points() != 0 {
            return;
        }
        let View::Plan(level) = self.view else { return };
        let pts = std::mem::take(&mut self.tool_points);
        self.do_run(k, level, &pts);
    }

    fn do_run(&mut self, k: Kind, level: usize, pts: &[DVec3]) {
        let Some(d) = self.doc.as_ref() else { return };
        let lv = d.levels.get(level).cloned();
        let lname = lv.as_ref().map(|l| l.name.clone()).unwrap_or_default();
        let ids: Vec<String> = self.selection.iter().filter_map(|&i| d.entities().get(i).map(|e| e.id.clone())).collect();
        let flat = |v: &[DVec3]| -> Vec<f64> { v.iter().flat_map(|p| [p.x, p.y, p.z]).collect() };
        let r = match k {
            Kind::Node => self.cmd("ADD", &json!({"entity": {"entity": "NODE", "pts": flat(&pts[..1])}})),
            Kind::Point => self.cmd("ADD", &json!({"entity": {"entity": "POINT", "pts": flat(&pts[..1])}})),
            Kind::Duct => self.cmd("ADD", &json!({"entity": {"entity": "DUCT", "pts": flat(&[pts[0], pts[0]])}})),
            Kind::Footing => {
                // the node nearest the click in plan (0.5 m)
                let node = d
                    .entities()
                    .iter()
                    .filter(|e| e.entity == "NODE")
                    .filter_map(|e| {
                        let q = DVec3::from(e.points().next()?);
                        let dd = DVec2::new(q.x - pts[0].x, q.z - pts[0].z).length();
                        (dd <= 0.5).then(|| (dd, e.id.clone(), q))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                match node {
                    Some((_, id, q)) => self.cmd("ADD", &json!({"entity": {"entity": "FOOTING", "pts": flat(&[q]), "props": {"node": id}}})),
                    None => json!({"ok": false, "error": "Click a node: the footing goes under it"}),
                }
            }
            Kind::StripFooting => {
                let wall = d
                    .entities()
                    .iter()
                    .filter(|e| e.entity == "SHEARWALL")
                    .filter_map(|e| {
                        let q: Vec<DVec3> = e.points().map(DVec3::from).collect();
                        let (a, b) = (DVec2::new(q[0].x, q[0].z), DVec2::new(q[1].x, q[1].z));
                        let c = DVec2::new(pts[0].x, pts[0].z);
                        let ab = b - a;
                        let t = ((c - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                        let dd = (a + ab * t).distance(c);
                        (dd <= 0.5).then(|| (dd, e.id.clone()))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                match wall {
                    Some((_, id)) => self.cmd("ADD", &json!({"entity": {"entity": "STRIPFOOTING", "props": {"wall": id}}})),
                    None => json!({"ok": false, "error": "Click a shear wall: the strip footing goes under its base"}),
                }
            }
            Kind::ShearWall => self.cmd("ADD", &json!({"entity": {"entity": "SHEARWALL", "pts": flat(pts), "props": {"level": lname}}})),
            Kind::Lift | Kind::Stair => {
                let dir = DVec2::new(pts[1].x - pts[0].x, pts[1].z - pts[0].z);
                // the heading: 0 looks to +Z, 90 to +X
                let rot = dir.x.atan2(dir.y).to_degrees();
                if k == Kind::Lift {
                    let top = d.levels.last().map(|l| l.name.clone()).unwrap_or_default();
                    self.cmd("ADD", &json!({"entity": {"entity": "LIFT", "pts": flat(&pts[..1]), "props": {"bottom": lname, "top": top, "rotation": rot}}}))
                } else {
                    self.cmd("ADD", &json!({"entity": {"entity": "STAIR", "pts": flat(&pts[..1]), "props": {"bottom": lname, "rotation": rot}}}))
                }
            }
            Kind::AirDuct => {
                if pts.len() < 2 {
                    return;
                }
                // it hangs under the slab above: the next level less a drop
                let (w, h) = (0.3, 0.2);
                let next = lv.as_ref().and_then(|l| d.levels.iter().find(|x| x.elevation > l.elevation + 0.01)).map(|x| x.elevation);
                let y = match next {
                    Some(n) => n - 0.3 - h / 2.0,
                    None => pts[0].y + 2.4,
                };
                let at: Vec<DVec3> = pts.iter().map(|p| DVec3::new(p.x, y, p.z)).collect();
                self.cmd("ADD", &json!({"entity": {"entity": "AIRDUCT", "pts": flat(&at), "props": {"width": w, "height": h}}}))
            }
            Kind::Line => self.cmd("ADD", &json!({"entity": {"entity": "LINE", "pts": flat(pts)}})),
            Kind::Polyline => {
                if pts.len() < 2 {
                    return;
                }
                self.cmd("ADD", &json!({"entity": {"entity": "POLYLINE", "pts": flat(pts)}}))
            }
            Kind::Rectangle => {
                let (a, b) = (pts[0], pts[1]);
                let q = [a, DVec3::new(b.x, a.y, a.z), DVec3::new(b.x, a.y, b.z), DVec3::new(a.x, a.y, b.z)];
                self.cmd("ADD", &json!({"entity": {"entity": "POLYLINE", "pts": flat(&q), "props": {"closed": true}}}))
            }
            Kind::Circle => {
                let r = DVec2::new(pts[1].x - pts[0].x, pts[1].z - pts[0].z).length();
                self.cmd("ADD", &json!({"entity": {"entity": "CIRCLE", "pts": flat(&pts[..1]), "props": {"radius": r}}}))
            }
            Kind::Copy => self.cmd("COPY", &json!({"ids": ids, "delta": [pts[1].x - pts[0].x, pts[1].y - pts[0].y, pts[1].z - pts[0].z]})),
            Kind::Rotate => {
                let a = (-(pts[1].z - pts[0].z)).atan2(pts[1].x - pts[0].x).to_degrees();
                self.cmd("ROTATE", &json!({"ids": ids, "center": flat(&pts[..1]), "angle": a}))
            }
            Kind::Scale => {
                let (r0, r1) = (pts[1].distance(pts[0]), pts[2].distance(pts[0]));
                if r0 < 1e-6 {
                    return;
                }
                self.cmd("SCALE", &json!({"ids": ids, "center": flat(&pts[..1]), "factor": r1 / r0}))
            }
            Kind::Mirror => self.cmd("MIRROR", &json!({"ids": ids, "p1": flat(&pts[..1]), "p2": flat(&pts[1..2])})),
            Kind::Ruler => {
                let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
                let delta = pts.last().copied().unwrap_or_default() - pts.first().copied().unwrap_or_default();
                self.status = tf("Total {0} m (dx {1}, dy {2}, dz {3})", &[&format!("{total:.3}"), &format!("{:.3}", delta.x), &format!("{:.3}", delta.y), &format!("{:.3}", delta.z)]);
                return;
            }
            Kind::Protractor => {
                let (a, v, b) = (pts[0] - pts[1], pts[1], pts[2] - pts[1]);
                let ang = a.angle_between(b).to_degrees();
                let _ = v;
                self.status = tf("Angle {0} degrees", &[&format!("{ang:.2}")]);
                return;
            }
            Kind::Arc => {
                // the circle through the three points, in plan
                let (a, b, c) = (DVec2::new(pts[0].x, -pts[0].z), DVec2::new(pts[1].x, -pts[1].z), DVec2::new(pts[2].x, -pts[2].z));
                let dd = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
                if dd.abs() < 1e-12 {
                    self.status = t("The three points are in line").to_string();
                    return;
                }
                let (a2, b2, c2) = (a.length_squared(), b.length_squared(), c.length_squared());
                let o = DVec2::new((a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / dd, (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / dd);
                let r = o.distance(a);
                let ang = |p: DVec2| (p - o).y.atan2((p - o).x).to_degrees().rem_euclid(360.0);
                let (s0, sm, s1) = (ang(a), ang(b), ang(c));
                // counterclockwise from start to end through the middle, else the other way
                let ccw = |x: f64| (x - s0).rem_euclid(360.0);
                let (start, end) = if ccw(sm) <= ccw(s1) { (s0, s1) } else { (s1, s0) };
                let center = [o.x, pts[0].y, -o.y];
                self.cmd("ADD", &json!({"entity": {"entity": "ARC", "pts": center, "props": {"radius": r, "start": start, "end": end}}}))
            }
            Kind::Spline => {
                if pts.len() < 2 {
                    return;
                }
                self.cmd("ADD", &json!({"entity": {"entity": "SPLINE", "pts": flat(pts)}}))
            }
            Kind::Polygon => {
                let (c, v) = (pts[0], pts[1]);
                let (r, a0) = (DVec2::new(v.x - c.x, v.z - c.z).length(), (v.z - c.z).atan2(v.x - c.x));
                let q: Vec<DVec3> = (0..6).map(|i| {
                    let t = a0 + std::f64::consts::TAU * i as f64 / 6.0;
                    DVec3::new(c.x + r * t.cos(), c.y, c.z + r * t.sin())
                }).collect();
                self.cmd("ADD", &json!({"entity": {"entity": "POLYLINE", "pts": flat(&q), "props": {"closed": true}}}))
            }
            Kind::DimLinear => {
                // horizontal when the line is above or below the points, vertical when beside them
                let (a, b, p) = (pts[0], pts[1], pts[2]);
                let beside = p.x < a.x.min(b.x) || p.x > a.x.max(b.x);
                let k2 = if beside && !(p.z < a.z.min(b.z) || p.z > a.z.max(b.z)) { Kind::DimVertical } else { Kind::DimHorizontal };
                self.do_run(k2, level, pts);
                return;
            }
            Kind::Solid | Kind::Cylinder | Kind::Sphere | Kind::Torus => {
                let h = self.command_line.trim().replace(',', ".").parse::<f64>().ok().filter(|h| *h > 0.0);
                if h.is_some() {
                    self.command_line.clear();
                }
                let h = h.unwrap_or(1.0);
                let (a, b) = (pts[0], pts[1]);
                let r = DVec3::new(b.x - a.x, 0.0, b.z - a.z).length();
                let e = match k {
                    Kind::Solid => json!({"entity": "PARALLELEPIPED", "pts": [a.x, a.y, a.z, b.x, a.y, a.z, b.x, a.y, b.z, a.x, a.y, b.z], "props": {"dy": h}}),
                    Kind::Cylinder => json!({"entity": "CILINDER", "pts": [a.x, a.y, a.z], "props": {"radius": r, "dy": h}}),
                    Kind::Sphere => json!({"entity": "SPHERE", "pts": [a.x, a.y + r, a.z], "props": {"radius": r}}),
                    _ => json!({"entity": "TORUS", "pts": [a.x, a.y, a.z], "props": {"radius": r, "tube": (r / 4.0).max(0.01)}}),
                };
                self.cmd("ADD", &json!({"entity": e}))
            }
            Kind::DimHorizontal | Kind::DimVertical | Kind::DimAligned => {
                // Gambas' layout: P[3], P[4] the measured points, P[0] on the dimension line, P[1] the text's center
                let (a, b, p) = (pts[0], pts[1], pts[2]);
                let (g, rot) = match k {
                    Kind::DimHorizontal => ("DIMENSION_LINEAR", 0.0),
                    Kind::DimVertical => ("DIMENSION_LINEAR", 90.0),
                    _ => ("DIMENSION_ALIGNED", 0.0),
                };
                let u = match k {
                    Kind::DimHorizontal => DVec3::X,
                    Kind::DimVertical => DVec3::NEG_Z,
                    _ => DVec3::new(b.x - a.x, 0.0, b.z - a.z).normalize_or(DVec3::X),
                };
                let (a2, b2) = (p + u * (a - p).dot(u), p + u * (b - p).dot(u));
                let mid = (a2 + b2) / 2.0;
                let mut q = vec![DVec3::ZERO; 8];
                q[0] = b2;
                q[1] = mid;
                q[3] = a;
                q[4] = b;
                self.cmd("ADD", &json!({"entity": {"entity": g, "pts": flat(&q), "props": {"rotation": rot}}}))
            }
            Kind::Text => {
                let text = std::mem::take(&mut self.command_line);
                let text = if text.trim().is_empty() { t("Text").to_string() } else { text.trim().to_string() };
                self.cmd("ADD", &json!({"entity": {"entity": "TEXT", "pts": flat(&pts[..1]), "props": {"text": text, "height": 0.3}}}))
            }
            Kind::Stretch => {
                // a number typed is the distance along the mouse's direction (negative shortens)
                let dist = self.command_line.trim().replace(',', ".").parse::<f64>().ok().filter(|d| *d != 0.0);
                if dist.is_some() {
                    self.command_line.clear();
                }
                let a = pts[1] - pts[0];
                match dist {
                    Some(dd) => self.cmd("STRETCH", &json!({"ids": ids, "base": [pts[0].x, pts[0].y, pts[0].z], "axis": [a.x, a.y, a.z], "distance": dd})),
                    None => self.cmd("STRETCH", &json!({"ids": ids, "base": [pts[0].x, pts[0].y, pts[0].z], "to": [pts[1].x, pts[1].y, pts[1].z]})),
                }
            }
            Kind::SelectPolygon => {
                if pts.len() < 3 {
                    return;
                }
                let poly: Vec<DVec2> = pts.iter().map(|p| DVec2::new(p.x, p.z)).collect();
                let inside = |x: f64, z: f64| {
                    let mut b = false;
                    let mut j = poly.len() - 1;
                    for i in 0..poly.len() {
                        if (poly[i].y > z) != (poly[j].y > z) && x < (poly[j].x - poly[i].x) * (z - poly[i].y) / (poly[j].y - poly[i].y) + poly[i].x {
                            b = !b;
                        }
                        j = i;
                    }
                    b
                };
                let d = self.doc.as_ref().unwrap();
                let sel: Vec<usize> = d
                    .items
                    .iter()
                    .filter(|it| self.shown(it))
                    .filter(|it| d.entities().get(it.entity).is_some_and(|e| e.points().next().is_some() && e.points().all(|q| inside(q[0], q[2]))))
                    .map(|it| it.entity)
                    .collect();
                self.status = tf("{0} selected", &[&sel.len()]);
                self.selection = sel;
                self.selection_dirty = true;
                return;
            }
            Kind::Area => {
                if pts.len() < 3 {
                    return;
                }
                let n = pts.len();
                let a: f64 = (0..n).map(|i| pts[i].x * pts[(i + 1) % n].z - pts[(i + 1) % n].x * pts[i].z).sum::<f64>().abs() / 2.0;
                let per: f64 = (0..n).map(|i| pts[i].distance(pts[(i + 1) % n])).sum();
                self.status = tf("Area {0} m2, perimeter {1} m", &[&format!("{a:.3}"), &format!("{per:.3}")]);
                return;
            }
        };
        if r["ok"] == json!(true) {
            let created = r["created"].as_array().map(|a| a.len()).unwrap_or(0);
            let mut msg = if created > 0 { tf("Added {0}", &[&created.to_string()]) } else { t("Done").to_string() };
            if let Some(w) = r["warnings"].as_array() {
                for x in w.iter().filter_map(|x| x.as_str()) {
                    msg.push_str("; ");
                    msg.push_str(x);
                }
            }
            self.status = msg;
            // the transforms end with what they made selected
            if matches!(k, Kind::Rotate | Kind::Scale | Kind::Mirror) {
                self.tool = Tool::Select;
            }
        } else {
            self.status = r["error"].as_str().unwrap_or("").to_string();
        }
    }
}

use super::View;

#[cfg(test)]
mod tests {
    use super::*;

    /// Each tool, by clicks on the base project's ground plan
    #[test]
    fn tools_by_clicks() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        let Ok((p, _)) = sumi_file::load(&f) else { return };
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        app.view = View::Plan(0);
        let count = |app: &App, g: &str| app.doc_ref().entities().iter().filter(|e| e.entity == g).count();
        let click = |app: &mut App, k: Kind, pts: &[[f64; 3]]| {
            app.tool = Tool::Do(k);
            app.tool_points.clear();
            for q in pts {
                app.do_click(k, 0, DVec3::from(*q));
            }
            if k.points() == 0 {
                app.do_finish();
            }
            app.status.clone()
        };
        for (k, g, pts) in [
            (Kind::Node, "NODE", vec![[30.0, 0.0, 0.0]]),
            (Kind::Duct, "DUCT", vec![[30.0, 0.0, 5.0]]),
            (Kind::ShearWall, "SHEARWALL", vec![[30.0, 0.0, 10.0], [33.0, 0.0, 10.0]]),
            (Kind::Lift, "LIFT", vec![[40.0, 0.0, 0.0], [40.0, 0.0, 2.0]]),
            (Kind::Stair, "STAIR", vec![[50.0, 0.0, 0.0], [50.0, 0.0, 3.0]]),
            (Kind::Line, "LINE", vec![[0.0, 0.0, 20.0], [5.0, 0.0, 20.0]]),
            (Kind::Polyline, "POLYLINE", vec![[0.0, 0.0, 22.0], [5.0, 0.0, 22.0], [5.0, 0.0, 25.0]]),
            (Kind::Circle, "CIRCLE", vec![[0.0, 0.0, 30.0], [2.0, 0.0, 30.0]]),
            (Kind::AirDuct, "AIRDUCT", vec![[60.0, 0.0, 0.0], [64.0, 0.0, 0.0]]),
        ] {
            let before = count(&app, g);
            let s = click(&mut app, k, &pts);
            assert!(count(&app, g) > before, "{k:?}: {s}");
        }
        // a footing under the node made above, a strip footing under the shear wall
        let before = count(&app, "FOOTING");
        let s = click(&mut app, Kind::Footing, &[[30.1, 0.0, 0.1]]);
        assert_eq!(count(&app, "FOOTING"), before + 1, "{s}");
        let s = click(&mut app, Kind::StripFooting, &[[31.5, 0.0, 10.1]]);
        assert!(count(&app, "STRIPFOOTING") > 0, "{s}");
        // the lift built its core
        assert!(app.doc_ref().entities().iter().filter(|e| e.entity == "SHEARWALL").count() > 4);
        // the measures
        assert!(click(&mut app, Kind::Ruler, &[[0.0, 0.0, 0.0], [3.0, 0.0, 4.0]]).contains("5.000"));
        assert!(click(&mut app, Kind::Area, &[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 3.0], [0.0, 0.0, 3.0]]).contains("6.000"));
        // an arc through three points: radius 1, from 0 to 180 degrees (its y toward -Z)
        click(&mut app, Kind::Arc, &[[11.0, 0.0, 40.0], [10.0, 0.0, 39.0], [9.0, 0.0, 40.0]]);
        let arc = app.doc_ref().entities().iter().rfind(|e| e.entity == "ARC").expect("an arc");
        let Some(sumi_file::drawing::Drawing::Arc { radius, start, end }) = arc.drawing() else { panic!("an arc") };
        assert!((radius - 1.0).abs() < 1e-9 && start.abs() < 1e-9 && (end - 180.0).abs() < 1e-9, "{radius} {start} {end}");
        assert!(click(&mut app, Kind::Protractor, &[[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]).contains("90.00"));
        let n = count(&app, "POLYLINE");
        click(&mut app, Kind::Polygon, &[[20.0, 0.0, 40.0], [21.0, 0.0, 40.0]]);
        assert_eq!(count(&app, "POLYLINE"), n + 1);
        click(&mut app, Kind::Spline, &[[0.0, 0.0, 50.0], [1.0, 0.0, 51.0], [2.0, 0.0, 50.0]]);
        assert_eq!(count(&app, "SPLINE"), 1);
        // an aligned dimension measures its two points; a horizontal one only along X; a text takes the command line
        click(&mut app, Kind::DimAligned, &[[0.0, 0.0, 60.0], [3.0, 0.0, 64.0], [0.0, 0.0, 62.0]]);
        let dm = app.doc_ref().entities().iter().rfind(|e| e.entity == "DIMENSION_ALIGNED").expect("a dimension");
        let q: Vec<DVec3> = dm.points().map(DVec3::from).collect();
        let (a, b, _, _) = sumi_geom::elements::dimension(dm, &q).unwrap();
        assert!((sumi_geom::elements::dim_value(dm, a, b) - 5.0).abs() < 1e-9);
        click(&mut app, Kind::DimHorizontal, &[[0.0, 0.0, 70.0], [3.0, 0.0, 74.0], [0.0, 0.0, 72.0]]);
        let dm = app.doc_ref().entities().iter().rfind(|e| e.entity == "DIMENSION_LINEAR").expect("a dimension");
        let q: Vec<DVec3> = dm.points().map(DVec3::from).collect();
        let (a, b, _, _) = sumi_geom::elements::dimension(dm, &q).unwrap();
        assert!((sumi_geom::elements::dim_value(dm, a, b) - 3.0).abs() < 1e-9);
        app.command_line = "Hola".into();
        click(&mut app, Kind::Text, &[[0.0, 0.0, 80.0]]);
        let Some(sumi_file::drawing::Drawing::Text(tx)) = app.doc_ref().entities().iter().rfind(|e| e.entity == "TEXT").unwrap().drawing() else { panic!("a text") };
        assert_eq!(tx.text, "Hola");
        // stretch: cut at x 5.5 along +X by 1 m: the line's end beyond moves, its start stays
        let li = app.doc_ref().entities().iter().position(|e| e.entity == "LINE").unwrap();
        let before = app.doc_ref().entities()[li].pts.clone();
        app.selection = vec![li];
        click(&mut app, Kind::Stretch, &[[before[0] + 0.5, 0.0, before[2]], [before[0] + 1.5, 0.0, before[2]]]);
        let after = app.doc_ref().entities()[li].pts.clone();
        assert_eq!((after[0], after[3]), (before[0], before[3] + 1.0), "{before:?} {after:?}");
        app.selection.clear();
        // a polygon around the circle selects it alone
        click(&mut app, Kind::SelectPolygon, &[[-3.0, 0.0, 27.0], [3.0, 0.0, 27.0], [3.0, 0.0, 33.0], [-3.0, 0.0, 33.0]]);
        let sel: Vec<&str> = app.selection.iter().map(|&i| app.doc_ref().entities()[i].entity.as_str()).collect();
        assert_eq!(sel, vec!["CIRCLE"]);
        // solids by two clicks: a 1 m box, a cylinder, a sphere and a torus, each a MESH
        let n0 = app.doc_ref().entities().iter().filter(|e| e.entity == "MESH").count();
        for k in [Kind::Solid, Kind::Cylinder, Kind::Sphere, Kind::Torus] {
            click(&mut app, k, &[[50.0, 0.0, 0.0], [51.0, 0.0, 1.0]]);
        }
        assert_eq!(app.doc_ref().entities().iter().filter(|e| e.entity == "MESH").count(), n0 + 4);
        // copy and mirror the line
        let line = app.doc_ref().entities().iter().position(|e| e.entity == "LINE").unwrap();
        app.selection = vec![line];
        let n = count(&app, "LINE");
        click(&mut app, Kind::Copy, &[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        assert_eq!(count(&app, "LINE"), n + 1);
    }
}

#[cfg(test)]
mod dim_file {
    use super::*;

    /// Writes target/gambas-check/dim-rust.designer-proj (a dimension and a text) for Gambas to open
    #[test]
    #[ignore]
    fn write_dim_file() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        app.view = View::Plan(0);
        app.tool_points.clear();
        for q in [[0.0, 0.0, 6.0], [4.0, 0.0, 6.0], [0.0, 0.0, 7.0]] {
            app.do_click(Kind::DimHorizontal, 0, DVec3::from(q));
        }
        app.command_line = "Hola".into();
        app.do_click(Kind::Text, 0, DVec3::new(1.0, 0.0, 6.5));
        let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/dim-rust.designer-proj");
        sumi_file::save(&out, &app.doc_ref().project).unwrap();
    }
}
