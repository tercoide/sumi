//! La ventana principal dispuesta como el `fMain` de GambasCAD: sin barra de menú; la barra de herramientas superior
//! (archivos, deshacer, portapapeles, zoom, la capa actual, color, tipo y ancho de línea, estilo de cota, formato de
//! texto, ajustes, informe, acerca de); la paleta de herramientas a la izquierda en grupos enmarcados (`LoadButtons`);
//! la pestaña del dibujo, el dibujo, las pestañas de hojas y la barra de estado (coordenadas, unidades, snaps,
//! interruptores, ventana de depuración) en el medio; a la derecha las pestañas Props / Capa / Bloques / Biblioteca /
//! Caddy sobre la ayuda. Junto al cursor, el aviso de lo que se dibuja y lo que se escribe (`DrawCursorInfo`).
//!
//! Los botones que Gambas tiene para lo que sumi-2d aún no tiene (Rayo, Multilínea, Spline, Sólido, Cara 3D, Directriz,
//! Vista, la grilla, orto, entrada dinámica...) están allí, atenuados, diciéndolo.

use glam::DVec2;
use s2d_core::snap::SnapKind;

use crate::app::{App, Side};
use crate::dialogs;
use crate::i18n::{tf, tr};
use crate::icons;
use crate::theme;
use crate::tools::Tool;

/// Lo que hace un botón de la paleta
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Tool(Tool),
    /// Un comando (`App::open_dialog_named`), o NEWSHEET
    Command(&'static str),
    /// Muestra la pestaña Props
    Props,
    /// Aún no está en sumi-2d
    None,
}

type Button = (&'static str, &'static str, Act);

