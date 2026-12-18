//! El diálogo de hojas (el `fSheet` de Gambas): una hoja de papel nueva, o el nombre, tamaño de papel y colores de una hoja de papel.

use eframe::egui;
use s2d_core::{sheets, Drawing};

use crate::printing::PAPERS;
use crate::i18n::tr;

/// Lo que hizo el diálogo.
pub enum SheetAction {
    /// Una hoja nueva, por su índice: se muestra de inmediato
    Created(usize),
    /// La hoja cambió
    Saved,
    Close,
}

// El estado del diálogo: la hoja que se cambia, su nombre, el papel, la orientación, el tamaño y el estilo de color.
pub struct SheetDialog {
    /// La hoja de papel que se cambia; None: una nueva
    pub sheet: Option<usize>,
    pub name: String,
    /// Índice en PAPERS, o None: tamaño propio
    pub paper: Option<usize>,
    pub landscape: bool,
    /// El papel como se ve la hoja, en mm
    pub width: f64,
    pub height: f64,
    /// 0 monocromo, 1 grises, 2 color
    pub color_style: i32,
    pub message: String,
}

impl SheetDialog {
    /// Se abre en la hoja que se muestra cuando es de papel, si no en una nueva (`Form_Open`).
    pub fn new(drw: &Drawing, shown: usize) -> SheetDialog {
        let mut d = SheetDialog { sheet: None, name: String::new(), paper: Some(3), landscape: true, width: 420.0, height: 297.0, color_style: drw.settings.plot_color_style, message: String::new() };
        if drw.sheets.get(shown).is_some_and(|s| !s.is_model) {
            d.choose(drw, Some(shown));
        }
        d
    }

    /// Muestra los valores de una hoja, o borra el nombre para una nueva (`cmbSheets_Click`, `ShowSheet`).
    pub fn choose(&mut self, drw: &Drawing, sheet: Option<usize>) {
        self.sheet = sheet;
        self.message.clear();
        let Some(s) = sheet.and_then(|i| drw.sheets.get(i)) else {
            self.name.clear();
            return;
        };
        self.name = s.name.clone();
        let (w, h) = (if s.paper_width > 0.0 { s.paper_width } else { 420.0 }, if s.paper_height > 0.0 { s.paper_height } else { 297.0 });
        // el papel como lo nombra el archivo (ajustes de trazado 4), cuando es uno de los nuestros
        let file_name = s.plot_settings.iter().find(|(c, _)| *c == 4).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        let by_name = PAPERS.iter().position(|p| file_name.eq_ignore_ascii_case(p.0));
        // si no, uno de los nuestros de ese tamaño, de cualquier orientación
        let by_size = PAPERS.iter().position(|p| ((p.1 - w).abs() < 0.5 && (p.2 - h).abs() < 0.5) || ((p.1 - h).abs() < 0.5 && (p.2 - w).abs() < 0.5));
        self.paper = by_name.or(by_size);
        self.landscape = w > h;
        self.width = (w * 10.0).round() / 10.0;
        self.height = (h * 10.0).round() / 10.0;
        self.paper_size();
    }

    /// Un papel estándar fija ancho y alto según la orientación (`cmbPaperSize_Click`).
    fn paper_size(&mut self) {
        if let Some(i) = self.paper {
            let (short, long) = (PAPERS[i].1, PAPERS[i].2);
            (self.width, self.height) = if self.landscape { (long, short) } else { (short, long) };
        }
    }

