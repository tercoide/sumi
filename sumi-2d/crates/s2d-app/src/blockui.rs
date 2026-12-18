//! Bloques en la ventana: la pestaña Bloques (el `fBlocks2` de Gambas), colocar un insert con el mouse (`cadBlocks`) y
//! sus valores de atributo (`FAttrib`), y el creador de bloques (`FBlocks`).

use egui::{Color32, Ui};
use glam::DVec2;
use s2d_core::blocks::{self, MakeOptions};
use s2d_core::{Entity, EntityKind, Handle};

use crate::doc::Doc;
use crate::tools::{Input, Job, Tool};
use crate::i18n::tr;

/// El bloque que se coloca: elegido en la pestaña Bloques con su escala, ángulo (grados) y espejo.
#[derive(Debug, Clone)]
pub struct InsertJob {
    pub block: String,
    pub scale: f64,
    pub angle: f64,
    pub mirror: bool,
    /// Colocado, esperando los valores de sus atributos: el INSERT y los ATTDEF que preguntan
    pub pending: Option<(Entity, Vec<Entity>)>,
}

impl Job {
    /// Colocar un bloque: sigue al mouse hasta un clic.
    pub fn insert_block(name: &str, scale: f64, angle: f64, mirror: bool) -> Job {
        let insert = InsertJob { block: name.to_string(), scale: if scale == 0.0 { 1.0 } else { scale }, angle, mirror, pending: None };
        let mut job = Job::default();
        job.tool = Tool::Insert;
        job.step = "point";
        job.insert = Some(insert);
        job
    }

    /// El INSERT como sería con el mouse en `m` (su punto de agarre debajo).
    pub fn insert_at(&self, doc: &Doc, m: DVec2) -> Option<Entity> {
        let i = self.insert.as_ref()?;
        let (s, rot) = (i.scale, i.angle.to_radians());
        let scale = DVec2::new(if i.mirror { -s } else { s }, s);
        let at = blocks::insertion_point(&doc.drawing, &i.block, m, scale, rot);
        let mut e = doc.new_entity(Handle(0), EntityKind::Insert(blocks::new_insert(&i.block, at, s, rot, i.mirror)));
        let st = &doc.drawing.settings;
        e.color = st.current_color;
        e.line_width = s2d_core::lineweights::snap(st.current_line_width);
        Some(e)
    }

    /// Un clic pone el bloque allí (`InsertInsert`); con atributos que preguntar, espera por ellos.
    pub(crate) fn insert_input(&mut self, doc: &mut Doc, input: Input, mouse: Option<DVec2>) -> Result<(), String> {
        if self.step == "choose" {
            return Err(tr("Choose a block in the Blocks tab"));
        }
        let p = match input {
            Input::Point(p) => p,
            Input::Text(t) if t.trim().is_empty() => {
                self.step = "done";
                return Ok(());
            }
            Input::Text(t) => crate::tools::parse_point(&t, None, mouse)?,
            Input::Picked { .. } => return Ok(()),
        };
        let mut e = self.insert_at(doc, p).ok_or("No block chosen")?;
        e.handle = doc.drawing.new_handle();
        let name = self.insert.as_ref().map(|i| i.block.clone()).unwrap_or_default();
        let asks = blocks::attdefs(&doc.drawing, &name);
        if asks.is_empty() {
            doc.add_entity("Insert block", e);
            self.step = "done";
        } else {
            if let Some(i) = self.insert.as_mut() {
                i.pending = Some((e, asks));
            }
            self.step = "attribs";
        }
        Ok(())
    }

    /// Llegaron los valores de los atributos (None: cancelado, no se inserta nada).
    pub fn finish_insert(&mut self, doc: &mut Doc, values: Option<Vec<String>>) {
        let pending = self.insert.as_mut().and_then(|i| i.pending.take());
        if let (Some((mut e, asks)), Some(values)) = (pending, values) {
            let mut attribs = blocks::make_attribs(&doc.drawing, &e, &asks, &values);
            for a in &mut attribs {
                a.handle = doc.drawing.new_handle();
            }
            if let EntityKind::Insert(i) = &mut e.kind {
                i.attribs = attribs;
            }
            doc.add_entity("Insert block", e);
        }
        self.step = "done";
    }
}

// ------------------------------------------------------------------------------------------------ la pestaña

/// El estado de la pestaña Bloques.
#[derive(Debug, Clone)]
pub struct BlocksTab {
    pub search: String,
    pub scale: f64,
    pub angle: f64,
    pub mirror: bool,
    pub chosen: Option<String>,
}

