//! Configuración (el `fSettings` de Gambas, de `DrawingSettings.Behaviour` y `Config.Behaviour`): un diálogo para los
//! ajustes del dibujo (guardados en él) y para los del programa (guardados en `config.json` de la carpeta de
//! configuración de sumi-2d, con los nombres de clave de Gambas). Filas por sección, un cuadro de búsqueda sobre todas,
//! Restaurar valores, Cancelar, Aplicar, Aceptar.
//!
//! Los ajustes del programa son los que sumi-2d usa hasta ahora; los demás de Gambas (íconos, el asistente...) llegan
//! con sus funciones.

use std::path::PathBuf;

use egui::Ui;
use serde_json::{json, Map, Value};

use s2d_core::Settings;
use crate::i18n::tr;

/// Los ajustes del programa (el `Config` de Gambas), con los valores por omisión de Gambas.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Qué tan cerca debe estar el cursor para elegir una entidad, en píxeles (`SelectTolerancePixDistance`)
    pub pick_pixels: i32,
    /// Qué tan cerca debe estar el cursor para enganchar a un punto, en píxeles (`SnapDistancePix`)
    pub snap_pixels: i32,
    /// Tamaño de los grips, en píxeles (`GripSize`)
    pub grip_pixels: i32,
    /// Decimales de la barra de coordenadas (`DigitsCoord`)
    pub digits_coord: i32,
    /// Decimales de distancias, áreas y otras consultas (`DigitsInquiries`)
    pub digits_inquiries: i32,
    /// Qué tan anchos se ven los anchos de línea en el Modelo, píxeles por mm (`LwDisplayScale`)
    pub lw_display_scale: f64,
    /// El fondo del Modelo (`ModelBackgroundColor`)
    pub background: [u8; 3],
    /// La barra de escala en la esquina inferior derecha de la vista (`ShowScaleBar`)
    pub show_scale_bar: bool,
    /// Al dibujar: la distancia y el ángulo junto al segmento, F6 (`DynInput`)
    pub dyn_input: bool,
    /// La grilla: puntos a su separación, y los puntos que toma una herramienta sin snap caen sobre ellos (`GridActive`, `GridMinorSpacing`)
    pub grid_on: bool,
    pub grid_size: f64,
    /// Al dibujar: dX y dY (`DynInputXY`)
    pub dyn_xy: bool,
    /// Minutos entre copias de un dibujo con cambios sin guardar; 0 nunca (`AutoSaveMinutes`)
    pub autosave_minutes: i32,
    /// Desde qué nivel se escribe el registro: 0 debug, 1 info, 2 warning, 3 error (`LogLevel`, guardado por su nombre)
    pub log_level: i32,
    /// El conversor de DWG elegido: 0 ODA, 1 LibreDWG (`FileConversion`, guardado por nombre)
    pub converter: i32,
    /// Cuánto es el ancho de línea por omisión, mm (`LwDefault`)
    pub lw_default: f64,
    /// La línea que une un grip con aquel del que depende (`GripLineColor`)
    pub grip_line: [u8; 3],
}

/// Los nombres de los niveles de registro, como los guarda `config.json`
pub const LOG_LEVELS: [&str; 4] = ["debug", "info", "warning", "error"];

impl Default for Config {
    fn default() -> Self {
        Config { pick_pixels: 8, snap_pixels: 32, grip_pixels: 8, digits_coord: 2, digits_inquiries: 2, lw_display_scale: 4.0, background: [0, 0, 0], show_scale_bar: true, dyn_input: false, grid_on: false, grid_size: 1.0, dyn_xy: false, autosave_minutes: 15, log_level: 1, converter: 0, lw_default: 0.25, grip_line: [0, 200, 255] }
    }
}

/// La carpeta de configuración de sumi-2d: $XDG_CONFIG_HOME o ~/.config (%APPDATA% en Windows), y luego sumi-2d.
pub fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("sumi-2d"))
}

