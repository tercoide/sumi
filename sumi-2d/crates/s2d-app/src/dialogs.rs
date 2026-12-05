//! Dialogs and the small editors they share: the colour palette (Gambas' `fColors`), line widths, line types,
//! and the layer manager (`fLayers`).

use egui::{Color32, Ui};
use s2d_core::tables::Layer;
use s2d_core::{color, lineweights, Drawing, Handle};
use crate::i18n::tr;

/// The colour of an AutoCAD index for the screen.
pub fn color32(index: i32) -> Color32 {
    let [r, g, b] = color::rgb(index);
    Color32::from_rgb(r, g, b)
}

/// The name of a colour index: ByBlock, ByLayer or its number (the first 7 by name).
pub fn color_name(index: i32) -> String {
    match index {
        0 => "ByBlock".into(),
        256 => "ByLayer".into(),
        1 => "Red".into(),
        2 => "Yellow".into(),
        3 => "Green".into(),
        4 => "Cyan".into(),
        5 => "Blue".into(),
        6 => "Magenta".into(),
        7 => "White".into(),
        c => c.to_string(),
    }
}

/// A button with the colour that opens the palette: the 255 colours as AutoCAD lays them out, and ByLayer /
/// ByBlock when `by` is true. True when a colour was chosen.
pub fn color_button(ui: &mut Ui, index: &mut i32, by: bool) -> bool {
    let fill = if matches!(*index, 0 | 256) { ui.visuals().widgets.inactive.bg_fill } else { color32(*index) };
    // dark text on light colours
    let light = fill.r() as u32 + fill.g() as u32 + fill.b() as u32 > 380;
    let text = egui::RichText::new(color_name(*index)).color(if light { Color32::BLACK } else { Color32::WHITE });
    let button = egui::Button::new(text).fill(fill).min_size(egui::vec2(70.0, 0.0));
    let mut chosen = None;
    egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(1.0, 1.0);
        let swatch = |ui: &mut Ui, c: i32, chosen: &mut Option<i32>| {
            let size = egui::vec2(14.0, 14.0);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            ui.painter().rect_filled(rect, 0.0, color32(c));
            if response.hovered() {
                ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Inside);
            }
            if response.on_hover_text(color_name(c)).clicked() {
                *chosen = Some(c);
            }
        };
        // 1 to 9, the standard ones
        ui.horizontal(|ui| {
            for c in 1..=9 {
                swatch(ui, c, &mut chosen);
            }
        });
        ui.add_space(4.0);
        // 10 to 249: 24 hues across, 10 shades down (even rows first, as AutoCAD)
        for row in [0, 2, 4, 6, 8, 1, 3, 5, 7, 9] {
            ui.horizontal(|ui| {
                for hue in 0..24 {
                    swatch(ui, 10 + hue * 10 + row, &mut chosen);
                }
            });
        }
        ui.add_space(4.0);
        // the greys
        ui.horizontal(|ui| {
            for c in 250..=255 {
                swatch(ui, c, &mut chosen);
            }
        });
        if by {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(tr("ByLayer")).clicked() {
                    chosen = Some(256);
                }
                if ui.button(tr("ByBlock")).clicked() {
                    chosen = Some(0);
                }
            });
        }
    });
    match chosen {
        Some(c) if c != *index => {
            *index = c;
            true
        }
        _ => false,
    }
}

/// The name of a line width (`Lineweights.Name`).
pub fn width_name(w: i32) -> String {
    match w {
        lineweights::BY_LAYER => "ByLayer".into(),
        lineweights::BY_BLOCK => "ByBlock".into(),
        lineweights::BY_DEFAULT => "Default".into(),
        // several entities with different widths
        i32::MIN => "*varies*".into(),
        w => format!("{:.2} mm", w as f64 / 100.0),
    }
}

