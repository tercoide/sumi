//! El diálogo de impresión (el `fPrint` de Gambas con `fPrintPreview`): un archivo PDF o una impresora, el papel, la
//! escala, qué imprimir, dónde va en la página, los colores y las plumas. Una hoja de papel imprime 1:1 en su propio
//! tamaño. Una impresora recibe el PDF por `lp` (CUPS), cuyas impresoras lista `lpstat`.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::printstyles;

use egui::{Color32, Ui};
use glam::DVec2;
use s2d_core::print::{self, Area, Page, Placing, PrintStyle};
use crate::i18n::{tf, tr};

/// La lista de papeles de Gambas: nombre y tamaño en mm (vertical)
pub const PAPERS: [(&str, f64, f64); 6] = [("A0", 841.0, 1189.0), ("A1", 594.0, 841.0), ("A2", 420.0, 594.0), ("A3", 297.0, 420.0), ("A4", 210.0, 297.0), ("A5", 148.0, 210.0)];

/// Las escalas de Gambas: papel : dibujo
const SCALES: [(f64, f64); 15] =
    [(1000.0, 1.0), (200.0, 1.0), (100.0, 1.0), (75.0, 1.0), (50.0, 1.0), (20.0, 1.0), (10.0, 1.0), (1.0, 1.0), (1.0, 10.0), (1.0, 20.0), (1.0, 50.0), (1.0, 75.0), (1.0, 100.0), (1.0, 200.0), (1.0, 1000.0)];

/// Qué imprimir del Modelo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AreaKind {
    All,
    /// Lo que muestra la vista
    View,
    /// Una ventana elegida en el dibujo
    Window,
}

/// Lo que el diálogo pide a la aplicación.
#[derive(Debug, PartialEq)]
pub enum PrintAction {
    /// Imprimir (o guardar el PDF) y cerrar
    Print,
    /// Elegir en el dibujo la ventana a imprimir
    PickWindow,
    PlotPens,
    Close,
}

/// Con qué imprime una hoja de papel, calculado por la aplicación (la caja y unidades de la hoja, su propia vista).
#[derive(Debug, Clone, Copy)]
pub struct SheetInfo {
    pub index: usize,
    pub sheet_box: (DVec2, DVec2),
    pub mm_per_unit: f64,
    pub frame: Option<s2d_core::Handle>,
}

pub struct PrintDialog {
    /// "" = archivo PDF, si no el nombre de una impresora
    pub printer: String,
    pub printers: Vec<String>,
    /// Índice en PAPERS, o None: tamaño propio
    pub paper: Option<usize>,
    /// Tamaño propio en mm (como se imprime)
    pub size: DVec2,
    pub landscape: bool,
    pub fit: bool,
    pub paper_units: f64,
    pub drawing_units: f64,
    pub area: AreaKind,
    /// Las esquinas de la vista cuando se abrió el diálogo, y la ventana elegida
    pub view: (DVec2, DVec2),
    pub window: Option<(DVec2, DVec2)>,
    /// 0 centrado, 1 arriba a la izquierda, 2 propio
    pub placing: usize,
    pub left: f64,
    pub top: f64,
    /// 0 negro, 1 grises, 2 color (el del dibujo, como Gambas: uno para las hojas de papel y la impresión)
    pub color_style: i32,
    /// None: el Modelo; Some: una hoja de papel
    pub sheet: Option<SheetInfo>,
    pub preview: bool,
    /// La última página mostrada y de qué se hizo (estilo, colores, hoja, la revisión del dibujo)
    preview_page: Option<(String, Result<Page, String>)>,
    pub message: String,
    /// Los estilos de impresión con nombre, su carpeta, el elegido, el nombre para uno nuevo, y si uno existente está
    /// por reemplazarse
    pub styles: Vec<printstyles::Style>,
    pub style_dir: std::path::PathBuf,
    pub style_chosen: String,
    pub new_style: String,
    pub overwrite: bool,
}