impl Config {
    /// Lee `config.json`; lo que le falta conserva su valor por omisión, igual que los archivos ilegibles.
    pub fn load() -> Config {
        let text = config_dir().and_then(|d| std::fs::read_to_string(d.join("config.json")).ok()).unwrap_or_default();
        Config::from_json(&serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    // Cada clave se lee con el nombre de Gambas y se limita a un rango razonable; lo que falta queda como estaba.
    pub fn from_json(v: &Value) -> Config {
        let mut c = Config::default();
        let int = |k: &str, d: i32| v.get(k).and_then(Value::as_f64).map_or(d, |x| x as i32);
        c.pick_pixels = int("SelectTolerancePixDistance", c.pick_pixels).clamp(1, 50);
        c.snap_pixels = int("SnapDistancePix", c.snap_pixels).clamp(2, 100);
        c.grip_pixels = int("GripSize", c.grip_pixels).clamp(3, 30);
        c.digits_coord = int("DigitsCoord", c.digits_coord).clamp(0, 8);
        c.digits_inquiries = int("DigitsInquiries", c.digits_inquiries).clamp(0, 8);
        c.lw_default = v.get("LwDefault").and_then(Value::as_f64).unwrap_or(c.lw_default).clamp(0.0, 2.11);
        if let Some(x) = v.get("GripLineColor").and_then(Value::as_i64) {
            c.grip_line = [(x >> 16 & 255) as u8, (x >> 8 & 255) as u8, (x & 255) as u8];
        }
        c.lw_display_scale = v.get("LwDisplayScale").and_then(Value::as_f64).unwrap_or(c.lw_display_scale).clamp(1.0, 20.0);
        // Gambas guarda los colores como 0xRRGGBB
        if let Some(x) = v.get("ModelBackgroundColor").and_then(Value::as_i64) {
            c.background = [(x >> 16 & 255) as u8, (x >> 8 & 255) as u8, (x & 255) as u8];
        }
        c.autosave_minutes = int("AutoSaveMinutes", c.autosave_minutes).clamp(0, 1440);
        c.show_scale_bar = v.get("ShowScaleBar").and_then(Value::as_bool).unwrap_or(c.show_scale_bar);
        c.dyn_input = v.get("DynInput").and_then(Value::as_bool).unwrap_or(c.dyn_input);
        c.grid_on = v.get("GridActive").and_then(Value::as_bool).unwrap_or(c.grid_on);
        c.grid_size = v.get("GridMinorSpacing").and_then(Value::as_f64).filter(|g| *g > 0.0).unwrap_or(c.grid_size);
        c.dyn_xy = v.get("DynInputXY").and_then(Value::as_bool).unwrap_or(c.dyn_xy);
        c.converter = i32::from(v.get("FileConversion").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("LibreDWG")));
        if let Some(l) = v.get("LogLevel").and_then(Value::as_str) {
            // como AppLog.SetLevel: un nombre desconocido es info
            c.log_level = LOG_LEVELS.iter().position(|n| *n == l.trim().to_lowercase()).unwrap_or(1) as i32;
        }
        c
    }

    /// Escribe `config.json`, conservando lo que más tenga el archivo.
    pub fn save(&self) -> Result<(), String> {
        let dir = config_dir().ok_or("No configuration folder")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("config.json");
        let mut map = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Map<String, Value>>(&t).ok()).unwrap_or_default();
        if let Value::Object(mine) = self.to_json() {
            map.extend(mine);
        }
        let text = serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| e.to_string())
    }

    // Los ajustes como el JSON de `config.json`, con las claves de Gambas.
    pub fn to_json(&self) -> Value {
        json!({
            "SelectTolerancePixDistance": self.pick_pixels, "SnapDistancePix": self.snap_pixels, "GripSize": self.grip_pixels,
            "DigitsCoord": self.digits_coord, "DigitsInquiries": self.digits_inquiries, "LwDisplayScale": self.lw_display_scale,
            "ModelBackgroundColor": (self.background[0] as i64) << 16 | (self.background[1] as i64) << 8 | self.background[2] as i64,
            "ShowScaleBar": self.show_scale_bar, "DynInput": self.dyn_input, "GridActive": self.grid_on, "GridMinorSpacing": self.grid_size, "DynInputXY": self.dyn_xy, "AutoSaveMinutes": self.autosave_minutes,
            "LwDefault": self.lw_default,
            "GripLineColor": (self.grip_line[0] as i64) << 16 | (self.grip_line[1] as i64) << 8 | self.grip_line[2] as i64,
            "LogLevel": self.log_name(),
            "FileConversion": self.converter_name(),
        })
    }

    /// El nombre del conversor de DWG (`FileConversion`)
    pub fn converter_name(&self) -> &'static str {
        if self.converter == 1 { "LibreDWG" } else { "ODA" }
    }

    /// El nombre del nivel de registro (`LogLevel`)
    pub fn log_name(&self) -> &'static str {
        LOG_LEVELS[self.log_level.clamp(0, 3) as usize]
    }
}