/// Los grupos de la paleta (`LoadButtons`): título, luego el ícono, el texto al pasar y la acción de cada botón, en el orden de Gambas
pub const PALETTE: &[(&str, &[Button])] = &[
    ("Selection", &[("select", "New Selection", Act::Tool(Tool::Select)), ("select-polyline", "Select with polyline", Act::Tool(Tool::SelectPoly))]),
    (
        "Entities",
        &[
            ("draw-line", "Line", Act::Tool(Tool::Line)),
            ("draw-ray", "Ray", Act::Tool(Tool::Ray)),
            ("draw-circle", "Circle", Act::Tool(Tool::Circle)),
            ("draw-arc", "Arc", Act::Tool(Tool::Arc)),
            ("draw-arc", "Arc 3 point", Act::Tool(Tool::Arc3)),
            ("draw-polyline", "Polyline", Act::Tool(Tool::Polyline)),
            ("draw-mline", "Multiline", Act::Tool(Tool::MLine)),
            ("draw-ellipse", "Ellipse", Act::Tool(Tool::Ellipse)),
            ("alter-attdef", "Attribute definition", Act::Tool(Tool::Attdef)),
            ("draw-mtext", "M-Text", Act::Tool(Tool::Text)),
            ("draw-text", "3D text", Act::Tool(Tool::Text3d)),
            ("draw-leader", "Leader", Act::Tool(Tool::Leader)),
            ("draw-mleader", "Multileader", Act::Tool(Tool::MultiLeader)),
            ("draw-spline", "Spline", Act::Tool(Tool::Spline)),
            ("draw-rectangle", "Rectangle", Act::Tool(Tool::Rectangle)),
            ("draw-polygon", "Polygon", Act::Tool(Tool::Polygon)),
            ("draw-point", "Point", Act::Tool(Tool::Point)),
            ("draw-solid", "Solid", Act::Tool(Tool::Solid)),
            ("draw-3dface", "3D face", Act::Tool(Tool::Face3d)),
            ("draw-pattern", "Pattern", Act::Tool(Tool::Hatch)),
        ],
    ),
    (
        "Dimmensions",
        &[
            ("dim-linear", "Linear dimmension", Act::Tool(Tool::DimLinear)),
            ("dim-aligned", "Aligned dimmension", Act::Tool(Tool::DimAligned)),
            ("dim-ang3pt", "Angle dimmension", Act::Tool(Tool::DimAngular)),
            ("dim-diameter", "Diameter dimmension", Act::Tool(Tool::DimDiameter)),
            ("dim-radius", "Radius dimmension", Act::Tool(Tool::DimRadius)),
            ("dim-ordinate", "Ordinate dimmension", Act::Tool(Tool::DimOrdinate)),
            ("dim-arc", "Arc dimmension", Act::Tool(Tool::DimArc)),
            ("dim-linear_h", "Horizontal dimmension", Act::Tool(Tool::DimHorizontal)),
            ("dim-linear_v", "Vertical dimmension", Act::Tool(Tool::DimVertical)),
            ("dim-baseline", "Baseline dimmension", Act::Tool(Tool::DimBaseline)),
            ("dim-continue", "Continue dimmension", Act::Tool(Tool::DimContinue)),
        ],
    ),
    (
        "Blocks",
        &[
            ("alter-complex", "Create block", Act::Command("BLOCK")),
            ("draw-pattern", "Pattern", Act::Tool(Tool::Hatch)),
            ("set-sheet-add", "New sheet", Act::Command("NEWSHEET")),
            ("set-viewport", "Viewport", Act::Tool(Tool::Viewport)),
            ("plot-pens", "Plot pens", Act::Command("PLOTPENS")),
            ("document-page-setup", "Drawing settings", Act::Command("DRAWINGSETTINGS")),
        ],
    ),
    (
        "Tools",
        &[
            ("alter-copy", "Copy", Act::Tool(Tool::Copy)),
            ("alter-move", "Move", Act::Tool(Tool::Move)),
            ("alter-delete", "Delete", Act::Tool(Tool::Erase)),
            ("alter-rotate", "Rotate", Act::Tool(Tool::Rotate)),
            ("alter-stretch", "Stretch", Act::Tool(Tool::Stretch)),
            ("alter-scale", "Scale", Act::Tool(Tool::Scale)),
            ("alter-fillet", "Fillet", Act::Tool(Tool::Fillet)),
            ("alter-chamfer", "Chamfler", Act::Tool(Tool::Chamfer)),
            ("alter-explode", "Explode", Act::Tool(Tool::Explode)),
            ("alter-trim", "Trim", Act::Tool(Tool::Trim)),
            ("alter-array", "Array", Act::Tool(Tool::Array)),
            ("alter-break", "Break", Act::Tool(Tool::Break)),
            ("alter-divide", "Divide", Act::Tool(Tool::Divide)),
            ("alter-mirror", "Mirror", Act::Tool(Tool::Mirror)),
            ("alter-offset", "Offset", Act::Tool(Tool::Offset)),
        ],
    ),
    (
        "Inquiry",
        &[
            ("measure-ruler", "Distance measure", Act::Tool(Tool::Ruler)),
            ("measure-protractor", "Angle measure", Act::Tool(Tool::Protractor)),
            ("measure-area", "Area measure", Act::Tool(Tool::Area)),
            ("alter-properties", "Alter properties", Act::Props),
        ],
    ),
];

/// Los snaps de la barra de estado, en el orden de Gambas: ícono, texto al pasar, y el snap si sumi-2d lo tiene
const SNAPS: &[(&str, &str, Option<SnapKind>)] = &[
    ("snap-apparent_intersection", "Snap apparent intersection", None),
    ("snap-center_point", "Snap center", Some(SnapKind::Center)),
    ("snap-end_point", "Snap end point", Some(SnapKind::End)),
    ("snap-geometric_center", "Snap apparent center", None),
    ("snap-insert", "Snap insert point", Some(SnapKind::Node)),
    ("snap-intersection", "Snap intersection", Some(SnapKind::Intersection)),
    ("snap-mid_point", "Snap mid point", Some(SnapKind::Mid)),
    ("snap-nearest", "Snap nearest", Some(SnapKind::Nearest)),
    ("snap-node", "Snap node", Some(SnapKind::Node)),
    ("snap-perpendicular", "Snap perpendicular", Some(SnapKind::Perpendicular)),
    ("snap-quadrant", "Snap quadrant", Some(SnapKind::Quadrant)),
    ("snap-tangent", "Snap tangent", Some(SnapKind::Tangent)),
];

/// El tamaño de los íconos de la barra de herramientas y la paleta, en puntos
const ICON: f32 = 22.0;
/// El de la barra de estado
const SMALL: f32 = 16.0;

