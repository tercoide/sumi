//! The window as Gambas lays it out (`fMain`, `fModels`): the icon toolbar on top, the main tabs (Models,
//! Building...), and in Models the tool groups on the left, the view with its bar of views, snaps and coordinates
//! above and the Model and plan buttons below, and on the right the Props / Layer / Parts tabs over the help text.

use egui::{Color32, RichText, Vec2};
use sumi_i18n::{t, tf};

use super::{example_project, save_dialog, App, Discipline, Pending, View};
use sumi_ui::icons::icon;
use crate::render::Mode;
use crate::tools::Tool;

/// The selected tab's orange (Gambas' TabPanel in the user's theme)
pub const ORANGE: Color32 = Color32::from_rgb(232, 84, 34);
const ICON: f32 = 26.0;
const TOOL_ICON: f32 = 22.0;

/// `fMain.tabMain`'s pages
pub const MAIN_TABS: [&str; 16] = [
    "Models",
    "Building",
    "Terrain",
    "Materials",
    "Sections",
    "Iron profiles",
    "Walls",
    "Slabs",
    "Rooms",
    "Electrical",
    "Low currents",
    "Plumbing",
    "HVAC",
    "Wiring",
    "Quantities",
    "Issues",
];

/// What a tool button does here (the rest are Gambas tools not ported yet: shown greyed, as Gambas greys what
/// can't be used).
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Tool(Tool),
    Delete,
    Mode(Mode),
    /// Isolate the selection in its own view
    Isolate,
    /// Snap to the grid or not
    Grid,
    /// The Props tab
    Props,
    /// A command to complete in the command line
    Prefill(&'static str),
    /// A placing tool with what it places set for a discipline (as the discipline's tab does)
    Place(Tool, Discipline),
    /// Another main tab
    Tab(&'static str),
    /// The wall editor of the one selected wall (its openings)
    EditWall,
    /// The Assets window
    Assets,
    None,
}

/// `fModels`' groups: (title, [(icon, tooltip, what it does)])
fn groups() -> Vec<(&'static str, Vec<(&'static str, &'static str, Act)>)> {
    use Act::*;
    vec![
        (
            "",
            vec![
                ("cad/select.svg", "New Selection", Tool(crate::tools::Tool::Select)),
                ("cad/select-polyline.svg", "Select with polyline", Tool(crate::tools::Tool::Do(crate::tools::Kind::SelectPolygon))),
                ("cad/locks-grid.svg", "Toggle Grid", Grid),
            ],
        ),
        (
            "Structure",
            vec![
                ("cad/draw-point.svg", "Structural node", Tool(crate::tools::Tool::Do(crate::tools::Kind::Node))),
                ("cad/bim-column.svg", "Column: on the current level, with the current section", Tool(crate::tools::Tool::Column)),
                ("cad/bim-beam.svg", "Beams: from node to node, or on the current level, one after another", Tool(crate::tools::Tool::Beam)),
                ("cad/bim-slab4p.svg", "Slab: four corners, on nodes or on the current level (Enter after two: a rectangle)", Tool(crate::tools::Tool::Slab)),
                ("cad/bim-shearwall.svg", "Shear wall: a concrete wall of the structure, its start and end in a plan; it goes down to where its storey starts", Tool(crate::tools::Tool::Do(crate::tools::Kind::ShearWall))),
                ("cad/bim-footing.svg", "Footing: under a node, usually a column's base", Tool(crate::tools::Tool::Do(crate::tools::Kind::Footing))),
                ("cad/bim-stripfooting.svg", "Strip footing: click a shear wall and it goes under its base", Tool(crate::tools::Tool::Do(crate::tools::Kind::StripFooting))),
                ("cad/bim-stair.svg", "Stair: the foot of its first riser in a plan, then where it climbs to. It goes up to the next level; shape and width from the Building tab", Tool(crate::tools::Tool::Do(crate::tools::Kind::Stair))),
                ("cad/bim-lift.svg", "Lift: the center of its shaft in the plan of its lowest stop, then where its door faces. It builds its concrete core up to the highest level", Tool(crate::tools::Tool::Do(crate::tools::Kind::Lift))),
            ],
        ),
        (
            "Walls and openings",
            vec![
                ("cad/bim-wallcolumn.svg", "Wall: on beams or slabs. Thickness and layers come from the current type, in the Walls tab", Tool(crate::tools::Tool::Wall)),
                ("cad/set-layers.svg", "Openings: select one wall and edit its doors and windows in the wall editor", EditWall),
                ("cad/set-styles.svg", "Wall and opening types: the Walls tab", Tab("Walls")),
            ],
        ),
        (
            "Floors and roofs",
            vec![
                ("cad/draw-pattern.svg", "Floor types and their finishes, top and bottom: the Slabs tab", Tab("Slabs")),
                ("cad/finish-paint.svg", "Paint: give the selected meshes' faces a finish (completes PAINT in the command line; at = the face nearest a point)", Prefill("PAINT finish=Painted")),
            ],
        ),
        (
            "Plumbing",
            vec![
                ("cad/plumb-fixture.svg", "Fixture: click by a wall and it goes against it (equipment also away from walls). Its kind, or a whole bathroom, is chosen in the Plumbing tab", Place(crate::tools::Tool::Fixture, Discipline::Plumbing)),
                ("cad/plumb-pipe.svg", "Pipe: the fixture or duct where it starts, then where it ends. What it carries is chosen in the Plumbing tab", Tool(crate::tools::Tool::Pipe)),
                ("cad/plumb-duct.svg", "Duct: the vertical shaft for the pipes of every storey; it cuts the slabs it crosses", Tool(crate::tools::Tool::Do(crate::tools::Kind::Duct))),
            ],
        ),
        (
            "Electrical",
            vec![
                ("cad/elec-outlet.svg", "Electrical box: click on a wall (a light outlet also under a slab). Its kind, apartment and height come from the Electrical tab", Place(crate::tools::Tool::Box, Discipline::Power)),
                ("cad/elec-conduit.svg", "Conduit: the box where it starts, then the box where it ends; points in between fix its path", Place(crate::tools::Tool::Conduit, Discipline::Power)),
            ],
        ),
        (
            "Low currents",
            vec![
                ("cad/low-box.svg", "Low-current device: click on a wall. Its system and kind come from the Low currents tab", Place(crate::tools::Tool::Box, Discipline::Low)),
                ("cad/low-conduit.svg", "Low-current conduit: the device where it starts, then where it ends; points in between fix its path", Place(crate::tools::Tool::Conduit, Discipline::Low)),
            ],
        ),
        (
            "HVAC",
            vec![
                ("cad/hvac-indoor.svg", "HVAC unit: click by a wall (condensers also away from walls). Its kind is chosen in the HVAC tab", Place(crate::tools::Tool::Fixture, Discipline::Hvac)),
                ("cad/hvac-line.svg", "HVAC line: the unit where it starts, then where it ends. What it carries, its tube and size are chosen in the HVAC tab", Place(crate::tools::Tool::Conduit, Discipline::Hvac)),
                ("cad/hvac-airduct.svg", "Air duct: the points of its axis in a plan, Enter to end. It hangs under the slab and cuts the walls and slabs it crosses; what it carries and its size are chosen in the HVAC tab", Tool(crate::tools::Tool::Do(crate::tools::Kind::AirDuct))),
            ],
        ),
        (
            "Entities",
            vec![
                ("cad/draw-line.svg", "Line", Tool(crate::tools::Tool::Do(crate::tools::Kind::Line))),
                ("cad/draw-ray.svg", "Ray", None),
                ("cad/draw-circle.svg", "Circle", Tool(crate::tools::Tool::Do(crate::tools::Kind::Circle))),
                ("cad/draw-arc.svg", "Arc", None),
                ("cad/draw-arc.svg", "Arc 3 point", Tool(crate::tools::Tool::Do(crate::tools::Kind::Arc))),
                ("cad/draw-polyline.svg", "Polyline", Tool(crate::tools::Tool::Do(crate::tools::Kind::Polyline))),
                ("cad/draw-ellipse.svg", "Ellipse", None),
                ("cad/draw-text.svg", "3D text", Tool(crate::tools::Tool::Do(crate::tools::Kind::Text))),
                ("cad/draw-spline.svg", "Spline", Tool(crate::tools::Tool::Do(crate::tools::Kind::Spline))),
                ("cad/draw-rectangle.svg", "Rectangle", Tool(crate::tools::Tool::Do(crate::tools::Kind::Rectangle))),
                ("cad/draw-polygon.svg", "Polygon", Tool(crate::tools::Tool::Do(crate::tools::Kind::Polygon))),
                ("cad/draw-point.svg", "Point", Tool(crate::tools::Tool::Do(crate::tools::Kind::Point))),
            ],
        ),
        (
            "Dimensions",
            vec![
                ("cad/dim-linear.svg", "Linear dimension", Tool(crate::tools::Tool::Do(crate::tools::Kind::DimLinear))),
                ("cad/dim-aligned.svg", "Aligned dimension", Tool(crate::tools::Tool::Do(crate::tools::Kind::DimAligned))),
                ("cad/dim-ang3pt.svg", "Angle dimension", None),
                ("cad/dim-diameter.svg", "Diameter dimension", None),
                ("cad/dim-radius.svg", "Radius dimension", None),
                ("cad/dim-ordinate.svg", "Ordinate dimension", None),
                ("cad/dim-arc.svg", "Arc dimension", None),
                ("cad/dim-linear_h.svg", "Horizontal dimension", Tool(crate::tools::Tool::Do(crate::tools::Kind::DimHorizontal))),
                ("cad/dim-linear_v.svg", "Vertical dimension", Tool(crate::tools::Tool::Do(crate::tools::Kind::DimVertical))),
                ("cad/dim-baseline.svg", "Baseline dimension", None),
                ("cad/dim-continue.svg", "Continue dimension", None),
            ],
        ),
        ("Asset", vec![("cad/set-sheet-add.svg", "New Model", None)]),
        ("Assets", vec![("block.svg", "Place an Asset: by its anchor against the face under the mouse; it stays linked to what receives it", Assets)]),
        (
            "Tools",
            vec![
                ("cad/alter-copy.svg", "Copy", Tool(crate::tools::Tool::Do(crate::tools::Kind::Copy))),
                ("cad/alter-move.svg", "Move", Tool(crate::tools::Tool::Move)),
                ("cad/alter-delete.svg", "Delete", Delete),
                ("cad/alter-rotate.svg", "Rotate", Tool(crate::tools::Tool::Do(crate::tools::Kind::Rotate))),
                ("cad/alter-stretch.svg", "Stretch", Tool(crate::tools::Tool::Do(crate::tools::Kind::Stretch))),
                ("cad/alter-scale.svg", "Scale", Tool(crate::tools::Tool::Do(crate::tools::Kind::Scale))),
                ("cad/alter-array.svg", "Array: completes ARRAY in the command line (nx, ny, nz copies spaced dx, dy, dz; or ARRAYPOLAR n base)", Prefill("ARRAY nx=3 ny=1 nz=1 dx=1 dy=0 dz=0")),
                ("cad/alter-mirror.svg", "Mirror", Tool(crate::tools::Tool::Do(crate::tools::Kind::Mirror))),
                ("cad/alter-rotate.svg", "Revolve: turn the selected profiles around an axis (completes REVOLVE in the command line)", Prefill("REVOLVE base=0,0,0 angle=360")),
                ("cad/draw-spline.svg", "Sweep: move the selected profiles along a path (completes SWEEP in the command line: path = its id)", Prefill("SWEEP path=")),
                ("block.svg", "Push/pull: a face of the selected mesh (completes PUSHPULL in the command line: at = a point on the face, distance)", Prefill("PUSHPULL at=0,0,0 distance=0.5")),
            ],
        ),
        (
            "Measure and view",
            vec![
                ("cad/measure-ruler.svg", "Distance measure", Tool(crate::tools::Tool::Do(crate::tools::Kind::Ruler))),
                ("cad/measure-protractor.svg", "Angle measure", Tool(crate::tools::Tool::Do(crate::tools::Kind::Protractor))),
                ("cad/measure-area.svg", "Area measure", Tool(crate::tools::Tool::Do(crate::tools::Kind::Area))),
                ("cad/view-wireframe.svg", "Show wireframe", Mode(crate::render::Mode::Wireframe)),
                ("cad/view-colours.svg", "Show color", Mode(crate::render::Mode::Shaded)),
                ("cad/view-textures.svg", "Show texture", Mode(crate::render::Mode::Textured)),
                ("cad/view-rendered.svg", "Textures without edges: the surfaces alone, as a rendering", Mode(crate::render::Mode::Rendered)),
                ("cad/isolate.svg", "Isolate: edit the selection alone, in its own tab", Isolate),
                ("cad/alter-properties.svg", "Alter properties", Props),
            ],
        ),
    ]
}

/// An icon button: greyed when it can't be used, framed when it is on, and while hovered or pressed.
fn icon_button(ui: &mut egui::Ui, path: &str, size: f32, tip: &str, enabled: bool, on: bool) -> egui::Response {
    let img = egui::Image::new(icon(path)).fit_to_exact_size(Vec2::splat(size));
    let img = if enabled { img } else { img.tint(Color32::from_rgba_unmultiplied(170, 170, 170, 120)) };
    let b = if on {
        egui::Button::image(img)
            .fill(Color32::from_rgb(58, 70, 88))
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(90, 130, 190)))
    } else {
        egui::Button::image(img).frame(true).frame_when_inactive(false)
    };
    let r = ui.add_enabled(enabled, b);
    let tip = t(tip).to_string();
    if enabled {
        r.on_hover_text(tip)
    } else {
        r.on_disabled_hover_text(format!("{tip}\n({})", t("not in this version yet")))
    }
}