/// Lo más que guarda la lista de recientes (`FilesLastOpen1` a `FilesLastOpen10`)
#[cfg(test)]
use sumi_recent::{recent_from_json, with_recent, RECENT_FILES};

/// Los archivos abiertos últimamente, el último primero (`FilesLastOpen1`... de `config.json`). Se lee del archivo cada
/// vez: otras ventanas de sumi-2d también agregan a él.
pub fn recent_files() -> Vec<String> {
    config_dir().map(|d| sumi_recent::recent_files(&d)).unwrap_or_default()
}

/// Pone `path` primero entre los recientes, conservando el resto de `config.json`
pub fn add_recent(path: &str) -> Result<(), String> {
    sumi_recent::add_recent(&config_dir().ok_or("No configuration folder")?, path)
}

/// Lo que edita una fila.
#[derive(Clone, Copy)]
enum Kind {
    Float(f64, f64),
    Int(i32, i32),
    Switch,
    /// Opciones: (lo que ve la gente, el valor)
    List(&'static [(&'static str, i32)]),
    /// Los estilos de multilínea del dibujo
    MLineStyles,
    /// Un botón que abre otro diálogo (las plumas de trazado)
    Button,
    /// Un color (rojo, verde, azul)
    Color,
}

/// Un ajuste: sección, etiqueta, editor, ayuda, clave (las entradas de `Behaviour` de Gambas).
struct Row {
    section: &'static str,
    label: &'static str,
    kind: Kind,
    help: &'static str,
    key: &'static str,
}

const fn row(section: &'static str, label: &'static str, kind: Kind, help: &'static str, key: &'static str) -> Row {
    Row { section, label, kind, help, key }
}

/// `DrawingSettings.Behaviour`. Las plumas de trazado son un botón en Gambas, llegan con la impresión.
const DRAWING_ROWS: &[Row] = &[
    row(
        "Units",
        "Drawing units",
        Kind::List(&[("Unitless", 0), ("Inches", 1), ("Feet", 2), ("Millimeters", 4), ("Centimeters", 5), ("Meters", 6)]),
        "What one drawing unit is. Used for DXF/DWG exchange and inserted blocks.",
        "Units",
    ),
    row("Units", "Metric", Kind::Switch, "Metric hatch patterns and line types.", "Metric"),
    row("Drawing", "Text height", Kind::Float(0.01, 100000.0), "Height of new texts.", "TextHeight"),
    row("Drawing", "Line type scale", Kind::Float(0.001, 100000.0), "General scale of the dashes of all line types.", "LinetypeScale"),
    row("Drawing", "Show line widths", Kind::Switch, "Show line widths in model space (LWT button).", "ShowLineWidths"),
    row("Editing", "Fillet radius", Kind::Float(0.0, 1000000.0), "", "FilletRadius"),
    row("Editing", "Chamfer first distance", Kind::Float(0.0, 1000000.0), "", "ChamferDistance1"),
    row("Editing", "Chamfer second distance", Kind::Float(0.0, 1000000.0), "", "ChamferDistance2"),
    row("Multilines", "Style", Kind::MLineStyles, "Style of new multilines.", "MLineStyle"),
    row("Multilines", "Scale", Kind::Float(0.001, 100000.0), "Separation of the lines of new multilines.", "MLineScale"),
    row("Multilines", "Justification", Kind::List(&[("Top", 0), ("Zero", 1), ("Bottom", 2)]), "Which line of new multilines follows the points.", "MLineJustification"),
    row(
        "Plotting",
        "Color style",
        Kind::List(&[("Black", 0), ("Grayscale", 1), ("Color", 2)]),
        "How paper sheets are plotted and shown. Saved in DXF as the sheets' plot style table (monochrome.ctb, grayscale.ctb or a color one).",
        "PlotColorStyle",
    ),
    row("Plotting", "Plot pens", Kind::Button, "Plot width for each color. Used on paper sheets and when printing.", "PlotPens"),
];

