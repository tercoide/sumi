//! The Models tab as `fModels` lays it out: on the left the frames of toolbuttons (3D, Entities, Dimensions, Asset,
//! Tools, Measure and view) in four columns, above the view its row of view and snap buttons (`pnlViews`), under it a
//! button for each Model with "+" (`hbModels`), on the right the Props / Layer panel. The buttons of tools this port
//! doesn't have yet are shown greyed, with their tip, so the window is the Gambas one.

use sumi_geom::meshbool::Op;
use sumi_render::render::Mode;

use super::gui::{self, Tabs};
use super::*;

/// What a window asks the user to name: a Model or a Scene being renamed.
#[derive(Debug, Clone)]
pub struct Rename {
    pub scene: bool,
    pub index: usize,
    pub text: String,
}

impl App {
    /// Left: the frames of toolbuttons (`pnlToolbarLeft`).
    pub(super) fn models_left(&mut self, ui: &mut egui::Ui) {
        sumi_ui::icons::set_dark(ui.visuals().dark_mode);
        let have = self.design.is_some();
        let selected = self.editor.selection.len();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            let mut todo: Option<Todo> = None;
            // the selection tools at the top
            gui::frame(ui, "", 4, |b| {
                if b.add("cad/select.svg", "New selection", self.editor.tool.is_none() && self.editor.drawing.is_none(), have) {
                    todo = Some(Todo::SelectNew);
                }
                b.add("cad/select-polyline.svg", "Select with polyline (not ported yet)", false, false);
                b.add("cad/locks-grid.svg", "Toggle grid (not ported yet)", false, false);
            });
            gui::frame(ui, "3D", 4, |b| {
                for (icon, tip, mode) in [
                    ("cad/view-wireframe.svg", "Show wireframe", Mode::Wireframe),
                    ("cad/set-colors.svg", "Show color", Mode::Hidden),
                    ("cad/set-styles.svg", "Show material", Mode::Textured),
                    ("cad/draw-pattern.svg", "Show texture", Mode::Shadows),
                ] {
                    if b.add(icon, tip, self.mode == mode, have) {
                        todo = Some(Todo::Mode(mode));
                    }
                }
                for (icon, tip, shape) in [
                    ("solid.svg", "Parallelepiped", Some(Shape::Parallelepiped)),
                    ("cad/draw-solid.svg", "3D face (not ported yet)", None),
                    ("drawing.svg", "NURBS surface (not ported yet)", None),
                    ("cad/draw-circle.svg", "Sphere", Some(Shape::Sphere)),
                    ("cad/draw-ellipse.svg", "Torus", Some(Shape::Torus)),
                    ("cad/solid-capsule.svg", "Capsule: a cylinder with round ends", Some(Shape::Capsule)),
                    ("cad/solid-tube.svg", "Tube: a hollow cylinder", Some(Shape::Tube)),
                    ("cad/draw-solid.svg", "Mesh (not ported yet)", None),
                    ("cad/alter-rotate.svg", "Revolve (not ported yet)", None),
                    ("cad/draw-spline.svg", "Sweep (not ported yet)", None),
                    ("block.svg", "Push/pull (not ported yet)", None),
                    ("cad/solid-shell.svg", "Shell (not ported yet)", None),
                ] {
                    let on = shape.is_some_and(|s| self.editor.drawing.as_ref().is_some_and(|d| d.shape == s));
                    if b.add(icon, tip, on, have && shape.is_some()) {
                        todo = shape.map(Todo::Draw);
                    }
                }
                for (icon, tip, op) in [
                    ("cad/solid-union.svg", "Union: the selected solids become one", Op::Union),
                    ("cad/solid-subtract.svg", "Subtract: the first selected loses the volume of the others", Op::Subtract),
                    ("cad/solid-intersect.svg", "Intersect: what the selected solids share", Op::Intersect),
                ] {
                    if b.add(icon, tip, false, have && selected >= 2) {
                        todo = Some(Todo::Boolean(op));
                    }
                }
                if b.add("cad/mesh-loopcut.svg", "Loop cut: select a mesh, point at an edge and press L", false, false) {}
                if b.add("cad/mesh-weld.svg", "Weld: the selected meshes become one, their near vertices are merged", false, have && selected > 0) {
                    todo = Some(Todo::Weld);
                }
                if b.add("cad/mesh-subdivide.svg", "Subdivide: rounds the selected meshes (Catmull-Clark)", false, have && selected > 0) {
                    todo = Some(Todo::Subdivide);
                }
                b.add("cad/alter-complex.svg", "NURBS from faces (not ported yet)", false, false);
            });
            gui::frame(ui, "Entities", 4, |b| {
                for (icon, tip, shape) in [
                    ("cad/draw-line.svg", "Line", Some(Shape::Line)),
                    ("cad/draw-ray.svg", "Ray (not ported yet)", None),
                    ("cad/draw-circle.svg", "Circle", Some(Shape::Circle)),
                    ("cad/draw-arc.svg", "Arc (3 points)", Some(Shape::Arc)),
                    ("cad/draw-polyline.svg", "Polyline", Some(Shape::Polyline)),
                    ("cad/draw-ellipse.svg", "Ellipse (not ported yet)", None),
                    ("cad/draw-text.svg", "3D text (not ported yet)", None),
                    ("cad/draw-spline.svg", "Spline (not ported yet)", None),
                    ("cad/draw-rectangle.svg", "Rectangle", Some(Shape::Rectangle)),
                    ("cad/draw-polygon.svg", "Polygon (not ported yet)", None),
                    ("cad/draw-point.svg", "Point (not ported yet)", None),
                ] {
                    let on = shape.is_some_and(|s| self.editor.drawing.as_ref().is_some_and(|d| d.shape == s));
                    if b.add(icon, tip, on, have && shape.is_some()) {
                        todo = shape.map(Todo::Draw);
                    }
                }
            });
            gui::frame(ui, "Dimensions", 4, |b| {
                for (icon, tip) in [
                    ("cad/dim-linear.svg", "Linear dimension"),
                    ("cad/dim-aligned.svg", "Aligned dimension"),
                    ("cad/dim-ang3pt.svg", "Angle dimension"),
                    ("cad/dim-diameter.svg", "Diameter dimension"),
                    ("cad/dim-radius.svg", "Radius dimension"),
                    ("cad/dim-ordinate.svg", "Ordinate dimension"),
                    ("cad/dim-arc.svg", "Arc dimension"),
                    ("cad/dim-linear_h.svg", "Horizontal dimension"),
                    ("cad/dim-linear_v.svg", "Vertical dimension"),
                    ("cad/dim-baseline.svg", "Baseline dimension"),
                    ("cad/dim-continue.svg", "Continue dimension"),
                ] {
                    b.add(icon, &format!("{tip} (not ported yet)"), false, false);
                }
            });
            gui::frame(ui, "Asset", 4, |b| {
                if b.add("cad/alter-complex.svg", "Assets", false, true) {
                    todo = Some(Todo::Assets);
                }
                if b.add("cad/set-sheet-add.svg", "New Model", false, have) {
                    todo = Some(Todo::NewModel);
                }
            });
            gui::frame(ui, "Tools", 4, |b| {
                for (icon, tip, kind) in [
                    ("cad/alter-copy.svg", "Copy", Some(Kind::Copy)),
                    ("cad/alter-move.svg", "Move", Some(Kind::Move)),
                    ("cad/alter-delete.svg", "Delete", Some(Kind::Erase)),
                    ("cad/alter-rotate.svg", "Rotate", Some(Kind::Rotate)),
                    ("cad/alter-stretch.svg", "Stretch (not ported yet)", None),
                    ("cad/alter-scale.svg", "Scale", Some(Kind::Scale)),
                    ("cad/alter-fillet.svg", "Fillet (not ported yet)", None),
                    ("cad/alter-chamfer.svg", "Chamfer (not ported yet)", None),
                    ("cad/alter-explode.svg", "Explode (not ported yet)", None),
                    ("cad/alter-trim.svg", "Trim (not ported yet)", None),
                    ("cad/alter-array.svg", "Array (not ported yet)", None),
                    ("cad/alter-break.svg", "Break (not ported yet)", None),
                    ("cad/alter-divide.svg", "Divide (not ported yet)", None),
                    ("cad/alter-mirror.svg", "Mirror", Some(Kind::Mirror)),
                    ("cad/alter-offset.svg", "Offset (not ported yet)", None),
                    ("cad/finish-paint.svg", "Paint (in the Materials tab)", None),
                ] {
                    let on = kind.is_some_and(|k| self.editor.tool.as_ref().is_some_and(|t| t.kind == k));
                    if b.add(icon, tip, on, have && kind.is_some()) {
                        todo = kind.map(Todo::Tool);
                    }
                }
            });
            gui::frame(ui, "Measure and view", 4, |b| {
                b.add("cad/measure-ruler.svg", "Distance measure (not ported yet)", false, false);
                b.add("cad/measure-protractor.svg", "Angle measure (not ported yet)", false, false);
                b.add("cad/measure-area.svg", "Area measure (not ported yet)", false, false);
                b.add("cad/select-box.svg", "Select by volume (not ported yet)", false, false);
                if b.add("cad/isolate.svg", "Isolate: edit the selection alone, in its own tab", self.isolation.is_some(), have && (selected > 0 || self.isolation.is_some())) {
                    todo = Some(Todo::Isolate);
                }
                b.add("cad/alter-properties.svg", "Alter properties (not ported yet)", false, false);
            });
            // what the asset commands (OWN) do, until they have their buttons
            ui.collapsing("Asset axes", |ui| {
                ui.label("Placed assets, on their own axes");
                let sel = selected > 0 && have;
                let mut own = None;
                ui.horizontal(|ui| {
                    for (i, a) in ["x", "y", "z"].iter().enumerate() {
                        if ui.add_enabled(sel, egui::Button::new(format!("Turn {a}"))).on_hover_text(format!("Turn 90° about its {a}")).clicked() {
                            own = Some(se_core::own::Own::Rotate(i, 90.0));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    for (i, a) in ["x", "y", "z"].iter().enumerate() {
                        if ui.add_enabled(sel, egui::Button::new(format!("Mirror {a}"))).on_hover_text(format!("Mirror across its {a}")).clicked() {
                            own = Some(se_core::own::Own::Mirror(i));
                        }
                    }
                });
                if let Some(what) = own {
                    todo = Some(Todo::Own(what));
                }
            });
            ui.checkbox(&mut self.editor.auto_divide, "Divide faces").on_hover_text(
                "A curve drawn closed inside a face of a mesh, or across it from edge to edge, divides the face and is used up",
            );
            if let Some(t) = todo {
                self.do_todo(t);
            }
        });
    }