/// A framed group with its title in the frame's top line, as Gambas' Frame.
fn group(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    egui::Frame::new()
        .stroke(stroke)
        .inner_margin(egui::Margin::symmetric(4, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.vertical_centered(|ui| ui.label(t(title)));
            }
            add(ui);
        });
    ui.add_space(4.0);
}

impl App {
    /// The theme: Gambas' dark one, orange for what is chosen.
    pub(super) fn style(ctx: &egui::Context) {
        let mut v = egui::Visuals::dark();
        v.panel_fill = Color32::from_rgb(45, 45, 45);
        v.window_fill = Color32::from_rgb(45, 45, 45);
        v.extreme_bg_color = Color32::from_rgb(30, 30, 30);
        v.selection.bg_fill = ORANGE;
        v.selection.stroke = egui::Stroke::new(1.0, Color32::WHITE);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(70, 70, 70);
        // pressed: sunk and tinted, so a click shows while the button is held
        v.widgets.active.weak_bg_fill = Color32::from_rgb(38, 50, 68);
        v.widgets.active.bg_fill = Color32::from_rgb(38, 50, 68);
        v.widgets.active.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(90, 130, 190));
        v.widgets.active.expansion = 0.0;
        sumi_ui::icons::set_dark(v.dark_mode);
        ctx.set_visuals(v);
        egui_extras::install_image_loaders(ctx);
    }

    /// `fMain`'s toolbar.
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let has = self.doc.is_some();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_button(ui, "actions/document-new.svg", ICON, "New", true, false).clicked() {
                self.ask_or(Pending::New);
            }
            // Open, with the recent files and the example project in its menu (Gambas' MenuButton)
            let open = icon_button(ui, "actions/document-open.svg", ICON, "Open…", true, false);
            if open.clicked() {
                self.ask_or(Pending::Open(None));
            }
            // the arrow by Open (and a right click on Open): the files opened lately and the example project
            let (rect, arrow) = ui.allocate_exact_size(egui::vec2(12.0, ICON + 8.0), egui::Sense::click());
            let arrow = arrow.on_hover_text(t("Recent files"));
            let ink = if arrow.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
            let c = rect.center();
            ui.painter().add(egui::Shape::convex_polygon(vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 3.0)], ink, egui::Stroke::NONE));
            let mut chosen = None;
            let mut list = |ui: &mut egui::Ui| {
                let recent = self.settings.recent_list();
                if recent.is_empty() {
                    ui.label(t("No recent files"));
                }
                for r in recent {
                    let name = r.file_name().map_or_else(|| r.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
                    if ui.add_enabled(r.exists(), egui::Button::new(name)).on_hover_text(r.to_string_lossy()).on_disabled_hover_text(t("The file is no longer there")).clicked() {
                        chosen = Some(r);
                        ui.close();
                    }
                }
                if let Some(ex) = example_project() {
                    ui.separator();
                    if ui.button(t("Open example project")).clicked() {
                        chosen = Some(ex);
                        ui.close();
                    }
                }
            };
            egui::Popup::menu(&arrow).show(&mut list);
            open.context_menu(&mut list);
            if let Some(p) = chosen {
                self.ask_or(Pending::Open(Some(p)));
            }
            if icon_button(ui, "actions/document-save.svg", ICON, "Save", has, false).clicked() {
                self.save(None);
            }
            if icon_button(ui, "actions/document-save-as.svg", ICON, "Save as…", has, false).clicked() {
                if let Some(p) = save_dialog(self.doc.as_ref().and_then(|d| d.path.as_deref())) {
                    self.save(Some(p));
                }
            }
            let ex = icon_button(ui, "actions/document-export.svg", ICON, "Export", has, false);
            egui::Popup::menu(&ex).show(|ui| {
                if ui.button(t(".glb for sumi-e")).clicked() {
                    self.export_glb();
                }
                if ui.button(t("IFC4 (Revit, ArchiCAD, Allplan...)…")).clicked() {
                    self.export_ifc(sumi_ifc::export::Schema::Ifc4);
                }
                if ui.button(t("IFC4.3…")).clicked() {
                    self.export_ifc(sumi_ifc::export::Schema::Ifc4x3);
                }
                if ui.button(t("Issues as BCF…")).clicked() {
                    self.main_tab = MAIN_TABS.iter().position(|x| *x == "Issues").unwrap_or(0);
                }
                if ui.button(t("sumi-struct3d (.struc3d-proj)…")).clicked() {
                    self.export_struct3d();
                }
            });
            ui.separator();
            // Preferences: here the language and the hover inspector
            let cfg = icon_button(ui, "actions/configure.svg", ICON, "Preferences", true, false);
            egui::Popup::menu(&cfg).show(|ui| {
                ui.label(t("Language"));
                if ui.radio(sumi_i18n::get() == sumi_i18n::Lang::Es, "Español").clicked() {
                    sumi_i18n::set(sumi_i18n::Lang::Es);
                    self.settings.language = "es".into();
                    self.settings.save();
                }
                if ui.radio(sumi_i18n::get() == sumi_i18n::Lang::En, "English").clicked() {
                    sumi_i18n::set(sumi_i18n::Lang::En);
                    self.settings.language = "en".into();
                    self.settings.save();
                }
                ui.separator();
                if ui.button(t("Settings…")).clicked() {
                    self.settings_win.open = true;
                }
                ui.separator();
                if ui.checkbox(&mut self.inspector, t("Hover inspector")).changed() {
                    self.settings.inspector = Some(self.inspector);
                    self.settings.save();
                }
                if ui.checkbox(&mut self.settings.glb_on_save, t("Write the .glb for sumi-e with every Save")).changed() {
                    self.settings.save();
                }
            });
            ui.separator();
            if icon_button(ui, "actions/zoom-fit-drawing.svg", ICON, "Zoom to view all drawing", has, false).clicked() {
                self.fit();
            }
            ui.separator();
            if icon_button(ui, "actions/edit-undo.svg", ICON, "Undo", self.history.can_undo(), false).clicked() {
                self.undo(false);
            }
            if icon_button(ui, "actions/edit-redo.svg", ICON, "Redo", self.history.can_redo(), false).clicked() {
                self.undo(true);
            }
            ui.separator();
            icon_button(ui, "cad/set-levels.svg", ICON, "Layer table", false, false);
            // the current layer and the dimension style, as Gambas shows them
            let layer = self.doc.as_ref().map(|d| d.project.current.layer.clone()).unwrap_or_else(|| "0".into());
            let r = ui.add_enabled(false, egui::Button::new(format!("     {layer}")).min_size(Vec2::new(220.0, 0.0)));
            ui.painter().circle_filled(r.rect.left_center() + Vec2::new(12.0, 0.0), 5.0, Color32::WHITE);
            ui.add_enabled(false, egui::Button::new("standard").min_size(Vec2::new(110.0, 0.0)));
            icon_button(ui, "cad/set-dim.svg", ICON, "Dimension styles", false, false);
            ui.separator();
            // the AI companion (fMain.tbtAI): special views and points of view are asked to it
            let ai = egui::Button::new(RichText::new("AI").strong().color(if self.ai.open { Color32::WHITE } else { Color32::from_rgb(90, 150, 230) }))
                .selected(self.ai.open)
                .min_size(Vec2::new(ICON + 8.0, ICON + 4.0));
            if ui.add(ai).on_hover_text(t("AI assistant")).clicked() {
                self.ai.open = !self.ai.open;
            }
            icon_button(ui, "cad/bim-column.svg", ICON, "Sections", false, false);
            icon_button(ui, "actions/help-about.svg", ICON, "About this program", false, false);
            if icon_button(ui, "actions/bug-report.svg", ICON, "Report a problem", true, self.report_win.is_some()).clicked() {
                self.manual_report();
            }
        });
    }

    /// The main tabs' row.
    pub(super) fn main_tabs(&mut self, ui: &mut egui::Ui) {
        // wrapped: with a bigger text size they take a second row instead of running off the window
        ui.horizontal_wrapped(|ui| {
            for (k, name) in MAIN_TABS.iter().enumerate() {
                let on = self.main_tab == k;
                let text = RichText::new(t(name)).color(if on { Color32::WHITE } else { ui.visuals().text_color() });
                let b = egui::Button::new(text)
                    .fill(if on { ORANGE } else { Color32::TRANSPARENT })
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(0.0);
                if ui.add(b).clicked() {
                    self.main_tab = k;
                }
            }
        });
    }

    /// `fModels`' left side: the tool groups.
    pub(super) fn tool_groups(&mut self, ui: &mut egui::Ui) {
        let plan = matches!(self.view, View::Plan(_));
        let has = self.doc.is_some();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (title, buttons) in groups() {
                group(ui, title, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                        for (path, tip, act) in buttons {
                            let (enabled, on) = match act {
                                // drawing in the plans (PlanView.CanEdit); select and move anywhere
                                Act::Tool(tool) => (
                                    has && (plan || matches!(tool, Tool::Select | Tool::Move)),
                                    self.tool == tool,
                                ),
                                Act::Delete => (!self.selection.is_empty(), false),
                                Act::Mode(m) => (has, self.mode == m),
                                Act::Isolate => (!self.selection.is_empty(), false),
                                Act::Grid => (has, self.grid_snap),
                                Act::Props => (has, self.side_tab == 0),
                                Act::Prefill(_) => (!self.selection.is_empty(), false),
                                Act::Place(tool, disc) => (has && plan, self.tool == tool && self.place.is(disc, tool)),
                                Act::Tab(_) => (has, false),
                                Act::EditWall => (self.selected_wall().is_some(), false),
                                Act::Assets => (has, self.assets_win.open),
                                Act::None => (false, false),
                            };
                            if icon_button(ui, path, TOOL_ICON, tip, enabled, on).clicked() {
                                match act {
                                    Act::Tool(tool) => {
                                        self.tool = tool;
                                        self.tool_points.clear();
                                    }
                                    Act::Delete => self.delete_selection(),
                                    Act::Mode(m) => {
                                        self.mode = m;
                                        self.scene_dirty = true;
                                    }
                                    Act::Isolate => {
                                        if let Some(d) = &self.doc {
                                            let f = super::Focus::new(d, self.selection.iter().copied().collect(), false, t("Isolated").to_string());
                                            self.open_focus(f);
                                        }
                                    }
                                    Act::Grid => self.grid_snap = !self.grid_snap,
                                    Act::Props => self.side_tab = 0,
                                    Act::Prefill(text) => {
                                        self.command_line = text.to_string();
                                        self.status = t("Complete the command and press Enter").to_string();
                                    }
                                    Act::Place(tool, disc) => {
                                        self.place.ready(disc);
                                        self.place.from = None;
                                        self.tool = tool;
                                        self.tool_points.clear();
                                    }
                                    Act::Tab(name) => self.main_tab = MAIN_TABS.iter().position(|x| *x == name).unwrap_or(0),
                                    Act::EditWall => {
                                        if let Some(i) = self.selected_wall() {
                                            self.edit_wall(i);
                                        }
                                    }
                                    Act::Assets => self.assets_win.open = !self.assets_win.open,
                                    Act::None => {}
                                }
                            }
                        }
                    });
                });
            }
        });
    }

    /// The bar over the view (`fModels.hbTop`): views, the shading mode, snaps, DYN, DXY, ORTHO and the coordinates.
    pub(super) fn view_bar(&mut self, ui: &mut egui::Ui) {
        let model = self.view == View::Model && self.doc.is_some();
        // wrapped: on a narrow window the snaps, ORTHO and the rest go to a second row instead of out of sight
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            icon_button(ui, "cad/set-view-orthographic.svg", TOOL_ICON, "Toggle orthogonal / perspective", false, false);
            for (k, path, tip) in [
                ("top", "cad/view-top.svg", "Top view"),
                ("bottom", "cad/view-bottom.svg", "Bottom view"),
                ("left", "cad/view-left.svg", "Left view"),
                ("right", "cad/view-right.svg", "Right view"),
                ("front", "cad/view-front.svg", "Front view"),
                ("back", "cad/view-back.svg", "Back view"),
            ] {
                // in a plan the views are refused (Gambas: only wireframe)
                if icon_button(ui, path, TOOL_ICON, tip, model && k != "bottom", false).clicked() {
                    self.standard_view(k);
                }
            }
            // the shading mode, its menu as fModels.ShadingMenu
            let (path, _) = mode_icon(self.mode);
            let b = icon_button(ui, path, TOOL_ICON, "View mode", model, false);
            // a text menu, as fModels.ShadingMenu
            egui::Popup::menu(&b).show(|ui| {
                for m in [Some(Mode::Wireframe), Some(Mode::Hidden), Some(Mode::XRay), Some(Mode::Shaded), Some(Mode::Shadows), Some(Mode::Textured), Some(Mode::Rendered)] {
                    match m {
                        Some(m) => {
                            if ui.add(egui::Button::new(t(mode_icon(m).1)).selected(self.mode == m).frame(true).frame_when_inactive(self.mode == m)).clicked() {
                                self.mode = m;
                                self.scene_dirty = true;
                            }
                        }
                        // hidden lines and shadows: not in this version yet
                        None => {}
                    }
                }
            });
            ui.separator();
            // the object snaps, each on or off (remembered)
            let snaps = self.settings.snaps();
            for (bit, path, tip) in crate::snaps::BUTTONS {
                if icon_button(ui, path, TOOL_ICON, tip, true, snaps & bit != 0).clicked() {
                    self.settings.snaps = Some(snaps ^ bit);
                    self.settings.save();
                }
            }
            ui.separator();
            icon_button(ui, "actions/locks-dyn.svg", TOOL_ICON, "Dynamic input", false, false);
            icon_button(ui, "actions/locks-dxy.svg", TOOL_ICON, "Dynamic XY", false, false);
            if icon_button(ui, "cad/locks-ortho.svg", TOOL_ICON, "Ortho", true, self.ortho).clicked() {
                self.ortho = !self.ortho;
            }
            if icon_button(ui, "cad/locks-grid.svg", TOOL_ICON, "Grid snap", true, self.grid_snap).clicked() {
                self.grid_snap = !self.grid_snap;
            }
            // the hover inspector, on or off (remembered, as in Preferences)
            if icon_button(ui, "cad/inspector.svg", TOOL_ICON, "Hover inspector: what is under the cursor", true, self.inspector).clicked() {
                self.inspector = !self.inspector;
                self.settings.inspector = Some(self.inspector);
                self.settings.save();
            }
            ui.separator();
            ui.label(t("Coords:"));
            let c = self.cursor.unwrap_or_default();
            match &mut self.goto {
                // Go to: typed x, y, z; Enter stands there (a point of view), Esc leaves
                Some(g) => {
                    let mut enter = false;
                    for (k, s) in g.iter_mut().enumerate() {
                        if k > 0 {
                            ui.label(";");
                        }
                        let r = ui.add(egui::TextEdit::singleline(s).desired_width(56.0));
                        enter |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    }
                    let go = ui.button(t("Go")).clicked() || enter;
                    let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if go {
                        let v: Vec<f64> = g.iter().filter_map(|s| s.trim().replace(',', ".").parse().ok()).collect();
                        if v.len() == 3 {
                            let eye = glam::DVec3::new(v[0], v[1], v[2]);
                            let dir = self.walk.as_ref().map(|(w, _)| w.dir()).unwrap_or(glam::DVec3::NEG_Z);
                            let h = glam::DVec3::new(dir.x, 0.0, dir.z).normalize_or(glam::DVec3::NEG_Z);
                            self.goto = None;
                            self.look_from(eye, eye + h);
                        }
                    } else if cancel {
                        self.goto = None;
                    }
                }
                None => {
                    for (k, v) in [c.x, c.y, c.z].into_iter().enumerate() {
                        if k > 0 {
                            ui.label(";");
                        }
                        let mut s = format!("{v:.2}");
                        ui.add_enabled(false, egui::TextEdit::singleline(&mut s).desired_width(56.0));
                    }
                    if ui.button(t("Go to")).on_hover_text(t("Stand at a point: x; height; z, then Enter")).clicked() {
                        let e = self.walk.as_ref().map(|(w, _)| w.eye).unwrap_or(c);
                        self.goto = Some([format!("{:.2}", e.x), format!("{:.2}", e.y), format!("{:.2}", e.z)]);
                    }
                }
            }
        });
    }

    /// Under the view (`fModels.hbModels`): the Model's button (3D) and one per floor.
    pub(super) fn models_row(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.doc else { return };
        let model = d.project.models.get(d.model).map(|m| m.name.clone()).unwrap_or_else(|| "Model1".into());
        // the other Models, to switch to (one at a time is drawn and edited)
        let others: Vec<(usize, String)> = d.project.models.iter().enumerate().filter(|(k, m)| *k != d.model && !m.is_auxiliar).map(|(k, m)| (k, m.name.clone())).collect();
        let mut switch: Option<usize> = None;
        let mut add = false;
        let plans = d.plans.clone();
        // wrapped, not scrolled: with many storeys the tabs take another row (a scroll bar covered them)
        {
            ui.horizontal_wrapped(|ui| {
                let special = self.focus.as_ref().is_some_and(|f| f.active);
                if ui.selectable_label(self.view == View::Model && !special, model).clicked() {
                    self.set_view(View::Model);
                    if let Some(f) = &mut self.focus {
                        f.active = false;
                    }
                    self.scene_dirty = true;
                }
                if let Some(f) = &self.focus {
                    // the special view, as Gambas' extra tab: its name and its x
                    let ghost = f.ghost;
                    let title = format!("{}: {}", t("View"), f.title);
                    if ui.selectable_label(self.view == View::Model && f.active, title).clicked() {
                        self.set_view(View::Model);
                        if let Some(f) = &mut self.focus {
                            f.active = true;
                        }
                        self.scene_dirty = true;
                    }
                    if ui.small_button("x").on_hover_text(t("Close")).clicked() {
                        self.focus = None;
                        self.scene_dirty = true;
                    }
                    // how see-through the rest is, when it is shown (remembered)
                    if ghost && self.focus.is_some() {
                        let mut pct = self.settings.ghost_opacity() * 100.0;
                        let r = ui
                            .add(egui::Slider::new(&mut pct, crate::app::GHOST_RANGE.0 * 100.0..=crate::app::GHOST_RANGE.1 * 100.0).logarithmic(true).suffix(" %").max_decimals(1))
                            .on_hover_text(t("Opacity of the rest, drawn see-through"));
                        if r.changed() {
                            self.settings.ghost_opacity = Some(pct / 100.0);
                        }
                        if r.drag_stopped() || (r.changed() && !r.dragged()) {
                            self.settings.save();
                        }
                    }
                }
                for (k, name) in &others {
                    if ui.selectable_label(false, name).clicked() {
                        switch = Some(*k);
                    }
                }
                if ui.button("+").on_hover_text(t("New Model")).clicked() {
                    add = true;
                }
                ui.label(t("Plans:"));
                for (name, level) in plans {
                    if ui.selectable_label(self.view == View::Plan(level), name).clicked() {
                        self.set_view(View::Plan(level));
                    }
                }
            });
        }
        if add || switch.is_some() {
            self.change_model(add, switch);
        }
    }

    /// A new empty Model like the current one (`sumi.AddModel`), or another one to draw and edit
    pub(super) fn change_model(&mut self, add: bool, mut switch: Option<usize>) {
        let Some(d) = &mut self.doc else { return };
        if add {
            let n = d.project.models.len() + 1;
            let mut m = d.project.models[d.model].clone();
            m.entities.clear();
            m.name = format!("Model{n}");
            m.id = format!("{n}");
            m.is_auxiliar = false;
            d.project.models.push(m);
            switch = Some(d.project.models.len() - 1);
            d.dirty = true;
        }
        if let Some(k) = switch {
            // the Undo goes by place in a Model's list: it starts again in another one
            d.model = k;
            d.rebuild_all();
            self.history.clear();
            self.selection.clear();
            self.focus = None;
            self.set_view(View::Model);
            self.mark_all();
        }
    }

    /// The right side: Props, Layer and Parts, and the help text under them (`txtHelp`).
    pub(super) fn side(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (k, name) in ["Props", "Layer", "Parts"].iter().enumerate() {
                let on = self.side_tab == k;
                let b = egui::Button::new(RichText::new(t(name)).color(if on { Color32::WHITE } else { ui.visuals().text_color() }))
                    .fill(if on { ORANGE } else { Color32::TRANSPARENT })
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(0.0);
                if ui.add(b).clicked() {
                    self.side_tab = k;
                }
            }
        });
        let help_h = 230.0;
        let top_h = (ui.available_height() - help_h).max(120.0);
        ui.allocate_ui(Vec2::new(ui.available_width(), top_h), |ui| {
            ui.set_min_height(top_h);
            match self.side_tab {
                0 => {
                    egui::ScrollArea::vertical().id_salt("props").show(ui, |ui| {
                        self.tool_options(ui);
                        self.properties(ui);
                    });
                }
                1 => self.layers(ui),
                _ => {
                    if let Some(d) = &self.doc {
                        if crate::parts::panel(ui, d, &mut self.vis) {
                            self.scene_dirty = true;
                            // locking drops it from the selection (designer.ToggleLock)
                            self.drop_locked_selection();
                            if let Some(d) = &mut self.doc {
                                self.vis.store(d);
                            }
                        }
                    }
                }
            }
        });
        ui.separator();
        // the command line: a tool's name starts it, a command runs (Gambas' typed commands)
        let r = ui.add(egui::TextEdit::singleline(&mut self.command_line).hint_text(t("Command")).desired_width(ui.available_width()));
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let line = std::mem::take(&mut self.command_line);
            self.typed(&line);
            r.request_focus();
        }
        egui::ScrollArea::vertical().id_salt("help").show(ui, |ui| {
            ui.set_width(ui.available_width());
            for line in self.help_lines() {
                ui.label(line);
            }
        });
    }

    /// The layers (the Layer tab): the ordinary ones, with the parts kept in Parts.
    fn layers(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.doc else { return };
        egui::ScrollArea::vertical().id_salt("layers").show(ui, |ui| {
            egui::Grid::new("layers").striped(true).show(ui, |ui| {
                for l in &d.project.layers {
                    if l.name.contains('/') {
                        continue;
                    }
                    let c = sumi_geom::builder::rgb(l.colour);
                    let col = Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
                    ui.label(RichText::new("■").color(col));
                    ui.label(&l.name);
                    ui.label(if l.visible { t("Visible") } else { t("Hidden") });
                    ui.end_row();
                }
            });
        });
    }

    /// The help text (Gambas' `txtHelp`): where the view is, what is selected, what the tool asks.
    fn help_lines(&self) -> Vec<String> {
        let mut v = Vec::new();
        let Some(d) = &self.doc else {
            v.push(t("No project open").to_string());
            v.push(t("Open a project with File > Open, or the example project.").to_string());
            return v;
        };
        if let Some((_, room)) = &self.walk {
            v.push(tf("Room view: {0}. Drag to look around, the wheel or the arrows to walk (Shift faster), PageUp / PageDown a floor up or down, a double click stands there, Esc to leave", &[room]));
        }
        let where_ = match self.view {
            View::Model if self.walk.is_none() => format!(
                "{} {}",
                tf("3D view. {0} entities.", &[&d.entities().len()]),
                t("Arrows move forward, back and sideways, PageUp / PageDown up and down; W / S toward the cursor and back, A / D sideways (Shift faster); Ctrl + drag looks around from where it stands.")
            ),
            View::Model => tf("3D view. {0} entities.", &[&d.entities().len()]),
            View::Plan(l) => tf("Plan {0}. {1} entities shown.", &[&d.levels.get(l).map(|x| x.name.as_str()).unwrap_or(""), &self.shown_count]),
        };
        v.push(where_);
        v.push(match self.selection.len() {
            0 => t("Nothing selected.").to_string(),
            n => tf("{0} selected", &[&n]),
        });
        v.push(String::new());
        let prompt = self.tool.prompt(self.tool_points.len());
        if prompt.is_empty() {
            v.push(t("Ready.").to_string());
        } else {
            v.push(t(prompt).to_string());
        }
        if !self.status.is_empty() {
            v.push(self.status.clone());
        }
        v.push(String::new());
        v.push(t("Click a tool, or type its name and press Enter.").to_string());
        v.push(String::new());
        v.push(t("Left click on an entity: select it. Ctrl adds, Shift removes.").to_string());
        v.push(t("Click on nothing, then click again: a window. To the right it takes what is inside, to the left also what it crosses.").to_string());
        v.push(t(if matches!(self.view, View::Plan(_)) {
            "Drag: pan · wheel: zoom"
        } else {
            "Left drag: orbit · right or middle drag: pan · wheel: toward the cursor and back"
        })
        .to_string());
        v
    }

    /// The tabs not in this version yet, and the Building tab's table of floors (read only for now).
    pub(super) fn other_tab(&mut self, ui: &mut egui::Ui) {
        let name = MAIN_TABS[self.main_tab];
        if self.data_tab(ui, name) {
            return;
        }
        if name == "Building" && self.doc.is_some() {
            self.building_tab(ui);
            return;
        }
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(t(name)).heading());
            ui.label(t("This tab is not in the Rust version yet: use the Gambas program for it."));
        });
    }
}

fn mode_icon(m: Mode) -> (&'static str, &'static str) {
    match m {
        Mode::Wireframe => ("cad/view-wireframe.svg", "Wireframe: only the edges"),
        Mode::Hidden => ("cad/view-hidden.svg", "Hidden lines: the edges you see, the faces in the background colour"),
        Mode::XRay => ("cad/view-xray.svg", "X-ray: see-through faces, to see what is inside"),
        Mode::Shadows => ("cad/view-shadows.svg", "Shadows: colours and the sun's shadows"),
        Mode::Shaded => ("cad/view-colours.svg", "Colours: solid faces in their colours, lit by the sun"),
        Mode::Textured => ("cad/view-textures.svg", "Textures: the materials' textures"),
        Mode::Rendered => ("cad/view-rendered.svg", "Textures without edges: the surfaces alone, as a rendering"),
    }
}