/// A list of the standard line widths, with ByLayer and ByBlock when `by` is true. True when changed.
pub fn width_combo(ui: &mut Ui, id: impl egui::AsIdSalt, width: &mut i32, by: bool) -> bool {
    let before = *width;
    egui::ComboBox::from_id_salt(id).selected_text(width_name(*width)).show_ui(ui, |ui| {
        let mut all = vec![];
        if by {
            all.extend([lineweights::BY_LAYER, lineweights::BY_BLOCK]);
        }
        all.push(lineweights::BY_DEFAULT);
        all.extend(lineweights::VALUES);
        for w in all {
            ui.selectable_value(width, w, width_name(w));
        }
    });
    *width != before
}

/// A list of the drawing's line types, with ByLayer and ByBlock when `by` is true. True when changed.
pub fn line_type_combo(ui: &mut Ui, id: impl egui::AsIdSalt, drw: &Drawing, name: &mut String, by: bool) -> bool {
    let before = name.clone();
    egui::ComboBox::from_id_salt(id).selected_text(name.as_str()).show_ui(ui, |ui| {
        if by {
            for n in ["ByLayer", "ByBlock"] {
                ui.selectable_value(name, n.to_uppercase(), n);
            }
        }
        for (n, lt) in &drw.line_types {
            if matches!(n.to_uppercase().as_str(), "BYLAYER" | "BYBLOCK") {
                continue;
            }
            ui.selectable_value(name, n.clone(), n).on_hover_text(&lt.description);
        }
    });
    *name != before
}

// ------------------------------------------------------------------------------------------------ layers

/// One row of the layer manager: the layer as it will be, the name it has in the drawing (None: new).
#[derive(Debug, Clone)]
pub struct LayerRow {
    pub layer: Layer,
    pub original: Option<String>,
    /// To be deleted when accepted
    pub delete: bool,
}

/// The layer manager (`fLayers`): nothing changes in the drawing until Accept.
#[derive(Debug, Clone, Default)]
pub struct LayersDialog {
    pub rows: Vec<LayerRow>,
    /// The current layer's row
    pub current: usize,
    /// The row chosen
    pub chosen: Option<usize>,
    /// The name being typed for a new layer
    pub new_name: String,
    /// The last complaint
    pub message: String,
}

impl LayersDialog {
    pub fn new(drw: &Drawing) -> LayersDialog {
        let rows: Vec<LayerRow> = drw.layers.values().map(|l| LayerRow { layer: l.clone(), original: Some(l.name.clone()), delete: false }).collect();
        let current = rows.iter().position(|r| r.layer.name == drw.settings.current_layer).unwrap_or(0);
        LayersDialog { rows, current, ..Default::default() }
    }

    fn name_taken(&self, name: &str, except: Option<usize>) -> bool {
        self.rows.iter().enumerate().any(|(i, r)| Some(i) != except && r.layer.name == name)
    }

