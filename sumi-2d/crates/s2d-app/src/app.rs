//! The window: menus, the layers on the left, the selected entity's properties on the right, the sheet tabs and
//! the status bar below, and the drawing in the middle.
//!
//! In the drawing (as GambasCAD): the wheel zooms at the cursor, the middle button pans, a double click of it shows
//! everything; a click selects (Shift adds), dragging the left button selects with a window (left to right: what
//! is inside; right to left: what it crosses); Esc clears the selection, Delete deletes it. Ctrl+Z / Ctrl+Y undo and
//! redo, Ctrl+S saves, Ctrl+O opens, Ctrl+N starts a drawing, Ctrl+A selects all.
//!
//! Typed letters go to the command line (as Gambas): a command's name starts its tool (L, PL, C, E, M, CO, RO, SC,
//! MI...), and while a tool works they are its input (points "x,y", "@dx,dy", "d<angle", numbers, letters).
//! Enter or the right click sends it; an empty Enter takes the default or ends, and with no tool repeats the last
//! command.

use std::path::Path;
use std::time::Instant;

use eframe::egui;
use glam::DVec2;
use s2d_core::geometry::{Fill, Shapes};
use s2d_core::grips;
use s2d_core::snap::{self, SnapKind};
use s2d_core::{Drawing, EntityKind};
use s2d_render::{DrawCall, Renderer, View};

use crate::doc::Doc;
use crate::pick;
use crate::tools::{self, Input, Job, Tool};

/// The Model's background (GambasCAD's default: black); paper sheets lie on a dark grey.
const MODEL_BACKGROUND: [u8; 3] = [0, 0, 0];
const PAPER_BACKGROUND: [u8; 3] = [60, 60, 60];
/// The selection is drawn again in this colour, on top.
const HIGHLIGHT: [u8; 3] = [255, 180, 0];
/// Picking reaches this many pixels around the cursor.
const PICK_PIXELS: f64 = 5.0;
/// A click this near a grip picks it up.
const GRIP_PIXELS: f64 = 6.0;
/// Grips are shown for this many selected entities at most.
const MAX_GRIP_ENTITIES: usize = 100;
/// Snaps reach this many pixels from the mouse (Gambas: 16).
const SNAP_PIXELS: f64 = 12.0;
/// At most this many points of the selection are drawn where a tool would put them.
const PREVIEW_SEGMENTS: usize = 200_000;
/// Line widths in the Model: pixels a mm (Gambas' default `LwDisplayScale`).
const MODEL_PX_PER_MM: f64 = 4.0;

/// Mesh slots of the renderer.
const MESH_MODEL: usize = 0;
const MESH_PAPER_SHEET: usize = 1;
const MESH_PAPER: usize = 2;
const MESH_HIGHLIGHT: usize = 3;
/// From here, one Model mesh for each set of layers frozen in viewports of the shown sheet.
const MESH_VIEWPORTS: usize = 4;

#[derive(Default)]
pub struct App {
    doc: Option<Doc>,
    renderer: Option<Renderer>,
    /// What the GPU has: the drawing's revision, its sheet and the selection it was given
    uploaded: Option<(u64, usize, Vec<s2d_core::Handle>)>,
    /// A box to show instead of the extents when the drawing first appears
    window: Option<(DVec2, DVec2)>,
    /// The last message for the status bar
    message: String,
    /// Where the cursor is, in drawing units
    cursor: String,
    /// The selection window being dragged: where it started, in pixels of the view
    drag_from: Option<egui::Pos2>,
    /// The grip being moved: its entity, which grip, where it was
    grip: Option<(s2d_core::Handle, usize, DVec2)>,
    /// The tool at work (Select when none)
    job: Job,
    /// The last tool started, for an empty Enter
    last_tool: Option<Tool>,
    /// What has been typed on the command line
    command: String,
    /// The mouse in drawing units (snapped) and the snap that caught it
    mouse: Option<(DVec2, Option<SnapKind>)>,
    /// The object snaps that are on (`SnapKind` bits)
    snap_modes: u32,
    /// The view's pixels per drawing unit, for the tools
    zoom: f64,
}

impl App {
    pub fn new() -> App {
        App { snap_modes: snap::DEFAULT_MODES, ..Default::default() }
    }

    /// Reads a DXF or GambasCAD .gcd and shows it.
    pub fn open(&mut self, path: &Path) {
        let start = Instant::now();
        let gcd = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gcd"));
        let loaded = if gcd { s2d_dxf::read_gcd(path) } else { s2d_dxf::read_dxf(path) };
        match loaded {
            Ok(l) => {
                let mut doc = Doc::new(l.drawing, Some(path.to_path_buf()));
                doc.load_seconds = start.elapsed().as_secs_f64();
                self.message = match l.warnings.len() {
                    0 => String::new(),
                    n => format!("{n} warnings while reading: {}", l.warnings[0]),
                };
                self.doc = Some(doc);
                self.uploaded = None;
            }
            Err(e) => self.message = format!("{}: {e}", path.display()),
        }
    }

    /// Shows the box `(lo, hi)` of the drawing, once the view knows its size.
    pub fn show_window(&mut self, lo: DVec2, hi: DVec2) {
        self.window = Some((lo, hi));
    }

