//! La biblioteca de bloques en la ventana: la pestaña Biblioteca (el `FLibrary` de Gambas), agregar un bloque a la
//! biblioteca (`FAddToLibrary`), traer un archivo al dibujo (`fBlocks2.AddFromLibrary`, `btnImport_Click`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{Color32, Ui};
use s2d_core::geometry::{self, Shapes};
use s2d_core::library;

use crate::blockui::paint_shapes;
use crate::doc::Doc;
use crate::i18n::tr;

/// Se muestran a lo sumo tantos archivos (`MaxFiles`)
const MAX_FILES: usize = 300;

/// La carpeta de la biblioteca: la configuración de sumi-2d, si no la biblioteca de GambasCAD cuando hay una (así los
/// dos programas la comparten), si no `blocks` en la carpeta de configuración de sumi-2d.
pub fn default_root() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(g) = home.map(|h| h.join(".config/gambascad/blocks")).filter(|p| p.is_dir()) {
        return g;
    }
    crate::settings::config_dir().unwrap_or_default().join("blocks")
}

/// Lee un archivo de la biblioteca (un DXF, o un SVG).
pub fn read_file(path: &Path) -> Result<s2d_core::Drawing, String> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        return s2d_dxf::svg::load(path).map_err(|e| format!("Could not load {}: {e}", path.display()));
    }
    s2d_dxf::read_dxf(path).map(|l| l.drawing).map_err(|e| format!("Could not load {}: {e}", path.display()))
}

/// Lo que la pestaña pide a la aplicación.
pub enum LibAction {
    /// El bloque está en el dibujo: colocarlo
    Insert(String),
    /// El bloque se agregó al dibujo
    Added(String),
}

/// Un archivo cuyo nombre el dibujo ya tiene como bloque: qué hacer (la pregunta de Gambas).
struct Conflict {
    path: PathBuf,
    insert: bool,
}

// La pestaña de biblioteca: carpeta raíz, familia y subfamilia elegidas, búsqueda y archivo elegido.
pub struct LibraryTab {
    pub root: PathBuf,
    pub family: String,
    /// None: toda la familia
    pub sub: Option<String>,
    pub search: String,
    pub chosen: Option<PathBuf>,
    /// Lo que dibuja cada archivo, leído una vez (None: no se pudo leer)
    previews: HashMap<PathBuf, Option<Shapes>>,
    conflict: Option<Conflict>,
    pub message: String,
}

impl LibraryTab {
    pub fn new(root: PathBuf) -> LibraryTab {
        let family = library::folders(&root).into_iter().next().unwrap_or_default();
        LibraryTab { root, family, sub: None, search: String::new(), chosen: None, previews: HashMap::new(), conflict: None, message: String::new() }
    }

    /// Se lee otra vez (se guardó un bloque), mostrando la familia de `path` (`ShowFamilyOf`).
    pub fn show_family_of(&mut self, path: &Path) {
        self.previews.remove(path);
        if let Ok(rel) = path.strip_prefix(&self.root) {
            if let Some(first) = rel.components().next().filter(|_| rel.components().count() > 1) {
                self.family = first.as_os_str().to_string_lossy().to_string();
                self.sub = None;
            }
        }
        self.search.clear();
    }

    /// Los archivos que se muestran: los que coinciden con la búsqueda, o los de la familia (y subfamilia) (`FillLibrary`).
    pub fn listed(&self) -> Vec<PathBuf> {
        let mut v = if !self.search.trim().is_empty() {
            library::search(&self.root, self.search.trim(), MAX_FILES)
        } else if self.family.is_empty() {
            library::files(&self.root, false)
        } else {
            let mut dir = self.root.join(&self.family);
            if let Some(s) = &self.sub {
                dir = dir.join(s);
            }
            library::files(&dir, true)
        };
        v.truncate(MAX_FILES);
        v
    }

    /// Agrega el archivo al dibujo como bloque (`AddFromLibrary`): con el nombre del archivo, salvo que el dibujo tenga
    /// un bloque con ese nombre (entonces pregunta). Ok(None) mientras pregunta.
    pub fn add_file(&mut self, doc: &mut Doc, path: &Path, insert: bool) -> Result<Option<String>, String> {
        let name = path.file_stem().map_or(String::new(), |s| s.to_string_lossy().to_string());
        if doc.drawing.blocks.contains_key(&name) {
            self.conflict = Some(Conflict { path: path.to_path_buf(), insert });
            return Ok(None);
        }
        add_as(doc, path, &name).map(Some)
    }