// El estado del diálogo se guarda en el trazado del Modelo (`save_to` / `load_from`), así lo elegido se conserva con el dibujo.
impl PrintDialog {
    pub fn new(color_style: i32, view: (DVec2, DVec2), sheet: Option<SheetInfo>) -> PrintDialog {
        PrintDialog {
            printer: String::new(),
            printers: printers(),
            paper: Some(3),
            size: DVec2::new(420.0, 297.0),
            landscape: true,
            fit: true,
            paper_units: 1.0,
            drawing_units: 1.0,
            area: AreaKind::All,
            view,
            window: None,
            placing: 0,
            left: 0.0,
            top: 0.0,
            color_style,
            sheet,
            preview: false,
            preview_page: None,
            message: String::new(),
            styles: Vec::new(),
            style_dir: std::path::PathBuf::new(),
            style_chosen: String::new(),
            new_style: String::new(),
            overwrite: false,
        }
    }

    /// Guarda las elecciones del diálogo en los ajustes de trazado del Modelo, como las guarda Gambas en el PrintStyle
    /// de su hoja (`SetStyle`; escrito como lo hace `objLayout.SaveDxf`): nombre y tamaño del papel (4, 44, 45),
    /// desplazamientos (46, 47), el área y su ventana (74: 0 todo, 1 vista, 2 ventana; 48, 49, 140, 141), escala (142
    /// dibujo, 143 papel); y, para AutoCAD, ajustar o no (75: 0 ajustar, 16 una escala) y centrado (70 & 4).
    pub fn save_to(&self, rec: &mut s2d_core::RawRecord) {
        use s2d_core::sheets::set_code;
        let size = self.page_size();
        if rec.is_empty() {
            *rec = s2d_core::sheets::default_plot_settings(size.x, size.y, true);
        }
        let paper_name = self.paper.map_or("Custom size in mm".to_string(), |i| format!("{} {}mm X {}mm", PAPERS[i].0, PAPERS[i].1, PAPERS[i].2));
        set_code(rec, 4, paper_name);
        set_code(rec, 44, size.x.to_string());
        set_code(rec, 45, size.y.to_string());
        set_code(rec, 46, self.left.to_string());
        set_code(rec, 47, self.top.to_string());
        let (area, (a, b)) = match self.area {
            AreaKind::All => (0, (DVec2::ZERO, DVec2::ZERO)),
            AreaKind::View => (1, self.view),
            AreaKind::Window => (2, self.window.unwrap_or_default()),
        };
        set_code(rec, 74, area.to_string());
        set_code(rec, 48, a.x.to_string());
        set_code(rec, 49, a.y.to_string());
        set_code(rec, 140, b.x.to_string());
        set_code(rec, 141, b.y.to_string());
        set_code(rec, 142, self.drawing_units.to_string());
        set_code(rec, 143, self.paper_units.to_string());
        set_code(rec, 75, (if self.fit { "0" } else { "16" }).to_string());
        let flags: i32 = s2d_core::sheets::code(rec, 70).trim().parse().unwrap_or(0);
        set_code(rec, 70, (if self.placing == 0 { flags | 4 } else { flags & !4 }).to_string());
    }