/// La parte de `Config.Behaviour` que tiene sumi-2d.
const PROGRAM_ROWS: &[Row] = &[
    row("Display", "Background color", Kind::Color, "Background of the Model.", "ModelBackgroundColor"),
    row("Drawing", "Default line width (mm)", Kind::Float(0.0, 2.11), "Used for entities and layers with the Default line width.", "LwDefault"),
    row("Display", "Show scale bar", Kind::Switch, "A bar of a round length at the lower right corner of the drawing.", "ShowScaleBar"),
    row("Display", "Line width display (pixels per mm)", Kind::Float(1.0, 20.0), "How wide line widths look in model space when they are shown (LWT button). Widths up to 0.25 mm are always one pixel.", "LwDisplayScale"),
    row(
        "Display",
        "Log level",
        Kind::List(&[("debug", 0), ("info", 1), ("warning", 2), ("error", 3)]),
        "How much sumi-2d writes to its log (the logs folder of its configuration folder). Warnings and errors are always written.",
        "LogLevel",
    ),
    row(
        "Files",
        "DWG converter",
        Kind::List(&[("ODA", 0), ("LibreDWG", 1)]),
        "External program used to open and save DWG files.",
        "FileConversion",
    ),
    row("Files", "Autosave every (minutes)", Kind::Int(0, 1440), "A copy of a drawing with unsaved changes, offered at the next start if sumi-2d closes without saving it. 0: never.", "AutoSaveMinutes"),
    row("Snap and selection", "Snap distance (pixels)", Kind::Int(2, 100), "How close the cursor must be to snap to a point.", "SnapDistancePix"),
    row("Snap and selection", "Pick tolerance (pixels)", Kind::Int(1, 50), "How close the cursor must be to pick an entity.", "SelectTolerancePixDistance"),
    row("Snap and selection", "Grip size (pixels)", Kind::Int(3, 30), "", "GripSize"),
    row("Units", "Decimals for coordinates", Kind::Int(0, 8), "Digits after the decimal point in the coordinates bar.", "DigitsCoord"),
    row("Units", "Decimals for inquiries", Kind::Int(0, 8), "Digits after the decimal point in distances, areas and other inquiries.", "DigitsInquiries"),
];

/// El valor de un ajuste mientras se edita.
#[derive(Debug, Clone, PartialEq)]
enum Val {
    F(f64),
    I(i32),
    B(bool),
    S(String),
    C([u8; 3]),
}

/// El diálogo de ajustes, para los del dibujo o los del programa.
pub struct SettingsDialog {
    pub for_drawing: bool,
    pub drawing: Settings,
    pub config: Config,
    section: &'static str,
    search: String,
    /// Cambió desde que se abrió o se aplicó
    changed: bool,
}

/// Lo que el diálogo pide a la aplicación.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// Poner estos ajustes en uso (Aplicar), y cerrar también (Aceptar)
    Apply { close: bool },
    Cancel,
    /// Abrir las plumas de trazado (el diálogo sigue abierto)
    PlotPens,
}

impl SettingsDialog {
    // Se abre con una copia de los ajustes y la primera sección de la lista de filas.
    pub fn new(for_drawing: bool, drawing: &Settings, config: &Config) -> SettingsDialog {
        let rows = if for_drawing { DRAWING_ROWS } else { PROGRAM_ROWS };
        SettingsDialog { for_drawing, drawing: drawing.clone(), config: config.clone(), section: rows[0].section, search: String::new(), changed: false }
    }