    /// Shows the sheet of that name.
    pub fn show_sheet(&mut self, name: &str) {
        if let Some(doc) = self.doc.as_mut() {
            if let Some(i) = doc.drawing.sheets.iter().position(|s| s.name == name) {
                doc.sheet = i;
            }
        }
    }

    fn new_drawing(&mut self) {
        self.doc = Some(Doc::new(Drawing::blank(), None));
        self.uploaded = None;
        self.message.clear();
    }

    fn open_dialog(&mut self) {
        if let Some(f) = rfd::FileDialog::new().add_filter("Drawings", &["dxf", "DXF", "gcd"]).pick_file() {
            self.open(&f);
        }
    }

    /// Saves as DXF where the drawing came from (a .gcd is saved next to it as .dxf), or asks where.
    fn save(&mut self, ask: bool) {
        let Some(doc) = self.doc.as_mut() else { return };
        let target = match (&doc.path, ask) {
            (Some(p), false) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf")) => Some(p.clone()),
            _ => {
                let mut d = rfd::FileDialog::new().add_filter("DXF", &["dxf"]);
                if let Some(p) = &doc.path {
                    d = d.set_file_name(p.with_extension("dxf").file_name().map_or("drawing.dxf".into(), |n| n.to_string_lossy().into_owned()));
                }
                d.save_file()
            }
        };
        let Some(path) = target else { return };
        match s2d_dxf::write_dxf(&path, &doc.drawing) {
            Ok(()) => {
                doc.path = Some(path.clone());
                doc.saved = true;
                self.message = format!("Saved {}", path.display());
            }
            Err(e) => self.message = format!("Could not save {}: {e}", path.display()),
        }
    }

    fn title(&self) -> String {
        match &self.doc {
            Some(d) => {
                let name = d.path.as_ref().and_then(|p| p.file_name()).map_or("New drawing".into(), |n| n.to_string_lossy().into_owned());
                format!("{}{name} - sumi-2d", if d.saved { "" } else { "*" })
            }
            None => "sumi-2d".into(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title()));
        let mut zoom_extents = false;
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui, &mut zoom_extents));
        egui::Panel::top("tools").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for t in Tool::ALL {
                    if ui.selectable_label(self.job.tool == t, t.name()).clicked() {
                        self.start_tool(t);
                    }
                }
                ui.separator();
                ui.label("Snap:");
                for k in SnapKind::ALL {
                    let on = self.snap_modes & k.bit() != 0;
                    if ui.selectable_label(on, k.name()).on_hover_text("F3 turns every snap off and on").clicked() {
                        self.snap_modes ^= k.bit();
                    }
                }
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::bottom("command").show(ui, |ui| self.command_line(ui));
        egui::Panel::bottom("sheets").show(ui, |ui| self.sheet_tabs(ui));
        egui::Panel::left("layers").resizable(true).default_size(260.0).min_size(200.0).max_size(400.0).show(ui, |ui| self.layers(ui));
        egui::Panel::right("properties").resizable(false).exact_size(280.0).show(ui, |ui| self.properties(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.view(ui, frame, zoom_extents));
    }
}