    /// Recupera las elecciones guardadas por `save_to` (o las de un archivo); un registro sin tamaño de papel no cambia nada.
    pub fn load_from(&mut self, rec: &s2d_core::RawRecord) {
        use s2d_core::sheets::code;
        let num = |c: i32| code(rec, c).trim().parse::<f64>().ok();
        let (Some(w), Some(h)) = (num(44), num(45)) else { return };
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let first = code(rec, 4).split_whitespace().next().unwrap_or("").to_string();
        self.paper = PAPERS.iter().position(|p| p.0.eq_ignore_ascii_case(&first));
        self.landscape = w > h;
        if self.paper.is_none() {
            self.size = DVec2::new(w, h);
        }
        self.left = num(46).unwrap_or(0.0);
        self.top = num(47).unwrap_or(0.0);
        let (d, p) = (num(142).unwrap_or(1.0), num(143).unwrap_or(1.0));
        if d > 0.0 && p > 0.0 {
            self.drawing_units = d;
            self.paper_units = p;
        }
        self.fit = code(rec, 75).trim() == "0";
        let centred = code(rec, 70).trim().parse::<i32>().unwrap_or(0) & 4 != 0;
        self.placing = if centred { 0 } else if self.left != 0.0 || self.top != 0.0 { 2 } else { 1 };
        let window = (DVec2::new(num(48).unwrap_or(0.0), num(49).unwrap_or(0.0)), DVec2::new(num(140).unwrap_or(0.0), num(141).unwrap_or(0.0)));
        self.area = match code(rec, 74).trim() {
            "1" => AreaKind::View,
            "2" if window.0 != window.1 => {
                self.window = Some(window);
                AreaKind::Window
            }
            _ => AreaKind::All,
        };
    }

    /// El tamaño de la página en mm como se imprime.
    pub fn page_size(&self) -> DVec2 {
        let s = match self.paper {
            Some(i) => DVec2::new(PAPERS[i].1, PAPERS[i].2),
            None => return self.size,
        };
        if self.landscape { DVec2::new(s.y, s.x) } else { s }
    }

    /// El estilo de impresión del Modelo que muestra el diálogo (`SetStyle`).
    pub fn style(&self) -> PrintStyle {
        let area = match self.area {
            AreaKind::All => Area::All,
            AreaKind::View => Area::Window(self.view.0, self.view.1),
            AreaKind::Window => self.window.map_or(Area::All, |(a, b)| Area::Window(a, b)),
        };
        let placing = match self.placing {
            1 => Placing::TopLeft,
            2 => Placing::Custom(self.left, self.top),
            _ => Placing::Center,
        };
        PrintStyle { paper: self.page_size(), fit: self.fit, paper_units: self.paper_units, drawing_units: self.drawing_units, area, placing, color_style: self.color_style }
    }

    /// La página que se imprimiría.
    pub fn page(&self, drw: &s2d_core::Drawing) -> Result<Page, String> {
        if let Some(s) = self.sheet {
            return print::sheet_page(drw, s.index, s.sheet_box, s.mm_per_unit, s.frame, self.color_style).ok_or_else(|| "The sheet has no size".into());
        }
        if !self.fit && (self.paper_units <= 0.0 || self.drawing_units <= 0.0) {
            return Err(tr("Wrong scale"));
        }
        if self.page_size().min_element() <= 0.0 {
            return Err(tr("Wrong paper size"));
        }
        print::model_page(drw, &self.style()).ok_or_else(|| "Wrong print area".into())
    }