    fn rows(&self) -> &'static [Row] {
        if self.for_drawing { DRAWING_ROWS } else { PROGRAM_ROWS }
    }

    fn get(&self, key: &str) -> Val {
        value(&self.drawing, &self.config, key)
    }

    fn set(&mut self, key: &str, v: Val) {
        set_value(&mut self.drawing, &mut self.config, key, v);
    }

    /// Pone en `target` los ajustes del dibujo que edita el diálogo, dejando los otros (la capa actual, ...).
    pub fn apply_drawing(&self, target: &mut Settings) {
        let mut unused = self.config.clone();
        for r in DRAWING_ROWS {
            set_value(target, &mut unused, r.key, self.get(r.key));
        }
    }

    /// Los valores por omisión de lo que muestra el diálogo (Restaurar valores).
    pub fn restore_defaults(&mut self) {
        if self.for_drawing {
            let defaults = Settings::default();
            for r in DRAWING_ROWS {
                self.set(r.key, value(&defaults, &self.config, r.key));
            }
        } else {
            self.config = Config::default();
        }
        self.changed = true;
    }

    // La ventana: búsqueda arriba, secciones a la izquierda, la tabla de filas a la derecha y los botones abajo.
    pub fn show(&mut self, ctx: &egui::Context, mline_styles: &[String]) -> Option<Answer> {
        let mut answer = None;
        let mut open = true;
        let title = if self.for_drawing { "Drawing settings" } else { "Settings" };
        egui::Window::new(title).open(&mut open).collapsible(false).resizable(false).default_width(620.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr("Search"));
                ui.text_edit_singleline(&mut self.search);
            });
            ui.separator();
            ui.horizontal_top(|ui| {
                // las secciones, salvo que se busque
                ui.vertical(|ui| {
                    ui.set_width(150.0);
                    let mut sections: Vec<&'static str> = Vec::new();
                    for r in self.rows() {
                        if !sections.contains(&r.section) {
                            sections.push(r.section);
                        }
                    }
                    ui.add_enabled_ui(self.search.trim().is_empty(), |ui| {
                        for s in sections {
                            ui.selectable_value(&mut self.section, s, s);
                        }
                    });
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_width(440.0);
                    ui.set_min_height(260.0);
                    if let Some(a) = self.table(ui, mline_styles) {
                        answer = Some(a);
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(tr("Restore defaults")).clicked() {
                    self.restore_defaults();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("OK")).clicked() {
                        answer = Some(Answer::Apply { close: true });
                    }
                    if ui.add_enabled(self.changed, egui::Button::new(tr("Apply"))).clicked() {
                        answer = Some(Answer::Apply { close: false });
                        self.changed = false;
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        answer = Some(Answer::Cancel);
                    }
                });
            });
        });
        if !open {
            answer = Some(Answer::Cancel);
        }
        answer
    }

    // La tabla de filas: según la búsqueda (en etiqueta, ayuda o sección) o la sección elegida, con el editor de cada tipo.
    fn table(&mut self, ui: &mut Ui, mline_styles: &[String]) -> Option<Answer> {
        let mut answer = None;
        let filter = self.search.trim().to_lowercase();
        let mut last_section = "";
        let mut shown = 0;
        egui::Grid::new("settings_rows").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            for r in self.rows() {
                let matches = |s: &str| s.to_lowercase().contains(&filter);
                if filter.is_empty() {
                    if r.section != self.section {
                        continue;
                    }
                } else {
                    if !(matches(r.label) || matches(r.help) || matches(r.section)) {
                        continue;
                    }
                    if r.section != last_section {
                        ui.strong(tr(r.section));
                        ui.end_row();
                        last_section = r.section;
                    }
                }
                shown += 1;
                let label = ui.label(tr(r.label));
                if !r.help.is_empty() {
                    label.on_hover_text(tr(r.help));
                }
                let before = self.get(r.key);
                let mut v = before.clone();
                match (r.kind, &mut v) {
                    (Kind::Float(lo, hi), Val::F(x)) => {
                        ui.add(egui::DragValue::new(x).range(lo..=hi).speed(0.01).max_decimals(6));
                    }
                    (Kind::Int(lo, hi), Val::I(x)) => {
                        ui.add(egui::DragValue::new(x).range(lo..=hi));
                    }
                    (Kind::Switch, Val::B(x)) => {
                        ui.checkbox(x, "");
                    }
                    (Kind::List(choices), Val::I(x)) => {
                        let text = choices.iter().find(|c| c.1 == *x).map_or(x.to_string(), |c| c.0.to_string());
                        egui::ComboBox::from_id_salt(r.key).selected_text(text).show_ui(ui, |ui| {
                            for (name, value) in choices {
                                ui.selectable_value(x, *value, *name);
                            }
                        });
                    }
                    (Kind::MLineStyles, Val::S(x)) => {
                        egui::ComboBox::from_id_salt(r.key).selected_text(x.as_str()).show_ui(ui, |ui| {
                            for name in mline_styles {
                                ui.selectable_value(x, name.clone(), name);
                            }
                        });
                    }
                    (Kind::Color, Val::C(c)) => {
                        ui.color_edit_button_srgb(c);
                    }
                    (Kind::Button, _) => {
                        if ui.button(tr("Edit…")).clicked() {
                            answer = Some(Answer::PlotPens);
                        }
                    }
                    _ => {
                        ui.label("");
                    }
                }
                if v != before {
                    self.set(r.key, v);
                    self.changed = true;
                }
                ui.end_row();
            }
            if shown == 0 {
                ui.label(tr("No setting matches"));
                ui.end_row();
            }
        });
        answer
    }
}

