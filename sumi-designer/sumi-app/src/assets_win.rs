//! Placing Assets (`cadAssets`): a window to choose the Asset, the anchor it goes by, its scale and turn, and the
//! tool that follows the mouse with a preview. A mesh Asset goes by one of its anchors against the face under the
//! mouse (a floor anchor on a floor, a wall one on a wall), a node-role anchor on a node; it is linked to what
//! receives it (`sumi_geom::hosting`) and follows it. A block (an Asset of entities) is inserted flat at the point.

use glam::{DMat4, DVec3};
use serde_json::json;
use sumi_geom::hosting::{self, Anchor, Target};
use sumi_i18n::{t, tf};

use super::{camera, App, View};
use crate::tools::Tool;

/// The Assets window and what is being placed.
#[derive(Default)]
pub struct AssetsWin {
    pub open: bool,
    pub(super) asset: String,
    pub(super) anchor: String,
    pub(super) scale: f64,
    pub(super) rot: f64,
    pub(super) mirror: bool,
    keep: bool,
    /// Where it would go, and its matrix there
    target: Option<(Target, DMat4)>,
    /// The Asset's box (its own coordinates), for the preview; None for a block
    bx: Option<(DVec3, DVec3)>,
    /// The chosen anchor's outline, in the Asset's coordinates
    outline: Vec<DVec3>,
    anchor_p: DVec3,
}

impl AssetsWin {
    fn scale(&self) -> f64 {
        if self.scale > 0.0 { self.scale } else { 1.0 }
    }

    /// What the window has set for placing, kept aside while the assistant places its own
    pub(super) fn take_setup(&mut self) -> (String, String, f64, f64, bool) {
        (std::mem::take(&mut self.asset), std::mem::take(&mut self.anchor), self.scale, self.rot, self.mirror)
    }

    pub(super) fn put_setup(&mut self, s: (String, String, f64, f64, bool)) {
        (self.asset, self.anchor, self.scale, self.rot, self.mirror) = s;
    }
}

impl App {
    /// The names of the design's Assets, and whether each is a mesh one.
    fn asset_names(&self) -> Vec<(String, bool)> {
        self.doc.as_ref().map(|d| d.project.assets.iter().map(|a| (a.name.clone(), sumi_geom::asset3d::is_mesh(a))).collect()).unwrap_or_default()
    }

    /// The anchors of the chosen Asset (none for a block).
    fn asset_anchors(&mut self) -> Vec<Anchor> {
        let name = self.assets_win.asset.clone();
        self.asset_anchors_of(&name)
    }

    pub(super) fn asset_anchors_of(&mut self, name: &str) -> Vec<Anchor> {
        let Some(d) = self.doc.as_mut() else { return vec![] };
        let Some(a) = d.project.assets.iter().find(|a| a.name == name).cloned() else { return vec![] };
        if !sumi_geom::asset3d::is_mesh(&a) {
            return vec![];
        }
        hosting::anchors_of(&a, &mut d.assets)
    }