impl App {
    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if pressed(Modifiers::COMMAND, Key::O) {
            self.open_dialog();
        }
        if pressed(Modifiers::COMMAND, Key::N) {
            self.new_drawing();
        }
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            self.save(true);
        } else if pressed(Modifiers::COMMAND, Key::S) {
            self.save(false);
        }
        // text fields keep their own keys
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        if pressed(Modifiers::COMMAND, Key::Z) {
            self.message = doc.undo().map_or("Nothing to undo".into(), |n| format!("Undone: {n}"));
        }
        if pressed(Modifiers::COMMAND, Key::Y) {
            self.message = doc.redo().map_or("Nothing to redo".into(), |n| format!("Redone: {n}"));
        }
        if pressed(Modifiers::COMMAND, Key::A) {
            doc.select_all();
        }
        if pressed(Modifiers::NONE, Key::Delete) && self.command.is_empty() {
            doc.delete_selection();
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            // what was typed goes first, then a grip being moved, then the tool, then the selection
            if !self.command.is_empty() {
                self.command.clear();
            } else if self.grip.is_some() {
                self.grip = None;
            } else if self.job.tool != Tool::Select {
                self.job = Job::default();
                self.message = "Cancelled".into();
            } else {
                doc.selection.clear();
            }
            self.drag_from = None;
        }
        if pressed(Modifiers::NONE, Key::F3) {
            // F3 (AutoCAD): all snaps off, or back to the usual ones
            self.snap_modes = if self.snap_modes == 0 { snap::DEFAULT_MODES } else { 0 };
        }
        if pressed(Modifiers::NONE, Key::Backspace) {
            self.command.pop();
        }
        // typed text goes to the command line
        let typed: String = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None })
                .collect()
        });
        self.command.push_str(&typed);
        if pressed(Modifiers::NONE, Key::Enter) {
            self.submit();
        }
    }

    /// Starts a tool (Erase with a selection erases it at once).
    fn start_tool(&mut self, tool: Tool) {
        self.job = Job::start(tool, self.doc.as_ref());
        self.command.clear();
        if tool != Tool::Select {
            self.last_tool = Some(tool);
        }
        if tool == Tool::Erase && self.doc.as_ref().is_some_and(|d| !d.selection.is_empty()) {
            self.command.clear();
            self.submit();
        }
    }

    /// Sends the command line (Enter, or a right click in the drawing).
    fn submit(&mut self) {
        let text = std::mem::take(&mut self.command);
        if let Some((_, _, from)) = self.grip {
            // a grip goes where the mouse is (Enter) or to the typed point, relative to where it was
            let mouse = self.mouse.map(|m| m.0);
            let to = if text.trim().is_empty() { mouse.ok_or_else(|| "Move the mouse".to_string()) } else { tools::parse_point(&text, Some(from), mouse) };
            match to {
                Ok(p) => self.place_grip(p),
                Err(e) => self.message = e,
            }
            return;
        }
        if self.job.tool == Tool::Select {
            if text.trim().is_empty() {
                if let Some(t) = self.last_tool {
                    self.start_tool(t);
                }
            } else if let Some(t) = Tool::from_command(&text) {
                self.start_tool(t);
            } else {
                self.message = format!("Unknown command: {}", text.trim());
            }
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        let mouse = self.mouse.map(|m| m.0);
        match self.job.input(doc, Input::Text(text), mouse, self.zoom) {
            Ok(()) => self.message.clear(),
            Err(e) => self.message = e,
        }
        if self.job.done() {
            self.job = Job::default();
        }
    }

    /// Puts the grip being moved at `p` (one undo step).
    fn place_grip(&mut self, p: DVec2) {
        let (Some((h, k, _)), Some(doc)) = (self.grip.take(), self.doc.as_mut()) else { return };
        let Some(e) = doc.drawing.blocks.get(&doc.sheet_block()).and_then(|b| b.entities.get(&h)).cloned() else { return };
        match grips::move_grip(&e, k, p) {
            Some(moved) => {
                doc.replace_entity(&format!("Edit {}", e.kind.gender()), moved);
                self.message.clear();
            }
            None => self.message = "That would leave it without size".into(),
        }
    }

    /// The grips of the selection (of the first entities only, when many are selected).
    fn selection_grips(&self) -> Vec<(s2d_core::Handle, usize, DVec2)> {
        let Some(doc) = &self.doc else { return vec![] };
        let Some(b) = doc.drawing.blocks.get(&doc.sheet_block()) else { return vec![] };
        doc.selection
            .iter()
            .take(MAX_GRIP_ENTITIES)
            .filter_map(|h| b.entities.get(h))
            .flat_map(|e| grips::grips(e).into_iter().enumerate().map(|(k, p)| (e.handle, k, p)))
            .collect()
    }

    /// A point clicked for the tool.
    fn tool_point(&mut self, p: DVec2) {
        let Some(doc) = self.doc.as_mut() else { return };
        match self.job.input(doc, Input::Point(p), Some(p), self.zoom) {
            Ok(()) => self.message.clear(),
            Err(e) => self.message = e,
        }
        if self.job.done() {
            self.job = Job::default();
        }
    }

    /// The prompt and what is being typed.
    fn command_line(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let prompt = self.job.prompt(self.mouse.map(|m| m.0), self.zoom);
            ui.label(egui::RichText::new(format!("{prompt}:")).strong());
            ui.label(egui::RichText::new(format!("{}▏", self.command)).monospace());
        });
    }

    fn menu(&mut self, ui: &mut egui::Ui, zoom_extents: &mut bool) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New").clicked() {
                    self.new_drawing();
                }
                if ui.button("Open…").clicked() {
                    self.open_dialog();
                }
                let has = self.doc.is_some();
                if ui.add_enabled(has, egui::Button::new("Save")).clicked() {
                    self.save(false);
                }
                if ui.add_enabled(has, egui::Button::new("Save as DXF…")).clicked() {
                    self.save(true);
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                let Some(doc) = self.doc.as_mut() else { return };
                if ui.add_enabled(doc.can_undo(), egui::Button::new("Undo")).clicked() {
                    doc.undo();
                }
                if ui.add_enabled(doc.can_redo(), egui::Button::new("Redo")).clicked() {
                    doc.redo();
                }
                ui.separator();
                if ui.add_enabled(!doc.selection.is_empty(), egui::Button::new("Delete")).clicked() {
                    doc.delete_selection();
                }
                if ui.button("Select all").clicked() {
                    doc.select_all();
                }
            });
            ui.menu_button("View", |ui| {
                if ui.button("Extents").clicked() {
                    *zoom_extents = true;
                }
                if let Some(doc) = self.doc.as_mut() {
                    // $LWDISPLAY: a drawing setting, saved with it
                    if ui.checkbox(&mut doc.drawing.settings.show_line_widths, "Line widths").changed() {
                        doc.saved = false;
                    }
                }
            });
        });
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(doc) = &self.doc {
                let entities: usize = doc.drawing.blocks.values().map(|b| b.entities.len()).sum();
                ui.label(format!("{entities} entities, read in {:.2} s", doc.load_seconds));
                ui.separator();
                if !doc.selection.is_empty() {
                    ui.label(format!("{} selected", doc.selection.len()));
                    ui.separator();
                }
            }
            ui.label(&self.cursor);
            if !self.message.is_empty() {
                ui.separator();
                ui.label(&self.message);
            }
        });
    }

    fn sheet_tabs(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_mut() else { return };
        ui.horizontal(|ui| {
            let mut order: Vec<usize> = (0..doc.drawing.sheets.len()).collect();
            order.sort_by_key(|&i| (!doc.drawing.sheets[i].is_model, doc.drawing.sheets[i].tab_order));
            for i in order {
                let name = doc.drawing.sheets[i].name.clone();
                if ui.selectable_label(doc.sheet == i, name).clicked() && doc.sheet != i {
                    doc.sheet = i;
                    doc.selection.clear();
                }
            }
        });
    }

    /// The layers: on / off, frozen, locked; the current one in bold.
    fn layers(&mut self, ui: &mut egui::Ui) {
        ui.heading("Layers");
        let Some(doc) = self.doc.as_mut() else { return };
        let mut changed = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("layers").striped(true).show(ui, |ui| {
                ui.label("");
                ui.label("On");
                ui.label("Frozen");
                ui.label("Locked");
                ui.end_row();
                let current = doc.drawing.settings.current_layer.clone();
                for layer in doc.drawing.layers.values_mut() {
                    let [r, g, b] = s2d_core::color::rgb(layer.color);
                    let text = egui::RichText::new(&layer.name).color(egui::Color32::from_rgb(r, g, b));
                    let label = egui::Label::new(if layer.name == current { text.strong() } else { text }).truncate();
                    let width = (ui.available_width() - 150.0).max(80.0);
                    ui.scope(|ui| {
                        ui.set_width(width);
                        ui.add(label).on_hover_text(&layer.name);
                    });
                    changed |= ui.checkbox(&mut layer.visible, "").changed();
                    changed |= ui.checkbox(&mut layer.frozen, "").changed();
                    ui.checkbox(&mut layer.locked, "");
                    ui.end_row();
                }
            });
        });
        if changed {
            doc.saved = false;
            doc.redraw_all();
        }
    }

    /// The selected entity's data; its layer and colour can be changed (one undo step each).
    fn properties(&mut self, ui: &mut egui::Ui) {
        ui.heading("Properties");
        let Some(doc) = self.doc.as_mut() else { return };
        let block = doc.sheet_block();
        let selected: Vec<s2d_core::Entity> = doc
            .drawing
            .blocks
            .get(&block)
            .map(|b| doc.selection.iter().filter_map(|h| b.entities.get(h).cloned()).collect())
            .unwrap_or_default();
        if selected.is_empty() {
            ui.label("Nothing selected.");
            return;
        }
        let first = &selected[0];
        let same = |f: &dyn Fn(&s2d_core::Entity) -> String| {
            let v = f(first);
            if selected.iter().all(|e| f(e) == v) { v } else { "*varies*".into() }
        };
        egui::Grid::new("props").num_columns(2).show(ui, |ui| {
            ui.label("Entities");
            ui.label(selected.len().to_string());
            ui.end_row();
            ui.label("Type");
            ui.label(same(&|e| e.kind.gender().to_string()));
            ui.end_row();
            if selected.len() == 1 {
                ui.label("Handle");
                ui.label(format!("{:X}", first.handle.0));
                ui.end_row();
            }
            ui.label("Layer");
            let mut layer = same(&|e| e.layer.clone());
            let before = layer.clone();
            egui::ComboBox::from_id_salt("layer").selected_text(&layer).show_ui(ui, |ui| {
                for name in doc.drawing.layers.keys() {
                    ui.selectable_value(&mut layer, name.clone(), name);
                }
            });
            ui.end_row();
            ui.label("Colour");
            let mut color = first.color;
            let color_text = match color {
                0 => "ByBlock".to_string(),
                256 => "ByLayer".to_string(),
                c => c.to_string(),
            };
            let changed_color = ui.add(egui::DragValue::new(&mut color).range(0..=256).custom_formatter(move |_, _| color_text.clone())).changed();
            ui.end_row();
            ui.label("Line type");
            ui.label(same(&|e| e.line_type.clone()));
            ui.end_row();
            ui.label("Line width");
            ui.label(same(&|e| match e.line_width {
                -1 => "ByLayer".into(),
                -2 => "ByBlock".into(),
                -3 => "Default".into(),
                w => format!("{:.2} mm", w as f64 / 100.0),
            }));
            ui.end_row();
            if selected.len() == 1 {
                for (k, v) in describe(&first.kind) {
                    ui.label(k);
                    ui.label(v);
                    ui.end_row();
                }
            }
            if layer != before {
                doc.modify_selection("Change layer", |e| e.layer = layer.clone());
            }
            if changed_color {
                doc.modify_selection("Change colour", |e| e.color = color);
            }
        });
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame, zoom_extents: bool) {
        let rect = ui.max_rect();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let size = DVec2::new(rect.width() as f64, rect.height() as f64);
        let Some(doc) = self.doc.as_mut() else {
            ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "File › Open… a DXF or .gcd, or File › New", egui::FontId::proportional(16.0), egui::Color32::GRAY);
            return;
        };
        let paper = doc.is_paper();
        let sheet_block = doc.sheet_block();
        let model_block = doc.model_block();

        // the view of the sheet: its extents (paper: the sheet) the first time
        let sheet = doc.sheet;
        if !doc.views.contains_key(&sheet) || zoom_extents || response.double_clicked_by(egui::PointerButton::Middle) {
            // paper: the sheet and whatever lies outside it (limits can be stale)
            let extents = if paper {
                let (lo, hi) = paper_box(doc);
                doc.bounds(&sheet_block).map_or((lo, hi), |(a, b)| (lo.min(a), hi.max(b)))
            } else {
                doc.bounds(&sheet_block).unwrap_or((DVec2::splat(-10.0), DVec2::splat(10.0)))
            };
            let (lo, hi) = if zoom_extents { extents } else { self.window.take().unwrap_or(extents) };
            doc.views.insert(sheet, View::fit(lo, hi, size));
        }
        let mut view = doc.views[&sheet];
        let pixel_of = |pos: egui::Pos2| DVec2::new((pos.x - rect.min.x) as f64, (pos.y - rect.min.y) as f64);

        // pan with the middle button, zoom with the wheel at the cursor
        if response.dragged_by(egui::PointerButton::Middle) {
            let d = response.drag_delta();
            view.center -= DVec2::new(d.x as f64, -d.y as f64) / view.zoom;
        }
        if let Some(pos) = response.hover_pos() {
            let pixel = pixel_of(pos);
            let scroll = ui.input(|i| i.smooth_scroll_delta.y) as f64;
            if scroll != 0.0 {
                let before = view.to_world(pixel, size);
                view.zoom *= (scroll / 200.0).exp();
                let after = view.to_world(pixel, size);
                view.center += before - after;
            }
            let w = view.to_world(pixel, size);
            self.cursor = format!("{:.4}, {:.4}", w.x, w.y);
        }
        doc.views.insert(sheet, view);

        // a tool's points snap to what is drawn; the right click is Enter (as Gambas)
        self.zoom = view.zoom;
        let snapping = self.job.wants_points() || self.grip.is_some();
        if let Some(pos) = response.hover_pos() {
            let w = view.to_world(pixel_of(pos), size);
            let from = self.grip.map(|g| g.2).or(self.job.last_point());
            self.mouse = Some(if snapping {
                match doc.snap(&sheet_block, w, SNAP_PIXELS / view.zoom, self.snap_modes, from) {
                    Some(sp) => (sp.at, Some(sp.kind)),
                    None => (w, None),
                }
            } else {
                (w, None)
            });
        }
        if self.job.wants_points() && response.clicked_by(egui::PointerButton::Primary) {
            if let Some((p, _)) = self.mouse {
                self.tool_point(p);
            }
        }
        if response.clicked_by(egui::PointerButton::Secondary) {
            self.submit();
        }
        // grips of the selection: a click on one picks it up, the next click puts it down
        let mut grip_clicked = false;
        if self.job.tool == Tool::Select && response.clicked_by(egui::PointerButton::Primary) {
            if self.grip.is_some() {
                if let Some((p, _)) = self.mouse {
                    self.place_grip(p);
                }
                grip_clicked = true;
            } else if let Some(pos) = response.interact_pointer_pos() {
                let w = view.to_world(pixel_of(pos), size);
                let near = self.selection_grips().into_iter().filter(|g| g.2.distance(w) * view.zoom <= GRIP_PIXELS).min_by(|a, b| a.2.distance(w).total_cmp(&b.2.distance(w)));
                if let Some(g) = near {
                    self.grip = Some(g);
                    grip_clicked = true;
                }
            }
        }
        let Some(doc) = self.doc.as_mut() else { return };
        // selection: a click picks, a drag of the left button is a window; a tool's selection step adds
        let shift = ui.input(|i| i.modifiers.shift) || self.job.step == "select";
        let selecting = self.job.selecting() && !grip_clicked && self.grip.is_none();
        if selecting && response.drag_started_by(egui::PointerButton::Primary) {
            self.drag_from = response.interact_pointer_pos();
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            if let (Some(a), Some(b)) = (self.drag_from.take(), response.interact_pointer_pos()) {
                let (pa, pb) = (view.to_world(pixel_of(a), size), view.to_world(pixel_of(b), size));
                let crossing = b.x < a.x;
                let mut got = pick::window(doc.shapes(&sheet_block), pa.min(pb), pa.max(pb), crossing);
                got.retain(|h| doc.selectable(h));
                if !shift {
                    doc.selection.clear();
                }
                doc.selection.extend(got);
            }
        }
        if selecting && response.clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                let w = view.to_world(pixel_of(pos), size);
                let hit = pick::nearest(doc.shapes(&sheet_block), w, PICK_PIXELS / view.zoom).filter(|h| doc.selectable(h));
                if !shift {
                    doc.selection.clear();
                }
                if let Some(h) = hit {
                    if !doc.selection.remove(&h) {
                        doc.selection.insert(h);
                    }
                }
            }
        }

        let Some(rs) = frame.wgpu_render_state() else { return };
        let renderer = self.renderer.get_or_insert_with(|| Renderer::new(rs));
        // upload what changed: the drawing, the sheet shown, the selection
        let selection: Vec<s2d_core::Handle> = doc.selection.iter().copied().collect();
        let fresh = self.uploaded.as_ref().is_some_and(|(rev, sh, sel)| *rev == doc.revision && *sh == doc.sheet && *sel == selection);
        if !fresh {
            let same_drawing = self.uploaded.as_ref().is_some_and(|(rev, sh, _)| *rev == doc.revision && *sh == doc.sheet);
            if !same_drawing {
                let model = doc.shapes(&model_block).clone();
                renderer.set_mesh(rs, MESH_MODEL, &model, None);
                if paper {
                    let shapes = doc.shapes(&sheet_block).clone();
                    renderer.set_mesh(rs, MESH_PAPER, &shapes, None);
                    let (lo, hi) = paper_box(doc);
                    let white = Shapes {
                        fills: vec![Fill { triangles: vec![[lo, DVec2::new(hi.x, lo.y), hi], [lo, hi, DVec2::new(lo.x, hi.y)]], rgb: [255; 3], owner: s2d_core::Handle(0) }],
                        ..Default::default()
                    };
                    renderer.set_mesh(rs, MESH_PAPER_SHEET, &white, None);
                    // viewports with layers frozen in them draw a Model of their own
                    for (i, frozen) in frozen_sets(doc).into_iter().enumerate() {
                        let shapes = doc.shapes_hiding(&model_block, &frozen).clone();
                        renderer.set_mesh(rs, MESH_VIEWPORTS + i, &shapes, None);
                    }
                }
            }
            let selected = doc.selection.clone();
            let shown = doc.shapes(&sheet_block);
            let highlight = Shapes {
                strokes: shown.strokes.iter().filter(|s| selected.contains(&s.owner)).cloned().collect(),
                dots: shown.dots.iter().filter(|d| selected.contains(&d.owner)).cloned().collect(),
                ..Default::default()
            };
            renderer.set_mesh(rs, MESH_HIGHLIGHT, &highlight, Some(HIGHLIGHT));
            self.uploaded = Some((doc.revision, doc.sheet, selection));
        }

        // the frame: the Model, or the paper with each viewport's piece of the Model
        let px = ui.ctx().pixels_per_point() as f64;
        let size_px = [(size.x * px) as u32, (size.y * px) as u32];
        let mut v = view;
        v.zoom *= px;
        let mut calls = Vec::new();
        // line widths: on paper at true size (paper units are mm), in the Model at 4 pixels a mm when shown
        let widths = if paper {
            v.zoom / paper_mm_per_unit(doc)
        } else if doc.drawing.settings.show_line_widths {
            MODEL_PX_PER_MM * px
        } else {
            0.0
        };
        if paper {
            let sets = frozen_sets(doc);
            calls.push(DrawCall { mesh: MESH_PAPER_SHEET, view: v, clip: None, paper: false, px_per_mm: widths });
            if let Some(b) = doc.drawing.blocks.get(&sheet_block) {
                let sheet_viewport = sheet_viewport(b);
                for e in b.entities.values() {
                    let EntityKind::Viewport(vp) = &e.kind else { continue };
                    if Some(e.handle) == sheet_viewport || !vp.visible() || vp.scale == 0.0 {
                        continue;
                    }
                    // paper = model × scale + pan
                    let center = (vp.min + vp.max) / 2.0;
                    let model_view = View { center: (center - vp.pan) / vp.scale, zoom: v.zoom * vp.scale };
                    let full = DVec2::new(size_px[0] as f64, size_px[1] as f64);
                    let (a, b) = (v.to_pixel(vp.min, full), v.to_pixel(vp.max, full));
                    let clip = [a.x.min(b.x).max(0.0) as u32, a.y.min(b.y).max(0.0) as u32, a.x.max(b.x).max(0.0) as u32, a.y.max(b.y).max(0.0) as u32];
                    let mesh = sets.iter().position(|s| *s == vp.frozen_layers).map_or(MESH_MODEL, |i| MESH_VIEWPORTS + i);
                    calls.push(DrawCall { mesh, view: model_view, clip: Some(clip), paper: true, px_per_mm: widths });
                }
            }
            calls.push(DrawCall { mesh: MESH_PAPER, view: v, clip: None, paper: true, px_per_mm: widths });
        } else {
            calls.push(DrawCall { mesh: MESH_MODEL, view: v, clip: None, paper: false, px_per_mm: widths });
        }
        calls.push(DrawCall { mesh: MESH_HIGHLIGHT, view: v, clip: None, paper: false, px_per_mm: widths });
        let background = if paper { PAPER_BACKGROUND } else { MODEL_BACKGROUND };
        if let Some(tex) = renderer.draw(rs, &calls, size_px, background) {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(tex, rect, uv, egui::Color32::WHITE);
        }
        // the tool's rubber band from its points to the mouse, the selection where it would go, the snap marker
        if let (Some((m, snapped)), true) = (self.mouse, self.job.wants_points()) {
            let screen = |w: DVec2| {
                let q = view.to_pixel(w, size);
                egui::pos2(rect.min.x + q.x as f32, rect.min.y + q.y as f32)
            };
            let band = egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 255, 120));
            match (self.job.tool, self.job.step) {
                (Tool::Circle, "radius") => {
                    if let Some(c) = self.job.points.first() {
                        ui.painter().circle_stroke(screen(*c), (c.distance(m) * view.zoom) as f32, band);
                    }
                }
                (Tool::Line | Tool::Polyline, _) | (Tool::Move | Tool::Copy | Tool::Rotate | Tool::Scale | Tool::Mirror, "final" | "angle" | "factor" | "second") => {
                    let mut pts: Vec<egui::Pos2> = self.job.points.iter().map(|p| screen(*p)).collect();
                    if !pts.is_empty() {
                        pts.push(screen(m));
                        ui.painter().add(egui::Shape::line(pts, band));
                    }
                }
                _ => {}
            }
            if let Some(kind) = self.job.ghost(Some(m)) {
                let e = tools::new_entity(s2d_core::Handle(0), "0", false, kind);
                for st in s2d_core::geometry::entity_shapes(&doc.drawing, &e).strokes {
                    ui.painter().add(egui::Shape::line(st.points.iter().map(|p| screen(*p)).collect(), band));
                }
            }
            if let Some(t) = self.job.preview(Some(m), view.zoom) {
                let ghost = egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 180, 0).gamma_multiply(0.8));
                let selected = doc.selection.clone();
                let mut budget = PREVIEW_SEGMENTS;
                for s in doc.shapes(&sheet_block).strokes.iter().filter(|s| selected.contains(&s.owner)) {
                    if budget < s.points.len() {
                        break;
                    }
                    budget -= s.points.len();
                    let pts: Vec<egui::Pos2> = s.points.iter().map(|p| screen(t.point2(*p))).collect();
                    ui.painter().add(egui::Shape::line(pts, ghost));
                }
            }
            if let Some(kind) = snapped {
                snap_marker(ui.painter(), screen(m), kind);
            }
        }
        // grips: blue squares on the selection; the one being moved red, with the entity where it would be
        let screen = |w: DVec2| {
            let q = view.to_pixel(w, size);
            egui::pos2(rect.min.x + q.x as f32, rect.min.y + q.y as f32)
        };
        if self.job.tool == Tool::Select {
            for (h, k, p) in self.selection_grips() {
                let hot = self.grip.is_some_and(|g| g.0 == h && g.1 == k);
                let color = if hot { egui::Color32::from_rgb(230, 40, 40) } else { egui::Color32::from_rgb(40, 110, 255) };
                ui.painter().rect_filled(egui::Rect::from_center_size(screen(p), egui::vec2(8.0, 8.0)), 0.0, color);
            }
        }
        if let (Some((h, k, _)), Some((m, snapped))) = (self.grip, self.mouse) {
            let Some(doc) = self.doc.as_ref() else { return };
            if let Some(moved) = doc.drawing.blocks.get(&doc.sheet_block()).and_then(|b| b.entities.get(&h)).and_then(|e| grips::move_grip(e, k, m)) {
                let ghost = egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 180, 0));
                for s in s2d_core::geometry::entity_shapes(&doc.drawing, &moved).strokes {
                    ui.painter().add(egui::Shape::line(s.points.iter().map(|p| screen(*p)).collect(), ghost));
                }
            }
            if let Some(kind) = snapped {
                snap_marker(ui.painter(), screen(m), kind);
            }
        }
        // the selection window being dragged: solid inside, dashed crossing (as Gambas)
        if let (Some(a), Some(b)) = (self.drag_from, response.interact_pointer_pos()) {
            let r = egui::Rect::from_two_pos(a, b);
            let crossing = b.x < a.x;
            let color = if crossing { egui::Color32::from_rgb(80, 200, 80) } else { egui::Color32::from_rgb(80, 140, 255) };
            ui.painter().rect_filled(r, 0.0, color.gamma_multiply(0.15));
            ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(1.0, color), egui::StrokeKind::Inside);
        }
    }
}

