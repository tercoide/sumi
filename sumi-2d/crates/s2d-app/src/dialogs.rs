//! Diálogos y los pequeños editores que comparten: la paleta de colores (el `fColors` de Gambas), anchos de línea,
//! tipos de línea, y el administrador de capas (`fLayers`).

use egui::{Color32, Ui};
use s2d_core::tables::Layer;
use s2d_core::{color, lineweights, Drawing, Handle};
use crate::i18n::tr;

/// El color de un índice de AutoCAD para la pantalla.
pub fn color32(index: i32) -> Color32 {
    let [r, g, b] = color::rgb(index);
    Color32::from_rgb(r, g, b)
}

/// El nombre de un índice de color: PorBloque, PorCapa o su número (los primeros 7 por nombre).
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

/// Un botón con el color que abre la paleta: los 255 colores como los dispone AutoCAD, y PorCapa / PorBloque cuando
/// `by` es verdadero. Verdadero cuando se eligió un color.
pub fn color_button(ui: &mut Ui, index: &mut i32, by: bool) -> bool {
    let fill = if matches!(*index, 0 | 256) { ui.visuals().widgets.inactive.bg_fill } else { color32(*index) };
    // texto oscuro sobre los colores claros
    let light = fill.r() as u32 + fill.g() as u32 + fill.b() as u32 > 380;
    let text = egui::RichText::new(color_name(*index)).color(if light { Color32::BLACK } else { Color32::WHITE });
    let button = egui::Button::new(text).fill(fill).min_size(egui::vec2(70.0, 0.0));
    let mut chosen = None;
    egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(1.0, 1.0);
        // una muestra de color cuadrada: se resalta bajo el mouse y al pulsarla elige el color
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
        // del 1 al 9, los estándar
        ui.horizontal(|ui| {
            for c in 1..=9 {
                swatch(ui, c, &mut chosen);
            }
        });
        ui.add_space(4.0);
        // del 10 al 249: 24 tonos a lo ancho, 10 matices hacia abajo (primero las filas pares, como AutoCAD)
        for row in [0, 2, 4, 6, 8, 1, 3, 5, 7, 9] {
            ui.horizontal(|ui| {
                for hue in 0..24 {
                    swatch(ui, 10 + hue * 10 + row, &mut chosen);
                }
            });
        }
        ui.add_space(4.0);
        // los grises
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

/// El nombre de un ancho de línea (`Lineweights.Name`).
pub fn width_name(w: i32) -> String {
    match w {
        lineweights::BY_LAYER => "ByLayer".into(),
        lineweights::BY_BLOCK => "ByBlock".into(),
        lineweights::BY_DEFAULT => "Default".into(),
        // varias entidades con anchos distintos
        i32::MIN => "*varies*".into(),
        w => format!("{:.2} mm", w as f64 / 100.0),
    }
}

/// Una lista de los anchos de línea estándar, con PorCapa y PorBloque cuando `by` es verdadero. Verdadero si cambió.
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

/// Una lista de los tipos de línea del dibujo, con PorCapa y PorBloque cuando `by` es verdadero. Verdadero si cambió.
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

// ------------------------------------------------------------------------------------------------ capas

/// Una fila del administrador de capas: la capa como quedará, el nombre que tiene en el dibujo (None: nueva).
#[derive(Debug, Clone)]
pub struct LayerRow {
    pub layer: Layer,
    pub original: Option<String>,
    /// Se borrará al aceptar
    pub delete: bool,
}

/// El administrador de capas (`fLayers`): nada cambia en el dibujo hasta Aceptar.
#[derive(Debug, Clone, Default)]
pub struct LayersDialog {
    pub rows: Vec<LayerRow>,
    /// La fila de la capa actual
    pub current: usize,
    /// La fila elegida
    pub chosen: Option<usize>,
    /// El nombre que se escribe para una capa nueva
    pub new_name: String,
    /// La última queja
    pub message: String,
}

impl LayersDialog {
    // El administrador parte de una copia de las capas del dibujo; la capa actual es la de la configuración.
    pub fn new(drw: &Drawing) -> LayersDialog {
        let rows: Vec<LayerRow> = drw.layers.values().map(|l| LayerRow { layer: l.clone(), original: Some(l.name.clone()), delete: false }).collect();
        let current = rows.iter().position(|r| r.layer.name == drw.settings.current_layer).unwrap_or(0);
        LayersDialog { rows, current, ..Default::default() }
    }

    // Si otra fila (distinta de `except`) ya tiene ese nombre.
    fn name_taken(&self, name: &str, except: Option<usize>) -> bool {
        self.rows.iter().enumerate().any(|(i, r)| Some(i) != except && r.layer.name == name)
    }

    /// Una capa nueva (`Button1_Click`): visible, blanca, ancho por omisión, CONTINUOUS, imprimible.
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

    /// Marca o desmarca la fila para borrar (`btnEliminar_Click`): no la capa actual, ni una en uso, ni la 0.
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

    /// Un nombre nuevo para la fila (`tblLayers_Save`).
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

    /// Las capas renombradas: (nombre viejo, nombre nuevo).
    pub fn renames(&self) -> Vec<(String, String)> {
        self.rows.iter().filter(|r| !r.delete).filter_map(|r| r.original.clone().filter(|o| *o != r.layer.name).map(|o| (o, r.layer.name.clone()))).collect()
    }

    /// Pone los cambios en el dibujo (`btnApply_Click`); no se puede deshacer, como en Gambas.
    pub fn apply(&self, drw: &mut Drawing) {
        let mut table = indexmap::IndexMap::new();
        for (i, r) in self.rows.iter().enumerate() {
            let mut l = r.layer.clone();
            if let Some(old) = &r.original {
                if r.delete {
                    continue;
                }
                // las entidades, bloques y la capa actual siguen el nombre nuevo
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

    /// Muestra el diálogo; devuelve Some(true) al aceptar, Some(false) al cancelar, None mientras está abierto.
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

    // La tabla de capas: nombre editable y casillas Encendida, Congelada, Bloqueada, Imprimible, color, ancho y tipo de línea.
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
        // una entidad en Muros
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
