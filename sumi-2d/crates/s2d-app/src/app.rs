//! La ventana: menús, las capas a la izquierda, las propiedades de la entidad elegida a la derecha, las pestañas de hojas
//! y la barra de estado abajo, y el dibujo en el medio.
//!
//! En el dibujo (como GambasCAD): la rueda hace zoom en el cursor, el botón del medio desplaza, su doble clic muestra
//! todo; un clic selecciona (Mayús agrega), arrastrar el botón izquierdo selecciona con una ventana (de izquierda a
//! derecha: lo que queda adentro; de derecha a izquierda: lo que cruza); Esc borra la selección, Supr la borra del
//! dibujo. Ctrl+Z / Ctrl+Y deshacen y rehacen, Ctrl+S guarda, Ctrl+O abre, Ctrl+N empieza un dibujo, Ctrl+A selecciona todo.
//!
//! Las letras escritas van a la línea de comandos (como Gambas): el nombre de un comando inicia su herramienta (L, PL, C,
//! E, M, CO, RO, SC, MI...), y mientras una herramienta trabaja son su entrada (puntos "x,y", "@dx,dy", "d<ángulo",
//! números, letras). Enter o el clic derecho la envía; un Enter vacío toma el valor por omisión o termina, y sin
//! herramienta repite el último comando.

use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui;
use glam::DVec2;
use s2d_core::geometry::{Fill, Shapes};
use s2d_core::grips;
use s2d_core::snap::{self, SnapKind};
use s2d_core::{Drawing, EntityKind};
use s2d_render::{DrawCall, PartIn, Renderer, View};

use crate::blockui::{self, AttribDialog, BlockCreator, BlocksTab, CreatorAction, TabAction};
use crate::clipboard::Clipboard;
use crate::dialogs::{self, LayersDialog};
use crate::dimstyles::DimStylesDialog;
use crate::settings::{Answer, Config, SettingsDialog};
use crate::doc::Doc;
use crate::libui::{self, AddToLibrary, LibAction, LibraryTab};
use crate::pens::PensDialog;
use crate::sheetui::{SheetAction, SheetDialog};
use s2d_core::props;
use crate::printing::{self, PrintAction, PrintDialog, SheetInfo};
use crate::textedit::TextKey;
use crate::tools::{self, Input, Job, Tool};
use crate::i18n::{tf, tr};

/// El fondo del Modelo (el de GambasCAD por omisión: negro); las hojas de papel están sobre un gris oscuro.
const PAPER_BACKGROUND: [u8; 3] = [60, 60, 60];
/// La selección se dibuja de nuevo en este color, encima.
const HIGHLIGHT: [u8; 3] = [255, 180, 0];
/// Se muestran grips para a lo sumo tantas entidades seleccionadas.
const MAX_GRIP_ENTITIES: usize = 100;
/// Se dibujan a lo sumo tantos puntos de la selección donde los pondría una herramienta.
const PREVIEW_SEGMENTS: usize = 200_000;

/// Ranuras de malla del renderizador.
const MESH_MODEL: usize = 0;
const MESH_PAPER_SHEET: usize = 1;
const MESH_PAPER: usize = 2;
const MESH_HIGHLIGHT: usize = 3;
/// Desde aquí, una malla del Modelo por cada conjunto de capas congeladas en las vistas de la hoja que se muestra.
const MESH_VIEWPORTS: usize = 4;

#[derive(Default)]
pub struct App {
    pub(crate) doc: Option<Doc>,
    /// Copias del dibujo mientras tiene cambios sin guardar
    pub(crate) autosave: crate::autosave::AutoSave,
    /// Copias que dejó un sumi-2d que se cerró sin quitarlas: se ofrecen al empezar
    pub(crate) recovery: Vec<PathBuf>,
    pub(crate) renderer: Option<Renderer>,
    /// Lo que tiene la GPU: la revisión del dibujo, su hoja y la selección que se le dio
    pub(crate) uploaded: Option<(u64, usize, Vec<s2d_core::Handle>)>,
    /// Una caja para mostrar en lugar de los límites cuando el dibujo aparece por primera vez
    pub(crate) window: Option<(DVec2, DVec2)>,
    /// El último mensaje para la barra de estado
    pub(crate) message: String,
    /// El título de la ventana, como se fijó la última vez
    pub(crate) title: String,
    /// Los archivos recientes, como se leyeron por última vez (la flecha del botón Abrir)
    pub(crate) recent: Vec<String>,
    /// Dónde está el cursor, en unidades del dibujo
    /// La ventana de selección que se arrastra: dónde empezó, en píxeles de la vista
    pub(crate) drag_from: Option<egui::Pos2>,
    /// El grip que se mueve: su entidad, qué grip, dónde estaba
    pub(crate) grip: Option<(s2d_core::Handle, usize, DVec2)>,
    /// La herramienta en marcha (Seleccionar cuando no hay)
    pub(crate) job: Job,
    /// La última herramienta iniciada, para un Enter vacío
    pub(crate) last_tool: Option<Tool>,
    /// Lo que se escribió en la línea de comandos
    pub(crate) command: String,
    /// El mouse en unidades del dibujo (con snap) y el snap que lo atrapó
    pub(crate) mouse: Option<(DVec2, Option<SnapKind>)>,
    /// Los snaps de objeto activados (bits de `SnapKind`)
    pub(crate) snap_modes: u32,
    /// Dibujo ortogonal (F8, el botón de la barra de estado): los puntos se mantienen en horizontal o vertical respecto del último
    pub(crate) ortho: bool,
    /// Los píxeles de la vista por unidad del dibujo, para las herramientas
    pub(crate) zoom: f64,
    /// Un texto nuevo que se arrastra desde su punto 1
    pub(crate) text_from: Option<DVec2>,
    /// Un arrastre en el texto que se escribe está seleccionando
    text_selecting: bool,
    /// Lo que se copió (el `CadClipboard` de Gambas)
    pub(crate) clipboard: Clipboard,
    /// El administrador de capas, mientras está abierto
    pub(crate) layers_dialog: Option<LayersDialog>,
    /// El diálogo de estilos de cota, mientras está abierto
    pub(crate) dimstyles_dialog: Option<DimStylesDialog>,
    /// Los ajustes del programa
    pub(crate) config: Config,
    /// El diálogo de ajustes (los del dibujo o los del programa), mientras está abierto
    pub(crate) settings_dialog: Option<SettingsDialog>,
    /// Lo que muestra el panel izquierdo
    pub(crate) side: Side,
    /// La pestaña de biblioteca de bloques (se hace al mostrarla por primera vez)
    pub(crate) library_tab: Option<LibraryTab>,
    /// Preguntando dónde va un bloque en la biblioteca
    pub(crate) add_to_library: Option<AddToLibrary>,
    /// La pestaña Bloques
    pub(crate) blocks_tab: BlocksTab,
    /// El panel de propiedades: el tipo de entidad que se muestra (vacío: todos), y los textos que se editan por clave de fila
    pub(crate) prop_filter: String,
    pub(crate) prop_texts: std::collections::BTreeMap<String, String>,
    /// Los valores de atributo que se piden al insertar un bloque
    pub(crate) attrib_dialog: Option<AttribDialog>,
    /// El creador de bloques, mientras está abierto
    pub(crate) block_creator: Option<BlockCreator>,
    /// Las plumas de trazado, mientras están abiertas
    pub(crate) pens_dialog: Option<PensDialog>,
    /// Una copia con punto base esperando el contexto de la ventana: cortar, y el punto
    pub(crate) copy_request: Option<(bool, Option<DVec2>)>,
    /// El menú pidió una copia (falso) o un corte (verdadero) con punto base
    pub(crate) copy_base_start: Option<bool>,
    /// El diálogo de hojas (hoja de papel nueva, o nombre y papel de una hoja)
    pub(crate) sheet_dialog: Option<SheetDialog>,
    /// El diálogo de impresión, mientras está abierto
    pub(crate) print_dialog: Option<PrintDialog>,
    /// Para qué diálogo son los puntos que se eligen (Tool::Pick)
    pub(crate) pick_for: PickFor,
    /// El tamaño de la vista del dibujo, en puntos
    pub(crate) view_size: DVec2,
    /// El informe de errores, mientras está abierto (tras un panic, la ventana entera)
    pub(crate) report_win: Option<crate::errors::ReportWin>,
    /// Un panic dejó una copia de recuperación: una salida limpia no debe quitarla
    pub(crate) crashed: bool,
    /// La ventana Acerca de (`fAbout`), mientras está abierta
    pub(crate) about: Option<crate::infowin::About>,
    /// La ventana del registro (`fDebug`), mientras está abierta
    pub(crate) log_window: bool,
    /// La entidad que muestra F5 (`FInspector`) y dónde estaba el mouse entonces
    pub(crate) inspector: Option<(s2d_core::Handle, egui::Pos2)>,
    /// Los comandos que empiezan con lo escrito (`FCompletion`)
    pub(crate) completion: crate::completion::Completion,
    /// Un DWG que se convierte a DXF en segundo plano
    pub(crate) converting: Option<Converting>,
    /// Zoom ventana (el botón de la barra): el próximo arrastre es la caja a mostrar
    pub(crate) zoom_window: bool,
    /// La entidad bajo el mouse al seleccionar (`HoveredEntity`), y dónde estaba el mouse cuando se la buscó
    pub(crate) hovered: Option<(egui::Pos2, Option<s2d_core::Handle>)>,
    /// Las coordenadas de la barra de estado, como se muestran o se escriben
    pub(crate) coord_x: String,
    pub(crate) coord_y: String,
    /// El cursor en unidades del dibujo (sin snap) y en puntos de la ventana, mientras está sobre el dibujo
    pub(crate) cursor_at: Option<DVec2>,
    pub(crate) cursor_px: Option<egui::Pos2>,
    /// El formato de los textos nuevos (`gcd.TextFont`, `TextBold`...): la barra de texto lo muestra y lo fija
    pub(crate) text_format: crate::textedit::TextBar,
    /// La hoja que se muestra una vez leído el dibujo que se convierte (`--sheet`)
    pub(crate) pending_sheet: Option<String>,
    /// Caddy, el asistente, y su ventana
    pub(crate) ai: crate::ai::Assistant,
}

/// Un DWG que se convierte: el DWG, cuándo empezó, y el DXF escrito (o por qué no) al terminar
pub(crate) struct Converting {
    dwg: PathBuf,
    started: Instant,
    done: std::sync::mpsc::Receiver<Result<PathBuf, String>>,
}

/// Si un archivo es un DWG
fn is_dwg(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dwg"))
}

/// Lo que muestra el panel derecho.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) enum Side {
    #[default]
    Props,
    Layers,
    Blocks,
    Library,
}

/// Quién pidió los puntos que se eligen en el dibujo.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) enum PickFor {
    #[default]
    Nobody,
    /// El punto de inserción del creador de bloques
    BlockBase,
    /// La ventana a imprimir
    PrintWindow,
    /// Copiar o cortar con punto base
    CopyBase { cut: bool },
}

impl App {
    pub fn new() -> App {
        let config = Config::load();
        tools::set_inquiry_digits(config.digits_inquiries);
        s2d_core::lineweights::set_default_mm(config.lw_default);
        let autosave = crate::autosave::AutoSave::default();
        let recovery = crate::autosave::left_over(&autosave.dir, autosave.pid);
        App { snap_modes: snap::DEFAULT_MODES, config, autosave, recovery, ..Default::default() }
    }

    /// El conversor de DWG instalado, el elegido en los ajustes primero (`main.module`)
    fn converter(&self) -> Option<s2d_dxf::dwg::Converter> {
        s2d_dxf::dwg::find(self.config.converter_name(), None)
    }

    /// Lee un DXF, .gcd de GambasCAD o DWG y lo muestra. Un DWG se convierte a DXF en segundo plano (ODA File Converter o
    /// LibreDWG); el dibujo aparece cuando se lee.
    pub fn open(&mut self, path: &Path) {
        if !is_dwg(path) {
            self.read(path, path, Instant::now());
            return;
        }
        let Some(c) = self.converter() else {
            self.message = tr("DWG files need the ODA File Converter or LibreDWG (dwgread) installed");
            sumi_report::log::warning(&format!("No DWG converter to open {}", path.display()), "App::open");
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let (dwg, work) = (path.to_path_buf(), crate::settings::config_dir().unwrap_or_else(std::env::temp_dir));
        sumi_report::log::info(&format!("Converting {} with {}", path.display(), c.kind.name()), "App::open");
        std::thread::spawn(move || {
            let _ = tx.send(s2d_dxf::dwg::dwg_to_dxf(&c, &dwg, &work));
        });
        self.message = tf("Converting {0}…", &[&path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())]);
        self.converting = Some(Converting { dwg: path.to_path_buf(), started: Instant::now(), done: rx });
    }