/// The viewport that is the paper sheet itself: id 1, or when no viewport has ids the largest (it covers the sheet).
fn sheet_viewport(b: &s2d_core::drawing::Block) -> Option<s2d_core::Handle> {
    let vps: Vec<(s2d_core::Handle, &s2d_core::entity::Viewport)> =
        b.entities.values().filter_map(|e| if let EntityKind::Viewport(v) = &e.kind { Some((e.handle, v)) } else { None }).collect();
    let area = |v: &s2d_core::entity::Viewport| (v.max - v.min).x * (v.max - v.min).y;
    vps.iter().find(|(_, v)| v.id == 1).or_else(|| vps.iter().max_by(|a, b| area(a.1).total_cmp(&area(b.1)))).map(|(h, _)| *h)
}

/// AutoCAD's marker of each snap: a square at an end, a triangle at a middle, a circle at a center...
fn snap_marker(p: &egui::Painter, c: egui::Pos2, kind: SnapKind) {
    let s = egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 220, 255));
    let r = 6.0;
    let v = |x: f32, y: f32| c + egui::vec2(x, y);
    match kind {
        SnapKind::End => {
            p.rect_stroke(egui::Rect::from_center_size(c, egui::vec2(2.0 * r, 2.0 * r)), 0.0, s, egui::StrokeKind::Middle);
        }
        SnapKind::Mid => {
            p.add(egui::Shape::closed_line(vec![v(0.0, -r), v(r, r * 0.8), v(-r, r * 0.8)], s));
        }
        SnapKind::Center => {
            p.circle_stroke(c, r, s);
        }
        SnapKind::Quadrant => {
            p.add(egui::Shape::closed_line(vec![v(0.0, -r), v(r, 0.0), v(0.0, r), v(-r, 0.0)], s));
        }
        SnapKind::Intersection => {
            p.line_segment([v(-r, -r), v(r, r)], s);
            p.line_segment([v(-r, r), v(r, -r)], s);
        }
        SnapKind::Perpendicular => {
            p.line_segment([v(-r, r), v(r, r)], s);
            p.line_segment([v(-r, r), v(-r, -r)], s);
            p.add(egui::Shape::line(vec![v(-r, 0.0), v(0.0, 0.0), v(0.0, r)], s));
        }
        SnapKind::Nearest => {
            p.add(egui::Shape::closed_line(vec![v(-r, -r), v(r, -r), v(-r, r), v(r, r)], s));
        }
        SnapKind::Node => {
            p.circle_stroke(c, r, s);
            p.line_segment([v(-r, -r), v(r, r)], s);
            p.line_segment([v(-r, r), v(r, -r)], s);
        }
    }
}