    fn do_todo(&mut self, t: Todo) {
        match t {
            Todo::SelectNew => {
                self.editor.cancel();
                self.marks_dirty = true;
            }
            Todo::Mode(m) => self.mode = m,
            Todo::Draw(s) => {
                if let Some(d) = self.design.as_ref() {
                    self.editor.start_draw(s, d);
                    self.marks_dirty = true;
                }
            }
            Todo::Tool(k) => {
                if let Some(d) = self.design.as_mut() {
                    self.editor.start(k, d);
                    self.marks_dirty = true;
                }
            }
            Todo::Boolean(op) => self.boolean(op),
            Todo::Weld => {
                let which = self.editor.selection.clone();
                if let Some(d) = self.design.as_mut() {
                    self.editor.message = match d.weld(&mut self.editor.history, &which, 0.001, true) {
                        Ok(w) => {
                            self.editor.selection = w.modified.clone();
                            format!("{} vertices welded, {} faces removed", w.welded, w.dropped)
                        }
                        Err(e) => e,
                    };
                }
            }
            Todo::Subdivide => {
                let which = self.editor.selection.clone();
                if let Some(d) = self.design.as_mut() {
                    self.editor.message = match d.subdivide(&mut self.editor.history, &which, 1) {
                        Ok(m) => format!("{} meshes subdivided", m.len()),
                        Err(e) => e,
                    };
                }
            }
            Todo::Own(what) => {
                let which = self.editor.selection.clone();
                if let Some(d) = self.design.as_mut() {
                    self.editor.message = match d.own(&mut self.editor.history, &which, what, false) {
                        Ok(o) => format!("{} assets changed", o.modified.len() + o.created.len()),
                        Err(e) => e,
                    };
                }
            }
            Todo::Isolate => {
                if self.isolation.is_some() {
                    self.close_iso = true;
                } else if let Some(d) = &self.design {
                    match se_core::isolation::Isolation::open(d, &self.editor.selection, &self.editor.history) {
                        Ok(iso) => {
                            self.editor.floor = iso.mark;
                            self.isolation = Some(iso);
                            self.build();
                            self.needs_fit = true;
                        }
                        Err(e) => self.editor.message = e,
                    }
                }
            }
            Todo::Assets => self.tab_named("Assets"),
            Todo::NewModel => {
                if let Some(d) = self.design.as_mut() {
                    let i = d.add_model();
                    self.show_model(i);
                }
            }
        }
    }