/// El nombre corto de las unidades del dibujo (`UiStatus.UnitsName`)
pub fn units_name(units: i32) -> String {
    match units {
        0 => tr("Unitless"),
        1 => tr("in"),
        2 => tr("ft"),
        4 => tr("mm"),
        5 => tr("cm"),
        6 => tr("m"),
        u => format!("{} {u}", tr("Units")),
    }
}

/// Un separador como el de la barra de Gambas: una línea vertical corta
fn sep(ui: &mut egui::Ui) {
    ui.add(egui::Separator::default().vertical().spacing(6.0));
}

impl App {
    /// La barra de herramientas superior (`pnlToolbarTop`)
    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui, zoom_extents: &mut bool) {
        // los botones de la derecha conservan su lugar; el resto toma lo que queda, en dos filas si hace falta
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = egui::vec2(3.0, 3.0);
            let right = 3.0 * (ICON + 8.0) + 12.0 + 64.0;
            let w = (ui.available_width() - right).max(200.0);
            ui.allocate_ui_with_layout(egui::vec2(w, ICON + 8.0), egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                ui.set_max_width(w);
                self.top_bar_left(ui, zoom_extents);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, "help-about", &tr("About this program"), true, false, ICON).clicked() {
                    self.about = Some(crate::infowin::About::default());
                }
                if icons::button(ui, "bug-report", &tr("Report a problem"), true, false, ICON).clicked() {
                    self.manual_report();
                }
                if icons::button(ui, "configure", &tr("Preferences"), true, false, ICON).clicked() {
                    self.open_dialog_named("SETTINGS");
                }
                // el asistente flota sobre el dibujo: esto abre o cierra su ventana
                if ui.add(egui::Button::new(crate::ai::AI_NAME).selected(self.ai.open).min_size(egui::vec2(56.0, ICON + 6.0))).on_hover_text(tr("AI assistant")).clicked() {
                    self.ai.open = !self.ai.open;
                }
            });
        });
    }

    /// La flecha junto a Abrir: los archivos abiertos últimamente (el `MenuButton1` con `mnuFiles` de Gambas)
    fn recent_menu(&mut self, ui: &mut egui::Ui) {
        let (rect, r) = ui.allocate_exact_size(egui::vec2(12.0, ICON + 8.0), egui::Sense::click());
        let r = r.on_hover_text(tr("Recent files"));
        let ink = if r.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
        let c = rect.center();
        ui.painter().add(egui::Shape::convex_polygon(vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 3.0)], ink, egui::Stroke::NONE));
        if r.clicked() {
            self.recent = crate::settings::recent_files();
        }
        let mut chosen = None;
        egui::Popup::menu(&r).show(|ui| {
            if self.recent.is_empty() {
                ui.label(tr("No recent files"));
            }
            for f in &self.recent {
                let p = std::path::Path::new(f);
                let name = p.file_name().map_or(f.clone(), |n| n.to_string_lossy().into_owned());
                let there = p.exists();
                if ui.add_enabled(there, egui::Button::new(name)).on_hover_text(f).on_disabled_hover_text(tr("The file is no longer there")).clicked() {
                    chosen = Some(p.to_path_buf());
                }
            }
        });
        if let Some(p) = chosen {
            self.file_open(&p);
        }
    }

    fn top_bar_left(&mut self, ui: &mut egui::Ui, zoom_extents: &mut bool) {
        {
            let has = self.doc.is_some();
            if icons::button(ui, "document-new", &tr("New"), true, false, ICON).clicked() {
                self.file_new();
            }
            if icons::button(ui, "document-open", &tr("Open (the arrow: recent files)"), true, false, ICON).clicked() {
                self.open_dialog();
            }
            self.recent_menu(ui);
            if icons::button(ui, "document-save", &tr("Save"), has, false, ICON).clicked() {
                self.save(false);
            }
            if icons::button(ui, "document-save-as", &tr("Save as"), has, false, ICON).clicked() {
                self.save(true);
            }
            if icons::button(ui, "document-print", &tr("Print"), has, false, ICON).clicked() {
                self.open_dialog_named("PRINT");
            }
            sep(ui);
            let (undo, redo) = self.doc.as_ref().map_or((false, false), |d| (d.can_undo(), d.can_redo()));
            if icons::button(ui, "edit-undo", &tr("Undo"), undo, false, ICON).clicked() {
                if let Some(d) = self.doc.as_mut() {
                    self.message = d.undo().map_or(tr("Nothing to undo"), |n| format!("{}: {n}", tr("Undone")));
                }
            }
            if icons::button(ui, "edit-redo", &tr("Redo"), redo, false, ICON).clicked() {
                if let Some(d) = self.doc.as_mut() {
                    self.message = d.redo().map_or(tr("Nothing to redo"), |n| format!("{}: {n}", tr("Redone")));
                }
            }
            sep(ui);
            let any = self.doc.as_ref().is_some_and(|d| !d.selection.is_empty());
            let cut_tip = tr("Cut with a base point: select, then click the base point (Enter: none). Ctrl+X cuts without asking");
            if icons::button(ui, "edit-cut", &cut_tip, has, false, ICON).clicked() {
                self.copy_base_start = Some(true);
            }
            let copy_tip = tr("Copy with a base point: select, then click the base point (Enter: none); pasting puts it on the cursor, here or in sumi-designer. Ctrl+C copies without asking");
            let copy = icons::button(ui, "edit-copy", &copy_tip, has, false, ICON);
            if copy.clicked() {
                self.copy_base_start = Some(false);
            }
            // un clic derecho: la selección como tabla, para pegar en una planilla
            copy.context_menu(|ui| {
                if ui.add_enabled(any, egui::Button::new(tr("Copy as table"))).on_hover_text(tr("The selection's data, one row each, to paste in a spreadsheet")).clicked() {
                    if let Some(doc) = self.doc.as_ref() {
                        ui.ctx().copy_text(crate::clipboard::entities_table(&doc.drawing, &doc.selected()));
                        self.message = format!("Copied {} rows", doc.selection.len());
                    }
                }
            });
            if icons::button(ui, "edit-paste", &tr("Paste (Ctrl+V): entities, images or tables from a spreadsheet"), true, false, ICON).clicked() {
                self.paste_clipboard();
            }
            sep(ui);
            if icons::button(ui, "zoom-fit-selection", &tr("Zoom to a defined window"), has, self.zoom_window, ICON).clicked() {
                self.zoom_window = !self.zoom_window;
            }
            if icons::button(ui, "zoom-fit-drawing", &tr("Zoom to view all drawing"), has, false, ICON).clicked() {
                *zoom_extents = true;
            }
            sep(ui);
            if icons::button(ui, "set-levels", &tr("Layer table"), has, false, ICON).clicked() {
                self.open_dialog_named("LAYER");
            }
            self.layer_combo(ui);
            self.current_bar(ui);
            sep(ui);
            self.dim_style_combo(ui);
            if icons::button(ui, "set-dim", &tr("Dimension styles"), has, false, ICON).clicked() {
                self.open_dialog_named("DIMSTYLE");
            }
            sep(ui);
            self.text_bar(ui);
        }
    }

    /// La capa actual (`mbtLayers`): su color y nombre; elegir una también mueve la selección a ella (un paso de
    /// deshacer) y borra la selección, como hace el color.
    fn layer_combo(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_mut() else { return };
        let current = doc.drawing.settings.current_layer.clone();
        let color = doc.drawing.layers.get(&current).map_or(7, |l| l.color);
        let mut chosen = None;
        color_dot(ui, color);
        egui::ComboBox::from_id_salt("current_layer")
            .selected_text(&current)
            .width(84.0)
            .show_ui(ui, |ui| {
                for l in doc.drawing.layers.values() {
                    ui.horizontal(|ui| {
                        color_dot(ui, l.color);
                        if ui.selectable_label(l.name == current, &l.name).clicked() {
                            chosen = Some(l.name.clone());
                        }
                    });
                }
            })
            .response
            .on_hover_text(tr("Current layer"));
        if let Some(name) = chosen {
            doc.drawing.settings.current_layer = name.clone();
            doc.modify_selection("Change layer", |e| e.layer = name.clone());
            doc.selection.clear();
            doc.saved = false;
        }
    }

    /// El estilo de cota actual (`cmbDimStyle`)
    fn dim_style_combo(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_mut() else { return };
        let mut current = doc.drawing.settings.current_dim_style.clone();
        if !doc.drawing.dim_styles.contains_key(&current) {
            current = doc.drawing.dim_styles.keys().next().cloned().unwrap_or_default();
        }
        let before = current.clone();
        egui::ComboBox::from_id_salt("current_dim_style")
            .selected_text(&current)
            .width(80.0)
            .show_ui(ui, |ui| {
                for n in doc.drawing.dim_styles.keys() {
                    ui.selectable_value(&mut current, n.clone(), n);
                }
            })
            .response
            .on_hover_text(tr("Current dimension style"));
        if current != before {
            doc.drawing.settings.current_dim_style = current;
            doc.saved = false;
        }
    }

    /// La paleta de herramientas (`pnlToolbarLeft`): cada grupo enmarcado con su título, cuatro botones por fila
    pub(crate) fn palette(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (title, buttons) in PALETTE {
                egui::Frame::group(ui.style()).inner_margin(4.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| ui.label(tr(title)));
                    egui::Grid::new(("palette", *title)).spacing([2.0, 2.0]).show(ui, |ui| {
                        for (i, (icon, tip, act)) in buttons.iter().enumerate() {
                            if *act == Act::None {
                                icons::missing(ui, icon, &tr(tip), ICON);
                            } else {
                                let enabled = self.doc.is_some() || matches!(act, Act::Props);
                                let on = matches!(act, Act::Tool(t) if *t == self.job.tool && *t != Tool::Select);
                                if icons::button(ui, icon, &tr(tip), enabled, on, ICON).clicked() {
                                    chosen = Some(*act);
                                }
                            }
                            if i % 4 == 3 {
                                ui.end_row();
                            }
                        }
                    });
                });
                ui.add_space(2.0);
            }
        });
        match chosen {
            Some(Act::Tool(t)) => self.start_tool(t),
            Some(Act::Command("NEWSHEET")) => self.new_sheet(),
            Some(Act::Command(c)) => {
                self.open_dialog_named(c);
            }
            Some(Act::Props) => self.side = Side::Props,
            _ => {}
        }
    }

    /// El panel derecho: sus pestañas sobre la ayuda (`TabPanel1`, `txtHelp`)
    pub(crate) fn right_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (side, name) in [(Side::Props, "Props"), (Side::Layers, "Layer"), (Side::Blocks, "Blocks"), (Side::Library, "Library")] {
                tab(ui, &mut self.side, side, &tr(name));
            }
        });
        ui.separator();
        let help_h = (ui.available_height() * 0.3).clamp(120.0, 260.0);
        let top_h = ui.available_height() - help_h - 8.0;
        ui.allocate_ui(egui::vec2(ui.available_width(), top_h), |ui| {
            ui.set_min_height(top_h);
            match self.side {
                Side::Props => self.properties(ui),
                Side::Layers => self.layers(ui),
                Side::Blocks => self.blocks(ui),
                Side::Library => self.library(ui),
            }
        });
        ui.separator();
        ui.strong(tr("Help"));
        let prompt = self.job.prompt(self.mouse.map(|m| m.0), self.zoom);
        let text = if self.zoom_window {
            tr("Drag a window around what you want to see.")
        } else {
            crate::help::help_text(&self.job, &prompt, &self.message)
        };
        egui::Frame::new().fill(theme::FIELD).inner_margin(6.0).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("help").auto_shrink([false, false]).show(ui, |ui| {
                ui.add(egui::Label::new(text).wrap());
            });
        });
    }

    /// La barra de estado (`StatusBar`): las coordenadas del cursor (escritas; la flecha centra la vista allí), las
    /// unidades, los snaps, los interruptores y la ventana de depuración
    pub(crate) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = egui::vec2(2.0, 2.0);
            ui.label(tr("Coord X"));
            let n = self.config.digits_coord as usize;
            let fx = ui.add(egui::TextEdit::singleline(&mut self.coord_x).desired_width(62.0).align(egui::Align2::RIGHT_CENTER)).on_hover_text(tr("Cursor X; type a value and press the arrow to go there"));
            ui.label("Y");
            let fy = ui.add(egui::TextEdit::singleline(&mut self.coord_y).desired_width(62.0).align(egui::Align2::RIGHT_CENTER)).on_hover_text(tr("Cursor Y; type a value and press the arrow to go there"));
            let go = icons::button(ui, "navigate-next", "", true, false, SMALL).on_hover_text(tr("Center the view on these coordinates"));
            let typing = fx.has_focus() || fy.has_focus();
            if go.clicked() || (typing && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                self.go_to();
                go.surrender_focus();
            }
            if !typing && !go.clicked() {
                if let Some(at) = self.cursor_at {
                    self.coord_x = format!("{:.n$}", at.x);
                    self.coord_y = format!("{:.n$}", at.y);
                }
            }
            sep(ui);
            let units = self.doc.as_ref().map(|d| d.drawing.settings.units);
            if let Some(u) = units {
                if ui.button(units_name(u)).on_hover_text(tr("Drawing units: click to change them in the drawing settings")).clicked() {
                    self.open_dialog_named("DRAWINGSETTINGS");
                }
                sep(ui);
            }
            for (icon, tip, kind) in SNAPS {
                let on = kind.is_some_and(|k| self.snap_modes & k.bit() != 0);
                let tip = format!("{}\n{}", tr(tip), tr("F3 turns every snap off and on"));
                match kind {
                    Some(k) => {
                        if icons::button(ui, icon, &tip, true, on, SMALL).clicked() {
                            self.snap_modes ^= k.bit();
                        }
                    }
                    None => {
                        icons::missing(ui, icon, &tip, SMALL);
                    }
                }
            }
            sep(ui);
            if icons::button(ui, "locks-grid", &format!("{}\n{}", tr("Show grid"), tr("F7 turns it on and off; with it on, points fall on it")), true, self.config.grid_on, SMALL).clicked() {
                self.config.grid_on = !self.config.grid_on;
                let _ = self.config.save();
            }
            let mut size = self.config.grid_size;
            let changed = ui.add(egui::DragValue::new(&mut size).speed(0.05).range(0.0001..=1.0e6).min_decimals(2).max_decimals(4)).on_hover_text(tr("Change grid size")).changed();
            if changed {
                self.config.grid_size = size;
                let _ = self.config.save();
            }
            let tip = format!("{}\n{}", tr("Orthogonal drawing"), tr("F8 turns it on and off; Ctrl held turns it on"));
            if icons::button(ui, "locks-ortho", &tip, true, self.ortho, SMALL).clicked() {
                self.ortho = !self.ortho;
            }
            let lwt = self.doc.as_ref().is_some_and(|d| d.drawing.settings.show_line_widths);
            if icons::button(ui, "locks-lwt", &tr("Show true line widths"), self.doc.is_some(), lwt, SMALL).clicked() {
                if let Some(d) = self.doc.as_mut() {
                    // $LWDISPLAY: un ajuste del dibujo, guardado con él
                    d.drawing.settings.show_line_widths = !lwt;
                    d.saved = false;
                }
            }
            if icons::button(ui, "locks-scale", &tr("Show scale bar"), true, self.config.show_scale_bar, SMALL).clicked() {
                self.config.show_scale_bar = !self.config.show_scale_bar;
                if let Err(e) = self.config.save() {
                    self.message = tf("The settings could not be saved: {0}", &[&e]);
                }
            }
            if icons::button(ui, "locks-dyn", &tr("Show dynamic input (F6)"), true, self.config.dyn_input, SMALL).clicked() {
                self.config.dyn_input = !self.config.dyn_input;
                let _ = self.config.save();
            }
            if icons::button(ui, "locks-dxy", &tr("Show dX,dY"), true, self.config.dyn_xy, SMALL).clicked() {
                self.config.dyn_xy = !self.config.dyn_xy;
                let _ = self.config.save();
            }
            sep(ui);
            if icons::button(ui, "debug-run", &tr("Debugging window"), true, self.log_window, SMALL).clicked() {
                self.log_window = !self.log_window;
            }
        });
    }

    /// La flecha junto a las coordenadas (`btnGoTo`): la vista centrada en ellas
    fn go_to(&mut self) {
        let parse = |s: &str| s.trim().replace(',', ".").parse::<f64>().ok();
        let (Some(x), Some(y)) = (parse(&self.coord_x), parse(&self.coord_y)) else { return };
        if let Some(doc) = self.doc.as_mut() {
            if let Some(v) = doc.views.get_mut(&doc.sheet) {
                v.center = DVec2::new(x, y);
            }
        }
    }

    /// Una hoja de papel nueva (Hoja nueva de la paleta, el + de las hojas)
    pub(crate) fn new_sheet(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return };
        let mut dlg = crate::sheetui::SheetDialog::new(&doc.drawing, 0);
        dlg.choose(&doc.drawing, None);
        self.sheet_dialog = Some(dlg);
    }

    /// Junto al cursor (`DrawCursorInfo`): el aviso de lo que se dibuja (caja oscura) y lo que se escribe (caja amarillo
    /// claro, con el cursor parpadeando); la lista de comandos va debajo. `view` es el rectángulo del dibujo.
    pub(crate) fn cursor_boxes(&mut self, ctx: &egui::Context, view: egui::Rect) {
        let at = self.cursor_px.unwrap_or(view.center());
        let mut pos = at + egui::vec2(18.0, 20.0);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("cursor_boxes")));
        let font = egui::FontId::monospace(12.0);
        let mut boxed = |text: String, fill: egui::Color32, ink: egui::Color32| {
            let galley = painter.layout_no_wrap(text, font.clone(), ink);
            let r = egui::Rect::from_min_size(pos, galley.size() + egui::vec2(10.0, 4.0));
            painter.rect(r, 1.0, fill, egui::Stroke::new(1.0, egui::Color32::GRAY), egui::StrokeKind::Inside);
            painter.galley(pos + egui::vec2(5.0, 2.0), galley, ink);
            pos.y += 20.0;
            r
        };
        let mut last = None;
        if crate::help::draws(self.job.tool) && self.job.text.is_none() {
            let prompt = self.job.prompt(self.mouse.map(|m| m.0), self.zoom);
            last = Some(boxed(prompt, theme::TIP_FILL, theme::TIP_TEXT));
        }
        if !self.command.is_empty() {
            let blink = (ctx.input(|i| i.time) * 2.0) as i64 % 2 == 0;
            last = Some(boxed(format!("{}{}", self.command, if blink { "|" } else { " " }), theme::INPUT_FILL, egui::Color32::BLACK));
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        if let Some(r) = last {
            self.completion_list(ctx, r);
        }
    }
}