    /// `revision`: la del dibujo, para rehacer la vista previa cuando cambia.
    pub fn show(&mut self, ctx: &egui::Context, drw: &s2d_core::Drawing, revision: u64, title: &str) -> Option<PrintAction> {
        let mut action = None;
        let mut open = true;
        egui::Window::new(format!("Print - {title}")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    self.print_styles(ui);
                    self.printer_and_paper(ui);
                    let model = self.sheet.is_none();
                    ui.add_enabled_ui(model, |ui| {
                        self.scale(ui);
                        if let Some(a) = self.what_to_print(ui) {
                            action = Some(a);
                        }
                        self.paper_fitting(ui);
                    });
                    ui.label(egui::RichText::new(tr("Colors")).strong());
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.color_style, 2, tr("Color"));
                        ui.radio_value(&mut self.color_style, 0, tr("Monochrome"));
                        ui.radio_value(&mut self.color_style, 1, tr("Gray scale"));
                    });
                    ui.label(egui::RichText::new(tr("Pens")).strong());
                    if ui.button(tr("Plot pens…")).clicked() {
                        action = Some(PrintAction::PlotPens);
                    }
                });
                if self.preview {
                    ui.add_space(12.0);
                    let key = format!("{:?} {:?} {} {revision}", self.style(), self.sheet.map(|s| s.index), self.color_style);
                    if self.preview_page.as_ref().is_none_or(|(k, _)| *k != key) {
                        self.preview_page = Some((key, self.page(drw)));
                    }
                    match self.preview_page.as_ref().map(|(_, p)| p) {
                        Some(Ok(page)) => paint_page(ui, page, egui::vec2(420.0, 420.0)),
                        Some(Err(e)) => {
                            ui.colored_label(Color32::from_rgb(255, 120, 100), e);
                        }
                        None => {}
                    }
                }
            });
            if !self.message.is_empty() {
                ui.colored_label(Color32::from_rgb(255, 120, 100), &self.message);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.selectable_label(self.preview, tr("Print Preview")).clicked() {
                    self.preview = !self.preview;
                }
                if ui.button(tr("Print")).clicked() {
                    action = Some(PrintAction::Print);
                }
                if ui.button(tr("Cancel")).clicked() {
                    action = Some(PrintAction::Close);
                }
            });
        });
        if !open {
            action = Some(PrintAction::Close);
        }
        action
    }

    /// La carpeta de estilos leída (una vez abierto el diálogo por la aplicación).
    pub fn load_styles(&mut self, dir: std::path::PathBuf) {
        self.styles = printstyles::load_all(&dir);
        self.style_dir = dir;
    }

    /// Estilos de impresión con nombre: uno elegido llena el diálogo; el diálogo guardado con un nombre nuevo.
    fn print_styles(&mut self, ui: &mut Ui) {
        ui.label(egui::RichText::new(tr("Print style")).strong());
        ui.horizontal(|ui| {
            let shown = if self.style_chosen.is_empty() { "(choose a style)".to_string() } else { self.style_chosen.clone() };
            let mut chosen = None;
            egui::ComboBox::from_id_salt("print_style").selected_text(shown).width(150.0).show_ui(ui, |ui| {
                for (i, (name, _)) in self.styles.iter().enumerate() {
                    if ui.selectable_label(*name == self.style_chosen, name).clicked() {
                        chosen = Some(i);
                    }
                }
            });
            if let Some(i) = chosen {
                let (name, m) = self.styles[i].clone();
                printstyles::show_style(self, &m);
                self.style_chosen = name;
                self.message.clear();
            }
            ui.add(egui::TextEdit::singleline(&mut self.new_style).desired_width(90.0).hint_text(tr("New name")));
            if ui.button(tr("Save style")).on_hover_text(tr("Saves these settings as a print style")).clicked() {
                self.save_style(false);
            }
        });
        if self.overwrite {
            ui.horizontal(|ui| {
                ui.label(tr("There is a print style with that name, overwrite?"));
                if ui.button(tr("Yes")).clicked() {
                    self.save_style(true);
                }
                if ui.button(tr("No")).clicked() {
                    self.overwrite = false;
                }
            });
        }
    }

    /// Guarda el diálogo como el estilo con el nombre de `new_style` (`btnCreateNewPrintStyle_Click`).
    fn save_style(&mut self, replace: bool) {
        let name = self.new_style.trim().to_string();
        if let Err(e) = printstyles::check_name(&name) {
            self.message = e;
            return;
        }
        let existing = self.styles.iter().position(|(n, _)| *n == name);
        if existing.is_some() && !replace {
            self.overwrite = true;
            return;
        }
        self.overwrite = false;
        let m = printstyles::make_style(self, &name, existing.map(|i| &self.styles[i].1));
        match printstyles::save(&self.style_dir, &name, &m) {
            Ok(()) => {
                match existing {
                    Some(i) => self.styles[i].1 = m,
                    None => {
                        self.styles.push((name.clone(), m));
                        self.styles.sort_by_key(|(n, _)| n.to_lowercase());
                    }
                }
                self.message = tf("Print style {0} saved", &[&name]);
                self.style_chosen = name;
                self.new_style.clear();
            }
            Err(e) => self.message = e,
        }
    }

    // Destino (archivo PDF o impresora) y papel: nombre, orientación y tamaño propio.
    fn printer_and_paper(&mut self, ui: &mut Ui) {
        ui.label(egui::RichText::new(tr("Printer and paper")).strong());
        let shown = if self.printer.is_empty() { "Print to PDF file".to_string() } else { self.printer.clone() };
        egui::ComboBox::from_id_salt("printer").selected_text(shown).width(300.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut self.printer, String::new(), tr("Print to PDF file"));
            for p in &self.printers {
                ui.selectable_value(&mut self.printer, p.clone(), p);
            }
        });
        let model = self.sheet.is_none();
        ui.add_enabled_ui(model, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr("Paper size"));
                let text = self.paper.map_or("Custom size in mm".to_string(), |i| format!("{} {}mm X {}mm", PAPERS[i].0, PAPERS[i].1, PAPERS[i].2));
                egui::ComboBox::from_id_salt("paper").selected_text(text).width(190.0).show_ui(ui, |ui| {
                    for (i, p) in PAPERS.iter().enumerate() {
                        ui.selectable_value(&mut self.paper, Some(i), format!("{} {}mm X {}mm", p.0, p.1, p.2));
                    }
                    if ui.selectable_value(&mut self.paper, None, tr("Custom size in mm")).clicked() {
                        self.size = self.page_size();
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.add_enabled_ui(self.paper.is_some(), |ui| {
                    ui.radio_value(&mut self.landscape, false, tr("Portrait"));
                    ui.radio_value(&mut self.landscape, true, tr("Landscape"));
                });
            });
        });
        ui.horizontal(|ui| {
            let mut size = match self.sheet {
                Some(s) => (s.sheet_box.1 - s.sheet_box.0) * s.mm_per_unit,
                None => self.page_size(),
            };
            let custom = model && self.paper.is_none();
            ui.add_enabled_ui(custom, |ui| {
                ui.label(tr("Width"));
                ui.add(egui::DragValue::new(&mut size.x).range(1.0..=10000.0).max_decimals(1).suffix(" mm"));
                ui.label(tr("Height"));
                ui.add(egui::DragValue::new(&mut size.y).range(1.0..=10000.0).max_decimals(1).suffix(" mm"));
            });
            if custom {
                self.size = size;
            }
        });
    }

    // La escala papel : dibujo, de la lista o escrita.
    fn scale(&mut self, ui: &mut Ui) {
        ui.label(egui::RichText::new(tr("Graphics Scale")).strong());
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.fit, true, tr("Fit to page"));
            ui.radio_value(&mut self.fit, false, tr("Scale:"));
            let now = SCALES.iter().find(|s| s.0 == self.paper_units && s.1 == self.drawing_units);
            let text = now.map_or("Custom".to_string(), |s| format!("{}:{}", s.0, s.1));
            egui::ComboBox::from_id_salt("scale").selected_text(text).width(80.0).show_ui(ui, |ui| {
                for s in SCALES {
                    if ui.selectable_label(now == Some(&s), format!("{}:{}", s.0, s.1)).clicked() {
                        (self.paper_units, self.drawing_units) = s;
                        self.fit = false;
                    }
                }
            });
        });
        ui.add_enabled_ui(!self.fit, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.paper_units).range(0.0001..=1e6).speed(0.1));
                ui.label(tr("Paper"));
                ui.add(egui::DragValue::new(&mut self.drawing_units).range(0.0001..=1e6).speed(0.1));
                ui.label(tr("Drawing"));
            });
        });
    }

    // Qué imprimir: todo, la vista o una ventana elegida en el dibujo.
    fn what_to_print(&mut self, ui: &mut Ui) -> Option<PrintAction> {
        let mut action = None;
        ui.label(egui::RichText::new(tr("What to print")).strong());
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.area, AreaKind::All, tr("All drawing"));
            ui.radio_value(&mut self.area, AreaKind::View, tr("Current viewport"));
        });
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.area, AreaKind::Window, tr("Window"));
            if ui.button(tr("Select…")).on_hover_text(tr("Click two corners in the drawing")).clicked() {
                self.area = AreaKind::Window;
                action = Some(PrintAction::PickWindow);
            }
            if self.area == AreaKind::Window && self.window.is_none() {
                ui.weak(tr("not chosen yet"));
            }
        });
        action
    }

    // Dónde va el dibujo en la página: centrado, arriba a la izquierda o con desplazamientos propios.
    fn paper_fitting(&mut self, ui: &mut Ui) {
        ui.label(egui::RichText::new(tr("Paper fitting")).strong());
        ui.add_enabled_ui(!self.fit, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.placing, 0, tr("Center page"));
                ui.radio_value(&mut self.placing, 1, tr("Top left"));
                ui.radio_value(&mut self.placing, 2, tr("Custom (mm):"));
            });
            ui.add_enabled_ui(self.placing == 2, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("Left"));
                    ui.add(egui::DragValue::new(&mut self.left).range(-10000.0..=10000.0).speed(0.5));
                    ui.label(tr("Top"));
                    ui.add(egui::DragValue::new(&mut self.top).range(-10000.0..=10000.0).speed(0.5));
                });
            });
        });
    }
}