/// El valor de un ajuste por su clave.
fn value(d: &Settings, c: &Config, key: &str) -> Val {
    match key {
        "Units" => Val::I(d.units),
        "Metric" => Val::B(d.metric),
        "TextHeight" => Val::F(d.text_height),
        "LinetypeScale" => Val::F(d.line_type_scale),
        "ShowLineWidths" => Val::B(d.show_line_widths),
        "FilletRadius" => Val::F(d.fillet_radius),
        "ChamferDistance1" => Val::F(d.chamfer_distance1),
        "ChamferDistance2" => Val::F(d.chamfer_distance2),
        "MLineStyle" => Val::S(d.mline_style.clone()),
        "MLineScale" => Val::F(d.mline_scale),
        "MLineJustification" => Val::I(d.mline_justification),
        "PlotColorStyle" => Val::I(d.plot_color_style),
        "LwDisplayScale" => Val::F(c.lw_display_scale),
        "LwDefault" => Val::F(c.lw_default),
        "GripLineColor" => Val::C(c.grip_line),
        "SnapDistancePix" => Val::I(c.snap_pixels),
        "SelectTolerancePixDistance" => Val::I(c.pick_pixels),
        "GripSize" => Val::I(c.grip_pixels),
        "ModelBackgroundColor" => Val::C(c.background),
        "ShowScaleBar" => Val::B(c.show_scale_bar),
        "AutoSaveMinutes" => Val::I(c.autosave_minutes),
        "LogLevel" => Val::I(c.log_level),
        "FileConversion" => Val::I(c.converter),
        "DigitsCoord" => Val::I(c.digits_coord),
        "DigitsInquiries" => Val::I(c.digits_inquiries),
        _ => Val::I(0),
    }
}