    /// El DWG que se convierte, cuando su DXF está listo: se lee como el DWG (`Can't open file: Error On conversion`).
    fn conversion_done(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.converting else { return };
        match c.done.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.converting = None,
            Ok(result) => {
                let c = self.converting.take().unwrap();
                match result {
                    Ok(dxf) => {
                        self.read(&dxf, &c.dwg, c.started);
                        if let Some(name) = self.pending_sheet.take() {
                            self.show_sheet(&name);
                        }
                    }
                    Err(e) => {
                        sumi_report::log::error(&format!("Could not convert {}: {e}", c.dwg.display()), "App::conversion_done");
                        self.message = tf("Can't open file: Error On conversion ({0})", &[&e]);
                    }
                }
            }
        }
    }

    /// Lee `file` (DXF o .gcd) como el dibujo en `path` (un DWG leído desde su DXF conserva la ruta del DWG).
    fn read(&mut self, file: &Path, path: &Path, start: Instant) {
        let gcd = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("gcd"));
        let loaded = if gcd { s2d_dxf::read_gcd(file) } else { s2d_dxf::read_dxf(file) };
        match loaded {
            Ok(l) => {
                let mut doc = Doc::new(l.drawing, Some(path.to_path_buf()));
                doc.load_seconds = start.elapsed().as_secs_f64();
                sumi_report::log::info(&format!("Opened {} ({} warnings)", path.display(), l.warnings.len()), "App::open");
                self.message = match l.warnings.len() {
                    0 => String::new(),
                    n => format!("{n} warnings while reading: {}", l.warnings[0]),
                };
                self.doc = Some(doc);
                self.uploaded = None;
                let full = sumi_recent::canonical(path);
                // no las copias guardadas para recuperar
                let copy = self.autosave.dir.exists() && full.starts_with(sumi_recent::canonical(&self.autosave.dir));
                if let Err(e) = if copy { Ok(()) } else { crate::settings::add_recent(&full.to_string_lossy()) } {
                    sumi_report::log::warning(&format!("Could not keep the recent files: {e}"), "App::open");
                }
            }
            Err(e) => {
                sumi_report::log::warning(&format!("Could not open {}: {e}", path.display()), "App::open");
                self.message = format!("{}: {e}", path.display());
            }
        }
    }

    /// Muestra la caja `(lo, hi)` del dibujo, una vez que la vista conoce su tamaño.
    pub fn show_window(&mut self, lo: DVec2, hi: DVec2) {
        self.window = Some((lo, hi));
    }

    /// Muestra la hoja con ese nombre.
    pub fn show_sheet(&mut self, name: &str) {
        if self.converting.is_some() {
            self.pending_sheet = Some(name.to_string());
        }
        if let Some(doc) = self.doc.as_mut() {
            if let Some(i) = doc.drawing.sheets.iter().position(|s| s.name == name) {
                doc.sheet = i;
            }
        }
    }

    /// Esta ventana está ocupada con un dibujo: uno nuevo u otro archivo se abre en otro sumi-2d (cada dibujo su propia
    /// ventana, como las pestañas de GambasCAD). Un dibujo nuevo sin tocar no cuenta.
    fn busy(&self) -> bool {
        self.converting.is_some() || self.doc.as_ref().is_some_and(|d| d.path.is_some() || d.can_undo() || d.can_redo())
    }

    /// Inicia otro sumi-2d con estos argumentos
    fn another_window(&mut self, args: &[std::ffi::OsString]) {
        let started = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(args).spawn());
        match started {
            Ok(_) => sumi_report::log::info(&format!("Another window for {args:?}"), "App::another_window"),
            Err(e) => {
                sumi_report::log::warning(&format!("Could not start another window: {e}"), "App::another_window");
                self.message = tf("Could not open another window: {0}", &[&e]);
            }
        }
    }

    /// Nuevo: aquí cuando esta ventana está libre, si no en otra ventana
    pub(crate) fn file_new(&mut self) {
        if self.busy() {
            self.another_window(&["--new".into()]);
        } else {
            self.new_drawing();
        }
    }

    /// Abre un archivo: aquí cuando esta ventana está libre, si no en otra ventana (el dibujo que ya se muestra aquí:
    /// nada que hacer)
    pub(crate) fn file_open(&mut self, path: &Path) {
        if !self.busy() {
            self.open(path);
            return;
        }
        let same = |p: &Path| std::fs::canonicalize(p).ok();
        if self.doc.as_ref().and_then(|d| d.path.as_deref()).is_some_and(|p| same(p).is_some() && same(p) == same(path)) {
            self.message = tr("That drawing is the one shown");
            return;
        }
        self.another_window(&[path.as_os_str().to_os_string()]);
    }

    pub fn new_drawing(&mut self) {
        self.doc = Some(Doc::new(Drawing::blank(), None));
        self.uploaded = None;
        self.message.clear();
    }

    pub(crate) fn open_dialog(&mut self) {
        // DWG cuando hay un conversor (el filtro de `file_open`)
        let mut kinds = vec!["dxf", "DXF", "gcd"];
        if self.converter().is_some() {
            kinds.extend(["dwg", "DWG"]);
        }
        if let Some(f) = rfd::FileDialog::new().add_filter(tr("Drawings"), &kinds).pick_file() {
            self.file_open(&f);
        }
    }

    /// Guarda donde vino el dibujo, como DXF, o como DWG (AutoCAD 2010) por el ODA File Converter (`file_save`); un
    /// .gcd, o un DWG sin ODA, pregunta dónde (como DXF).
    pub(crate) fn save(&mut self, ask: bool) {
        let oda = self.converter().filter(|c| c.kind == s2d_dxf::dwg::Kind::Oda);
        let Some(doc) = self.doc.as_mut() else { return };
        let target = match (&doc.path, ask) {
            (Some(p), false) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf")) => Some(p.clone()),
            (Some(p), false) if is_dwg(p) && oda.is_some() => Some(p.clone()),
            _ => {
                let mut d = rfd::FileDialog::new().add_filter(tr("DXF drawings (2010)"), &["dxf"]);
                if oda.is_some() {
                    d = d.add_filter(tr("DWG drawings (2010)"), &["dwg"]);
                }
                if let Some(p) = &doc.path {
                    let keep = is_dwg(p) && oda.is_some();
                    let name = if keep { p.clone() } else { p.with_extension("dxf") };
                    d = d.set_file_name(name.file_name().map_or("drawing.dxf".into(), |n| n.to_string_lossy().into_owned()));
                }
                // sin extensión: DXF
                d.save_file().map(|p| if p.extension().is_none() { p.with_extension("dxf") } else { p })
            }
        };
        let Some(path) = target else { return };
        let written = match (&oda, is_dwg(&path)) {
            (Some(c), true) => {
                // primero el DXF, luego convertido
                let work = crate::settings::config_dir().unwrap_or_else(std::env::temp_dir);
                let dxf = std::env::temp_dir().join(format!("sumi-2d-{}.dxf", std::process::id()));
                let r = s2d_dxf::write_dxf(&dxf, &doc.drawing).map_err(|e| e.to_string()).and_then(|()| s2d_dxf::dwg::dxf_to_dwg(c, &dxf, &path, &work));
                let _ = std::fs::remove_file(&dxf);
                r
            }
            (None, true) => Err(tr("Saving as DWG needs the ODA File Converter")),
            _ => s2d_dxf::write_dxf(&path, &doc.drawing).map_err(|e| e.to_string()),
        };
        match written {
            Ok(()) => {
                doc.path = Some(path.clone());
                doc.saved = true;
                sumi_report::log::info(&format!("Saved {}", path.display()), "App::save");
                self.message = format!("Saved {}", path.display());
            }
            Err(e) => {
                sumi_report::log::error(&format!("Could not save {}: {e}", path.display()), "App::save");
                self.message = format!("Could not save {}: {e}", path.display());
            }
        }
    }
}

impl App {
    /// Las copias que dejó un sumi-2d que se cerró (`OfferRecovery`): Abrir muestra una, como dibujo nuevo para guardar
    /// en algún lado; Descartar las quita todas; Después las conserva para el próximo inicio.
    fn recovery_question(&mut self, ctx: &egui::Context) {
        if self.recovery.is_empty() {
            return;
        }
        let mut open = None;
        let mut close = false;
        egui::Window::new(tr("Recovered drawings")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(format!("sumi-2d closed unexpectedly last time. {} drawing(s) were saved before closing.", self.recovery.len()));
            for f in &self.recovery {
                ui.horizontal(|ui| {
                    if ui.button(tr("Open")).clicked() {
                        open = Some(f.clone());
                    }
                    let when = std::fs::metadata(f).and_then(|m| m.modified()).ok().map(chrono_like).unwrap_or_default();
                    ui.label(format!("{} {when}", f.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string())));
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Discard")).clicked() {
                    for f in &self.recovery {
                        let _ = std::fs::remove_file(f);
                    }
                    close = true;
                }
                if ui.button(tr("Later")).clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.recovery.clear();
        }
        if let Some(f) = open {
            self.open(&f);
            // se guarda con "Guardar como", no en la carpeta de recuperación
            if let Some(doc) = self.doc.as_mut().filter(|d| d.path.as_deref() == Some(f.as_path())) {
                doc.path = None;
                doc.saved = false;
                let _ = std::fs::remove_file(&f);
                self.message = format!("Recovered {}: save it with Save as", f.display());
            }
            self.recovery.retain(|x| *x != f);
        }
    }
}

impl App {
    /// Tras un panic: una copia del dibujo si tiene trabajo que perder (`SaveRecovery`: cambios sin guardar), donde el
    /// autoguardado pone sus copias, así el próximo inicio la ofrece. Si se escribió una.
    pub(crate) fn save_recovery(&mut self) -> bool {
        let Some(doc) = self.doc.as_ref().filter(|d| !d.saved) else { return false };
        // la copia del autoguardado, si ésta falla, queda también
        self.crashed = true;
        let m = self.autosave.save_now(&doc.drawing, doc.path.as_deref());
        let ok = m.starts_with("Autosaved");
        if ok {
            sumi_report::log::info(&format!("Recovery copy: {m}"), "App::save_recovery");
        } else {
            sumi_report::log::error(&format!("Could not save a recovery copy: {m}"), "App::save_recovery");
        }
        ok
    }

    /// Lo que dice el informe que hacía sumi-2d (el Context de `BuildReport`)
    pub(crate) fn report_context(&self) -> Vec<String> {
        let mut v = vec![format!("Active tool: {}", self.job.tool.name())];
        if let Some(d) = &self.doc {
            let name = d.path.as_ref().and_then(|p| p.file_name()).map_or("-".into(), |n| n.to_string_lossy().into_owned());
            let sheet = d.drawing.sheets.get(d.sheet).map_or("-", |s| s.name.as_str());
            let n = d.drawing.blocks.get(&d.sheet_block()).map_or(0, |b| b.entities.len());
            v.push(format!("Drawing: {name}, sheet {sheet}, {n} entities, {} selected{}", d.selection.len(), if d.saved { "" } else { ", unsaved changes" }));
        }
        v
    }
}

/// Hace cuánto se escribió un archivo, para la pregunta de recuperación.
fn chrono_like(t: std::time::SystemTime) -> String {
    let Ok(age) = t.elapsed() else { return String::new() };
    let m = age.as_secs() / 60;
    match m {
        0 => "(just now)".into(),
        1..=59 => format!("({m} min ago)"),
        60..=2879 => format!("({} h ago)", m / 60),
        _ => format!("({} days ago)", m / 1440),
    }
}

impl eframe::App for App {
    /// Una salida limpia: las copias no hacen falta (`AutoSave.ForgetAll`).
    /// Tras un panic la copia queda, para ofrecerla en el próximo inicio.
    fn on_exit(&mut self) {
        if !self.crashed {
            crate::autosave::forget_all(&self.autosave.dir, self.autosave.pid);
        }
        sumi_report::log::info("sumi-2d closed", "App::on_exit");
    }

    /// Un panic en un cuadro se atrapa: se guarda el dibujo y se muestra el informe (errors.rs, el ErrorReport de Gambas).
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.crash_mode() {
            self.report_window(&ctx, Some(ui));
            return;
        }
        if let Err(c) = sumi_report::report::guard(|| self.frame(ui, frame)) {
            self.crashed(c);
            ctx.request_repaint();
        }
    }
}

impl App {
    fn frame(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // la ventana dice qué dibujo tiene (cada dibujo tiene su propia ventana)
        let title = match self.doc.as_ref() {
            Some(d) => {
                let name = d.path.as_deref().map_or(tr("<new>"), shown_path);
                format!("{name}{} - sumi-2d", if d.saved { "" } else { " *" })
            }
            None => "sumi-2d".to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        // cuadros lentos en el registro (debug): con dibujos grandes, lo que cuesta la pantalla
        {
            static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
            let now = std::time::Instant::now();
            if let Ok(mut last) = LAST.lock() {
                if let Some(ms) = last.map(|l| now.duration_since(l).as_secs_f64() * 1000.0).filter(|ms| *ms > 250.0 && *ms < 5000.0 && ctx.input(|i| i.pointer.has_pointer())) {
                    sumi_report::log::debug(&format!("A frame took {ms:.0} ms"), "App::frame");
                }
                *last = Some(now);
            }
        }
        crate::errors::crash_test(self.doc.as_mut());
        self.conversion_done(&ctx);
        self.recovery_question(&ctx);
        let idle = self.job.tool == Tool::Select && self.job.points.is_empty();
        let drawing = self.doc.as_ref().map(|d| (&d.drawing, d.path.as_deref(), d.saved));
        if let Some(m) = self.autosave.tick(drawing, self.config.autosave_minutes, idle) {
            self.message = m;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(60));
        self.shortcuts(&ctx);
        let mut zoom_extents = false;
        egui::Panel::top("tools").show(ui, |ui| self.top_bar(ui, &mut zoom_extents));
        self.hatch_dialog(&ctx);
        self.layers_dialog(&ctx);
        if let (Some(dlg), Some(doc)) = (self.dimstyles_dialog.as_mut(), self.doc.as_mut()) {
            if dlg.show(&ctx, doc) {
                self.dimstyles_dialog = None;
            }
        }
        self.settings_dialog(&ctx);
        self.block_dialogs(&ctx);
        self.print_dialog(&ctx);
        self.add_to_library_dialog(&ctx);
        self.sheet_dialog(&ctx);
        self.report_window(&ctx, None);
        self.info_windows(&ctx);
        self.ai_poll(&ctx);
        self.ai_window(&ctx);
        if let Some(cut) = self.copy_base_start.take() {
            self.start_copy_base(cut);
        }
        if let Some((cut, base)) = self.copy_request.take() {
            self.copy_at(&ctx, cut, base);
        }
        if let (Some(dlg), Some(doc)) = (self.pens_dialog.as_mut(), self.doc.as_mut()) {
            match dlg.show(&ctx) {
                Some(true) => {
                    doc.drawing.plot_pens = dlg.result();
                    doc.drawing.plot_pens_file = dlg.file.clone();
                    doc.saved = false;
                    // las hojas de papel muestran los anchos de las plumas
                    doc.redraw_all();
                    self.pens_dialog = None;
                }
                Some(false) => self.pens_dialog = None,
                None => {}
            }
        }
        egui::Panel::left("palette").resizable(false).exact_size(176.0).show(ui, |ui| self.palette(ui));
        egui::Panel::right("right").resizable(true).default_size(280.0).min_size(240.0).max_size(560.0).show(ui, |ui| self.right_panel(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::bottom("sheets").show(ui, |ui| self.sheet_tabs(ui));
        let view = egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            self.view(ui, frame, zoom_extents);
            ui.max_rect()
        });
        self.cursor_boxes(&ctx, view.inner);
    }
}

impl App {
    /// Copiar o cortar con punto base: el punto que se pide, Enter para ninguno (`cadCopyBase`).
    fn start_copy_base(&mut self, cut: bool) {
        let Some(doc) = self.doc.as_mut() else { return };
        if doc.selection.is_empty() {
            self.message = tr("Select entities first");
            return;
        }
        self.job.abandon(doc);
        self.job = Job::pick("Base point (Enter: none)", "", 1);
        self.job.pick_optional = true;
        self.pick_for = PickFor::CopyBase { cut };
    }