    /// Above the view (`pnlViews`): the standard views, wireframe and the snaps.
    pub(super) fn views_row(&mut self, ui: &mut egui::Ui) {
        sumi_ui::icons::set_dark(ui.visuals().dark_mode);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
            gui::tool_button(ui, "cad/set-view-orthographic.svg", "Toggle orthogonal / perspective (not ported yet)", false, false);
            for (icon, tip, which) in [
                ("cad/view-top.svg", "Top view", "top"),
                ("cad/view-bottom.svg", "Bottom view", "bottom"),
                ("cad/view-left.svg", "Left view", "left"),
                ("cad/view-right.svg", "Right view", "right"),
                ("cad/view-front.svg", "Front view", "front"),
                ("cad/view-back.svg", "Back view", "back"),
            ] {
                if gui::tool_button(ui, icon, tip, false, self.design.is_some()).clicked() {
                    self.orbit.standard(which);
                    self.vp = self.view_proj();
                }
            }
            if gui::tool_button(ui, "cad/view-wireframe.svg", "Toggle wireframe", self.mode == Mode::Wireframe, self.design.is_some()).clicked() {
                self.mode = if self.mode == Mode::Wireframe { Mode::Textured } else { Mode::Wireframe };
            }
            ui.separator();
            for (bit, icon, tip) in [
                (snaps::END, "cad/snap-end_point.svg", "Snap end point"),
                (snaps::MID, "cad/snap-mid_point.svg", "Snap mid point"),
                (snaps::CENTER, "cad/snap-center_point.svg", "Snap center"),
                (snaps::NEAREST, "cad/snap-nearest.svg", "Snap nearest"),
            ] {
                if gui::tool_button(ui, icon, tip, self.snaps & bit != 0, true).clicked() {
                    self.snaps ^= bit;
                }
            }
            for (icon, tip) in [
                ("cad/snap-intersection.svg", "Snap intersection"),
                ("cad/snap-perpendicular.svg", "Snap perpendicular"),
                ("cad/snap-quadrant.svg", "Snap quadrant"),
                ("cad/snap-tangent.svg", "Snap tangent"),
                ("cad/snap-node.svg", "Snap node"),
            ] {
                gui::tool_button(ui, icon, &format!("{tip} (not ported yet)"), false, false);
            }
        });
    }

    /// Under the view (`hbModels`): a button for each Model, "+", and the isolated one.
    pub(super) fn models_row(&mut self, ui: &mut egui::Ui) {
        let Some(d) = self.design.as_ref() else { return };
        let tabs = d.model_tabs();
        let names: Vec<String> = tabs.iter().map(|&i| d.project.models[i].name.clone()).collect();
        let cur = d.model_index().and_then(|m| tabs.iter().position(|&t| t == m)).unwrap_or(0);
        let on_view = self.isolation.is_none();
        let mut act = Tabs::Nothing;
        ui.horizontal(|ui| {
            act = gui::tab_row(ui, &names, if on_view { cur } else { usize::MAX }, "Add a Model");
            if let Some(iso) = &self.isolation {
                let n = iso.changes(&self.editor.history);
                ui.add(egui::Button::selectable(true, format!("Isolated: {} ({n})", iso.title)))
                    .on_hover_text("Only this, from the Model. It is the real thing, not a copy.");
                if ui.button("×").on_hover_text("Close: save or discard what was done").clicked() {
                    self.close_iso = true;
                }
            }
        });
        match act {
            Tabs::Nothing => {}
            Tabs::Select(i) => {
                if self.isolation.is_some() {
                    self.close_iso = true;
                } else {
                    self.show_model(tabs[i]);
                }
            }
            Tabs::Add => {
                if let Some(d) = self.design.as_mut() {
                    let i = d.add_model();
                    self.show_model(i);
                }
            }
            Tabs::Rename(i) => self.rename = Some(Rename { scene: false, index: tabs[i], text: names[i].clone() }),
            Tabs::Delete(i) => {
                let m = tabs[i];
                if let Some(d) = self.design.as_mut() {
                    match d.delete_model(m) {
                        Ok(()) => {
                            let now = d.model_index().unwrap_or(0);
                            self.show_model(now);
                        }
                        Err(e) => self.editor.message = e,
                    }
                }
            }
        }
    }

    /// The Model `i` is the one on view: its own Undo, nothing selected, all of it in view the first time.
    pub(super) fn show_model(&mut self, i: usize) {
        let Some(d) = self.design.as_mut() else { return };
        let before = d.model_index().and_then(|m| d.project.models.get(m)).map(|m| m.id.clone());
        if let Some(b) = before {
            let h = std::mem::take(&mut self.editor.history);
            self.model_history.insert(b, h);
        }
        if !d.select_model(i) {
            return;
        }
        let id = d.project.models[i].id.clone();
        self.editor.history = self.model_history.remove(&id).unwrap_or_default();
        self.editor.floor = 0;
        self.editor.reset();
        self.hover = None;
        self.marks_dirty = true;
        self.build();
        self.needs_fit = true;
    }

    /// The window that renames a Model or a Scene.
    pub(super) fn rename_window(&mut self, ctx: &egui::Context) {
        let Some(r) = self.rename.as_mut() else { return };
        let mut done = None;
        egui::Window::new(if r.scene { "Rename the scene" } else { "Rename the Model" }).collapsible(false).resizable(false).show(ctx, |ui| {
            let e = ui.text_edit_singleline(&mut r.text);
            e.request_focus();
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() || (e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
        });
        if let Some(ok) = done {
            let r = self.rename.take().expect("renaming");
            if ok {
                if let Some(d) = self.design.as_mut() {
                    if r.scene {
                        if let Some(s) = d.scenes.scenes.get_mut(r.index) {
                            if !r.text.trim().is_empty() {
                                s.name = r.text.trim().to_string();
                                d.dirty = true;
                            }
                        }
                    } else {
                        d.rename_model(r.index, &r.text);
                    }
                }
            }
        }
    }

    /// The window of the isolated tab's ×: keep what was done, discard it, or go on.
    pub(super) fn close_iso_window(&mut self, ctx: &egui::Context) {
        if !self.close_iso {
            return;
        }
        let Some(iso) = &self.isolation else {
            self.close_iso = false;
            return;
        };
        let n = iso.changes(&self.editor.history);
        let mut choice = None;
        egui::Window::new("Close the isolated tab").collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label(format!("{n} changes were made in it."));
            ui.horizontal(|ui| {
                if ui.button("Keep the changes").clicked() {
                    choice = Some(Some(true));
                }
                if ui.button("Discard them").clicked() {
                    choice = Some(Some(false));
                }
                if ui.button("Go on").clicked() {
                    choice = Some(None);
                }
            });
        });
        match choice {
            Some(Some(keep)) => {
                self.close_iso = false;
                self.close_isolation(keep);
            }
            Some(None) => self.close_iso = false,
            None => {}
        }
    }

    /// Right (`TabPanel1`): Props, of what is selected, and Layer, the table of layers.
    pub(super) fn models_right(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.props_tab, 0, "Props");
            ui.selectable_value(&mut self.props_tab, 1, "Layer");
        });
        ui.separator();
        let Some(d) = self.design.as_ref() else { return };
        if self.props_tab == 1 {
            egui::Grid::new("layers").num_columns(4).striped(true).show(ui, |ui| {
                ui.label("");
                ui.label(egui::RichText::new("Visible").small());
                ui.label(egui::RichText::new("Frozen").small());
                ui.label(egui::RichText::new("Locked").small());
                ui.end_row();
                for l in &d.project.layers {
                    ui.label(&l.name);
                    ui.label(if l.visible { "●" } else { "○" });
                    ui.label(if l.frozen { "●" } else { "○" });
                    ui.label(if l.locked { "●" } else { "○" });
                    ui.end_row();
                }
            });
            return;
        }
        let ents = d.entities();
        let sel: Vec<&sumi_file::Entity> = self.editor.selection.iter().filter_map(|&i| ents.get(i)).collect();
        egui::ScrollArea::vertical().max_height((ui.available_height() - 110.0).max(60.0)).show(ui, |ui| match sel.as_slice() {
            [] => {
                ui.weak("Nothing selected");
            }
            [e] => {
                egui::Grid::new("props").num_columns(2).striped(true).show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, k: &str, v: String| {
                        ui.label(k);
                        ui.label(v);
                        ui.end_row();
                    };
                    row(ui, "Type", e.entity.clone());
                    row(ui, "Handle", e.id.clone());
                    row(ui, "Layer", e.layer.clone());
                    row(ui, "Linetype", e.linetype.clone());
                    row(ui, "Color", e.color.to_string());
                    row(ui, "Visible", e.visible.to_string());
                    for (n, p) in e.pts.chunks_exact(3).take(6).enumerate() {
                        row(ui, &format!("Point {}", n + 1), format!("{:.3} ; {:.3} ; {:.3}", p[0], p[1], p[2]));
                    }
                    if e.pts.len() > 18 {
                        row(ui, "Points", format!("{}", e.pts.len() / 3));
                    }
                });
            }
            many => {
                ui.label(format!("{} entities", many.len()));
                let mut kinds: Vec<(String, usize)> = Vec::new();
                for e in many {
                    match kinds.iter_mut().find(|k| k.0 == e.entity) {
                        Some(k) => k.1 += 1,
                        None => kinds.push((e.entity.clone(), 1)),
                    }
                }
                for (k, n) in kinds {
                    ui.label(format!("{n} × {k}"));
                }
            }
        });
        ui.separator();
        // the help (`txtHelp`): what the tool asks now
        let help = if !self.editor.prompt.is_empty() {
            self.editor.prompt.clone()
        } else {
            "Click an entity to select it; drag left to right to take what is inside a window, right to left for what it touches. Pick a tool on the left to start it.".to_string()
        };
        ui.add(egui::Label::new(egui::RichText::new(help).weak()).wrap());
    }
}

enum Todo {
    SelectNew,
    Mode(Mode),
    Draw(Shape),
    Tool(Kind),
    Boolean(Op),
    Weld,
    Subdivide,
    Own(se_core::own::Own),
    Isolate,
    Assets,
    NewModel,
}