/// El color de una capa, como un punto antes de su nombre
fn color_dot(ui: &mut egui::Ui, color: i32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 5.0, dialogs::color32(color));
}

/// Una pestaña como las dibuja el escritorio: la elegida en naranja
fn tab<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, value: T, name: &str) {
    let on = *current == value;
    let text = if on { egui::RichText::new(name).color(egui::Color32::WHITE) } else { egui::RichText::new(name) };
    let b = egui::Button::new(text).fill(if on { theme::ACCENT } else { egui::Color32::TRANSPARENT }).corner_radius(2.0);
    let r = ui.add(b);
    if r.clicked() {
        *current = value;
        r.surrender_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_in_the_palette_and_every_icon_built_in() {
        for t in Tool::ALL {
            assert!(PALETTE.iter().flat_map(|(_, b)| b.iter()).any(|(_, _, a)| *a == Act::Tool(t)), "{t:?}");
        }
        for (icon, _, _) in PALETTE.iter().flat_map(|(_, b)| b.iter()) {
            assert!(icons::icon(icon).is_some(), "{icon}");
        }
        for (icon, _, _) in SNAPS {
            assert!(icons::icon(icon).is_some(), "{icon}");
        }
        // lo que abren los comandos de la paleta
        for (_, _, a) in PALETTE.iter().flat_map(|(_, b)| b.iter()) {
            if let Act::Command(c) = a {
                assert!(*c == "NEWSHEET" || crate::completion::DIALOG_COMMANDS.contains(c), "{c}");
            }
        }
        assert_eq!(units_name(4), "mm");
    }
}