    /// Copia la selección al portapapeles, y con `cut` la borra.
    fn copy(&mut self, ctx: &egui::Context, cut: bool) {
        self.copy_at(ctx, cut, None);
    }

    /// Como `copy`, con el punto que sigue al mouse al pegar.
    fn copy_at(&mut self, ctx: &egui::Context, cut: bool, base: Option<DVec2>) {
        let Some(doc) = self.doc.as_mut() else { return };
        match self.clipboard.copy_with_base(doc, base) {
            Some(text) => {
                let n = doc.selection.len();
                ctx.copy_text(text);
                if cut {
                    doc.delete_selection();
                }
                self.message = format!("{} {n} entities", if cut { "Cut" } else { "Copied" });
            }
            None => self.message = tr("Nothing selected to copy"),
        }
    }

    /// Pega el texto del portapapeles: lo pegado queda seleccionado y sigue al mouse hasta que un clic lo deja.
    fn paste(&mut self, text: &str) {
        if let crate::clipboard::Content::Files(files) = crate::clipboard::classify(text) {
            return self.paste_files(&files);
        }
        let Some(doc) = self.doc.as_mut() else { return };
        // donde está el mouse, o el centro de la vista
        let at = self.mouse.map(|m| m.0).or_else(|| doc.views.get(&doc.sheet).map(|v| v.center)).unwrap_or_default();
        match self.clipboard.paste(doc, text, at) {
            Ok(p) => {
                self.job.abandon(doc);
                doc.selection = p.handles.into_iter().collect();
                self.job = Job::move_from(p.base);
                self.message = match crate::clipboard::classify(text) {
                    crate::clipboard::Content::Table { rows, cols } => tf("Pasted a table of {0} rows and {1} columns: click where it goes", &[&rows.to_string(), &cols.to_string()]),
                    crate::clipboard::Content::Entities => tr("Pasted drawing entities: click where they go"),
                    _ => tr("Pasted text: click where it goes"),
                };
            }
            Err(m) => self.message = m,
        }
    }

    /// Dónde se guardan las imágenes pegadas: junto al dibujo (su carpeta `images`), o en la carpeta del programa
    /// mientras no tiene archivo.
    fn pictures_dir(&self) -> std::path::PathBuf {
        match self.doc.as_ref().and_then(|d| d.path.as_ref()).and_then(|p| p.parent()) {
            Some(d) => d.join("images"),
            None => crate::settings::config_dir().unwrap_or_default().join("pasted"),
        }
    }

    /// Ctrl+V encontró una imagen y ningún texto (egui-winit): las celdas de una planilla vienen primero como texto, así
    /// que el texto se intenta de nuevo aquí (la lectura propia de arboard), y sólo después se pega la imagen.
    fn paste_image(&mut self, img: &egui::ColorImage) {
        if let Some(text) = crate::clipboard::clipboard_text().filter(|t| !t.trim().is_empty()) {
            self.paste(&text);
            return;
        }
        let dir = self.pictures_dir();
        match crate::clipboard::save_picture(&dir, img.size[0], img.size[1], img.pixels.iter().flat_map(|c| c.to_array())) {
            Some(f) => self.paste_files(&[f]),
            None => self.message = tr("The picture could not be saved"),
        }
    }

    /// El botón Pegar: el portapapeles leído aquí (primero texto: celdas de planilla; luego una imagen, luego archivos).
    pub(crate) fn paste_clipboard(&mut self) {
        if let Some(text) = crate::clipboard::clipboard_text().filter(|t| !t.trim().is_empty()) {
            return self.paste(&text);
        }
        let dir = self.pictures_dir();
        let files = crate::clipboard::clipboard_pictures(&dir);
        if files.is_empty() {
            self.message = tr("The clipboard is empty");
        } else {
            self.paste_files(&files);
        }
    }