/// The different lists of frozen layers of the shown paper sheet's viewports (empty lists left out).
fn frozen_sets(doc: &Doc) -> Vec<Vec<String>> {
    let mut sets: Vec<Vec<String>> = Vec::new();
    if let Some(b) = doc.drawing.blocks.get(&doc.sheet_block()) {
        for e in b.entities.values() {
            if let EntityKind::Viewport(vp) = &e.kind {
                if !vp.frozen_layers.is_empty() && !sets.contains(&vp.frozen_layers) {
                    sets.push(vp.frozen_layers.clone());
                }
            }
        }
    }
    sets
}

/// Millimetres in a unit of the paper sheet: by $INSUNITS when it says inches, cm or metres, else by the sheet's
/// size (a sheet less than 3 units across is in metres: files with no units at all do that).
fn paper_mm_per_unit(doc: &Doc) -> f64 {
    match doc.drawing.settings.units {
        1 => 25.4,
        5 => 10.0,
        6 => 1000.0,
        _ => {
            let (lo, hi) = paper_box(doc);
            let side = (hi - lo).max_element();
            if side > 0.0 && side < 3.0 { 1000.0 } else { 1.0 }
        }
    }
}

/// A paper sheet's box: its limits, else its paper size from the origin.
fn paper_box(doc: &Doc) -> (DVec2, DVec2) {
    let s = &doc.drawing.sheets[doc.sheet];
    s.limits.unwrap_or_else(|| {
        let (w, h) = (if s.paper_width > 0.0 { s.paper_width } else { 420.0 }, if s.paper_height > 0.0 { s.paper_height } else { 297.0 });
        (DVec2::ZERO, DVec2::new(w, h))
    })
}