/// Pone un ajuste por su clave.
fn set_value(d: &mut Settings, c: &mut Config, key: &str, v: Val) {
    match (key, v) {
        ("Units", Val::I(x)) => d.units = x,
        ("Metric", Val::B(x)) => d.metric = x,
        ("TextHeight", Val::F(x)) => d.text_height = x,
        ("LinetypeScale", Val::F(x)) => d.line_type_scale = x,
        ("ShowLineWidths", Val::B(x)) => d.show_line_widths = x,
        ("FilletRadius", Val::F(x)) => d.fillet_radius = x,
        ("ChamferDistance1", Val::F(x)) => d.chamfer_distance1 = x,
        ("ChamferDistance2", Val::F(x)) => d.chamfer_distance2 = x,
        ("MLineStyle", Val::S(x)) => d.mline_style = x,
        ("MLineScale", Val::F(x)) => d.mline_scale = x,
        ("MLineJustification", Val::I(x)) => d.mline_justification = x,
        ("PlotColorStyle", Val::I(x)) => d.plot_color_style = x,
        ("LwDisplayScale", Val::F(x)) => c.lw_display_scale = x,
        ("LwDefault", Val::F(x)) => c.lw_default = x,
        ("GripLineColor", Val::C(x)) => c.grip_line = x,
        ("SnapDistancePix", Val::I(x)) => c.snap_pixels = x,
        ("SelectTolerancePixDistance", Val::I(x)) => c.pick_pixels = x,
        ("GripSize", Val::I(x)) => c.grip_pixels = x,
        ("ModelBackgroundColor", Val::C(x)) => c.background = x,
        ("ShowScaleBar", Val::B(x)) => c.show_scale_bar = x,
        ("AutoSaveMinutes", Val::I(x)) => c.autosave_minutes = x,
        ("LogLevel", Val::I(x)) => c.log_level = x,
        ("FileConversion", Val::I(x)) => c.converter = x,
        ("DigitsCoord", Val::I(x)) => c.digits_coord = x,
        ("DigitsInquiries", Val::I(x)) => c.digits_inquiries = x,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_files_last_first() {
        let l = recent_from_json(&json!({"FilesLastOpen1": "a.dxf", "FilesLastOpen2": "", "FilesLastOpen3": "b.dxf"}));
        assert_eq!(l, ["a.dxf", "b.dxf"]);
        assert_eq!(with_recent(l.clone(), "b.dxf"), ["b.dxf", "a.dxf"]);
        let many: Vec<String> = (0..RECENT_FILES).map(|i| format!("{i}.dxf")).collect();
        let l = with_recent(many, "new.dxf");
        assert_eq!((l.len(), l[0].as_str(), l[RECENT_FILES - 1].as_str()), (RECENT_FILES, "new.dxf", "8.dxf"));
    }

    #[test]
    fn background_and_scale_bar_in_config_json() {
        let c = Config::from_json(&json!({"ModelBackgroundColor": 0x102030, "ShowScaleBar": false}));
        assert_eq!((c.background, c.show_scale_bar), ([16, 32, 48], false));
        assert_eq!(c.to_json()["ModelBackgroundColor"], json!(0x102030));
        assert!(Config::from_json(&Value::Null).show_scale_bar);
    }

    #[test]
    fn config_from_and_to_json() {
        let c = Config::from_json(&json!({"SnapDistancePix": 20, "DigitsCoord": 99, "LwDisplayScale": 6.5, "Other": 1}));
        assert_eq!((c.snap_pixels, c.digits_coord, c.lw_display_scale, c.pick_pixels), (20, 8, 6.5, 8));
        assert_eq!(Config::from_json(&c.to_json()), c);
        // el nivel de registro por su nombre, como lo escribe Gambas
        let c = Config::from_json(&json!({"LogLevel": "Warning"}));
        assert_eq!((c.log_level, c.to_json()["LogLevel"].clone()), (2, json!("warning")));
        assert_eq!(Config::from_json(&json!({"LogLevel": "x"})).log_level, 1);
        // el conversor de DWG por nombre; Gambas escribe "" cuando no hay ninguno instalado
        let c = Config::from_json(&json!({"FileConversion": "LibreDWG"}));
        assert_eq!((c.converter, c.to_json()["FileConversion"].clone()), (1, json!("LibreDWG")));
        assert_eq!(Config::from_json(&json!({"FileConversion": ""})).converter_name(), "ODA");
    }

    #[test]
    fn rows_edit_their_settings() {
        let mut dlg = SettingsDialog::new(true, &Settings::default(), &Config::default());
        dlg.set("TextHeight", Val::F(5.0));
        dlg.set("Units", Val::I(6));
        assert_eq!((dlg.drawing.text_height, dlg.drawing.units), (5.0, 6));
        dlg.restore_defaults();
        assert_eq!((dlg.drawing.text_height, dlg.drawing.units), (2.5, 4));
        // cada fila tiene su valor
        for r in DRAWING_ROWS.iter().chain(PROGRAM_ROWS) {
            let v = dlg.get(r.key);
            dlg.set(r.key, v.clone());
            assert_eq!(dlg.get(r.key), v, "{}", r.key);
            assert!(!matches!((r.kind, v), (Kind::Switch, Val::I(_))), "{}", r.key);
        }
    }
}