    /// Los archivos de imagen pasan a ser IMAGEs que siguen al mouse.
    fn paste_files(&mut self, files: &[std::path::PathBuf]) {
        let Some(doc) = self.doc.as_mut() else { return };
        let view = doc.views.get(&doc.sheet).cloned();
        let at = self.mouse.map(|m| m.0).or_else(|| view.as_ref().map(|v| v.center)).unwrap_or_default();
        let width = view.map_or(100.0, |v| 400.0 / v.zoom.max(1e-9));
        match crate::clipboard::paste_pictures(doc, files, at, width) {
            Ok(p) => {
                self.job.abandon(doc);
                doc.selection = p.handles.into_iter().collect();
                self.job = Job::move_from(p.base);
                self.message = tr("Paste: click where it goes");
            }
            Err(m) => self.message = m,
        }
    }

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
        // los campos de texto conservan sus propias teclas; con un diálogo abierto (modal en Gambas) el dibujo no toma ninguna
        if ctx.egui_wants_keyboard_input() || self.layers_dialog.is_some() || self.dimstyles_dialog.is_some() || self.settings_dialog.is_some() || self.attrib_dialog.is_some() || self.pens_dialog.is_some() || self.sheet_dialog.is_some() || self.add_to_library.is_some() || (self.print_dialog.is_some() && self.job.tool != Tool::Pick) {
            return;
        }
        if self.job.text.is_some() {
            self.type_text(ctx);
            return;
        }
        // Ctrl+C, Ctrl+X y Ctrl+V llegan como estos
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Copy => self.copy(ctx, false),
                egui::Event::Cut => self.copy(ctx, true),
                egui::Event::Paste(text) => self.paste(&text),
                // egui-winit da esto cuando el portapapeles tiene una imagen y ningún texto que pudiera leer
                egui::Event::PasteImage(img) => self.paste_image(&img),
                _ => {}
            }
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
        // la lista de comandos abierta: las flechas eligen y Esc la cierra (Enter toma el elegido, abajo)
        if self.completion.visible() {
            if pressed(Modifiers::NONE, Key::ArrowDown) {
                self.completion.move_sel(1);
            }
            if pressed(Modifiers::NONE, Key::ArrowUp) {
                self.completion.move_sel(-1);
            }
            if pressed(Modifiers::NONE, Key::Escape) {
                self.completion.hide();
            }
        }
        if pressed(Modifiers::NONE, Key::F5) {
            // la primera entidad seleccionada, junto al mouse (FInspector); sin selección desaparece
            self.inspector = doc.selected().first().map(|e| (e.handle, ctx.pointer_latest_pos().unwrap_or_default()));
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            // primero lo escrito, luego un grip que se mueve, luego la herramienta, luego la selección
            if !self.command.is_empty() {
                self.command.clear();
            } else if self.grip.is_some() {
                self.grip = None;
            } else if self.job.tool != Tool::Select {
                self.job.abandon(doc);
                self.job = Job::default();
                self.message = tr("Cancelled");
            } else {
                doc.selection.clear();
            }
            self.drag_from = None;
        }
        if pressed(Modifiers::NONE, Key::F7) {
            self.config.grid_on = !self.config.grid_on;
            let _ = self.config.save();
        }
        if pressed(Modifiers::NONE, Key::F6) {
            self.config.dyn_input = !self.config.dyn_input;
            let _ = self.config.save();
        }
        if pressed(Modifiers::NONE, Key::F8) {
            self.ortho = !self.ortho;
            self.message = if self.ortho { tr("Ortho on") } else { tr("Ortho off") };
        }
        if pressed(Modifiers::NONE, Key::F3) {
            // F3 (AutoCAD): todos los snaps apagados, o de vuelta a los habituales
            self.snap_modes = if self.snap_modes == 0 { snap::DEFAULT_MODES } else { 0 };
        }
        if pressed(Modifiers::NONE, Key::Backspace) {
            self.command.pop();
        }
        // el texto escrito va a la línea de comandos
        let typed: String = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None })
                .collect()
        });
        self.command.push_str(&typed);
        self.completion.update(&self.command, self.job.tool == Tool::Select && self.grip.is_none());
        if pressed(Modifiers::NONE, Key::Enter) {
            self.command = self.completion.on_enter(&self.command);
            self.submit();
        }
    }

    /// Las teclas mientras se escribe un texto (todas van a él): Enter termina, Ctrl+Enter es una línea nueva, Esc
    /// cancela.
    fn type_text(&mut self, ctx: &egui::Context) {
        use egui::{Event, Key};
        let events = ctx.input(|i| i.events.clone());
        let Some(doc) = self.doc.as_mut() else { return };
        for ev in events {
            let Some(t) = self.job.text.as_mut() else { break };
            let key = match ev {
                Event::Text(s) => TextKey::Type(s),
                Event::Key { key, pressed: true, modifiers, .. } => match key {
                    Key::Enter if modifiers.command => TextKey::NewLine,
                    Key::Enter => {
                        let mouse = self.mouse.map(|m| m.0);
                        if let Err(e) = self.job.input(doc, Input::Text(String::new()), mouse, self.zoom) {
                            self.message = e;
                        }
                        self.job = Job::default();
                        break;
                    }
                    Key::Escape => {
                        self.job.abandon(doc);
                        self.job = Job::default();
                        self.message = tr("Cancelled");
                        break;
                    }
                    Key::Backspace => TextKey::Backspace,
                    Key::Delete => TextKey::Delete,
                    Key::A if modifiers.command => TextKey::SelectAll,
                    Key::ArrowLeft if modifiers.shift => TextKey::SelectLeft,
                    Key::ArrowRight if modifiers.shift => TextKey::SelectRight,
                    Key::Home if modifiers.shift => TextKey::SelectHome,
                    Key::End if modifiers.shift => TextKey::SelectEnd,
                    Key::ArrowLeft => TextKey::Left,
                    Key::ArrowRight => TextKey::Right,
                    Key::Home => TextKey::Home,
                    Key::End => TextKey::End,
                    _ => continue,
                },
                _ => continue,
            };
            t.key(key);
        }
    }

    /// La barra de texto, mientras se escribe un texto: su altura, negrita, cursiva, subrayado, tachado.
    /// El color, tipo de línea y ancho de línea de las entidades nuevas (los botones de color, tipo de línea y ancho de
    /// Gambas, las acciones `color_*`, `ltype_change_*` y `linewt_change_*`): una elección también cambia las entidades
    /// seleccionadas (un paso de deshacer) y borra la selección; un texto que se escribe toma el color (`TopBarColor`).
    pub(crate) fn current_bar(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_mut() else { return };
        let st = &doc.drawing.settings;
        let mut color = if (0..=256).contains(&st.current_color) { st.current_color } else { 256 };
        let mut line_type = if st.current_line_type.is_empty() { "BYLAYER".to_string() } else { st.current_line_type.to_uppercase() };
        if !matches!(line_type.as_str(), "BYLAYER" | "BYBLOCK") {
            line_type = st.current_line_type.clone();
        }
        let mut width = s2d_core::lineweights::snap(st.current_line_width);
        let color_changed = ui.scope(|ui| dialogs::color_button(ui, &mut color, true)).inner;
        let type_changed = dialogs::line_type_combo(ui, "current_line_type", &doc.drawing, &mut line_type, true);
        let width_changed = dialogs::width_combo(ui, "current_line_width", &mut width, true);
        if color_changed {
            doc.drawing.settings.current_color = color;
            doc.modify_selection("Change colour", |e| e.color = color);
            if let Some(t) = self.job.text.as_mut() {
                t.change_color(color);
            }
        }
        if type_changed {
            doc.drawing.settings.current_line_type = line_type.clone();
            doc.modify_selection("Change line type", |e| e.line_type = line_type.clone());
        }
        if width_changed {
            doc.drawing.settings.current_line_width = width;
            doc.modify_selection("Change line width", |e| e.line_width = width);
        }
        if color_changed || type_changed || width_changed {
            doc.saved = false;
            doc.selection.clear();
        }
    }

    /// El formato de texto (`cmbTextFont`, `cmbTextHeight`, B / I / S / U), siempre en la barra de herramientas como la de
    /// Gambas: mientras se escribe un texto es el de ese texto (todo el texto lo toma de una vez); si no, el de los
    /// textos nuevos, con la altura de texto del dibujo. Un texto que se escribe también deja su formato para el próximo.
    pub(crate) fn text_bar(&mut self, ui: &mut egui::Ui) {
        let drawing_height = self.doc.as_ref().map_or(2.5, |d| d.drawing.settings.text_height);
        let mut bar = match &self.job.text {
            Some(t) => t.shown_bar(),
            None => crate::textedit::TextBar { height: drawing_height, ..self.text_format.clone() },
        };
        // se muestra como lo toma el campo (un dibujo puede no tener): no es un cambio por sí mismo
        bar.height = bar.height.clamp(0.001, 1e6);
        let before = bar.clone();
        let shown = if bar.font.is_empty() { tr("(style font)") } else { bar.font.clone() };
        egui::ComboBox::from_id_salt("text_font")
            .selected_text(shown)
            .width(88.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut bar.font, String::new(), tr("(style font)"));
                for name in s2d_core::lff::names() {
                    ui.selectable_value(&mut bar.font, name.to_string(), name);
                }
            })
            .response
            .on_hover_text(tr("Font for new texts"));
        let r = ui.add(egui::DragValue::new(&mut bar.height).range(0.001..=1e6).speed(0.05)).on_hover_text(tr("Height for new texts"));
        if r.lost_focus() || r.drag_stopped() {
            r.surrender_focus();
        }
        egui::ComboBox::from_id_salt("text_heights").selected_text("").width(14.0).show_ui(ui, |ui| {
            for h in [0.1, 0.2, 0.25, 0.5, 1.0, 2.0, 2.5, 5.0, 10.0] {
                ui.selectable_value(&mut bar.height, h, h.to_string());
            }
        });
        let styles: [(&str, &str, egui::RichText, &mut bool); 4] = [
            ("B", "Bold text", egui::RichText::new("B").strong(), &mut bar.bold),
            ("I", "Italic text", egui::RichText::new("I").italics(), &mut bar.italic),
            ("S", "Strike-through text", egui::RichText::new("S").strikethrough(), &mut bar.strike),
            ("U", "Underlined text", egui::RichText::new("U").underline(), &mut bar.underline),
        ];
        for (_, tip, text, on) in styles {
            let b = ui.add(egui::Button::new(text).selected(*on).frame_when_inactive(*on)).on_hover_text(tr(tip));
            if b.clicked() {
                b.surrender_focus();
                *on = !*on;
            }
        }
        // una parte del texto seleccionada: el botón de fracción
        if let Some(t) = self.job.text.as_mut().filter(|t| t.selection().is_some()) {
            let b = ui.add(egui::Button::new("a/b")).on_hover_text(tr("Stack the selected 1/2, 1#2 or 1^2 as a fraction"));
            if b.clicked() {
                b.surrender_focus();
                if !t.stack_selection() {
                    self.message = tr("Select text like 1/2 to stack it");
                }
            }
        }
        if bar == before {
            return;
        }
        if let Some(t) = self.job.text.as_mut().filter(|t| t.selection().is_some()) {
            t.change_bar(&before, bar);
            return;
        }
        self.text_format = crate::textedit::TextBar { height: 0.0, color: 256, ..bar.clone() };
        match self.job.text.as_mut() {
            Some(t) => t.set_bar(bar),
            None => {
                if let Some(d) = self.doc.as_mut().filter(|_| bar.height != before.height) {
                    d.drawing.settings.text_height = bar.height;
                    d.saved = false;
                }
            }
        }
    }

    /// Abre el diálogo que nombra un comando (LAYER / LA, DIMSTYLE / D); falso si no nombra ninguno.
    pub(crate) fn open_dialog_named(&mut self, command: &str) -> bool {
        let command = command.trim().to_uppercase();
        if matches!(command.as_str(), "SETTINGS" | "OPTIONS" | "OP") {
            let st = self.doc.as_ref().map(|d| d.drawing.settings.clone()).unwrap_or_default();
            self.settings_dialog = Some(SettingsDialog::new(false, &st, &self.config));
            return true;
        }
        if matches!(command.as_str(), "COPYBASE" | "CUTBASE") {
            self.start_copy_base(command == "CUTBASE");
            return true;
        }
        let Some(doc) = self.doc.as_ref() else { return false };
        match command.as_str() {
            "DRAWINGSETTINGS" | "UNITS" | "UN" => self.settings_dialog = Some(SettingsDialog::new(true, &doc.drawing.settings, &self.config)),
            "LAYER" | "LA" => self.layers_dialog = Some(LayersDialog::new(&doc.drawing)),
            "DIMSTYLE" | "D" | "DDIM" => self.dimstyles_dialog = Some(DimStylesDialog::new(&doc.drawing)),
            "BLOCK" | "B" | "BMAKE" => self.block_creator = Some(BlockCreator::new(doc)),
            "PRINT" | "PLOT" => self.print_dialog = Some(self.new_print_dialog()),
            "SHEET" | "SHEETS" | "LAYOUT" => self.sheet_dialog = Some(SheetDialog::new(&doc.drawing, doc.sheet)),
            "PLOTPENS" | "PENS" => self.pens_dialog = Some(PensDialog::new(&doc.drawing.plot_pens, &doc.drawing.plot_pens_file)),
            _ => return false,
        }
        true
    }

    /// El diálogo de ajustes: Aplicar y Aceptar ponen los ajustes en uso (los del programa se guardan enseguida).
    fn settings_dialog(&mut self, ctx: &egui::Context) {
        let Some(dlg) = self.settings_dialog.as_mut() else { return };
        let styles: Vec<String> = self.doc.as_ref().map(|d| d.drawing.mline_styles.keys().cloned().collect()).unwrap_or_default();
        let Some(answer) = dlg.show(ctx, &styles) else { return };
        if answer == Answer::PlotPens {
            if let Some(doc) = self.doc.as_ref() {
                self.pens_dialog = Some(PensDialog::new(&doc.drawing.plot_pens, &doc.drawing.plot_pens_file));
            }
            return;
        }
        if let Answer::Apply { close } = answer {
            if dlg.for_drawing {
                if let Some(doc) = self.doc.as_mut() {
                    dlg.apply_drawing(&mut doc.drawing.settings);
                    doc.saved = false;
                    doc.redraw_all();
                }
            } else {
                self.config = dlg.config.clone();
                tools::set_inquiry_digits(self.config.digits_inquiries);
                s2d_core::lineweights::set_default_mm(self.config.lw_default);
                if let Some(doc) = self.doc.as_mut() {
                    doc.redraw_all();
                }
                sumi_report::log::set_level(self.config.log_name());
                if let Err(e) = self.config.save() {
                    self.message = tf("The settings could not be saved: {0}", &[&e]);
                }
            }
            if !close {
                return;
            }
        }
        self.settings_dialog = None;
    }

    /// El diálogo de impresión de la hoja que se muestra: las esquinas de la vista para "Vista actual"; una hoja de papel
    /// con su caja, unidades y vista propia.
    fn new_print_dialog(&self) -> PrintDialog {
        let Some(doc) = self.doc.as_ref() else { return PrintDialog::new(0, (DVec2::ZERO, DVec2::ONE), None) };
        let view = doc.views.get(&doc.sheet).map_or((DVec2::ZERO, DVec2::ONE), |v| (v.to_world(DVec2::new(0.0, self.view_size.y), self.view_size), v.to_world(DVec2::new(self.view_size.x, 0.0), self.view_size)));
        let sheet = doc.is_paper().then(|| SheetInfo {
            index: doc.sheet,
            sheet_box: paper_box(doc),
            mm_per_unit: paper_mm_per_unit(doc),
            frame: doc.drawing.blocks.get(&doc.sheet_block()).and_then(sheet_viewport),
        });
        let mut dlg = PrintDialog::new(doc.drawing.settings.plot_color_style, view, sheet);
        // el Modelo: con lo que se imprimió la última vez (guardado en sus ajustes de trazado)
        if let Some(model) = doc.drawing.sheets.iter().find(|s| s.is_model).filter(|_| !doc.is_paper()) {
            dlg.load_from(&model.plot_settings);
        }
        dlg.load_styles(crate::printstyles::default_dir());
        dlg
    }

    /// El diálogo de impresión: Imprimir escribe el PDF (o lo envía a la impresora) y cierra; oculto mientras se elige su
    /// ventana en el dibujo.
    fn print_dialog(&mut self, ctx: &egui::Context) {
        if self.pick_for == PickFor::PrintWindow && self.job.tool == Tool::Pick {
            return;
        }
        let (Some(dlg), Some(doc)) = (self.print_dialog.as_mut(), self.doc.as_mut()) else { return };
        let title = doc.drawing.sheets.get(doc.sheet).map_or(String::new(), |s| s.name.clone());
        let Some(action) = dlg.show(ctx, &doc.drawing, doc.revision, &title) else { return };
        match action {
            PrintAction::Close => self.print_dialog = None,
            PrintAction::PlotPens => self.pens_dialog = Some(PensDialog::new(&doc.drawing.plot_pens, &doc.drawing.plot_pens_file)),
            PrintAction::PickWindow => {
                self.job.abandon(doc);
                self.job = Job::pick("Print window: first corner", "Print window: opposite corner", 2);
                self.pick_for = PickFor::PrintWindow;
            }
            PrintAction::Print => {
                // los colores de trazado son los del dibujo: las hojas de papel también los usan (`SetColorStyle`)
                if doc.drawing.settings.plot_color_style != dlg.color_style {
                    doc.drawing.settings.plot_color_style = dlg.color_style;
                    doc.saved = false;
                }
                let page = match dlg.page(&doc.drawing) {
                    Ok(p) => p,
                    Err(e) => {
                        dlg.message = e;
                        return;
                    }
                };
                // el Modelo conserva con lo que se imprimió, guardado con el dibujo (`SetStyle`)
                if dlg.sheet.is_none() {
                    if let Some(model) = doc.drawing.sheets.iter_mut().find(|s| s.is_model) {
                        let before = model.plot_settings.clone();
                        dlg.save_to(&mut model.plot_settings);
                        if model.plot_settings != before {
                            doc.saved = false;
                        }
                    }
                }
                let file_title = doc.path.as_ref().and_then(|p| p.file_stem()).map_or(title.clone(), |s| format!("{} - {title}", s.to_string_lossy()));
                let pdf = s2d_core::pdf::write_with(&page, &file_title, dlg.color_style);
                if dlg.printer.is_empty() {
                    let suggested = printing::pdf_path(doc.path.as_deref(), &title);
                    let mut ask = rfd::FileDialog::new().set_title("Save as PDF").add_filter("PDF files", &["pdf"]);
                    if let Some(dir) = suggested.parent().filter(|d| !d.as_os_str().is_empty()) {
                        ask = ask.set_directory(dir);
                    }
                    if let Some(name) = suggested.file_name() {
                        ask = ask.set_file_name(name.to_string_lossy());
                    }
                    let Some(mut path) = ask.save_file() else { return };
                    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                        path.set_extension("pdf");
                    }
                    match std::fs::write(&path, pdf) {
                        Ok(()) => self.message = format!("Printed to {}", path.display()),
                        Err(e) => {
                            dlg.message = format!("Could not write {}: {e}", path.display());
                            return;
                        }
                    }
                } else {
                    match printing::send_to_printer(&dlg.printer, &pdf) {
                        Ok(()) => self.message = format!("Sent to {}", dlg.printer),
                        Err(e) => {
                            dlg.message = e;
                            return;
                        }
                    }
                }
                self.print_dialog = None;
            }
        }
    }

    /// Una herramienta terminada cede el paso a Seleccionar; un punto elegido para el creador de bloques va a él.
    fn end_job_if_done(&mut self) {
        if !self.job.done() {
            return;
        }
        if self.job.tool == Tool::Pick {
            let pts = self.job.points.clone();
            match (self.pick_for, pts.as_slice()) {
                (PickFor::BlockBase, [p, ..]) => {
                    if let Some(c) = self.block_creator.as_mut() {
                        c.base = *p;
                    }
                }
                (PickFor::PrintWindow, [a, b, ..]) => {
                    if let Some(d) = self.print_dialog.as_mut() {
                        d.window = Some((*a, *b));
                    }
                }
                // se copia cuando la ventana tiene el contexto para llegar al portapapeles del sistema
                (PickFor::CopyBase { cut }, pts) => self.copy_request = Some((cut, pts.first().copied())),
                _ => {}
            }
            self.pick_for = PickFor::Nobody;
        }
        self.job = Job::default();
    }

    /// La pestaña Bloques: un bloque elegido se coloca con el mouse.
    pub(crate) fn blocks(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_mut() else { return };
        match self.blocks_tab.show(ui, doc) {
            Some(TabAction::Insert(name)) => self.start_insert(&name),
            Some(TabAction::Remove(name)) => match blockui::remove_block(doc, &name) {
                Ok(()) => self.message = tf("Block removed: {0}", &[&name]),
                Err(e) => self.message = e,
            },
            Some(TabAction::Create) => self.block_creator = Some(BlockCreator::new(doc)),
            Some(TabAction::AddToLibrary(name)) => {
                let family = self.library_tab.as_ref().map_or(String::new(), |t| t.family.clone());
                self.add_to_library = Some(AddToLibrary::new(&name, &family));
            }
            None => {}
        }
    }

    /// El diálogo de hojas: una hoja nueva se muestra enseguida; una cambiada se dibuja de nuevo.
    fn sheet_dialog(&mut self, ctx: &egui::Context) {
        let (Some(dlg), Some(doc)) = (self.sheet_dialog.as_mut(), self.doc.as_mut()) else { return };
        let Some(action) = dlg.show(ctx, &mut doc.drawing) else { return };
        match action {
            SheetAction::Created(i) => {
                doc.sheet = i;
                doc.selection.clear();
                doc.saved = false;
                self.message = format!("New sheet {}", doc.drawing.sheets[i].name);
            }
            SheetAction::Saved => {
                doc.saved = false;
                doc.redraw_all();
            }
            SheetAction::Close => {}
        }
        self.sheet_dialog = None;
    }

    /// La biblioteca de bloques: un archivo con doble clic se coloca (escala 1, sin giro: el `InsertFile` de Gambas).
    pub(crate) fn library(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.as_mut() else { return };
        let tab = self.library_tab.get_or_insert_with(|| LibraryTab::new(libui::default_root()));
        match tab.show(ui, doc) {
            Some(LibAction::Insert(name)) => {
                self.job.abandon(doc);
                self.job = Job::insert_block(&name, 1.0, 0.0, false);
                self.blocks_tab.chosen = Some(name);
                self.command.clear();
            }
            Some(LibAction::Added(name)) => {
                self.message = tf("{0} is now a block of this drawing", &[&name]);
                self.blocks_tab.chosen = Some(name);
            }
            None => {}
        }
    }

    /// Preguntando dónde va un bloque en la biblioteca; Aceptar lo guarda allí.
    fn add_to_library_dialog(&mut self, ctx: &egui::Context) {
        let (Some(dlg), Some(doc)) = (self.add_to_library.as_mut(), self.doc.as_ref()) else { return };
        let root = self.library_tab.as_ref().map_or_else(libui::default_root, |t| t.root.clone());
        let Some(answer) = dlg.show(ctx, &root) else { return };
        if let Some(path) = answer {
            match libui::save_block(doc, &dlg.block, &path) {
                Ok(()) => {
                    self.message = format!("{} added to the library", path.file_stem().map_or(String::new(), |s| s.to_string_lossy().to_string()));
                    self.library_tab.get_or_insert_with(|| LibraryTab::new(root)).show_family_of(&path);
                }
                Err(e) => {
                    dlg.message = e;
                    return;
                }
            }
        }
        self.add_to_library = None;
    }

    /// Empieza a colocar un bloque con la escala, ángulo y espejo de la pestaña Bloques (`StartInsertBlock`).
    fn start_insert(&mut self, name: &str) {
        let Some(doc) = self.doc.as_mut() else { return };
        self.job.abandon(doc);
        let t = &self.blocks_tab;
        self.job = Job::insert_block(name, t.scale, t.angle, t.mirror);
        self.blocks_tab.chosen = Some(name.to_string());
        self.command.clear();
    }

    /// Los valores de atributo de un bloque que se inserta, y el creador de bloques.
    fn block_dialogs(&mut self, ctx: &egui::Context) {
        if self.job.tool == Tool::Insert && self.job.step == "attribs" {
            let pending = self.job.insert.as_ref().and_then(|i| i.pending.as_ref().map(|(_, asks)| (i.block.clone(), asks.clone())));
            if self.attrib_dialog.is_none() {
                if let Some((name, asks)) = &pending {
                    self.attrib_dialog = Some(AttribDialog::new(name, asks));
                }
            }
            if let (Some(dlg), Some(doc)) = (self.attrib_dialog.as_mut(), self.doc.as_mut()) {
                if let Some(values) = dlg.show(ctx) {
                    self.job.finish_insert(doc, values);
                    self.attrib_dialog = None;
                    self.end_job_if_done();
                }
            }
        } else {
            self.attrib_dialog = None;
        }
        if let (Some(c), Some(doc)) = (self.block_creator.as_mut(), self.doc.as_mut()) {
            match c.show(ctx, doc) {
                Some(CreatorAction::PickBase) => {
                    self.job.abandon(doc);
                    self.job = Job::pick("Block creator: the insertion point", "", 1);
                    self.pick_for = PickFor::BlockBase;
                }
                Some(CreatorAction::Created(name)) => {
                    self.message = tf("Block created: {0}", &[&name]);
                    self.blocks_tab.chosen = Some(name);
                    self.side = Side::Blocks;
                    self.block_creator = None;
                }
                Some(CreatorAction::Close) => self.block_creator = None,
                None => {}
            }
        }
    }

    /// El administrador de capas: al Aceptar sus cambios entran en el dibujo.
    fn layers_dialog(&mut self, ctx: &egui::Context) {
        let (Some(dlg), Some(doc)) = (self.layers_dialog.as_mut(), self.doc.as_mut()) else { return };
        match dlg.show(ctx, &doc.drawing) {
            Some(true) => {
                // lo que guarda deshacer también sigue los nombres nuevos
                for (old, new) in dlg.renames() {
                    doc.rename_in_history(|e| {
                        if e.layer == old {
                            e.layer = new.clone();
                        }
                    });
                }
                dlg.apply(&mut doc.drawing);
                // lo que está en capas bloqueadas u ocultas ya no se puede editar
                let sel: Vec<_> = doc.selection.iter().copied().filter(|h| doc.selectable(h)).collect();
                doc.selection = sel.into_iter().collect();
                doc.saved = false;
                doc.redraw_all();
                self.layers_dialog = None;
            }
            Some(false) => self.layers_dialog = None,
            None => {}
        }
    }

    fn hatch_dialog(&mut self, ctx: &egui::Context) {
        if self.job.step != "options" {
            return;
        }
        let Some(h) = self.job.hatch.as_mut() else { return };
        let mut action = "";
        egui::Window::new(tr("Hatch")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            egui::Grid::new("hatch").num_columns(2).show(ui, |ui| {
                ui.label(tr("Pattern"));
                egui::ComboBox::from_id_salt("pattern").selected_text(h.pattern.clone()).width(220.0).show_ui(ui, |ui| {
                    for name in tools::hatch_patterns() {
                        ui.selectable_value(&mut h.pattern, name.clone(), name);
                    }
                });
                ui.end_row();
                ui.label(tr("Scale"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut h.scale).range(1e-6..=1e6).speed(0.01));
                    if ui.button(tr("×2")).clicked() {
                        h.scale *= 2.0;
                    }
                    if ui.button(tr("÷2")).clicked() {
                        h.scale /= 2.0;
                    }
                });
                ui.end_row();
                ui.label(tr("Angle"));
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut h.angle).speed(1.0).suffix("°"));
                    if ui.button(tr("+15")).clicked() {
                        h.angle += 15.0;
                    }
                    if ui.button(tr("−15")).clicked() {
                        h.angle -= 15.0;
                    }
                });
                ui.end_row();
                ui.label(tr("Boundary"));
                ui.horizontal(|ui| {
                    if ui.button(tr("Select objects")).clicked() {
                        action = "contour";
                    }
                    if ui.button(tr("Pick points")).clicked() {
                        action = "points";
                    }
                });
                ui.end_row();
                ui.label("");
                ui.label(format!("{} boundaries marked", h.loops.len()));
                ui.end_row();
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(tr("OK")).clicked() {
                    action = "ok";
                }
                if ui.button(tr("Cancel")).clicked() {
                    action = "cancel";
                }
            });
        });
        let Some(doc) = self.doc.as_mut() else { return };
        match action {
            "contour" | "points" => self.job.hatch_mode(doc, if action == "contour" { "contour" } else { "points" }),
            "ok" => match self.job.hatch_ok(doc) {
                Ok(()) => {
                    self.message.clear();
                    self.job = Job::default();
                }
                Err(e) => self.message = e,
            },
            "cancel" => {
                self.job = Job::default();
                self.message = tr("Cancelled");
            }
            _ => {}
        }
    }

    /// Inicia una herramienta (Borrar con una selección la borra enseguida).
    pub(crate) fn start_tool(&mut self, tool: Tool) {
        // INSERT: la pestaña Bloques, y el bloque elegido allí sigue al mouse
        if tool == Tool::Insert {
            self.side = Side::Blocks;
            if let Some(name) = self.blocks_tab.chosen.clone() {
                self.start_insert(&name);
                return;
            }
        }
        if let Some(doc) = self.doc.as_mut() {
            self.job.abandon(doc);
            tools::prepare(tool, doc);
        }
        self.job = Job::start(tool, self.doc.as_ref());
        // un texto nuevo toma el formato de los textos nuevos (`gcd.TextFont`, `TextBold`...)
        if let Some(t) = self.job.text.as_mut() {
            let f = &self.text_format;
            let bar = crate::textedit::TextBar { font: f.font.clone(), bold: f.bold, italic: f.italic, underline: f.underline, strike: f.strike, ..t.bar.clone() };
            t.set_bar(bar);
        }
        self.command.clear();
        if tool != Tool::Select {
            self.last_tool = Some(tool);
        }
        if tool == Tool::Erase && self.doc.as_ref().is_some_and(|d| !d.selection.is_empty()) {
            self.command.clear();
            self.submit();
        }
        // Explotar con una selección la explota enseguida
        if let (Tool::Explode, Some(doc)) = (tool, self.doc.as_mut()) {
            if !doc.selection.is_empty() {
                match self.job.input(doc, Input::Picked { at: DVec2::ZERO, center: DVec2::ZERO }, None, self.zoom) {
                    Ok(()) => self.message.clear(),
                    Err(e) => self.message = e,
                }
                self.job = Job::default();
            }
        }
    }

    /// Envía la línea de comandos (Enter, o un clic derecho en el dibujo).
    fn submit(&mut self) {
        let text = std::mem::take(&mut self.command);
        if let Some((_, _, from)) = self.grip {
            // un grip va donde está el mouse (Enter) o al punto escrito, relativo a donde estaba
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
            } else if !self.open_dialog_named(&text) {
                self.message = format!("Unknown command: {}", text.trim());
            }
            return;
        }
        let Some(doc) = self.doc.as_mut() else { return };
        let mouse = self.mouse.map(|m| m.0);
        let tool = self.job.tool;
        match self.job.input(doc, Input::Text(text), mouse, self.zoom) {
            Ok(()) => self.message.clear(),
            Err(e) => self.message = e,
        }
        if let Some(info) = self.job.info.take() {
            self.message = info;
        }
        self.end_job_if_done();
        // un clic derecho o Enter que termina una herramienta (Línea y Polilínea siguen hasta entonces) lo dice
        if self.job.tool == Tool::Select && tool != Tool::Select && self.message.is_empty() {
            self.message = tf("{0} ended. Right click or Enter repeats it", &[&tr(tool.name())]);
        }
    }

    /// Pone el grip que se mueve en `p` (un paso de deshacer).
    fn place_grip(&mut self, p: DVec2) {
        let (Some((h, k, _)), Some(doc)) = (self.grip.take(), self.doc.as_mut()) else { return };
        let Some(e) = doc.drawing.blocks.get(&doc.sheet_block()).and_then(|b| b.entities.get(&h)).cloned() else { return };
        match grips::move_grip(&e, k, p) {
            Some(moved) => {
                doc.replace_entity(&format!("Edit {}", e.kind.gender()), moved);
                self.message.clear();
            }
            None => self.message = tr("That would leave it without size"),
        }
    }

    /// Los grips de la selección (sólo de las primeras entidades, cuando hay muchas seleccionadas).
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

    /// Un punto pulsado para la herramienta.
    fn tool_point(&mut self, p: DVec2) {
        let Some(doc) = self.doc.as_mut() else { return };
        match self.job.input(doc, Input::Point(p), Some(p), self.zoom) {
            Ok(()) => self.message.clear(),
            Err(e) => self.message = e,
        }
        if let Some(info) = self.job.info.take() {
            self.message = info;
        }
        self.end_job_if_done();
    }

    /// Los comandos que empiezan con lo escrito, bajo su caja en el cursor (`FCompletion`): un clic ejecuta uno.
    pub(crate) fn completion_list(&mut self, ctx: &egui::Context, typed: egui::Rect) {
        if !self.completion.visible() {
            return;
        }
        let mut chosen = None;
        egui::Area::new(egui::Id::unique("completion")).order(egui::Order::Foreground).pivot(egui::Align2::LEFT_TOP).fixed_pos(typed.left_bottom() + egui::vec2(0.0, 2.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(200.0);
                let row = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0 * ui.spacing().button_padding.y + ui.spacing().item_spacing.y;
                // ocho filas como máximo, como Gambas
                let h = row * self.completion.items.len().min(8) as f32;
                egui::ScrollArea::vertical().min_scrolled_height(h).max_height(h).show(ui, |ui| {
                    for (i, c) in self.completion.items.iter().enumerate() {
                        let r = ui.selectable_label(i == self.completion.index, egui::RichText::new(*c).monospace());
                        if i == self.completion.index {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() {
                            chosen = Some(i);
                        }
                    }
                });
            });
        });
        if let Some(i) = chosen {
            // `CompletionChosen`
            self.completion.index = i;
            self.command = self.completion.on_enter("");
            self.submit();
        }
    }

    fn sheet_tabs(&mut self, ui: &mut egui::Ui) {
        let mut new_sheet = false;
        let mut open_sheets = false;
        let Some(doc) = self.doc.as_mut() else { return };
        ui.horizontal(|ui| {
            let mut order: Vec<usize> = (0..doc.drawing.sheets.len()).collect();
            order.sort_by_key(|&i| (!doc.drawing.sheets[i].is_model, doc.drawing.sheets[i].tab_order));
            for i in order {
                let name = doc.drawing.sheets[i].name.clone();
                // la hoja que se muestra en naranja, como las pestañas del escritorio
                let on = doc.sheet == i;
                let text = if on { egui::RichText::new(name).color(egui::Color32::WHITE) } else { egui::RichText::new(name) };
                let tab = ui.add(egui::Button::new(text).fill(if on { crate::theme::ACCENT } else { egui::Color32::TRANSPARENT }).corner_radius(2.0));
                if tab.clicked() && doc.sheet != i {
                    doc.sheet = i;
                    doc.selection.clear();
                }
                // el nombre y papel de una hoja de papel (el menú de pestaña de hoja de Gambas)
                if !doc.drawing.sheets[i].is_model {
                    tab.context_menu(|ui| {
                        if ui.button(tr("Sheet…")).clicked() {
                            self.sheet_dialog = Some(SheetDialog::new(&doc.drawing, i));
                        }
                        if ui.button(tr("Sheets…")).clicked() {
                            open_sheets = true;
                        }
                    });
                }
            }
            if ui.small_button("+").on_hover_text(tr("New paper sheet")).clicked() {
                new_sheet = true;
            }
        });
        if new_sheet {
            self.new_sheet();
        }
        if open_sheets {
            self.open_dialog_named("SHEET");
        }
    }

    /// Las capas: encendida / apagada, congelada, bloqueada; la actual en negrita.
    pub(crate) fn layers(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(tr("Layers"));
            if self.doc.is_some() && ui.small_button(tr("Manage…")).clicked() {
                self.layers_dialog = self.doc.as_ref().map(|d| LayersDialog::new(&d.drawing));
            }
        });
        let Some(doc) = self.doc.as_mut() else { return };
        let mut changed = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("layers").striped(true).show(ui, |ui| {
                ui.label("");
                ui.label(tr("On"));
                ui.label(tr("Frozen"));
                ui.label(tr("Locked"));
                ui.end_row();
                let current = doc.drawing.settings.current_layer.clone();
                let mut make_current = None;
                for layer in doc.drawing.layers.values_mut() {
                    // la actual resaltada; un clic hace actual a una capa
                    let text = egui::RichText::new(&layer.name).color(dialogs::color32(layer.color));
                    let text = if layer.name == current { text.strong().background_color(ui.visuals().selection.bg_fill) } else { text };
                    let label = egui::Label::new(text).truncate().sense(egui::Sense::click());
                    let width = (ui.available_width() - 150.0).max(80.0);
                    ui.scope(|ui| {
                        ui.set_width(width);
                        if ui.add(label).on_hover_text(format!("{} (click: make it the current layer)", layer.name)).clicked() {
                            make_current = Some(layer.name.clone());
                        }
                    });
                    changed |= ui.checkbox(&mut layer.visible, "").changed();
                    changed |= ui.checkbox(&mut layer.frozen, "").changed();
                    ui.checkbox(&mut layer.locked, "");
                    ui.end_row();
                }
                if let Some(name) = make_current {
                    doc.drawing.settings.current_layer = name;
                    doc.saved = false;
                }
            });
        });
        if changed {
            doc.saved = false;
            doc.redraw_all();
        }
    }

    /// Los datos de la entidad elegida; su capa y color se pueden cambiar (un paso de deshacer cada uno).
    pub(crate) fn properties(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Properties"));
        let Some(doc) = self.doc.as_mut() else { return };
        let block = doc.sheet_block();
        let selected: Vec<s2d_core::Entity> = doc
            .drawing
            .blocks
            .get(&block)
            .map(|b| doc.selection.iter().filter_map(|h| b.entities.get(h).cloned()).collect())
            .unwrap_or_default();
        if selected.is_empty() {
            ui.label(tr("Nothing selected."));
            return;
        }
        let first = &selected[0];
        let same = |f: &dyn Fn(&s2d_core::Entity) -> String| {
            let v = f(first);
            if selected.iter().all(|e| f(e) == v) { v } else { "<< varies >>".into() }
        };
        egui::Grid::new("props").num_columns(2).show(ui, |ui| {
            ui.label(tr("Entities"));
            ui.label(selected.len().to_string());
            ui.end_row();
            ui.label(tr("Type"));
            ui.label(same(&|e| e.kind.gender().to_string()));
            ui.end_row();
            if selected.len() == 1 {
                ui.label(tr("Handle"));
                ui.label(format!("{:X}", first.handle.0));
                ui.end_row();
            }
            ui.label(tr("Layer"));
            let mut layer = same(&|e| e.layer.clone());
            let before = layer.clone();
            egui::ComboBox::from_id_salt("layer").selected_text(&layer).show_ui(ui, |ui| {
                for name in doc.drawing.layers.keys() {
                    ui.selectable_value(&mut layer, name.clone(), name);
                }
            });
            ui.end_row();
            ui.label(tr("Colour"));
            let mut color = first.color;
            let changed_color = dialogs::color_button(ui, &mut color, true);
            ui.end_row();
            ui.label(tr("Line type"));
            let mut line_type = same(&|e| e.line_type.clone());
            let changed_type = dialogs::line_type_combo(ui, "prop_lt", &doc.drawing, &mut line_type, true);
            ui.end_row();
            ui.label(tr("Line width"));
            let mut width = if selected.iter().all(|e| e.line_width == first.line_width) { first.line_width } else { i32::MIN };
            let changed_width = dialogs::width_combo(ui, "prop_width", &mut width, true);
            ui.end_row();
            if layer != before {
                doc.modify_selection("Change layer", |e| e.layer = layer.clone());
            }
            if changed_color {
                doc.modify_selection("Change colour", |e| e.color = color);
            }
            if changed_type {
                doc.modify_selection("Change line type", |e| e.line_type = line_type.clone());
            }
            if changed_width {
                doc.modify_selection("Change line width", |e| e.line_width = width);
            }
        });
        self.entity_rows(ui, &selected);
    }

    /// Lo que depende del tipo de entidad (el `fProps` de Gambas): un filtro por tipo, luego cada fila; un valor escrito y
    /// confirmado con Enter cambia toda entidad seleccionada de ese tipo que tenga la fila, en un solo paso de deshacer.
    fn entity_rows(&mut self, ui: &mut egui::Ui, selected: &[s2d_core::Entity]) {
        let Some(doc) = self.doc.as_mut() else { return };
        // los tipos seleccionados, para el filtro
        let mut types: Vec<&'static str> = Vec::new();
        for e in selected {
            if !types.contains(&e.kind.gender()) {
                types.push(e.kind.gender());
            }
        }
        if !self.prop_filter.is_empty() && !types.contains(&self.prop_filter.as_str()) {
            self.prop_filter.clear();
        }
        ui.separator();
        if types.len() > 1 {
            let shown = if self.prop_filter.is_empty() { "All types".to_string() } else { self.prop_filter.clone() };
            egui::ComboBox::from_id_salt("prop_filter").selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.prop_filter, String::new(), tr("All types"));
                for t in &types {
                    ui.selectable_value(&mut self.prop_filter, t.to_string(), *t);
                }
            });
        }
        let filter = self.prop_filter.clone();
        let wanted = |e: &s2d_core::Entity| filter.is_empty() || e.kind.gender() == filter;

        // las filas de todas, un valor que difiere se muestra como lo hace Gambas
        let varies = "<< varies >>";
        let mut rows: Vec<props::Row> = Vec::new();
        for e in selected.iter().filter(|e| wanted(e)) {
            for r in props::rows(&doc.drawing, e) {
                match rows.iter_mut().find(|x| x.key == r.key) {
                    Some(x) if x.value != r.value => x.value = varies.into(),
                    Some(_) => {}
                    None => rows.push(r),
                }
            }
        }
        // las entidades que la tabla no conoce muestran qué son
        if rows.is_empty() && selected.len() == 1 {
            for (k, v) in describe(&selected[0].kind) {
                rows.push(props::Row { key: String::new(), label: k.into(), value: v, editable: false });
            }
        }
        // los textos que no se editan siguen al dibujo
        self.prop_texts.retain(|k, _| rows.iter().any(|r| &r.key == k));

        let mut apply: Option<(String, String, String)> = None;
        egui::ScrollArea::vertical().id_salt("prop_rows").show(ui, |ui| {
            egui::Grid::new("prop_rows_grid").num_columns(2).show(ui, |ui| {
                for r in &rows {
                    ui.label(&r.label);
                    if !r.editable {
                        ui.add(egui::Label::new(egui::RichText::new(&r.value).strong()).truncate()).on_hover_text(&r.value);
                        ui.end_row();
                        continue;
                    }
                    let text = self.prop_texts.entry(r.key.clone()).or_insert_with(|| r.value.clone());
                    let response = ui.add(egui::TextEdit::singleline(text).desired_width(150.0).font(egui::TextStyle::Body));
                    if response.lost_focus() {
                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) && *text != r.value && *text != varies {
                            apply = Some((r.key.clone(), r.label.clone(), text.clone()));
                        }
                        // Enter aplica; salir o Escape devuelve el valor
                        self.prop_texts.remove(&r.key);
                    } else if !response.has_focus() && *text != r.value {
                        *text = r.value.clone();
                    }
                    ui.end_row();
                }
            });
        });

        // `ApplyChanges`: primero se revisa sobre copias, para que nada quede a medias
        if let Some((key, label, value)) = apply {
            let mut changed = Vec::new();
            for e in selected.iter().filter(|e| wanted(e)) {
                let mut after = e.clone();
                if let Err(err) = props::set(&doc.drawing, &mut after, &key, &value) {
                    self.message = tf("{0}: {1}", &[&label, &err]);
                    return;
                }
                if after != *e {
                    changed.push(after);
                }
            }
            if !changed.is_empty() {
                doc.edit("Change properties", changed, vec![], vec![]);
                self.message.clear();
            }
        }
    }

    fn view(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame, zoom_extents: bool) {
        let rect = ui.max_rect();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let size = DVec2::new(rect.width() as f64, rect.height() as f64);
        self.view_size = size;
        let Some(doc) = self.doc.as_mut() else {
            ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "File › Open… a DXF or .gcd, or File › New", egui::FontId::proportional(16.0), egui::Color32::GRAY);
            return;
        };
        let paper = doc.is_paper();
        let sheet_block = doc.sheet_block();
        let model_block = doc.model_block();

        // la vista de la hoja: sus límites (papel: la hoja) la primera vez
        let sheet = doc.sheet;
        if !doc.views.contains_key(&sheet) || zoom_extents || response.double_clicked_by(egui::PointerButton::Middle) {
            // papel: la hoja y lo que quede fuera de ella (los límites pueden estar viejos)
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

        // desplazar con el botón del medio, zoom con la rueda en el cursor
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
            self.cursor_at = Some(view.to_world(pixel, size));
            self.cursor_px = Some(pos);
        } else {
            self.cursor_px = None;
        }
        doc.views.insert(sheet, view);

        // los puntos de una herramienta enganchan a lo dibujado; el clic derecho es Enter (como Gambas)
        self.zoom = view.zoom;
        let snapping = self.job.snaps() || self.grip.is_some();
        if let Some(pos) = response.hover_pos() {
            let w = view.to_world(pixel_of(pos), size);
            let from = self.grip.map(|g| g.2).or(self.job.last_point());
            let mut m = if snapping {
                match doc.snap(&sheet_block, w, self.config.snap_pixels as f64 / view.zoom, self.snap_modes, from) {
                    Some(sp) => (sp.at, Some(sp.kind)),
                    None => (w, None),
                }
            } else {
                (w, None)
            };
            // la grilla activa: un punto sin snap cae en su punto más cercano (el `gcd.Near` de Gambas)
            if snapping && self.config.grid_on && m.1.is_none() {
                let g = grid_spacing(self.config.grid_size, view.zoom);
                m.0 = DVec2::new((m.0.x / g).round() * g, (m.0.y / g).round() * g);
            }
            // ortogonal (F8, o Ctrl sostenido): gana el eje en que el puntero está más lejos, como Gambas
            if snapping && (self.ortho || ui.input(|i| i.modifiers.ctrl)) {
                if let Some(f) = from {
                    if (m.0.x - f.x).abs() > (m.0.y - f.y).abs() {
                        m.0.y = f.y;
                    } else {
                        m.0.x = f.x;
                    }
                }
            }
            self.mouse = Some(m);
        }
        // un texto escrito o editado: un clic sobre él pone el cursor, un arrastre selecciona
        let mut on_text = false;
        if let (Some(t), Some(doc), Some((w, _))) = (self.job.text.as_mut().filter(|t| t.placed), self.doc.as_ref(), self.mouse) {
            if response.drag_started_by(egui::PointerButton::Primary) {
                let origin = ui.input(|i| i.pointer.press_origin()).map(|q| view.to_world(pixel_of(q), size));
                if let Some(i) = origin.and_then(|o| t.index_at(&doc.drawing, o)) {
                    t.caret = i;
                    t.anchor = Some(i);
                    self.text_selecting = true;
                }
            }
            if self.text_selecting && response.dragged_by(egui::PointerButton::Primary) {
                if let Some(i) = t.index_at(&doc.drawing, w) {
                    t.caret = i;
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                self.text_selecting = false;
                on_text = true;
            }
            if response.clicked_by(egui::PointerButton::Primary) {
                if let Some(i) = t.index_at(&doc.drawing, w) {
                    t.caret = i;
                    t.anchor = None;
                    on_text = true;
                }
            }
        }
        // un texto nuevo: un arrastre da su punto 1 y punto 2
        if self.job.text.as_ref().is_some_and(|t| !t.placed) && response.drag_started_by(egui::PointerButton::Primary) {
            self.text_from = self.mouse.map(|m| m.0);
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            if let (Some(a), Some((b, _))) = (self.text_from.take(), self.mouse) {
                self.job.text_drag(a, b);
            }
        }
        // un clic que una herramienta toma como punto no selecciona también (aunque terminara la herramienta)
        let mut tool_clicked = false;
        if self.job.wants_points() && !on_text && response.clicked_by(egui::PointerButton::Primary) {
            if let Some((p, _)) = self.mouse {
                self.tool_point(p);
                tool_clicked = true;
            }
        }
        if response.clicked_by(egui::PointerButton::Secondary) {
            self.submit();
        }
        // grips de la selección: un clic en uno lo levanta, el siguiente clic lo deja
        let mut grip_clicked = false;
        if self.job.tool == Tool::Select && response.clicked_by(egui::PointerButton::Primary) {
            if self.grip.is_some() {
                if let Some((p, _)) = self.mouse {
                    self.place_grip(p);
                }
                grip_clicked = true;
            } else if let Some(pos) = response.interact_pointer_pos() {
                let w = view.to_world(pixel_of(pos), size);
                let near = self.selection_grips().into_iter().filter(|g| g.2.distance(w) * view.zoom <= self.config.grip_pixels as f64).min_by(|a, b| a.2.distance(w).total_cmp(&b.2.distance(w)));
                if let Some(g) = near {
                    self.grip = Some(g);
                    grip_clicked = true;
                }
            }
        }
        // zoom ventana (el botón de la barra): un arrastre del botón izquierdo es la caja a mostrar (`cadZoomW`)
        if self.zoom_window {
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.drag_from = response.interact_pointer_pos();
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                if let (Some(a), Some(b), Some(doc)) = (self.drag_from.take(), response.interact_pointer_pos(), self.doc.as_mut()) {
                    let (pa, pb) = (view.to_world(pixel_of(a), size), view.to_world(pixel_of(b), size));
                    if a.distance(b) > 4.0 {
                        doc.views.insert(sheet, View::fit(pa.min(pb), pa.max(pb), size));
                    }
                    self.zoom_window = false;
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.zoom_window = false;
                self.drag_from = None;
            }
        }
        let Some(doc) = self.doc.as_mut() else { return };
        // selección: un clic elige, un arrastre del botón izquierdo es una ventana; el paso de selección de una herramienta agrega
        let shift = ui.input(|i| i.modifiers.shift) || self.job.adds_to_selection();
        let selecting = self.job.selecting() && !grip_clicked && !tool_clicked && self.grip.is_none() && !self.zoom_window;
        let mut picked: Option<(DVec2, DVec2)> = None;
        if selecting && response.drag_started_by(egui::PointerButton::Primary) {
            self.drag_from = response.interact_pointer_pos();
        }
        if selecting && response.drag_stopped_by(egui::PointerButton::Primary) {
            if let (Some(a), Some(b)) = (self.drag_from.take(), response.interact_pointer_pos()) {
                let (pa, pb) = (view.to_world(pixel_of(a), size), view.to_world(pixel_of(b), size));
                let crossing = b.x < a.x || self.job.crossing_only();
                let mut got = doc.pick_window(&sheet_block, pa.min(pb), pa.max(pb), crossing);
                got.retain(|h| doc.selectable(h));
                self.job.note_window(pa.min(pb), pa.max(pb));
                if !shift {
                    doc.selection.clear();
                }
                doc.selection.extend(got);
                picked = Some((pb, (pa + pb) / 2.0));
            }
        }
        if selecting && !self.job.windows_only() && response.clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                let w = view.to_world(pixel_of(pos), size);
                let hit = doc.pick_nearest(&sheet_block, w, self.config.pick_pixels as f64 / view.zoom).filter(|h| doc.selectable(h));
                if !shift {
                    doc.selection.clear();
                }
                if let Some(h) = hit {
                    if !doc.selection.remove(&h) {
                        doc.selection.insert(h);
                    }
                }
                picked = Some((w, w));
            }
        }
        // un doble clic en un MTEXT lo edita
        if self.job.tool == Tool::Select && response.double_clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                let w = view.to_world(pixel_of(pos), size);
                let hit = doc.pick_nearest(&sheet_block, w, self.config.pick_pixels as f64 / view.zoom).filter(|h| doc.selectable(h));
                let e = hit.and_then(|h| doc.drawing.blocks.get(&sheet_block).and_then(|b| b.entities.get(&h)).cloned());
                if let Some(job) = e.and_then(|e| Job::edit_text(doc, &e)) {
                    self.job = job;
                }
            }
        }
        // un paso que toma la primera elección sigue con ella
        if let (Some((at, center)), true) = (picked, self.job.picks()) {
            if !doc.selection.is_empty() {
                match self.job.input(doc, Input::Picked { at, center }, Some(at), self.zoom) {
                    Ok(()) => self.message.clear(),
                    Err(e) => self.message = e,
                }
                if self.job.done() {
                    self.job = Job::default();
                }
            }
        }

        let Some(rs) = frame.wgpu_render_state() else { return };
        let renderer = self.renderer.get_or_insert_with(|| Renderer::new(rs));
        // sube lo que cambió: cada hoja en trozos (sólo suben de nuevo aquellos cuya versión cambió), la selección
        let started = std::time::Instant::now();
        let mut uploaded = 0;
        // los mismos búferes sirven al Modelo y al papel (donde las vistas lo muestran con los anchos de las plumas): pasar
        // de uno al otro no sube nada
        let model = parts(doc.chunks(&model_block));
        uploaded += renderer.set_parts(rs, MESH_MODEL, &model, None);
        if paper {
            let sheet = parts(doc.chunks(&sheet_block));
            uploaded += renderer.set_parts(rs, MESH_PAPER, &sheet, None);
            let (lo, hi) = paper_box(doc);
            let white = Shapes {
                fills: vec![Fill { triangles: vec![[lo, DVec2::new(hi.x, lo.y), hi], [lo, hi, DVec2::new(lo.x, hi.y)]], rgb: [255; 3], owner: s2d_core::Handle(0) }],
                ..Default::default()
            };
            let key = [lo.x, lo.y, hi.x, hi.y].iter().fold(17u64, |k, v| k.rotate_left(13) ^ v.to_bits());
            renderer.set_parts(rs, MESH_PAPER_SHEET, &[PartIn { key, lo, hi, shapes: &white }], None);
            // las vistas con capas congeladas dibujan un Modelo propio
            for (i, frozen) in frozen_sets(doc).into_iter().enumerate() {
                let c = parts(doc.chunks_hiding(&model_block, &frozen));
                uploaded += renderer.set_parts(rs, MESH_VIEWPORTS + i, &c, None);
            }
        }
        let selection: Vec<s2d_core::Handle> = doc.selection.iter().copied().collect();
        let fresh = self.uploaded.as_ref().is_some_and(|(rev, sh, sel)| *rev == doc.revision && *sh == doc.sheet && *sel == selection);
        if !fresh {
            let highlight = doc.selected_shapes(&sheet_block, usize::MAX);
            renderer.set_mesh(rs, MESH_HIGHLIGHT, &highlight, Some(HIGHLIGHT));
            self.uploaded = Some((doc.revision, doc.sheet, selection));
        }
        if uploaded > 0 {
            sumi_report::log::debug(&format!("{uploaded} chunks built and uploaded in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0), "App::view");
        }

        // el marco: el Modelo, o el papel con el trozo del Modelo de cada vista
        let px = ui.ctx().pixels_per_point() as f64;
        let size_px = [(size.x * px) as u32, (size.y * px) as u32];
        let mut v = view;
        v.zoom *= px;
        let mut calls = Vec::new();
        // anchos de línea: en papel a tamaño real (las unidades del papel son mm), en el Modelo a 4 píxeles por mm cuando se muestran
        let widths = if paper {
            v.zoom / paper_mm_per_unit(doc)
        } else if doc.drawing.settings.show_line_widths {
            self.config.lw_display_scale * px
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
                    // papel = modelo × escala + desplazamiento: el punto del Modelo bajo el medio de la pantalla es el del papel allí
                    // llevado de vuelta al Modelo
                    let model_view = View { center: (v.center - vp.pan) / vp.scale, zoom: v.zoom * vp.scale };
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
        let background = if paper { PAPER_BACKGROUND } else { self.config.background };
        if let Some(tex) = renderer.draw(rs, &calls, size_px, background) {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(tex, rect, uv, egui::Color32::WHITE);
        }
        if self.config.show_scale_bar {
            let unit = if paper { "mm" } else { crate::clipboard::unit_name(doc.drawing.settings.units) };
            scale_bar(ui.painter(), rect, view.zoom, unit);
        }
        // la grilla: puntos, a la separación que los mantiene separados
        if self.config.grid_on {
            let g = grid_spacing(self.config.grid_size, view.zoom);
            let (lo, hi) = (view.to_world(DVec2::new(0.0, size.y), size), view.to_world(DVec2::new(size.x, 0.0), size));
            let dot = egui::Color32::from_gray(if paper { 150 } else { 110 });
            let mut dots = Vec::new();
            let mut y = (lo.y / g).ceil() * g;
            while y <= hi.y && dots.len() < 40000 {
                let mut x = (lo.x / g).ceil() * g;
                while x <= hi.x {
                    let q = view.to_pixel(DVec2::new(x, y), size);
                    dots.push(egui::Shape::circle_filled(egui::pos2(rect.min.x + q.x as f32, rect.min.y + q.y as f32), 0.9, dot));
                    x += g;
                }
                y += g;
            }
            ui.painter().extend(dots);
        }
        // la entidad bajo el mouse al seleccionar, resaltada (`DrawHoveredEntity`, `DrawRemark`): se busca cuando
        // el mouse se mueve
        let selecting_now = self.job.tool == Tool::Select && self.grip.is_none() && self.drag_from.is_none() && !self.zoom_window;
        match response.hover_pos().filter(|_| selecting_now) {
            Some(pos) => {
                if self.hovered.is_none_or(|(at, _)| at != pos) {
                    let w = view.to_world(pixel_of(pos), size);
                    let h = doc.pick_nearest(&sheet_block, w, self.config.pick_pixels as f64 / view.zoom).filter(|h| doc.selectable(h));
                    self.hovered = Some((pos, h));
                }
            }
            None => self.hovered = None,
        }
        if let Some((_, Some(h))) = self.hovered {
            let screen = |w: DVec2| {
                let q = view.to_pixel(w, size);
                egui::pos2(rect.min.x + q.x as f32, rect.min.y + q.y as f32)
            };
            let back = if paper { PAPER_BACKGROUND } else { self.config.background };
            for st in doc.entity_drawn(&sheet_block, h, PREVIEW_SEGMENTS).strokes {
                let ink = egui::Stroke::new(2.0, remark(st.rgb, back));
                ui.painter().add(egui::Shape::line(st.points.iter().map(|p| screen(*p)).collect(), ink));
            }
        }
        // la banda elástica de la herramienta desde sus puntos al mouse, la selección donde iría, el marcador de snap
        if let (Some((m, snapped)), true) = (self.mouse, self.job.wants_points()) {
            let screen = |w: DVec2| {
                let q = view.to_pixel(w, size);
                egui::pos2(rect.min.x + q.x as f32, rect.min.y + q.y as f32)
            };
            let band = egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 255, 120));
            match (self.job.tool, self.job.step) {
                // la ventana de impresión que se elige
                (Tool::Pick, _) if self.job.picks_wanted() == 2 && self.job.points.len() == 1 => {
                    let a = self.job.points[0];
                    let corners = [a, DVec2::new(m.x, a.y), m, DVec2::new(a.x, m.y), a];
                    ui.painter().add(egui::Shape::line(corners.iter().map(|p| screen(*p)).collect(), band));
                }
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
            // entrada dinámica: la distancia y el ángulo, dX y dY desde el último punto (el `DrawDynInput` de Gambas)
            if let Some(from) = self.job.last_point() {
                let radius_only = matches!((self.job.tool, self.job.step), (Tool::Circle | Tool::Arc | Tool::Polygon, "radius"));
                let digits = self.config.digits_coord as usize;
                dynamic_input(ui.painter(), screen(from), screen(m), (m - from, self.config.dyn_input, self.config.dyn_xy), radius_only, digits, paper);
            }
            // una cota que se dibuja
            for part in self.job.dim_preview(doc, m) {
                for st in s2d_core::geometry::entity_shapes(&doc.drawing, &part).strokes {
                    ui.painter().add(egui::Shape::line(st.points.iter().map(|p| screen(*p)).collect(), band));
                }
            }
            // una entidad que se construye (`builders`)
            for part in self.job.build_preview(doc, m) {
                for st in s2d_core::geometry::entity_shapes(&doc.drawing, &part).strokes {
                    ui.painter().add(egui::Shape::line(st.points.iter().map(|p| screen(*p)).collect(), band));
                }
            }
            // un bloque que se coloca
            if let (Tool::Insert, "point", Some(e)) = (self.job.tool, self.job.step, self.job.insert_at(doc, m)) {
                for st in s2d_core::geometry::entity_shapes(&doc.drawing, &e).strokes {
                    ui.painter().add(egui::Shape::line(st.points.iter().map(|p| screen(*p)).collect(), band));
                }
            }
            if let Some(kind) = self.job.ghost(Some(m)) {
                // Área: el polígono relleno, azul; rojo y sin relleno cuando se cruza a sí mismo (el `cadArea.Draw` de Gambas)
                let mut area_drawn = false;
                if let (Tool::Area, EntityKind::LwPolyline(p)) = (self.job.tool, &kind) {
                    let pts: Vec<DVec2> = p.vertices.iter().map(|v| v.at).collect();
                    if pts.len() >= 3 {
                        let crossing = s2d_core::geometry::self_crossing(&pts);
                        if !crossing {
                            let mut mesh = egui::Mesh::default();
                            let fill = egui::Color32::from_rgba_unmultiplied(0, 100, 255, 100);
                            for t in s2d_core::geometry::triangulate(std::slice::from_ref(&pts)) {
                                for q in t {
                                    mesh.colored_vertex(screen(q), fill);
                                }
                                let k = mesh.vertices.len() as u32;
                                mesh.add_triangle(k - 3, k - 2, k - 1);
                            }
                            ui.painter().add(egui::Shape::mesh(mesh));
                        }
                        let edge = egui::Stroke::new(1.0, if crossing { egui::Color32::RED } else { egui::Color32::from_rgb(0, 100, 255) });
                        let mut ring: Vec<egui::Pos2> = pts.iter().map(|q| screen(*q)).collect();
                        ring.push(ring[0]);
                        ui.painter().add(egui::Shape::line(ring, edge));
                        area_drawn = true;
                    }
                }
                let e = tools::new_entity(s2d_core::Handle(0), "0", false, kind);
                for st in s2d_core::geometry::entity_shapes(&doc.drawing, &e).strokes.into_iter().filter(|_| !area_drawn) {
                    ui.painter().add(egui::Shape::line(st.points.iter().map(|p| screen(*p)).collect(), band));
                }
            }
            if let Some(t) = self.job.preview(Some(m), view.zoom) {
                let ghost = egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 180, 0).gamma_multiply(0.8));
                for s in doc.selected_shapes(&sheet_block, PREVIEW_SEGMENTS).strokes {
                    let pts: Vec<egui::Pos2> = s.points.iter().map(|p| screen(t.point2(*p))).collect();
                    ui.painter().add(egui::Shape::line(pts, ghost));
                }
            }
            if let Some((windows, d)) = self.job.stretch_preview(Some(m)) {
                let ghost = egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 180, 0).gamma_multiply(0.8));
                let caught = |q: DVec2| windows.is_empty() || windows.iter().any(|(lo, hi)| q.x >= lo.x && q.x <= hi.x && q.y >= lo.y && q.y <= hi.y);
                let entities: Vec<s2d_core::Entity> = doc.drawing.blocks.get(&sheet_block).map(|b| b.entities.values().filter(|e| doc.selection.contains(&e.handle)).cloned().collect()).unwrap_or_default();
                let mut budget = PREVIEW_SEGMENTS;
                for e in &entities {
                    // lo que se mueve entero se dibuja movido; lo que se estira, como quedaría
                    let (shapes, shift) = match s2d_core::transform::stretch(e, &caught, d) {
                        s2d_core::transform::Stretched::Unchanged => continue,
                        s2d_core::transform::Stretched::Whole => (s2d_core::geometry::entity_shapes(&doc.drawing, e), d),
                        s2d_core::transform::Stretched::Changed(x) => (s2d_core::geometry::entity_shapes(&doc.drawing, &x), DVec2::ZERO),
                    };
                    for s in &shapes.strokes {
                        if budget < s.points.len() {
                            break;
                        }
                        budget -= s.points.len();
                        let pts: Vec<egui::Pos2> = s.points.iter().map(|p| screen(*p + shift)).collect();
                        ui.painter().add(egui::Shape::line(pts, ghost));
                    }
                }
            }
            if let Some(kind) = snapped {
                snap_marker(ui.painter(), screen(m), kind);
            }
        }
        // el texto que se escribe, su cursor (parpadeante) y el arrastre que da sus puntos
        if let Some(t) = &self.job.text {
            let screen = |w: DVec2| {
                let q = view.to_pixel(w, size);
                egui::pos2(rect.min.x + q.x as f32, rect.min.y + q.y as f32)
            };
            let ink = egui::Stroke::new(1.0, egui::Color32::from_rgb(230, 230, 230));
            let mouse = self.mouse.map(|m| m.0);
            let e = t.shown(if self.text_from.is_some() { self.text_from } else { mouse });
            let shapes = s2d_core::geometry::entity_shapes(&doc.drawing, &e);
            for st in &shapes.strokes {
                ui.painter().add(egui::Shape::line(st.points.iter().map(|p| screen(*p)).collect(), ink));
            }
            for f in &shapes.fills {
                for tri in &f.triangles {
                    ui.painter().add(egui::Shape::convex_polygon(tri.iter().map(|p| screen(*p)).collect(), ink.color, egui::Stroke::NONE));
                }
            }
            if let (EntityKind::MText(m), Some((a, b))) = (&e.kind, t.selection()) {
                // cada posición seleccionada como el tramo de su línea entre dos cursores
                let font = s2d_core::geometry::style_font(&doc.drawing, &m.content.style);
                let mut prev = s2d_core::text_layout::mtext_caret(m, font, a);
                for i in a + 1..=b {
                    let next = s2d_core::text_layout::mtext_caret(m, font, i);
                    if let (Some([p0, p1]), Some([n0, n1])) = (prev, next) {
                        // en una línea: el pie apenas se mueve a lo ancho de la línea
                        let across = (n0 - p0).dot((p1 - p0).perp().normalize_or_zero()).abs();
                        if across < (p1 - p0).length() * 0.3 {
                            let quad = vec![screen(p0), screen(n0), screen(n1), screen(p1)];
                            ui.painter().add(egui::Shape::convex_polygon(quad, egui::Color32::from_rgba_unmultiplied(70, 130, 255, 120), egui::Stroke::NONE));
                        }
                    }
                    prev = next;
                }
            }
            let time = ui.input(|i| i.time);
            if let (EntityKind::MText(m), true) = (&e.kind, (time * 2.0) as i64 % 2 == 0) {
                let font = s2d_core::geometry::style_font(&doc.drawing, &m.content.style);
                if let Some([a, b]) = s2d_core::text_layout::mtext_caret(m, font, t.caret) {
                    ui.painter().line_segment([screen(a), screen(b)], egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 255, 120)));
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            if let (Some(a), Some(b)) = (self.text_from, mouse) {
                ui.painter().line_segment([screen(a), screen(b)], egui::Stroke::new(1.0, egui::Color32::from_rgb(180, 80, 220)));
            }
        }
        // los contornos del sombreado marcados
        if let Some(h) = &self.job.hatch {
            let screen = |w: DVec2| {
                let q = view.to_pixel(w, size);
                egui::pos2(rect.min.x + q.x as f32, rect.min.y + q.y as f32)
            };
            for l in &h.loops {
                ui.painter().add(egui::Shape::line(l.iter().map(|p| screen(*p)).collect(), egui::Stroke::new(3.0, egui::Color32::from_rgb(0, 200, 255))));
            }
        }
        // grips: cuadrados azules sobre la selección; el que se mueve rojo, con la entidad donde quedaría
        let screen = |w: DVec2| {
            let q = view.to_pixel(w, size);
            egui::pos2(rect.min.x + q.x as f32, rect.min.y + q.y as f32)
        };
        if self.job.tool == Tool::Select {
            for (h, k, p) in self.selection_grips() {
                let hot = self.grip.is_some_and(|g| g.0 == h && g.1 == k);
                let color = if hot { egui::Color32::from_rgb(230, 40, 40) } else { egui::Color32::from_rgb(40, 110, 255) };
                let g = self.config.grip_pixels as f32;
                ui.painter().rect_filled(egui::Rect::from_center_size(screen(p), egui::vec2(g, g)), 0.0, color);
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
        // la ventana de selección que se arrastra: sólida adentro, a trazos al cruzar (como Gambas)
        if let (Some(a), Some(b)) = (self.drag_from, response.interact_pointer_pos()) {
            let r = egui::Rect::from_two_pos(a, b);
            let crossing = b.x < a.x && !self.zoom_window;
            let color = if crossing { egui::Color32::from_rgb(80, 200, 80) } else { egui::Color32::from_rgb(80, 140, 255) };
            ui.painter().rect_filled(r, 0.0, color.gamma_multiply(0.15));
            ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(1.0, color), egui::StrokeKind::Inside);
        }
    }
}