impl Default for BlocksTab {
    fn default() -> Self {
        BlocksTab { search: String::new(), scale: 1.0, angle: 0.0, mirror: false, chosen: None }
    }
}

/// Lo que la pestaña pide a la aplicación.
pub enum TabAction {
    Insert(String),
    Remove(String),
    Create,
    AddToLibrary(String),
}

// La pestaña: búsqueda, opciones de inserción (escala, ángulo, espejo), botones y la grilla de bloques con su vista previa.
impl BlocksTab {
    pub fn show(&mut self, ui: &mut Ui, doc: &mut Doc) -> Option<TabAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(tr("Search"));
            ui.text_edit_singleline(&mut self.search);
        });
        egui::Grid::new("insert_options").num_columns(4).show(ui, |ui| {
            ui.label(tr("Scale"));
            ui.add(egui::DragValue::new(&mut self.scale).speed(0.01).max_decimals(4));
            ui.label(tr("Angle"));
            ui.add(egui::DragValue::new(&mut self.angle).speed(1.0).suffix("°"));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.mirror, tr("Mirror"));
            let chosen = self.chosen.clone();
            if ui.add_enabled(chosen.is_some(), egui::Button::new(tr("Insert"))).clicked() {
                action = chosen.map(TabAction::Insert);
            }
            if ui.button(tr("New block…")).on_hover_text(tr("The block creator")).clicked() {
                action = Some(TabAction::Create);
            }
        });
        if ui.add_enabled(self.chosen.is_some(), egui::Button::new(tr("Add to library…"))).clicked() {
            action = self.chosen.clone().map(TabAction::AddToLibrary);
        }
        ui.separator();
        let filter = self.search.trim().to_lowercase();
        let names: Vec<String> = blocks::insertable(&doc.drawing).into_iter().filter(|n| filter.is_empty() || n.to_lowercase().contains(&filter)).collect();
        if names.is_empty() {
            ui.weak(tr("No blocks"));
        }
        let size = 72.0;
        let width = ui.available_width();
        egui::ScrollArea::vertical().show(ui, |ui| {
            // tantos por fila como caben en el panel (una fila que se envuelva lo ensancharía)
            let per_row = ((width / (size + 8.0)) as usize).max(1);
            for row in names.chunks(per_row) {
            ui.horizontal(|ui| {
                for name in row {
                    let name = name.clone();
                    let chosen = self.chosen.as_deref() == Some(name.as_str());
                    let r = ui.vertical(|ui| {
                        let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
                        ui.painter().rect_filled(rect, 3.0, Color32::BLACK);
                        if chosen {
                            ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(2.0, ui.visuals().selection.bg_fill), egui::StrokeKind::Inside);
                        }
                        paint_block(ui, doc, &name, rect.shrink(4.0));
                        let label = if name.chars().count() > 10 { format!("{}…", name.chars().take(9).collect::<String>()) } else { name.clone() };
                        ui.add(egui::Label::new(egui::RichText::new(label).small()).truncate());
                        response
                    });
                    let response = r.inner.on_hover_text(&name);
                    if response.clicked() {
                        self.chosen = Some(name.clone());
                    }
                    if response.double_clicked() {
                        action = Some(TabAction::Insert(name.clone()));
                    }
                    response.context_menu(|ui| {
                        if ui.button(tr("Insert")).clicked() {
                            action = Some(TabAction::Insert(name.clone()));
                        }
                        if ui.button(tr("Remove from the drawing")).clicked() {
                            action = Some(TabAction::Remove(name.clone()));
                        }
                    });
                }
            });
            }
        });
        action
    }
}

/// El dibujo de un bloque ajustado en `rect`.
fn paint_block(ui: &Ui, doc: &mut Doc, name: &str, rect: egui::Rect) {
    paint_shapes(ui, doc.shapes(name), rect);
}

/// Formas ajustadas en `rect` (a lo sumo unos miles de puntos: es una vista previa).
pub fn paint_shapes(ui: &Ui, shapes: &s2d_core::geometry::Shapes, rect: egui::Rect) {
    let Some((lo, hi)) = s2d_core::geometry::bounds(&shapes.strokes) else { return };
    let span = (hi - lo).max_element().max(1e-9);
    let scale = (rect.width().min(rect.height()) as f64) / span;
    let mid = (lo + hi) / 2.0;
    let c = rect.center();
    let to = |p: DVec2| egui::pos2(c.x + ((p.x - mid.x) * scale) as f32, c.y - ((p.y - mid.y) * scale) as f32);
    let mut budget = 4000usize;
    for s in &shapes.strokes {
        if budget < s.points.len() {
            break;
        }
        budget -= s.points.len();
        let [r, g, b] = s.rgb;
        ui.painter().add(egui::Shape::line(s.points.iter().map(|p| to(*p)).collect(), egui::Stroke::new(1.0, Color32::from_rgb(r, g, b))));
    }
}