    pub(super) fn assets_window(&mut self, ctx: &egui::Context) {
        if !self.assets_win.open {
            return;
        }
        let names = self.asset_names();
        if !names.iter().any(|n| n.0 == self.assets_win.asset) {
            self.assets_win.asset = names.first().map(|n| n.0.clone()).unwrap_or_default();
            self.assets_win.anchor.clear();
        }
        let anchors = self.asset_anchors();
        let mesh = names.iter().find(|n| n.0 == self.assets_win.asset).is_some_and(|n| n.1);
        let mut open = true;
        let mut start = false;
        let mut add_file = false;
        egui::Window::new(t("Assets")).open(&mut open).resizable(false).show(ctx, |ui| {
            if ui.button(t("Add from a file...")).clicked() {
                add_file = true;
            }
            if names.is_empty() {
                ui.label(t("This design has no Assets"));
                return;
            }
            let w = &mut self.assets_win;
            if w.scale <= 0.0 {
                w.scale = 1.0;
            }
            egui::Grid::new("assets_grid").num_columns(2).show(ui, |ui| {
                ui.label(t("Asset"));
                let before = w.asset.clone();
                egui::ComboBox::from_id_salt("asset").selected_text(&w.asset).show_ui(ui, |ui| {
                    for (n, _) in &names {
                        ui.selectable_value(&mut w.asset, n.clone(), n);
                    }
                });
                if w.asset != before {
                    w.anchor.clear();
                }
                ui.end_row();
                if mesh {
                    ui.label(t("Anchor"));
                    let shown = anchors.iter().find(|a| a.name == w.anchor).map(|a| a.label()).unwrap_or_else(|| t("(default)").to_string());
                    egui::ComboBox::from_id_salt("anchor").selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut w.anchor, String::new(), t("(default)"));
                        for a in &anchors {
                            ui.selectable_value(&mut w.anchor, a.name.clone(), a.label());
                        }
                    });
                    ui.end_row();
                }
                ui.label(t("Scale"));
                ui.add(egui::DragValue::new(&mut w.scale).speed(0.01).range(1e-6..=1e6));
                ui.end_row();
                ui.label(t("Turn (degrees)"));
                ui.add(egui::DragValue::new(&mut w.rot).speed(1.0));
                ui.end_row();
            });
            ui.checkbox(&mut w.mirror, t("Mirrored"));
            ui.checkbox(&mut w.keep, t("Keep placing the same one"));
            ui.horizontal(|ui| {
                if ui.button(t("Place")).clicked() {
                    start = true;
                }
                if self.tool == Tool::Asset && ui.button(t("Stop")).clicked() {
                    self.tool = Tool::Select;
                }
            });
        });
        if !open {
            self.assets_win.open = false;
            if self.tool == Tool::Asset {
                self.tool = Tool::Select;
            }
        }
        if add_file {
            self.add_asset_file();
        }
        if start {
            self.tool = Tool::Asset;
            self.tool_points.clear();
            self.status = t("Click where it goes (Esc ends; [ ] turn, + - scale): a wall anchor on a wall, a floor anchor on a floor").to_string();
        }
    }

    /// A mesh file (glTF, OBJ, STL) becomes an Asset of the design, by the file's name; the file is referenced, not
    /// copied (it goes in the package when the design is packed).
    fn add_asset_file(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter(t("Meshes"), &["glb", "gltf", "obj", "stl"]).pick_file() else { return };
        self.add_asset_path(&path);
    }

    /// A mesh file as a new Asset of the design: its name
    pub(super) fn add_asset_path(&mut self, path: &std::path::Path) -> Option<String> {
        let folders: Vec<std::path::PathBuf> = self.doc.as_ref().map(|d| d.assets.folders.clone()).unwrap_or_default();
        let d = self.doc.as_mut()?;
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Asset".into());
        let mut name = stem.clone();
        let mut k = 1;
        while d.project.assets.iter().any(|a| a.name == name) {
            k += 1;
            name = format!("{stem} {k}");
        }
        // the path inside the asset folder that holds it, else its name (`Asset.NameInFolders`)
        let in_folder = folders.iter().find_map(|f| path.strip_prefix(f).ok()).map(|p| p.to_string_lossy().replace('\\', "/"));
        let source_name = in_folder.unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        let up = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("stl")) { "Z" } else { "Y" };
        let a = serde_json::from_value(json!({"name": name, "Source": path.to_string_lossy(), "SourceName": source_name, "Unit": "m", "UpAxis": up}));
        let a = a.ok()?;
        d.project.assets.push(a);
        d.dirty = true;
        self.assets_win.asset = name.clone();
        self.assets_win.anchor.clear();
        self.status = tf("Asset {0} added", &[&name]);
        Some(name)
    }

    /// While placing: `[` and `]` turn it 15 degrees (5 with Shift), `+` and `-` scale it 10% (1% with Shift).
    pub(super) fn asset_keys(&mut self, ctx: &egui::Context) {
        if self.tool != Tool::Asset {
            return;
        }
        use egui::Key::*;
        let (turn, grow) = ctx.input(|i| {
            let fine = i.modifiers.shift;
            let turn = if i.key_pressed(CloseBracket) { 1.0 } else if i.key_pressed(OpenBracket) { -1.0 } else { 0.0 } * if fine { 5.0 } else { 15.0 };
            let up = i.key_pressed(Plus) || i.key_pressed(Equals);
            let grow = if up { 1.0 } else if i.key_pressed(Minus) { -1.0 } else { 0.0 } * if fine { 0.01 } else { 0.1 };
            (turn, grow)
        });
        let w = &mut self.assets_win;
        if turn != 0.0 {
            w.rot = (w.rot + turn).rem_euclid(360.0);
        }
        if grow != 0.0 {
            w.scale = (w.scale() * (1.0 + grow)).clamp(1e-6, 1e6);
        }
    }

    /// Where the Asset would go with the mouse at `pos`, and its preview.
    pub(super) fn asset_update(&mut self, pos: Option<egui::Pos2>) {
        self.assets_win.target = None;
        let Some(pos) = pos else { return };
        if self.tool != Tool::Asset {
            return;
        }
        let anchors = self.asset_anchors();
        let w = &self.assets_win;
        let (name, anchor_name, scale, rot, mirror) = (w.asset.clone(), w.anchor.clone(), w.scale(), w.rot, w.mirror);
        let (nx, ny) = self.ndc(pos);
        let (o, dir) = camera::ray(self.vp, nx, ny);
        let mouse = self.cursor.or_else(|| self.pick_point(pos)).or_else(|| (dir.y.abs() > 1e-9 && -o.y / dir.y > 0.0).then(|| o + dir * (-o.y / dir.y)));
        let Some(mouse) = mouse else { return };
        let hovered = self.pick(pos);
        let Some(d) = self.doc.as_mut() else { return };
        let Some(asset) = d.project.assets.iter().find(|a| a.name == name).cloned() else { return };
        if !sumi_geom::asset3d::is_mesh(&asset) {
            // a block: flat at the point
            self.assets_win.bx = None;
            self.assets_win.outline.clear();
            self.assets_win.target = Some((Target { p: mouse, n: DVec3::Y, host: String::new(), face: -1 }, DMat4::IDENTITY));
            return;
        }
        let Some(a) = hosting::anchor_named(&anchors, &anchor_name, asset.extra.get("DefaultAnchor").and_then(|v| v.as_str()).unwrap_or("")).cloned() else { return };
        let bx = d.assets.mesh(&asset).bounds;
        let items = &d.items;
        let by_entity = &d.by_entity;
        let tris = |e: &sumi_file::Entity| -> Vec<sumi_geom::Vertex> {
            d.entities().iter().position(|x| std::ptr::eq(x, e)).and_then(|i| by_entity.get(i).copied().flatten()).and_then(|k| items.get(k)).map(|it| it.geo.tris.clone()).unwrap_or_default()
        };
        let hov = hovered.and_then(|i| d.entities().get(i));
        let t = hosting::target(&a, d.entities(), mouse, Some((o, dir)), hov, 0.05, &tris);
        let m = hosting::place_matrix(&a, t.p, t.n, rot, scale, mirror);
        let w = &mut self.assets_win;
        w.bx = bx;
        w.outline = a.outline.chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect();
        w.anchor_p = a.p;
        w.anchor = if anchor_name.is_empty() { String::new() } else { w.anchor.clone() };
        w.target = Some((t, m));
    }

    /// A click of the Asset tool: it is placed where the preview is, with ADD.
    pub(super) fn asset_place(&mut self, pos: Option<egui::Pos2>) {
        self.asset_update(pos);
        let Some((tg, m)) = self.assets_win.target.clone() else { return };
        let keep = self.assets_win.keep;
        match self.asset_put(tg, m) {
            Ok(()) => {
                if !keep {
                    self.tool = Tool::Select;
                }
            }
            Err(e) => self.status = format!("{}: {e}", t("The asset could not be inserted")),
        }
    }

    /// The window's Asset with its matrix, added where `tg` says
    fn asset_put(&mut self, tg: Target, m: DMat4) -> Result<(), String> {
        let w = &self.assets_win;
        let (name, scale, rot, mirror) = (w.asset.clone(), w.scale(), w.rot, w.mirror);
        let asset = self.doc.as_ref().and_then(|d| d.project.assets.iter().find(|a| a.name == name).cloned()).ok_or("No such asset")?;
        let ent = if sumi_geom::asset3d::is_mesh(&asset) {
            let anchors = self.asset_anchors();
            let def = asset.extra.get("DefaultAnchor").and_then(|v| v.as_str()).unwrap_or("");
            let anchor = hosting::anchor_named(&anchors, &self.assets_win.anchor, def).map(|a| a.name.clone()).unwrap_or_default();
            let d = self.doc.as_ref().ok_or("No design open")?;
            let ctx = sumi_geom::Ctx::with_entities(&d.project, d.entities());
            let props = hosting::link_props(&ctx, &anchor, &tg.host, tg.face, d.entities());
            json!({"entity": sumi_geom::asset3d::GENDER, "pts": [tg.p.x, tg.p.y, tg.p.z], "sparam": [name], "fparam": m.to_cols_array(), "props": props})
        } else {
            json!({"entity": sumi_geom::asset3d::INSERT, "pts": [tg.p.x, tg.p.y, tg.p.z], "Asset": name,
                "props": {"scaleX": scale * if mirror { -1.0 } else { 1.0 }, "scaleY": scale, "scaleZ": scale, "rotation": rot}})
        };
        let r = self.cmd("ADD", &json!({"entities": [ent]}));
        if r["ok"] != json!(true) {
            return Err(r["error"].as_str().unwrap_or("").to_string());
        }
        let on = if tg.host.is_empty() { t("free").to_string() } else { format!("{} {}", t("on"), tg.host) };
        self.status = tf("{0} placed, {1}", &[&name, &on]);
        self.mark_all();
        Ok(())
    }

    /// The window's Asset placed at `at` without the mouse: against the face of entity `host` there, else free
    pub(super) fn asset_place_at(&mut self, at: DVec3, host: Option<usize>) -> Result<(), String> {
        let name = self.assets_win.asset.clone();
        let (want, scale, rot, mirror) = (self.assets_win.anchor.clone(), self.assets_win.scale(), self.assets_win.rot, self.assets_win.mirror);
        let anchors = self.asset_anchors();
        let d = self.doc.as_ref().ok_or("No design open")?;
        let asset = d.project.assets.iter().find(|a| a.name == name).ok_or("No such asset")?;
        if !sumi_geom::asset3d::is_mesh(asset) {
            return self.asset_put(Target { p: at, n: DVec3::Y, host: String::new(), face: -1 }, DMat4::IDENTITY);
        }
        let def = asset.extra.get("DefaultAnchor").and_then(|v| v.as_str()).unwrap_or("");
        let a = hosting::anchor_named(&anchors, &want, def).cloned().ok_or("The asset has no anchors (its file could not be read)")?;
        let items = &d.items;
        let by_entity = &d.by_entity;
        let tris = |e: &sumi_file::Entity| -> Vec<sumi_geom::Vertex> {
            d.entities().iter().position(|x| std::ptr::eq(x, e)).and_then(|i| by_entity.get(i).copied().flatten()).and_then(|k| items.get(k)).map(|it| it.geo.tris.clone()).unwrap_or_default()
        };
        let hov = host.and_then(|i| d.entities().get(i));
        let tg = match hov {
            // a ray onto the host from just off each side of it that looks a different way: the hit nearest `at`
            Some(h) if a.role != "node" => {
                let mut sides: Vec<DVec3> = Vec::new();
                for t in tris(h).as_chunks::<3>().0 {
                    let p = t.map(|v| DVec3::new(v.pos[0] as f64, v.pos[1] as f64, v.pos[2] as f64));
                    let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
                    if n != DVec3::ZERO && !sides.iter().any(|x| x.dot(n) > 0.999) {
                        sides.push(n);
                    }
                }
                sides
                    .into_iter()
                    .map(|n| hosting::target(&a, d.entities(), at, Some((at + n * 0.05, -n)), Some(h), 0.05, &tris))
                    .filter(|t| !t.host.is_empty())
                    .min_by(|x, y| x.p.distance(at).total_cmp(&y.p.distance(at)))
                    .filter(|t| t.p.distance(at) < 0.5)
                    .ok_or_else(|| format!("No face of {} at that point that the anchor {} fits", h.id, a.name))?
            }
            _ => hosting::target(&a, d.entities(), at, None, hov, 0.05, &tris),
        };
        let m = hosting::place_matrix(&a, tg.p, tg.n, rot, scale, mirror);
        self.asset_put(tg, m)
    }

    /// The preview: the Asset's box where it goes, the anchor's outline, and the normal it sits against.
    pub(super) fn asset_overlay(&self, painter: &egui::Painter) {
        let Some((tg, m)) = &self.assets_win.target else { return };
        let w = &self.assets_win;
        let col = if tg.host.is_empty() { egui::Color32::from_rgb(120, 200, 255) } else { egui::Color32::from_rgb(120, 255, 150) };
        let stroke = egui::Stroke::new(1.5, col);
        let line = |a: DVec3, b: DVec3| {
            if let (Some(a), Some(b)) = (self.to_screen(a), self.to_screen(b)) {
                painter.line_segment([a, b], stroke);
            }
        };
        if let Some((lo, hi)) = w.bx {
            let c = |i: usize| DVec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
            for i in 0..8usize {
                for b in [1usize, 2, 4] {
                    if i & b == 0 {
                        line(m.transform_point3(c(i)), m.transform_point3(c(i | b)));
                    }
                }
            }
            let n = w.outline.len();
            for i in 0..n {
                let thick = egui::Stroke::new(2.5, egui::Color32::from_rgb(255, 170, 40));
                if let (Some(a), Some(b)) = (self.to_screen(m.transform_point3(w.outline[i])), self.to_screen(m.transform_point3(w.outline[(i + 1) % n]))) {
                    painter.line_segment([a, b], thick);
                }
            }
        }
        let p = tg.p;
        line(p, p + tg.n.normalize_or_zero() * 0.4);
        if let Some(s) = self.to_screen(p) {
            painter.circle_stroke(s, 5.0, stroke);
            painter.text(s + egui::vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM, if tg.host.is_empty() { t("free").to_string() } else { format!("{} {}", t("on"), tg.host) }, egui::FontId::proportional(13.0), col);
        }
        let _ = View::Model;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Placed on a wall by its back, linked; the wall moves and the Asset goes with it (Gambas' smoke test).
    #[test]
    fn placed_on_a_wall_follows_it() {
        let f = crate::app::test_base_project();
        let Ok((mut p, _)) = sumi_file::load(&f) else { return };
        p.assets.push(serde_json::from_value(json!({"name": "Lamp", "Source": "no-such.obj"})).unwrap());
        let mut app = App::test_with(crate::doc::Doc::from_project(p));
        // a wall of 0.2 x 3 x 4 as a mesh: faces at x = 0 and x = 0.2
        let quad = |x: f64| json!([x, 0.0, 0.0, x, 3.0, 0.0, x, 3.0, 4.0, x, 0.0, 4.0]);
        let r = app.cmd("ADD", &json!({"entity": {"entity": "MESH", "pts": [0.0, 0.0, 0.0], "faces": [quad(0.0), quad(0.2)]}}));
        assert_eq!(r["ok"], json!(true), "{r}");
        let wall = r["created"][0].as_str().unwrap().to_string();
        // the Lamp's back (its placeholder box) against the face at x = 0.2 that looks to +X
        let anchors = app.asset_anchors_of("Lamp");
        let back = anchors.iter().find(|a| a.name == "back").unwrap().clone();
        let d = app.doc.as_ref().unwrap();
        let wi = d.entities().iter().position(|e| e.id == wall).unwrap();
        let ray = Some((DVec3::new(5.0, 1.5, 2.0), DVec3::new(-1.0, 0.0, 0.0)));
        let none = |_: &sumi_file::Entity| Vec::new();
        let tg = hosting::target(&back, d.entities(), DVec3::new(0.2, 1.5, 2.0), ray, Some(&d.entities()[wi]), 0.05, &none);
        assert_eq!(tg.host, wall, "{tg:?}");
        assert_eq!(tg.face, 1);
        let m = hosting::place_matrix(&back, tg.p, tg.n, 0.0, 1.0, false);
        let ctx = sumi_geom::Ctx::with_entities(&d.project, d.entities());
        let props = hosting::link_props(&ctx, "back", &tg.host, tg.face, d.entities());
        drop(ctx);
        let r = app.cmd("ADD", &json!({"entities": [{"entity": "3DAsset", "pts": [tg.p.x, tg.p.y, tg.p.z], "sparam": ["Lamp"], "fparam": m.to_cols_array(), "props": props}]}));
        assert_eq!(r["ok"], json!(true), "{r}");
        let lamp = r["created"][0].as_str().unwrap().to_string();
        let at = |app: &App| {
            let e = app.doc_ref().entities().iter().find(|e| e.id == lamp).unwrap();
            (sumi_geom::asset3d::matrix(e).transform_point3(back.p), hosting::host_of(e).to_string())
        };
        let (q, h) = at(&app);
        assert_eq!(h, wall);
        assert!(q.distance(DVec3::new(0.2, 1.5, 2.0)) < 1e-6, "{q:?}");
        let r = app.cmd("MOVE", &json!({"ids": [wall], "dx": 1.0, "dy": 0.0, "dz": 0.0}));
        assert_eq!(r["ok"], json!(true), "{r}");
        let (q, h) = at(&app);
        assert_eq!(h, wall);
        assert!(q.distance(DVec3::new(1.2, 1.5, 2.0)) < 1e-6, "the wall moved, the lamp follows: {q:?}");
    }
}