/// La ruta de un dibujo para el título de la ventana: entera, la carpeta personal como ~
fn shown_path(p: &Path) -> String {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from);
    match home.as_deref().and_then(|h| p.strip_prefix(h).ok()) {
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => p.display().to_string(),
    }
}

/// La vista que es la hoja de papel misma: id 1, o cuando ninguna vista tiene ids la mayor (cubre la hoja).
fn sheet_viewport(b: &s2d_core::drawing::Block) -> Option<s2d_core::Handle> {
    let vps: Vec<(s2d_core::Handle, &s2d_core::entity::Viewport)> =
        b.entities.values().filter_map(|e| if let EntityKind::Viewport(v) = &e.kind { Some((e.handle, v)) } else { None }).collect();
    let area = |v: &s2d_core::entity::Viewport| (v.max - v.min).x * (v.max - v.min).y;
    // (las hojas hechas aquí no tienen: sus vistas son todas ventanas sobre el Modelo)
    let no_ids = vps.iter().all(|(_, v)| v.id == 0);
    vps.iter().find(|(_, v)| v.id == 1).or_else(|| vps.iter().filter(|_| no_ids).max_by(|a, b| area(a.1).total_cmp(&area(b.1)))).map(|(h, _)| *h)
}

/// El marcador de AutoCAD de cada snap: un cuadrado en un extremo, un triángulo en un medio, un círculo en un centro...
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
        SnapKind::Tangent => {
            p.circle_stroke(c + egui::vec2(0.0, 2.0), r - 1.0, s);
            p.line_segment([v(-r, -r + 1.0), v(r, -r + 1.0)], s);
        }
        SnapKind::Node => {
            p.circle_stroke(c, r, s);
            p.line_segment([v(-r, -r), v(r, r)], s);
            p.line_segment([v(-r, r), v(r, -r)], s);
        }
    }
}