/// Quita un bloque que nada inserta (`RemoveBlock`); no se puede deshacer, como en Gambas.
pub fn remove_block(doc: &mut Doc, name: &str) -> Result<(), String> {
    if let Some(user) = blocks::used_in(&doc.drawing, name) {
        return Err(format!("The block {name} is inserted in {user}, it can't be removed."));
    }
    doc.drawing.blocks.shift_remove(name);
    doc.saved = false;
    Ok(())
}

// ------------------------------------------------------------------------------------------------ atributos

/// Los valores de atributo que se piden al insertar un bloque (`FAttrib`): el aviso (o la etiqueta) y el valor, con el
/// valor por omisión para empezar.
pub struct AttribDialog {
    pub block: String,
    pub rows: Vec<(String, String)>,
}

impl AttribDialog {
    pub fn new(block: &str, asks: &[Entity]) -> AttribDialog {
        let rows = asks
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Attdef(a) => Some((if a.prompt.is_empty() { a.tag.clone() } else { a.prompt.clone() }, a.text.clone())),
                _ => None,
            })
            .collect();
        AttribDialog { block: block.to_string(), rows }
    }

    /// Some(Some(values)) con OK, Some(None) con Cancelar, None mientras está abierto.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Option<Vec<String>>> {
        let mut answer = None;
        egui::Window::new(tr("Attributes")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(format!("Block: {}", self.block));
            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                egui::Grid::new("attrib_values").num_columns(2).show(ui, |ui| {
                    for (prompt, value) in &mut self.rows {
                        ui.label(prompt.as_str());
                        ui.text_edit_singleline(value);
                        ui.end_row();
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.button(tr("OK")).clicked() {
                    answer = Some(Some(self.rows.iter().map(|(_, v)| v.replace('\n', " ")).collect()));
                }
                if ui.button(tr("Cancel")).clicked() {
                    answer = Some(None);
                }
            });
        });
        answer
    }
}

// ------------------------------------------------------------------------------------------------ el creador

/// El creador de bloques (`FBlocks`): un nombre, entidades de la selección, el punto de inserción (escrito o elegido),
/// si conservan su capa, tipo de línea y color, y si los inserts se explotan.
#[derive(Default)]
pub struct BlockCreator {
    pub name: String,
    pub entities: Vec<Entity>,
    pub base: DVec2,
    pub include_data: bool,
    pub explode: bool,
    pub message: String,
}

/// Lo que el creador pide a la aplicación.
#[derive(Debug, PartialEq)]
pub enum CreatorAction {
    /// Elegir el punto de inserción en el dibujo
    PickBase,
    /// Se creó el bloque
    Created(String),
    Close,
}

impl BlockCreator {
    /// Se abre con la selección, si hay.
    pub fn new(doc: &Doc) -> BlockCreator {
        BlockCreator { entities: doc.selected(), ..Default::default() }
    }

    /// Crea el bloque en el dibujo (`CreateBlock`); no se puede deshacer, como en Gambas.
    pub fn create(&self, doc: &mut Doc) -> Result<String, String> {
        let opts = MakeOptions { include_data: self.include_data, explode: self.explode };
        let b = blocks::make_block(&mut doc.drawing, &self.name, &self.entities, self.base, opts)?;
        let name = b.name.clone();
        doc.drawing.blocks.insert(name.clone(), b);
        doc.saved = false;
        Ok(name)
    }