    // La pestaña: búsqueda, familia y subfamilia, botones Agregar e Importar, y la grilla de vistas previas.
    pub fn show(&mut self, ui: &mut Ui, doc: &mut Doc) -> Option<LibAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(tr("Search"));
            ui.text_edit_singleline(&mut self.search);
        });
        let families = library::folders(&self.root);
        ui.add_enabled_ui(self.search.trim().is_empty(), |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("lib_family").selected_text(self.family.as_str()).width(110.0).show_ui(ui, |ui| {
                    for f in &families {
                        if ui.selectable_label(self.family == *f, f).clicked() {
                            self.family = f.clone();
                            self.sub = None;
                        }
                    }
                });
                let subs = if self.family.is_empty() { vec![] } else { library::folders(&self.root.join(&self.family)) };
                egui::ComboBox::from_id_salt("lib_sub").selected_text(self.sub.clone().unwrap_or_else(|| "All".into())).width(100.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.sub, None, tr("All"));
                    for s in subs {
                        ui.selectable_value(&mut self.sub, Some(s.clone()), s);
                    }
                });
            });
        });
        ui.horizontal(|ui| {
            let chosen = self.chosen.clone();
            if ui.add_enabled(chosen.is_some(), egui::Button::new(tr("Add to drawing"))).on_hover_text(tr("Make it a block of this drawing, without inserting it")).clicked() {
                if let Some(p) = chosen {
                    match self.add_file(doc, &p, false) {
                        Ok(Some(name)) => action = Some(LibAction::Added(name)),
                        Ok(None) => {}
                        Err(e) => self.message = e,
                    }
                }
            }
            if ui.button(tr("Import files…")).on_hover_text(tr("DXF files from any folder, as blocks of this drawing")).clicked() {
                if let Some(paths) = rfd::FileDialog::new().set_title("Import files as blocks").add_filter("DXF drawings and SVG files", &["dxf", "DXF", "svg", "SVG"]).pick_files() {
                    let (added, failed) = import_files(doc, &paths);
                    self.message = if failed.is_empty() { String::new() } else { format!("Could not import:\n{}", failed.join("\n")) };
                    if let Some(last) = added.last() {
                        action = Some(LibAction::Added(last.clone()));
                    }
                }
            }
        });
        if !self.message.is_empty() {
            ui.colored_label(Color32::from_rgb(255, 120, 100), &self.message);
        }
        ui.separator();
        let files = self.listed();
        if files.is_empty() {
            ui.weak(format!("No blocks in {}", self.root.display()));
        }
        let size = 72.0;
        let width = ui.available_width();
        egui::ScrollArea::vertical().show(ui, |ui| {
            // tantos por fila como caben en el panel (una fila que se envuelva lo ensancharía)
            let per_row = ((width / (size + 8.0)) as usize).max(1);
            for row in files.chunks(per_row) {
            ui.horizontal(|ui| {
                for path in row {
                    let path = path.clone();
                    let chosen = self.chosen.as_ref() == Some(&path);
                    let name = path.file_stem().map_or(String::new(), |s| s.to_string_lossy().to_string());
                    let r = ui.vertical(|ui| {
                        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
                        // sólo se lee lo que está en pantalla
                        if ui.is_rect_visible(rect) {
                            ui.painter().rect_filled(rect, 3.0, Color32::BLACK);
                            if chosen {
                                ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(2.0, ui.visuals().selection.bg_fill), egui::StrokeKind::Inside);
                            }
                            let shapes = self.previews.entry(path.clone()).or_insert_with(|| {
                                read_file(&path).ok().map(|d| {
                                    let model = d.sheets.iter().find(|s| s.is_model).map(|s| s.block.clone()).unwrap_or_default();
                                    geometry::shapes(&d, &model)
                                })
                            });
                            if let Some(s) = shapes {
                                paint_shapes(ui, s, rect.shrink(4.0));
                            }
                        }
                        let label = if name.chars().count() > 10 { format!("{}…", name.chars().take(9).collect::<String>()) } else { name.clone() };
                        ui.add(egui::Label::new(egui::RichText::new(label).small()).truncate());
                        response
                    });
                    let response = r.inner.on_hover_text(path.display().to_string());
                    if response.clicked() {
                        self.chosen = Some(path.clone());
                    }
                    if response.double_clicked() {
                        match self.add_file(doc, &path, true) {
                            Ok(Some(name)) => action = Some(LibAction::Insert(name)),
                            Ok(None) => {}
                            Err(e) => self.message = e,
                        }
                    }
                }
            });
            }
        });
        if let Some(a) = self.conflict_dialog(ui.ctx(), doc) {
            action = Some(a);
        }
        action
    }

    /// "El dibujo ya tiene un bloque llamado …": usarlo, cargar el archivo como bloque nuevo, o cancelar.
    fn conflict_dialog(&mut self, ctx: &egui::Context, doc: &mut Doc) -> Option<LibAction> {
        let c = self.conflict.as_ref()?;
        let name = c.path.file_stem().map_or(String::new(), |s| s.to_string_lossy().to_string());
        let mut answer = None;
        egui::Window::new(tr("Block library")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(format!("The drawing already has a block named {name}."));
            ui.horizontal(|ui| {
                if ui.button(tr("Use it")).clicked() {
                    answer = Some(1);
                }
                if ui.button(tr("Load as a new block")).clicked() {
                    answer = Some(2);
                }
                if ui.button(tr("Cancel")).clicked() {
                    answer = Some(0);
                }
            });
        });
        let answer = answer?;
        let c = self.conflict.take()?;
        let name = match answer {
            1 => name,
            2 => {
                let free = library::free_name(&doc.drawing, &name);
                match add_as(doc, &c.path, &free) {
                    Ok(n) => n,
                    Err(e) => {
                        self.message = e;
                        return None;
                    }
                }
            }
            _ => return None,
        };
        Some(if c.insert { LibAction::Insert(name) } else { LibAction::Added(name) })
    }
}

