//! El diálogo de plumas de trazado (el `FPlotPens` de Gambas): el ancho de pluma en mm de cada color CAD, editado sobre
//! una copia; OK la pasa al dibujo.

use egui::Ui;
use s2d_core::plot_pens;

use crate::dialogs;
use crate::i18n::tr;

// El diálogo: los 256 anchos, el archivo de origen, el texto de cada fila y el último mensaje de error.
pub struct PensDialog {
    /// 256 anchos, 0 = el propio de la entidad
    pub pens: Vec<f64>,
    /// De dónde vinieron
    pub file: String,
    /// Lo que muestra la caja de cada fila mientras se edita
    texts: Vec<String>,
    message: String,
}

impl PensDialog {
    pub fn new(pens: &[f64], file: &str) -> PensDialog {
        let mut pens = pens.to_vec();
        pens.resize(256, 0.0);
        let texts = pens.iter().map(|f| shown(*f)).collect();
        PensDialog { pens, file: file.to_string(), texts, message: String::new() }
    }

    /// Toma lo que se escribió en la fila `color` (`tvPens_Save`): vacío es sin pluma; con coma o punto, de 0 a 10 mm.
    pub fn set_text(&mut self, color: usize, text: &str) -> Result<(), String> {
        let t = text.trim();
        if t.is_empty() {
            self.pens[color] = 0.0;
        } else {
            match t.replace(',', ".").parse::<f64>() {
                Ok(f) if (0.0..=10.0).contains(&f) => self.pens[color] = f,
                _ => {
                    self.texts[color] = shown(self.pens[color]);
                    return Err(tr("Enter the pen width in mm, for example 0.35"));
                }
            }
        }
        self.texts[color] = shown(self.pens[color]);
        Ok(())
    }

    /// Lee un .ctb de AutoCAD (`btnLoad_Click`).
    pub fn load(&mut self, path: &std::path::Path) -> Result<(), String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let pens = plot_pens::load_ctb(&data).map_err(|e| format!("Could not read the pen table\n{e}"))?;
        *self = PensDialog::new(&pens, &path.to_string_lossy());
        Ok(())
    }

    /// Sin plumas (`btnClear_Click`).
    pub fn clear(&mut self) {
        *self = PensDialog::new(&[], "");
    }

    /// Las plumas para el dibujo: vacío cuando no hay ninguna.
    pub fn result(&self) -> Vec<f64> {
        if plot_pens::has_pens(&self.pens) { self.pens.clone() } else { vec![] }
    }

    /// Some(true) con OK, Some(false) con Cancelar, None mientras está abierto.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        let mut answer = None;
        let mut open = true;
        egui::Window::new(tr("Plot pens")).open(&mut open).collapsible(false).resizable(false).default_height(520.0).show(ctx, |ui| {
            ui.label(tr("Pen width used to print each color. Empty: the entity's own lineweight."));
            ui.separator();
            self.table(ui);
            if !self.file.is_empty() {
                let name = std::path::Path::new(&self.file).file_name().map_or(self.file.clone(), |n| n.to_string_lossy().to_string());
                ui.label(format!("Loaded from {name}"));
            }
            if !self.message.is_empty() {
                ui.colored_label(egui::Color32::from_rgb(255, 120, 100), &self.message);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(tr("Load AutoCAD pens (.ctb)…")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_title("Load AutoCAD pen table").add_filter("AutoCAD color dependent plot styles", &["ctb", "CTB"]).pick_file() {
                        if let Err(e) = self.load(&p) {
                            self.message = e;
                        }
                    }
                }
                if ui.button(tr("Clear")).clicked() {
                    self.clear();
                }
                if ui.button(tr("Ok")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if !open {
            answer = Some(false);
        }
        answer
    }

    /// Los 255 colores: número, muestra, ancho.
    fn table(&mut self, ui: &mut Ui) {
        let row_height = ui.spacing().interact_size.y + 2.0;
        ui.horizontal(|ui| {
            ui.add_sized([40.0, 16.0], egui::Label::new(egui::RichText::new(tr("Color")).strong()));
            ui.add_space(48.0);
            ui.label(egui::RichText::new(tr("Pen (mm)")).strong());
        });
        egui::ScrollArea::vertical().max_height(400.0).show_rows(ui, row_height, 255, |ui, rows| {
            for row in rows {
                let color = row + 1;
                ui.horizontal(|ui| {
                    ui.add_sized([40.0, 16.0], egui::Label::new(color.to_string()));
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 16.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, dialogs::color32(color as i32));
                    let r = ui.add(egui::TextEdit::singleline(&mut self.texts[color]).desired_width(70.0).align(egui::Align2::RIGHT_CENTER));
                    if r.lost_focus() {
                        let text = self.texts[color].clone();
                        self.message = self.set_text(color, &text).err().unwrap_or_default();
                    }
                });
            }
        });
    }
}

/// Un ancho como lo muestra la tabla: dos decimales, vacío si no hay.
fn shown(f: f64) -> String {
    if f > 0.0 { format!("{f:.2}") } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_typed_and_cleared() {
        let mut d = PensDialog::new(&[], "");
        assert!(d.result().is_empty());
        d.set_text(1, "0,35").unwrap();
        d.set_text(7, " 0.5 ").unwrap();
        assert!(d.set_text(2, "11").is_err());
        assert!(d.set_text(3, "abc").is_err());
        assert_eq!((d.pens[1], d.pens[2], d.pens[7]), (0.35, 0.0, 0.5));
        assert_eq!(d.texts[1], "0.35");
        let pens = d.result();
        assert_eq!(pens.len(), 256);
        d.set_text(1, "").unwrap();
        d.clear();
        assert!(d.result().is_empty());
    }
}