    // El nombre del papel estándar elegido ("" si es de tamaño propio).
    fn paper_name(&self) -> &'static str {
        self.paper.map_or("", |i| PAPERS[i].0)
    }

    /// Crear: una hoja nueva con un nombre libre (`btnCreate_Click`).
    fn create(&mut self, drw: &mut Drawing) -> Option<SheetAction> {
        if !(self.width > 0.0 && self.height > 0.0) {
            self.message = tr("The paper size is not valid");
            return None;
        }
        let name = sheets::free_name(drw, &self.name);
        let i = sheets::new_sheet(drw, &name, self.width, self.height);
        drw.settings.plot_color_style = self.color_style;
        Some(SheetAction::Created(i))
    }

    /// Guardar: el nombre, papel y colores de la hoja (`btnSave_Click`).
    fn save(&mut self, drw: &mut Drawing) -> Option<SheetAction> {
        let i = self.sheet?;
        match sheets::change_sheet(drw, i, &self.name, self.width, self.height, self.paper_name()) {
            Ok(()) => {
                drw.settings.plot_color_style = self.color_style;
                Some(SheetAction::Saved)
            }
            Err(e) => {
                self.message = e;
                None
            }
        }
    }

    // La ventana: lista de hojas, nombre, papel, orientación, tamaño propio, colores y los botones Crear / Guardar / Cancelar.
    pub fn show(&mut self, ctx: &egui::Context, drw: &mut Drawing) -> Option<SheetAction> {
        let mut action = None;
        let mut open = true;
        egui::Window::new(tr("Sheets")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            egui::Grid::new("sheet_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label(tr("Sheet:"));
                let shown = self.sheet.and_then(|i| drw.sheets.get(i)).map_or("(new sheet)".to_string(), |s| s.name.clone());
                let mut chosen = self.sheet;
                egui::ComboBox::from_id_salt("sheet_which").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, tr("(new sheet)"));
                    for (i, s) in drw.sheets.iter().enumerate().filter(|(_, s)| !s.is_model) {
                        ui.selectable_value(&mut chosen, Some(i), &s.name);
                    }
                });
                if chosen != self.sheet {
                    self.choose(drw, chosen);
                }
                ui.end_row();

                ui.label(tr("Sheet name:"));
                ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(220.0).hint_text(if self.sheet.is_none() { "SheetN" } else { "" }));
                ui.end_row();

                ui.label(tr("Paper size"));
                let text = self.paper.map_or("Custom size in mm".to_string(), |i| format!("{} {}mm X {}mm", PAPERS[i].0, PAPERS[i].1, PAPERS[i].2));
                let mut paper = self.paper;
                egui::ComboBox::from_id_salt("sheet_paper").selected_text(text).width(220.0).show_ui(ui, |ui| {
                    for (i, p) in PAPERS.iter().enumerate() {
                        ui.selectable_value(&mut paper, Some(i), format!("{} {}mm X {}mm", p.0, p.1, p.2));
                    }
                    ui.selectable_value(&mut paper, None, tr("Custom size in mm"));
                });
                if paper != self.paper {
                    self.paper = paper;
                    self.paper_size();
                }
                ui.end_row();

                ui.label("");
                ui.horizontal(|ui| {
                    let before = self.landscape;
                    ui.radio_value(&mut self.landscape, false, tr("Portrait"));
                    ui.radio_value(&mut self.landscape, true, tr("Landscape"));
                    if before != self.landscape {
                        if self.paper.is_some() {
                            self.paper_size();
                        } else {
                            std::mem::swap(&mut self.width, &mut self.height);
                        }
                    }
                });
                ui.end_row();

                let custom = self.paper.is_none();
                ui.add_enabled(custom, egui::Label::new(tr("Width")));
                ui.add_enabled(custom, egui::DragValue::new(&mut self.width).range(1.0..=100000.0).suffix(" mm"));
                ui.end_row();
                ui.add_enabled(custom, egui::Label::new(tr("Height")));
                ui.add_enabled(custom, egui::DragValue::new(&mut self.height).range(1.0..=100000.0).suffix(" mm"));
                ui.end_row();

                ui.label(tr("Colors"));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.color_style, 0, tr("Monochrome"));
                    ui.radio_value(&mut self.color_style, 1, tr("Gray scale"));
                    ui.radio_value(&mut self.color_style, 2, tr("Color"));
                });
                ui.end_row();
            });
            if !self.message.is_empty() {
                ui.colored_label(ui.visuals().warn_fg_color, &self.message);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(self.sheet.is_none(), egui::Button::new(tr("Create"))).clicked() {
                    action = self.create(drw);
                }
                if ui.add_enabled(self.sheet.is_some(), egui::Button::new(tr("Save"))).clicked() {
                    action = self.save(drw);
                }
                if ui.button(tr("Cancel")).clicked() {
                    action = Some(SheetAction::Close);
                }
            });
        });
        if !open {
            action = Some(SheetAction::Close);
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_then_changed() {
        let mut drw = Drawing::blank();
        let mut d = SheetDialog::new(&drw, 0);
        assert_eq!((d.sheet, d.width, d.height), (None, 420.0, 297.0));
        let Some(SheetAction::Created(i)) = d.create(&mut drw) else { panic!() };
        assert_eq!(drw.sheets[i].name, "Sheet1");

        let mut d = SheetDialog::new(&drw, i);
        assert_eq!((d.sheet, d.paper, d.landscape), (Some(i), Some(3), true));
        d.landscape = false;
        d.paper = Some(4);
        d.paper_size();
        d.name = "Plan".into();
        assert!(matches!(d.save(&mut drw), Some(SheetAction::Saved)));
        assert_eq!((drw.sheets[i].name.as_str(), drw.sheets[i].paper_width, drw.sheets[i].paper_height), ("Plan", 210.0, 297.0));

        d.name = "Model".into();
        assert!(d.save(&mut drw).is_none());
        assert!(!d.message.is_empty());
    }
}