    /// A new layer (`Button1_Click`): visible, white, default width, CONTINUOUS, printable.
    pub fn add(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(tr("Type the new layer's name"));
        }
        if self.name_taken(name, None) {
            return Err(tr("There is already a layer with that name"));
        }
        let layer = Layer {
            handle: Handle(0),
            name: name.to_string(),
            color: 7,
            line_type: "CONTINUOUS".into(),
            line_width: lineweights::BY_DEFAULT,
            visible: true,
            frozen: false,
            locked: false,
            printable: true,
        };
        self.rows.push(LayerRow { layer, original: None, delete: false });
        self.chosen = Some(self.rows.len() - 1);
        Ok(())
    }

    /// Marks or unmarks the row for deleting (`btnEliminar_Click`): not the current layer, nor one in use, nor 0.
    pub fn toggle_delete(&mut self, row: usize, drw: &Drawing) -> Result<(), String> {
        let r = &self.rows[row];
        if row == self.current {
            return Err(tr("The current layer can't be deleted"));
        }
        if r.original.as_deref() == Some("0") {
            return Err(tr("Layer 0 can't be deleted"));
        }
        if r.original.as_ref().is_some_and(|n| drw.layer_in_use(n)) {
            return Err(tr("A layer with entities can't be deleted"));
        }
        self.rows[row].delete = !self.rows[row].delete;
        Ok(())
    }

    /// A new name for the row (`tblLayers_Save`).
    pub fn rename(&mut self, row: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(tr("A layer needs a name"));
        }
        if self.name_taken(name, Some(row)) {
            return Err(tr("There is already a layer with that name"));
        }
        if self.rows[row].original.as_deref() == Some("0") && name != "0" {
            return Err(tr("Layer 0 can't be renamed"));
        }
        self.rows[row].layer.name = name.to_string();
        Ok(())
    }

    /// The layers renamed: (old name, new name).
    pub fn renames(&self) -> Vec<(String, String)> {
        self.rows.iter().filter(|r| !r.delete).filter_map(|r| r.original.clone().filter(|o| *o != r.layer.name).map(|o| (o, r.layer.name.clone()))).collect()
    }

    /// Puts the changes in the drawing (`btnApply_Click`); not undoable, as in Gambas.
    pub fn apply(&self, drw: &mut Drawing) {
        let mut table = indexmap::IndexMap::new();
        for (i, r) in self.rows.iter().enumerate() {
            let mut l = r.layer.clone();
            if let Some(old) = &r.original {
                if r.delete {
                    continue;
                }
                // entities, blocks and the current layer follow the new name
                if *old != l.name {
                    drw.rename_layer(old, &l.name);
                }
                l.handle = drw.layers.get(&l.name).map_or(l.handle, |x| x.handle);
            } else {
                if r.delete {
                    continue;
                }
                l.handle = drw.new_handle();
            }
            if i == self.current {
                drw.settings.current_layer = l.name.clone();
            }
            table.insert(l.name.clone(), l);
        }
        drw.layers = table;
    }

    /// Shows the dialog; returns Some(true) when accepted, Some(false) when cancelled, None while open.
    pub fn show(&mut self, ctx: &egui::Context, drw: &Drawing) -> Option<bool> {
        let mut result = None;
        let mut open = true;
        egui::Window::new(tr("Layers")).open(&mut open).collapsible(false).resizable(true).default_size([720.0, 420.0]).show(ctx, |ui| {
            egui::Panel::bottom("layers_buttons").show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(self.chosen.is_some(), egui::Button::new(tr("Current"))).on_hover_text(tr("Makes this layer the current one")).clicked() {
                        if let Some(c) = self.chosen {
                            if self.rows[c].delete {
                                self.message = tr("That layer is to be deleted");
                            } else {
                                self.current = c;
                            }
                        }
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text(tr("new layer")).desired_width(140.0));
                    if ui.button(tr("New")).on_hover_text(tr("Creates a new layer with this name")).clicked() {
                        match self.add(&self.new_name.clone()) {
                            Ok(()) => {
                                self.new_name.clear();
                                self.message.clear();
                            }
                            Err(m) => self.message = m,
                        }
                    }
                    if ui.add_enabled(self.chosen.is_some(), egui::Button::new(tr("Delete"))).on_hover_text(tr("Marks the layer to be deleted (again: not)")).clicked() {
                        if let Some(c) = self.chosen {
                            self.message = self.toggle_delete(c, drw).err().unwrap_or_default();
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr("Cancel")).clicked() {
                            result = Some(false);
                        }
                        if ui.button(tr("Accept")).on_hover_text(tr("Applies the changes and closes")).clicked() {
                            result = Some(true);
                        }
                    });
                });
                if !self.message.is_empty() {
                    ui.colored_label(Color32::from_rgb(255, 120, 100), &self.message);
                }
            });
            egui::ScrollArea::both().show(ui, |ui| self.table(ui, drw));
        });
        if !open {
            result = Some(false);
        }
        result
    }

    fn table(&mut self, ui: &mut Ui, drw: &Drawing) {
        egui::Grid::new("layers_table").striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
            for title in ["Name", "On", "Frozen", "Locked", "Colour", "Width", "Line type", "Print"] {
                ui.strong(title);
            }
            ui.end_row();
            for i in 0..self.rows.len() {
                let chosen = self.chosen == Some(i);
                let mut name = self.rows[i].layer.name.clone();
                let mut text = egui::TextEdit::singleline(&mut name).desired_width(200.0);
                if i == self.current {
                    text = text.font(egui::TextStyle::Heading);
                }
                let response = ui.add_sized([200.0, 22.0], text);
                if response.gained_focus() || response.clicked() {
                    self.chosen = Some(i);
                }
                if response.changed() {
                    match self.rename(i, &name) {
                        Ok(()) => self.message.clear(),
                        Err(m) => self.message = m,
                    }
                }
                let r = &mut self.rows[i];
                if r.delete {
                    ui.painter().line_segment([response.rect.left_center(), response.rect.right_center()], egui::Stroke::new(2.0, Color32::RED));
                }
                if chosen {
                    ui.painter().rect_stroke(response.rect.expand(2.0), 2.0, egui::Stroke::new(1.0, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
                }
                let mut touched = ui.checkbox(&mut r.layer.visible, "").changed();
                touched |= ui.checkbox(&mut r.layer.frozen, "").changed();
                touched |= ui.checkbox(&mut r.layer.locked, "").changed();
                touched |= color_button(ui, &mut r.layer.color, false);
                touched |= width_combo(ui, ("layer_width", i), &mut r.layer.line_width, false);
                touched |= line_type_combo(ui, ("layer_lt", i), drw, &mut r.layer.line_type, false);
                touched |= ui.checkbox(&mut r.layer.printable, "").changed();
                if touched {
                    self.chosen = Some(i);
                }
                ui.end_row();
            }
        });
        if self.rows.get(self.current).is_some_and(|r| !r.layer.visible) {
            ui.label(tr("The current layer is off: what you draw won't show."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use s2d_core::entity::Line;
    use s2d_core::{Entity, EntityKind};

    #[test]
    fn layers_added_renamed_and_deleted() {
        let mut drw = Drawing::blank();
        let mut dlg = LayersDialog::new(&drw);
        dlg.add("Walls").unwrap();
        dlg.add("Doors").unwrap();
        assert!(dlg.add("Walls").is_err());
        dlg.apply(&mut drw);
        assert!(drw.layers.contains_key("Walls") && drw.layers.contains_key("Doors"));
        // an entity on Walls
        let model = drw.sheets[0].block.clone();
        let h = drw.new_handle();
        let kind = EntityKind::Line(Line { start: DVec3::ZERO, end: DVec3::X });
        let e = Entity { handle: h, layer: "Walls".into(), color: 256, line_width: -1, line_type: "BYLAYER".into(), line_type_scale: 1.0, paper_space: false, visible: true, extrusion: DVec3::Z, kind };
        drw.blocks.get_mut(&model).unwrap().entities.insert(h, e);

        let mut dlg = LayersDialog::new(&drw);
        let walls = dlg.rows.iter().position(|r| r.layer.name == "Walls").unwrap();
        let doors = dlg.rows.iter().position(|r| r.layer.name == "Doors").unwrap();
        assert!(dlg.toggle_delete(walls, &drw).is_err(), "it has an entity");
        assert!(dlg.toggle_delete(dlg.current, &drw).is_err(), "the current one");
        dlg.toggle_delete(doors, &drw).unwrap();
        assert!(dlg.rename(walls, "0").is_err());
        dlg.rename(walls, "Muros").unwrap();
        dlg.rows[walls].layer.color = 1;
        dlg.current = walls;
        dlg.apply(&mut drw);
        assert!(!drw.layers.contains_key("Doors") && !drw.layers.contains_key("Walls"));
        assert_eq!(drw.layers["Muros"].color, 1);
        assert_eq!(drw.settings.current_layer, "Muros");
        assert_eq!(drw.blocks[&model].entities[&h].layer, "Muros");
    }
}