/// Las distintas listas de capas congeladas de las vistas de la hoja de papel que se muestra (las listas vacías se omiten).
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

/// Milímetros en una unidad de la hoja de papel: por $INSUNITS cuando dice pulgadas, cm o metros, si no por el tamaño de
/// la hoja (una hoja de menos de 3 unidades de ancho está en metros: los archivos sin unidades hacen eso).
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

/// La caja de una hoja de papel: sus límites, si no su tamaño de papel desde el origen.
fn paper_box(doc: &Doc) -> (DVec2, DVec2) {
    let s = &doc.drawing.sheets[doc.sheet];
    s.limits.unwrap_or_else(|| {
        let (w, h) = (if s.paper_width > 0.0 { s.paper_width } else { 420.0 }, if s.paper_height > 0.0 { s.paper_height } else { 297.0 });
        (DVec2::ZERO, DVec2::new(w, h))
    })
}

/// Los datos principales de una entidad, para el panel de propiedades.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entity_under_the_mouse_is_remarked_toward_white() {
        assert_eq!(remark([255, 0, 0], [0; 3]), egui::Color32::from_rgb(255, 127, 127));
        // blanco: hacia el fondo
        assert_eq!(remark([255; 3], [0; 3]), egui::Color32::from_rgb(127, 127, 127));
    }

    #[test]
    fn dialog_commands_open_their_dialogs() {
        for c in crate::completion::DIALOG_COMMANDS {
            let mut app = App { doc: Some(Doc::new(Drawing::blank(), None)), ..Default::default() };
            assert!(app.open_dialog_named(c), "{c}");
        }
        let mut app = App { doc: Some(Doc::new(Drawing::blank(), None)), ..Default::default() };
        assert!(!app.open_dialog_named("NOTHING"));
    }

}