/// La página pintada en `size` puntos, blanca con sus líneas (la vista previa de impresión).
pub fn paint_page(ui: &mut Ui, page: &Page, size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let k = ((size.x as f64) / page.size.x).min(size.y as f64 / page.size.y);
    let paper = egui::Rect::from_center_size(rect.center(), egui::vec2((page.size.x * k) as f32, (page.size.y * k) as f32));
    let p = ui.painter().with_clip_rect(paper);
    p.rect_filled(paper, 0.0, Color32::WHITE);
    let to = |q: DVec2| egui::pos2(paper.min.x + (q.x * k) as f32, paper.max.y - (q.y * k) as f32);
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let mut budget = 200_000usize;
    for g in &page.groups {
        let clipped = match g.clip {
            Some((a, b)) => p.with_clip_rect(egui::Rect::from_two_pos(to(a), to(b)).intersect(paper)),
            None => p.clone(),
        };
        // las imágenes primero, bajo el resto, en sus esquinas (abajo a la izquierda, abajo a la derecha, arriba a la derecha, arriba a la izquierda)
        for (path, k) in &g.pictures {
            let Some(tex) = picture_texture(ui.ctx(), path) else { continue };
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let uv = [egui::pos2(0.0, 1.0), egui::pos2(1.0, 1.0), egui::pos2(1.0, 0.0), egui::pos2(0.0, 0.0)];
            for (c, uv) in k.iter().zip(uv) {
                mesh.vertices.push(egui::epaint::Vertex { pos: to(*c), uv, color: Color32::WHITE });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            clipped.add(egui::Shape::mesh(mesh));
        }
        for (tris, c) in &g.fills {
            let mut mesh = egui::Mesh::default();
            for t in tris {
                let i = mesh.vertices.len() as u32;
                for v in t {
                    mesh.colored_vertex(to(*v), rgb(*c));
                }
                mesh.add_triangle(i, i + 1, i + 2);
            }
            clipped.add(egui::Shape::mesh(mesh));
        }
        for s in &g.strokes {
            if budget < s.points.len() {
                return;
            }
            budget -= s.points.len();
            let w = ((s.width * k) as f32).max(0.5);
            clipped.add(egui::Shape::line(s.points.iter().map(|q| to(*q)).collect(), egui::Stroke::new(w, rgb(s.rgb))));
        }
    }
}

/// Una imagen del dibujo como textura, leída una vez (a lo sumo 2048 px en su lado más largo).
fn picture_texture(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    type Cache = std::collections::HashMap<String, Option<egui::TextureHandle>>;
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Cache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(t) = cache.lock().ok().and_then(|c| c.get(path).cloned()) {
        return t;
    }
    let tex = image::open(path).ok().map(|img| {
        let img = if img.width().max(img.height()) > 2048 { img.thumbnail(2048, 2048) } else { img };
        let rgba = img.to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
        ctx.load_texture(path, ci, egui::TextureOptions::LINEAR)
    });
    if let Ok(mut c) = cache.lock() {
        c.insert(path.to_string(), tex.clone());
    }
    tex
}

/// Las impresoras que conoce CUPS (`lpstat -e`); ninguna donde no hay CUPS.
fn printers() -> Vec<String> {
    let Ok(out) = Command::new("lpstat").arg("-e").output() else { return vec![] };
    String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// Dónde se ofrece primero el PDF: junto al dibujo, con el nombre de la hoja (`btnPrint_Click`).
pub fn pdf_path(drawing: Option<&Path>, sheet: &str) -> PathBuf {
    let dir = drawing.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
    let stem = drawing.and_then(Path::file_stem).map_or("drawing".to_string(), |s| s.to_string_lossy().to_string());
    dir.join(format!("{stem}-{sheet}.pdf"))
}

/// Envía un PDF a una impresora por `lp`.
pub fn send_to_printer(printer: &str, pdf: &[u8]) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("sumi-2d-print-{}.pdf", std::process::id()));
    std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
    let out = Command::new("lp").arg("-d").arg(printer).arg(&path).output().map_err(|e| format!("Could not run lp: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choices_kept_in_the_plot_settings() {
        let mut dlg = PrintDialog::new(0, (DVec2::ZERO, DVec2::ONE), None);
        dlg.paper = Some(4);
        dlg.landscape = false;
        dlg.fit = false;
        dlg.drawing_units = 50.0;
        dlg.placing = 2;
        dlg.left = 5.0;
        dlg.top = 7.0;
        dlg.area = AreaKind::Window;
        dlg.window = Some((DVec2::new(1.0, 2.0), DVec2::new(3.0, 4.0)));
        let mut rec = Vec::new();
        dlg.save_to(&mut rec);
        assert_eq!(s2d_core::sheets::code(&rec, 4), "A4 210mm X 297mm");
        assert_eq!(s2d_core::sheets::code(&rec, 142), "50");
        let mut back = PrintDialog::new(0, (DVec2::ZERO, DVec2::ONE), None);
        back.load_from(&rec);
        assert_eq!((back.paper, back.landscape, back.fit, back.drawing_units, back.placing, back.left, back.top), (Some(4), false, false, 50.0, 2, 5.0, 7.0));
        assert_eq!((back.area, back.window), (AreaKind::Window, dlg.window));
        // un archivo sin tamaño no cambia nada
        let mut same = PrintDialog::new(0, (DVec2::ZERO, DVec2::ONE), None);
        same.load_from(&vec![(4, "A1".to_string())]);
        assert_eq!(same.paper, Some(3));
    }


    #[test]
    fn paper_scale_and_area() {
        let mut d = PrintDialog::new(0, (DVec2::ZERO, DVec2::new(10.0, 5.0)), None);
        assert_eq!(d.page_size(), DVec2::new(420.0, 297.0), "A3 landscape");
        d.landscape = false;
        d.paper = Some(4);
        assert_eq!(d.page_size(), DVec2::new(210.0, 297.0));
        d.area = AreaKind::View;
        d.fit = false;
        d.placing = 2;
        (d.left, d.top) = (5.0, 7.0);
        let st = d.style();
        assert_eq!((st.area, st.placing), (Area::Window(DVec2::ZERO, DVec2::new(10.0, 5.0)), Placing::Custom(5.0, 7.0)));
        // una ventana no elegida imprime todo
        d.area = AreaKind::Window;
        assert_eq!(d.style().area, Area::All);
        d.drawing_units = 0.0;
        assert_eq!(d.page(&s2d_core::Drawing::blank()), Err("Wrong scale".to_string()));
        assert_eq!(pdf_path(Some(Path::new("/x/plan.dxf")), "Model"), PathBuf::from("/x/plan-Model.pdf"));
    }
}