/// The main data of an entity, for the properties panel.
fn describe(k: &EntityKind) -> Vec<(&'static str, String)> {
    let p = |v: glam::DVec3| format!("{:.4}, {:.4}", v.x, v.y);
    let f = |x: f64| format!("{x:.4}");
    let deg = |x: f64| format!("{:.4}°", x.to_degrees());
    match k {
        EntityKind::Line(l) => vec![("Start", p(l.start)), ("End", p(l.end)), ("Length", f(l.start.distance(l.end)))],
        EntityKind::Circle(c) => vec![("Center", p(c.center)), ("Radius", f(c.radius))],
        EntityKind::Arc(a) => vec![("Center", p(a.center)), ("Radius", f(a.radius)), ("Start angle", deg(a.start_angle)), ("End angle", deg(a.end_angle))],
        EntityKind::Ellipse(e) => vec![("Center", p(e.center)), ("Major axis", p(e.major_axis)), ("Ratio", f(e.ratio))],
        EntityKind::LwPolyline(l) => vec![("Vertices", l.vertices.len().to_string()), ("Closed", l.closed.to_string())],
        EntityKind::Polyline(l) => vec![("Vertices", l.vertices.len().to_string()), ("Flags", l.flags.to_string())],
        EntityKind::Spline(s) => vec![("Degree", s.degree.to_string()), ("Control points", s.control_points.len().to_string())],
        EntityKind::MText(m) => vec![("Insertion", p(m.at)), ("Height", f(m.content.height)), ("Style", m.content.style.clone()), ("Text", m.content.plain())],
        EntityKind::Insert(i) | EntityKind::Table(i) => vec![
            ("Block", i.block.clone()),
            ("Insertion", p(i.at)),
            ("Scale", format!("{:.4}, {:.4}", i.scale.x, i.scale.y)),
            ("Rotation", deg(i.rotation)),
            ("Attributes", i.attribs.len().to_string()),
        ],
        EntityKind::Dimension(d) => vec![("Style", d.style.clone()), ("Measure", f(d.measure)), ("Text", d.text_override.clone())],
        EntityKind::Hatch(h) => vec![("Pattern", h.pattern.clone()), ("Solid", h.solid.to_string()), ("Loops", h.loops.len().to_string())],
        EntityKind::Attdef(a) | EntityKind::Attrib(a) => vec![("Tag", a.tag.clone()), ("Text", a.text.clone())],
        EntityKind::Viewport(v) => vec![("Id", v.id.to_string()), ("Scale", f(v.scale))],
        _ => vec![],
    }
}