/// Una barra de largo redondo (una potencia de diez, a lo sumo una décima del ancho de la vista) en la esquina inferior
/// derecha de la vista, blanca sobre una caja negra, con su largo escrito dentro (el `DrawScaleBar` de Gambas).
fn scale_bar(painter: &egui::Painter, rect: egui::Rect, zoom: f64, unit: &str) {
    if zoom <= 0.0 || !zoom.is_finite() {
        return;
    }
    let power = (rect.width() as f64 / 10.0 / zoom).log10().floor() as i32;
    let value = 10f64.powi(power);
    let len = (value * zoom) as f32;
    let number = if power < 0 { format!("{:.*}", (-power) as usize, value) } else { format!("{value:.0}") };
    let text = format!("{number}{unit}");
    let white = egui::Color32::WHITE;
    let font = egui::FontId::proportional(11.0);
    let galley = painter.layout_no_wrap(text, font, white);
    let text_w = galley.size().x;
    let right = rect.max.x - 20.0;
    let left = right - len;
    let y = rect.max.y - 20.0;
    // el texto en un hueco de la barra, o encima cuando la barra es muy corta
    let gap = (len - text_w) / 2.0 - 4.0;
    let text_x = (left + (len - text_w) / 2.0).min(right - text_w);
    let box_x = left.min(text_x) - 6.0;
    let mut box_y = y - 11.0;
    if gap <= 2.0 {
        box_y -= galley.size().y + 8.0;
    }
    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(box_x, box_y), egui::pos2(right + 6.0, y + 11.0)), 0.0, egui::Color32::BLACK);
    let line = |a: (f32, f32), b: (f32, f32)| painter.line_segment([egui::pos2(a.0, a.1), egui::pos2(b.0, b.1)], egui::Stroke::new(1.0, white));
    line((left, y - 5.0), (left, y + 5.0));
    line((right, y - 5.0), (right, y + 5.0));
    let h = galley.size().y;
    if gap > 2.0 {
        line((left, y), (left + gap, y));
        line((right - gap, y), (right, y));
        painter.galley(egui::pos2(text_x, y - h / 2.0), galley, white);
    } else {
        line((left, y), (right, y));
        painter.galley(egui::pos2(text_x, y - 8.0 - h), galley, white);
    }
}