/// Agrega el archivo como bloque `name` (no se puede deshacer, como en Gambas).
fn add_as(doc: &mut Doc, path: &Path, name: &str) -> Result<String, String> {
    let file = read_file(path)?;
    library::add_block(&mut doc.drawing, &file, name)?;
    doc.saved = false;
    doc.redraw_all();
    Ok(name.to_string())
}

/// Archivos DXF como bloques del dibujo, cada uno con un nombre libre (`btnImport_Click`): los nombres agregados y los
/// archivos que fallaron.
pub fn import_files(doc: &mut Doc, paths: &[PathBuf]) -> (Vec<String>, Vec<String>) {
    let (mut added, mut failed) = (Vec::new(), Vec::new());
    for p in paths {
        let stem = p.file_stem().map_or("block".to_string(), |s| s.to_string_lossy().to_string());
        let name = library::free_name(&doc.drawing, &stem);
        match add_as(doc, p, &name) {
            Ok(n) => added.push(n),
            Err(_) => failed.push(p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string())),
        }
    }
    (added, failed)
}

// ------------------------------------------------------------------------------------------------ agregar a la biblioteca

/// Dónde va un bloque del dibujo en la biblioteca (`FAddToLibrary`): el nombre de su archivo, familia, subfamilia.
pub struct AddToLibrary {
    pub block: String,
    pub name: String,
    pub family: String,
    pub sub: String,
    pub message: String,
    /// El archivo existe: se pregunta si reemplazarlo
    replace: Option<PathBuf>,
}

impl AddToLibrary {
    pub fn new(block: &str, family: &str) -> AddToLibrary {
        let family = if family.is_empty() { "General".to_string() } else { family.to_string() };
        AddToLibrary { block: block.to_string(), name: library::safe_name(block), family, sub: String::new(), message: String::new(), replace: None }
    }

    /// El archivo que sería, o por qué no (`btnOk_Click`).
    pub fn path(&self, root: &Path) -> Result<PathBuf, String> {
        let (name, family, sub) = (self.name.trim(), self.family.trim(), self.sub.trim());
        if !library::is_valid_name(name) {
            return Err(tr("The name can't be empty or have any of these characters: / \\ : * ? \" < > |"));
        }
        if !library::is_valid_name(family) {
            return Err(tr("Choose or write a family, without any of these characters: / \\ : * ? \" < > |"));
        }
        if !sub.is_empty() && !library::is_valid_name(sub) {
            return Err(tr("The subfamily can't have any of these characters: / \\ : * ? \" < > |"));
        }
        let mut p = root.join(family);
        if !sub.is_empty() {
            p = p.join(sub);
        }
        Ok(p.join(format!("{name}.dxf")))
    }