    pub fn show(&mut self, ctx: &egui::Context, doc: &mut Doc) -> Option<CreatorAction> {
        let mut action = None;
        let mut open = true;
        egui::Window::new(tr("Block creator")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            egui::Grid::new("creator").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Name"));
                ui.text_edit_singleline(&mut self.name);
                ui.end_row();
                ui.label(tr("Entities"));
                ui.horizontal(|ui| {
                    ui.label(self.entities.len().to_string());
                    if ui.button(tr("Add the selection")).on_hover_text(tr("Select in the drawing, then press this")).clicked() {
                        for e in doc.selected() {
                            if !self.entities.iter().any(|x| x.handle == e.handle) {
                                self.entities.push(e);
                            }
                        }
                    }
                    if ui.button(tr("Remove entities")).clicked() {
                        self.entities.clear();
                    }
                });
                ui.end_row();
                ui.label(tr("Insertion point"));
                ui.horizontal(|ui| {
                    ui.label(tr("X"));
                    ui.add(egui::DragValue::new(&mut self.base.x).speed(0.1).max_decimals(4));
                    ui.label(tr("Y"));
                    ui.add(egui::DragValue::new(&mut self.base.y).speed(0.1).max_decimals(4));
                    if ui.button(tr("Pick…")).on_hover_text(tr("Click the point in the drawing")).clicked() {
                        action = Some(CreatorAction::PickBase);
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut self.include_data, tr("Include layer, line and colors"));
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut self.explode, tr("Explode all inserts"));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button(tr("Create")).clicked() {
                    match self.create(doc) {
                        Ok(name) => action = Some(CreatorAction::Created(name)),
                        Err(m) => self.message = m,
                    }
                }
                if ui.button(tr("Close")).clicked() {
                    action = Some(CreatorAction::Close);
                }
            });
            if !self.message.is_empty() {
                ui.colored_label(Color32::from_rgb(255, 120, 100), &self.message);
            }
        });
        if !open {
            action = Some(CreatorAction::Close);
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use s2d_core::entity::{Attribute, Line};
    use s2d_core::Drawing;

    fn sheet(doc: &Doc) -> Vec<Entity> {
        doc.drawing.blocks[&doc.sheet_block()].entities.values().cloned().collect()
    }

    #[test]
    fn create_insert_with_attributes_and_remove() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let h = doc.drawing.new_handle();
        let kind = EntityKind::Line(Line { start: DVec3::new(10.0, 0.0, 0.0), end: DVec3::new(20.0, 0.0, 0.0) });
        doc.add_entity("LINE", crate::tools::new_entity(h, "0", false, kind));
        doc.selection.insert(h);
        let mut c = BlockCreator::new(&doc);
        assert!(c.create(&mut doc).is_err(), "no name");
        c.name = "Bar".into();
        c.base = DVec2::new(10.0, 0.0);
        assert_eq!(c.create(&mut doc).unwrap(), "Bar");
        assert_eq!(sheet(&doc).len(), 1, "the drawing's entities stay");

        // colocado con el mouse, escala 2
        let mut job = Job::insert_block("Bar", 2.0, 0.0, false);
        job.input(&mut doc, Input::Point(DVec2::new(100.0, 50.0)), None, 1.0).unwrap();
        assert!(job.done());
        let ins = sheet(&doc).into_iter().find(|e| matches!(e.kind, EntityKind::Insert(_))).unwrap();
        let EntityKind::Insert(i) = &ins.kind else { panic!() };
        assert_eq!((i.at, i.scale.x), (DVec3::new(100.0, 50.0, 0.0), 2.0));
        assert!(remove_block(&mut doc, "Bar").is_err(), "in use");
        doc.undo();
        remove_block(&mut doc, "Bar").unwrap();
        assert!(!doc.drawing.blocks.contains_key("Bar"));

        // un bloque con un atributo que pregunta: espera el valor
        let mut c = BlockCreator::new(&doc);
        c.name = "Tag".into();
        let a = Attribute {
            at: DVec3::ZERO,
            align_at: None,
            text: "?".into(),
            style: "standard".into(),
            height: 1.0,
            rotation: 0.0,
            width_factor: 1.0,
            oblique: 0.0,
            h_justify: 0,
            v_justify: 0,
            generation_flags: 0,
            tag: "ROOM".into(),
            prompt: "Room name".into(),
            flags: 0,
        };
        c.entities.push(crate::tools::new_entity(Handle(77), "0", false, EntityKind::Attdef(a)));
        c.create(&mut doc).unwrap();
        let mut job = Job::insert_block("Tag", 1.0, 0.0, false);
        job.input(&mut doc, Input::Point(DVec2::new(5.0, 5.0)), None, 1.0).unwrap();
        assert_eq!(job.step, "attribs");
        let (_, asks) = job.insert.as_ref().unwrap().pending.clone().unwrap();
        let dlg = AttribDialog::new("Tag", &asks);
        assert_eq!(dlg.rows, [("Room name".to_string(), "?".to_string())]);
        job.finish_insert(&mut doc, Some(vec!["Kitchen".into()]));
        let ins = sheet(&doc).into_iter().find(|e| matches!(e.kind, EntityKind::Insert(_))).unwrap();
        let EntityKind::Insert(i) = &ins.kind else { panic!() };
        let EntityKind::Attrib(a) = &i.attribs[0].kind else { panic!() };
        assert_eq!((a.text.as_str(), a.at), ("Kitchen", DVec3::new(5.0, 5.0, 0.0)));
    }
}