/// Formas como se trazan: un trazo cuyo color tiene una pluma de trazado toma su ancho (el `PlotWideBucket` de Gambas).
/// El color en que se dibuja una entidad bajo el mouse (`gcd.ColorRemark`): a medio camino del blanco, o del fondo
/// si ya es blanco
fn remark(rgb: [u8; 3], background: [u8; 3]) -> egui::Color32 {
    let mix = |to: [u8; 3]| [0, 1, 2].map(|i| ((rgb[i] as u16 + to[i] as u16) / 2) as u8);
    let c = if mix([255; 3]) == rgb { mix(background) } else { mix([255; 3]) };
    egui::Color32::from_rgb(c[0], c[1], c[2])
}

/// Los trozos de una hoja como las partes del renderizador
fn parts(c: &s2d_core::chunks::Chunked) -> Vec<PartIn<'_>> {
    c.chunks.iter().map(|k| PartIn { key: k.version, lo: k.lo, hi: k.hi, shapes: &k.shapes }).collect()
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn the_title_shows_the_path_from_home() {
        let home = std::path::PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap());
        assert_eq!(shown_path(&home.join("planos").join("casa.dxf")), format!("~{0}planos{0}casa.dxf", std::path::MAIN_SEPARATOR));
        assert_eq!(shown_path(Path::new("/srv/casa.dxf")), "/srv/casa.dxf");
    }
}

/// Una caja con el texto centrado en `c`, girada `angle` radianes (en sentido horario en pantalla).
fn dyn_box(painter: &egui::Painter, c: egui::Pos2, text: &str, fill: egui::Color32, angle: f32) {
    let galley = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(11.0), egui::Color32::BLACK);
    let (w, h) = (galley.size().x + 8.0, galley.size().y + 4.0);
    let (cos, sin) = (angle.cos(), angle.sin());
    let turn = |x: f32, y: f32| egui::pos2(c.x + x * cos - y * sin, c.y + x * sin + y * cos);
    let corners = vec![turn(-w / 2.0, -h / 2.0), turn(w / 2.0, -h / 2.0), turn(w / 2.0, h / 2.0), turn(-w / 2.0, h / 2.0)];
    painter.add(egui::Shape::convex_polygon(corners, fill, egui::Stroke::NONE));
    let at = turn(-galley.size().x / 2.0, -galley.size().y / 2.0);
    painter.add(egui::epaint::TextShape::new(at, galley, egui::Color32::BLACK).with_angle(angle));
}

/// El ángulo del texto se mantiene legible (nunca al revés).
fn readable(mut a: f32) -> f32 {
    use std::f32::consts::PI;
    while a > PI / 2.0 {
        a -= PI;
    }
    while a < -PI / 2.0 {
        a += PI;
    }
    a
}

/// Entrada dinámica junto al segmento de `pa` a `pc` (puntos de pantalla): `(d, on, xy)` es la diferencia en el mundo y los
/// dos interruptores. Un radio muestra sólo su largo.
fn dynamic_input(painter: &egui::Painter, pa: egui::Pos2, pc: egui::Pos2, (d, on, xy): (DVec2, bool, bool), radius_only: bool, digits: usize, paper: bool) {
    if !on && !xy {
        return;
    }
    let aux = egui::Stroke::new(1.0, if paper { egui::Color32::from_gray(180) } else { egui::Color32::from_gray(110) });
    let dashed = |a: egui::Pos2, b: egui::Pos2| painter.extend(egui::Shape::dashed_line(&[a, b], aux, 4.0, 3.0));
    let mid = egui::pos2((pa.x + pc.x) / 2.0, (pa.y + pc.y) / 2.0);
    let blue = egui::Color32::from_rgb(120, 180, 230);
    let grey = egui::Color32::from_rgb(205, 205, 205);
    let line_angle = (pc.y - pa.y).atan2(pc.x - pa.x);
    let dist = format!("{:.*}", digits, d.length());
    if radius_only {
        if on {
            dashed(pa, pc);
            dyn_box(painter, mid, &dist, blue, readable(line_angle));
        }
        return;
    }
    if on {
        let r = 45.0_f32;
        dashed(pa, egui::pos2(pa.x + r * 1.3, pa.y));
        let arc: Vec<egui::Pos2> = (0..=24).map(|i| {
            let a = line_angle * i as f32 / 24.0;
            egui::pos2(pa.x + r * a.cos(), pa.y + r * a.sin())
        }).collect();
        painter.extend(egui::Shape::dashed_line(&arc, aux, 3.0, 3.0));
        dyn_box(painter, mid, &dist, blue, readable(line_angle));
        let mut deg = d.y.atan2(d.x).to_degrees();
        if deg < 0.0 {
            deg += 360.0;
        }
        let sign = if line_angle >= 0.0 { 1.0 } else { -1.0 };
        dyn_box(painter, egui::pos2(pa.x + r * 1.5 + 18.0, pa.y + r * 0.45 * sign), &format!("{deg:.1}°"), grey, 0.0);
    }
    if xy {
        dashed(pa, egui::pos2(pc.x, pa.y));
        dashed(egui::pos2(pc.x, pa.y), pc);
        dyn_box(painter, egui::pos2((pa.x + pc.x) / 2.0, pa.y + 14.0), &format!("{:.*}", digits, d.x), grey, 0.0);
        dyn_box(painter, egui::pos2(pc.x + 14.0, (pa.y + pc.y) / 2.0), &format!("{:.*}", digits, d.y), grey, std::f32::consts::FRAC_PI_2);
    }
}

/// El espaciado de la grilla como se muestra: diez veces más mientras los puntos estarían a menos de 8 píxeles (el `RebuildGrid` de Gambas).
fn grid_spacing(size: f64, zoom: f64) -> f64 {
    let mut g = size.max(1e-6);
    while g * zoom < 8.0 {
        g *= 10.0;
    }
    g
}