    /// Some(Some(path)) para guardar allí, Some(None) cancelado, None mientras está abierto.
    pub fn show(&mut self, ctx: &egui::Context, root: &Path) -> Option<Option<PathBuf>> {
        let mut answer = None;
        let mut open = true;
        egui::Window::new(tr("Add to library")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            if let Some(p) = self.replace.clone() {
                ui.label(format!("The library already has {} in that family.", self.name.trim()));
                ui.horizontal(|ui| {
                    if ui.button(tr("Replace")).clicked() {
                        answer = Some(Some(p));
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        self.replace = None;
                    }
                });
                return;
            }
            egui::Grid::new("add_to_library").num_columns(2).show(ui, |ui| {
                ui.label(tr("Name"));
                ui.text_edit_singleline(&mut self.name);
                ui.end_row();
                ui.label(tr("Family"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.family).desired_width(140.0));
                    egui::ComboBox::from_id_salt("add_family").selected_text("").width(20.0).show_ui(ui, |ui| {
                        for f in library::folders(root) {
                            if ui.selectable_label(self.family == f, &f).clicked() {
                                self.family = f;
                                self.sub.clear();
                            }
                        }
                    });
                });
                ui.end_row();
                ui.label(tr("Subfamily"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.sub).desired_width(140.0));
                    let subs = if library::is_valid_name(self.family.trim()) { library::folders(&root.join(self.family.trim())) } else { vec![] };
                    egui::ComboBox::from_id_salt("add_sub").selected_text("").width(20.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.sub, String::new(), tr("(none)"));
                        for s in subs {
                            ui.selectable_value(&mut self.sub, s.clone(), s);
                        }
                    });
                });
                ui.end_row();
            });
            if !self.message.is_empty() {
                ui.colored_label(Color32::from_rgb(255, 120, 100), &self.message);
            }
            ui.horizontal(|ui| {
                if ui.button(tr("OK")).clicked() {
                    match self.path(root) {
                        Ok(p) if p.exists() => self.replace = Some(p),
                        Ok(p) => answer = Some(Some(p)),
                        Err(e) => self.message = e,
                    }
                }
                if ui.button(tr("Cancel")).clicked() {
                    answer = Some(None);
                }
            });
        });
        if !open {
            answer = Some(None);
        }
        answer
    }
}

/// Guarda el bloque `block` del dibujo como el archivo `path` de la biblioteca (`SaveBlock`), creando sus carpetas.
pub fn save_block(doc: &Doc, block: &str, path: &Path) -> Result<(), String> {
    let b = doc.drawing.blocks.get(block).ok_or_else(|| format!("No block {block}"))?;
    if b.entities.is_empty() {
        return Err(format!("The block {block} is empty."));
    }
    let dir = path.parent().ok_or("No folder")?;
    std::fs::create_dir_all(dir).map_err(|_| format!("Could not write in {}", dir.display()))?;
    let file = library::block_drawing(&doc.drawing, block)?;
    s2d_dxf::write_dxf(path, &file).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use s2d_core::entity::Line;
    use s2d_core::{Drawing, EntityKind};

    #[test]
    fn saved_found_and_brought_back() {
        let root = std::env::temp_dir().join(format!("sumi-2d-lib-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut doc = Doc::new(Drawing::blank(), None);
        // un bloque "Bar"
        let h = doc.drawing.new_handle();
        let e = crate::tools::new_entity(h, "0", false, EntityKind::Line(Line { start: DVec3::ZERO, end: DVec3::new(5.0, 0.0, 0.0) }));
        let mut b = s2d_core::drawing::Block { name: "Bar".into(), layer: "0".into(), ..Default::default() };
        b.entities.insert(h, e);
        doc.drawing.blocks.insert("Bar".into(), b);

        let mut ask = AddToLibrary::new("Bar", "");
        assert_eq!(ask.family, "General");
        ask.sub = "Bad/sub".into();
        assert!(ask.path(&root).is_err());
        ask.sub = "Steel".into();
        let path = ask.path(&root).unwrap();
        assert_eq!(path, root.join("General/Steel/Bar.dxf"));
        save_block(&doc, "Bar", &path).unwrap();

        let mut tab = LibraryTab::new(root.clone());
        assert_eq!(tab.family, "General");
        assert_eq!(tab.listed(), vec![path.clone()]);
        tab.sub = Some("Steel".into());
        assert_eq!(tab.listed().len(), 1);
        tab.search = "ba".into();
        assert_eq!(tab.listed().len(), 1);

        // en el dibujo: el nombre está tomado, así que pregunta; en otro dibujo entra como Bar
        assert_eq!(tab.add_file(&mut doc, &path, true), Ok(None));
        let mut other = Doc::new(Drawing::blank(), None);
        assert_eq!(tab.add_file(&mut other, &path, true), Ok(Some("Bar".to_string())));
        assert_eq!(other.drawing.blocks["Bar"].entities.len(), 1);
        let (added, failed) = import_files(&mut other, &[path.clone(), root.join("missing.dxf")]);
        assert_eq!((added, failed.len()), (vec!["Bar1".to_string()], 1));
        let _ = std::fs::remove_dir_all(&root);
    }
}

