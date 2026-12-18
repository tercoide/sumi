//! El diálogo de estilos de cota (el `fDimStyles` de Gambas): elegir, crear, renombrar, borrar y hacer actual un
//! estilo; editar sus variables por pestañas (líneas, símbolos, texto, ajuste, unidades) con una vista previa de cotas de
//! muestra; guardarlo (las cotas que lo usan se rehacen, un paso de deshacer), o aplicarlo a las cotas seleccionadas (lo
//! que difiere del estilo guardado queda como sus excepciones).

use egui::{Color32, Ui};
use glam::DVec2;
use s2d_core::entity::{Dimension, DimensionKind};
use s2d_core::geometry::{self, Shapes};
use s2d_core::tables::DimStyle;
use s2d_core::{dimension, Drawing, Entity, EntityKind, Handle};

use crate::dialogs;
use crate::doc::Doc;
use crate::tools::new_entity;
use crate::i18n::tr;

const TABS: [&str; 5] = ["Lines", "Symbols", "Text", "Fit", "Units"];

/// Lo que espera una respuesta sobre cambios sin guardar.
#[derive(Debug, Clone, PartialEq)]
enum Pending {
    /// Se eligió otro estilo
    Load(String),
    Close,
}

// El estado del diálogo: el estilo en edición (una copia), la pestaña, el nombre tipeado y la vista previa.
pub struct DimStylesDialog {
    /// El estilo que se edita (una copia: la tabla cambia al Guardar)
    pub edit: DimStyle,
    tab: usize,
    pub message: String,
    /// El nombre escrito para Nuevo y Renombrar
    name: String,
    pending: Option<Pending>,
    /// La vista previa: el estilo para el que se hizo, las formas de las cotas de muestra y las líneas que miden
    preview: Option<(DimStyle, Vec<Shapes>, Vec<[DVec2; 2]>)>,
}

impl DimStylesDialog {
    /// Se abre en el estilo actual (o el primero).
    pub fn new(drw: &Drawing) -> DimStylesDialog {
        let name = current_style(drw);
        let edit = drw.dim_styles.get(&name).cloned().unwrap_or_else(|| DimStyle { name: "standard".into(), ..Default::default() });
        DimStylesDialog { edit, tab: 0, message: String::new(), name: String::new(), pending: None, preview: None }
    }

    /// El estilo editado difiere del de la tabla.
    pub fn dirty(&self, drw: &Drawing) -> bool {
        drw.dim_styles.get(&self.edit.name).is_some_and(|d| *d != self.edit)
    }

    pub fn load(&mut self, drw: &Drawing, name: &str) {
        if let Some(d) = drw.dim_styles.get(name) {
            self.edit = d.clone();
        }
    }

    /// Un estilo nuevo que parte de lo que se edita (`btnNew_Click`); los cambios sin guardar del viejo se pierden.
    pub fn new_style(&mut self, doc: &mut Doc, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(tr("Type the new style's name"));
        }
        if doc.drawing.dim_styles.contains_key(name) {
            return Err(tr("Name already exists, choose another one"));
        }
        let mut d = self.edit.clone();
        d.name = name.to_string();
        d.handle = doc.drawing.new_handle();
        doc.drawing.dim_styles.insert(d.name.clone(), d.clone());
        doc.saved = false;
        self.edit = d;
        Ok(())
    }

    /// Renombra el estilo y las cotas que lo usan (`btnRename_Click`).
    pub fn rename(&mut self, doc: &mut Doc, name: &str) -> Result<(), String> {
        let (old, name) = (self.edit.name.clone(), name.trim().to_string());
        if name.is_empty() || name == old || !doc.drawing.dim_styles.contains_key(&old) {
            return Ok(());
        }
        if doc.drawing.dim_styles.contains_key(&name) {
            return Err(tr("Name already exists, choose another one"));
        }
        let index = doc.drawing.dim_styles.get_index_of(&old).expect("it is there");
        let (_, mut d) = doc.drawing.dim_styles.shift_remove_index(index).expect("it is there");
        d.name = name.clone();
        doc.drawing.dim_styles.shift_insert(index, name.clone(), d);
        let follow = |e: &mut Entity| {
            if let EntityKind::Dimension(d) = &mut e.kind {
                if d.style == old {
                    d.style = name.clone();
                }
            }
        };
        for b in doc.drawing.blocks.values_mut() {
            b.entities.values_mut().for_each(follow);
        }
        doc.rename_in_history(follow);
        if doc.drawing.settings.current_dim_style == old {
            doc.drawing.settings.current_dim_style = name.clone();
        }
        self.edit.name = name;
        doc.saved = false;
        Ok(())
    }

    /// Borra el estilo si ninguna cota lo usa y no es el último (`btnDelete_Click`).
    pub fn delete(&mut self, doc: &mut Doc) -> Result<(), String> {
        let name = self.edit.name.clone();
        if doc.drawing.dim_styles.len() <= 1 {
            return Err(tr("The drawing needs at least one dimension style"));
        }
        let used = dimension::style_users(&doc.drawing, &name);
        if used > 0 {
            return Err(format!("The style is used by {used} dimensions, it can't be deleted"));
        }
        doc.drawing.dim_styles.shift_remove(&name);
        let first = doc.drawing.dim_styles.keys().next().cloned().unwrap_or_default();
        if doc.drawing.settings.current_dim_style == name {
            doc.drawing.settings.current_dim_style = first.clone();
        }
        let cur = doc.drawing.settings.current_dim_style.clone();
        self.load(&doc.drawing, &cur);
        doc.saved = false;
        Ok(())
    }

    pub fn set_current(&self, doc: &mut Doc) {
        if doc.drawing.dim_styles.contains_key(&self.edit.name) {
            doc.drawing.settings.current_dim_style = self.edit.name.clone();
            doc.saved = false;
        }
    }

    /// Pone el estilo editado en la tabla y rehace las cotas que lo usan (`SaveStyle`).
    pub fn save(&self, doc: &mut Doc) {
        if !doc.drawing.dim_styles.contains_key(&self.edit.name) {
            return;
        }
        doc.drawing.dim_styles.insert(self.edit.name.clone(), self.edit.clone());
        doc.saved = false;
        let users = doc.dimensions(Some(&self.edit.name));
        if users.is_empty() {
            doc.redraw_all();
        } else {
            doc.rebuild_dimensions("Dimension style", users);
        }
    }

    /// Las cotas seleccionadas toman el estilo; lo que la edición tiene distinto del estilo guardado queda como sus
    /// excepciones (`btnApplySelected_Click`). Un paso de deshacer.
    pub fn apply_selected(&self, doc: &mut Doc) -> Result<(), String> {
        let base = doc.drawing.dim_styles.get(&self.edit.name).cloned().ok_or("Save the style first")?;
        let overrides = self.edit.differences(&base);
        let dims = selected_dimensions(doc, |d| {
            d.style = base.name.clone();
            d.overrides = overrides.clone();
        });
        if dims.is_empty() {
            return Err(tr("No dimension selected"));
        }
        doc.rebuild_dimensions("Apply dimension style", dims);
        Ok(())
    }

    /// Los textos de las cotas seleccionadas vuelven donde los pone el estilo (`btnResetText_Click`).
    pub fn reset_text(&self, doc: &mut Doc) {
        let dims = selected_dimensions(doc, |d| d.user_text_position = false);
        doc.rebuild_dimensions("Reset text position", dims);
    }

    /// Muestra el diálogo; verdadero cuando se cierra.
    pub fn show(&mut self, ctx: &egui::Context, doc: &mut Doc) -> bool {
        let mut close = false;
        let mut open = true;
        egui::Window::new(tr("Dimension Styles")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            self.top(ui, doc);
            ui.separator();
            if let Some(p) = self.pending.clone() {
                close |= self.ask_save(ui, doc, p);
                ui.separator();
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(420.0);
                    ui.horizontal(|ui| {
                        for (i, t) in TABS.iter().enumerate() {
                            ui.selectable_value(&mut self.tab, i, *t);
                        }
                    });
                    ui.separator();
                    egui::Grid::new("dimstyle_vars").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| match self.tab {
                        0 => self.lines(ui),
                        1 => self.symbols(ui),
                        2 => self.text(ui, &doc.drawing),
                        3 => self.fit(ui),
                        _ => self.units(ui),
                    });
                });
                ui.add_space(8.0);
                self.preview(ui, &doc.drawing);
            });
            ui.separator();
            ui.horizontal(|ui| {
                let any = doc.selected().iter().any(|e| matches!(e.kind, EntityKind::Dimension(_)));
                if ui.add_enabled(any, egui::Button::new(tr("Reset text position"))).clicked() {
                    self.reset_text(doc);
                }
                if ui.add_enabled(any, egui::Button::new(tr("Apply to selected"))).clicked() {
                    self.message = self.apply_selected(doc).err().unwrap_or_default();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Close")).clicked() {
                        if self.dirty(&doc.drawing) {
                            self.pending = Some(Pending::Close);
                        } else {
                            close = true;
                        }
                    }
                    if ui.add_enabled(self.dirty(&doc.drawing), egui::Button::new(tr("Save style"))).on_hover_text(tr("Saves the style and builds again its dimensions")).clicked() {
                        self.save(doc);
                    }
                });
            });
            if !self.message.is_empty() {
                ui.colored_label(Color32::from_rgb(255, 120, 100), &self.message);
            }
        });
        if !open {
            close = true;
        }
        close
    }

    // La parte de arriba: la lista de estilos y los botones Nuevo, Renombrar, Borrar, Actual, Guardar y Aplicar.
    fn top(&mut self, ui: &mut Ui, doc: &mut Doc) {
        ui.horizontal(|ui| {
            ui.label(tr("Style"));
            let mut chosen = self.edit.name.clone();
            egui::ComboBox::from_id_salt("dimstyle_name").selected_text(&chosen).width(160.0).show_ui(ui, |ui| {
                for n in doc.drawing.dim_styles.keys() {
                    ui.selectable_value(&mut chosen, n.clone(), n);
                }
            });
            if chosen != self.edit.name {
                if self.dirty(&doc.drawing) {
                    self.pending = Some(Pending::Load(chosen));
                } else {
                    self.load(&doc.drawing, &chosen);
                }
            }
            let current = current_style(&doc.drawing);
            if ui.add_enabled(current != self.edit.name, egui::Button::new(tr("Set current"))).clicked() {
                self.set_current(doc);
            }
            ui.label(format!("Current: {current}"));
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.name).hint_text(tr("name")).desired_width(160.0));
            if ui.button(tr("New")).on_hover_text(tr("A new style like this one, with this name")).clicked() {
                let name = self.name.clone();
                match self.new_style(doc, &name) {
                    Ok(()) => {
                        self.name.clear();
                        self.message.clear();
                    }
                    Err(m) => self.message = m,
                }
            }
            if ui.button(tr("Rename")).on_hover_text(tr("Gives this style that name")).clicked() {
                let name = self.name.clone();
                match self.rename(doc, &name) {
                    Ok(()) => {
                        self.name.clear();
                        self.message.clear();
                    }
                    Err(m) => self.message = m,
                }
            }
            if ui.button(tr("Delete")).clicked() {
                self.message = self.delete(doc).err().unwrap_or_default();
            }
        });
    }

    /// Cambios sin guardar (`AskSave`): verdadero cuando el diálogo puede cerrarse.
    fn ask_save(&mut self, ui: &mut Ui, doc: &mut Doc, p: Pending) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(format!("Save the changes to {}?", self.edit.name));
            let mut go = |me: &mut DimStylesDialog, doc: &mut Doc| {
                match &p {
                    Pending::Load(n) => me.load(&doc.drawing, n),
                    Pending::Close => close = true,
                }
                me.pending = None;
            };
            if ui.button(tr("Save")).clicked() {
                self.save(doc);
                go(self, doc);
            }
            if ui.button(tr("Discard")).clicked() {
                go(self, doc);
            }
            if ui.button(tr("Cancel")).clicked() {
                self.pending = None;
            }
        });
        close
    }

    // ------------------------------------------------------------------------------------------------ pestañas

    // Pestaña Líneas: las de cota y de extensión (colores, anchos, separaciones, extensiones).
    fn lines(&mut self, ui: &mut Ui) {
        let e = &mut self.edit;
        ui.strong(tr("Dimension lines"));
        ui.end_row();
        ui.label(tr("Colour"));
        dialogs::color_button(ui, &mut e.dimclrd, true);
        ui.end_row();
        ui.label(tr("Line width"));
        dialogs::width_combo(ui, "dimlwd", &mut e.dimlwd, true);
        ui.end_row();
        num(ui, "Extend beyond ticks", &mut e.dimdle);
        num(ui, "Baseline spacing", &mut e.dimdli);
        flag(ui, "Suppress dim line 1", &mut e.dimsd1);
        flag(ui, "Suppress dim line 2", &mut e.dimsd2);
        ui.strong(tr("Extension lines"));
        ui.end_row();
        ui.label(tr("Colour"));
        dialogs::color_button(ui, &mut e.dimclre, true);
        ui.end_row();
        ui.label(tr("Line width"));
        dialogs::width_combo(ui, "dimlwe", &mut e.dimlwe, true);
        ui.end_row();
        num(ui, "Extend beyond dim", &mut e.dimexe);
        num(ui, "Offset from origin", &mut e.dimexo);
        flag(ui, "Suppress ext line 1", &mut e.dimse1);
        flag(ui, "Suppress ext line 2", &mut e.dimse2);
    }

    fn symbols(&mut self, ui: &mut Ui) {
        let e = &mut self.edit;
        ui.strong(tr("Arrowheads"));
        ui.end_row();
        let (mut m1, mut m2) = (marker_index(&e.marker(1)), marker_index(&e.marker(2)));
        let c1 = marker_combo(ui, "First", "blk1", &mut m1);
        let c2 = marker_combo(ui, "Second", "blk2", &mut m2);
        if c1 || c2 {
            // lo mismo en ambos extremos: DIMBLK, si no DIMBLK1 y DIMBLK2 (`ReadControls`)
            let (s1, s2) = (DimStyle::MARKERS[m1].0.to_string(), DimStyle::MARKERS[m2].0.to_string());
            if s1 == s2 {
                e.dimblk = s1;
                e.dimsah = 0;
            } else {
                e.dimblk1 = s1;
                e.dimblk2 = s2;
                e.dimsah = 1;
            }
        }
        num(ui, "Arrow size", &mut e.dimasz);
        num(ui, "Tick size (0: arrowheads)", &mut e.dimtsz);
        ui.strong(tr("Center marks"));
        ui.end_row();
        let mut kind = if e.dimcen > 0.0 { 1 } else if e.dimcen < 0.0 { 2 } else { 0 };
        let mut size = e.dimcen.abs();
        ui.label(tr("Kind"));
        let names = ["None", "Mark", "Line"];
        egui::ComboBox::from_id_salt("dimcen").selected_text(names[kind]).show_ui(ui, |ui| {
            for (i, n) in names.iter().enumerate() {
                ui.selectable_value(&mut kind, i, *n);
            }
        });
        ui.end_row();
        num(ui, "Size", &mut size);
        e.dimcen = match kind {
            1 => size.abs(),
            2 => -size.abs(),
            _ => 0.0,
        };
    }

    // Pestaña Texto: estilo, altura, posición respecto de la línea y alineación.
    fn text(&mut self, ui: &mut Ui, drw: &Drawing) {
        let e = &mut self.edit;
        ui.strong(tr("Text appearance"));
        ui.end_row();
        ui.label(tr("Text style"));
        egui::ComboBox::from_id_salt("dimtxsty").selected_text(&e.dimtxsty).show_ui(ui, |ui| {
            for n in drw.text_styles.keys() {
                ui.selectable_value(&mut e.dimtxsty, n.clone(), n);
            }
        });
        ui.end_row();
        ui.label(tr("Colour"));
        dialogs::color_button(ui, &mut e.dimclrt, true);
        ui.end_row();
        num(ui, "Text height", &mut e.dimtxt);
        num(ui, "Gap from line", &mut e.dimgap);
        ui.strong(tr("Text placement"));
        ui.end_row();
        // DIMTAD 0 centrado, 1 encima, 2 afuera, 4 debajo
        let mut tad = match e.dimtad {
            0 => 0,
            2 => 2,
            4 => 3,
            _ => 1,
        };
        choice(ui, "Vertical", "dimtad", &mut tad, &["Centered", "Above", "Outside", "Below"]);
        e.dimtad = [0, 1, 2, 4][tad];
        let mut just = e.dimjust.clamp(0, 2) as usize;
        choice(ui, "Horizontal", "dimjust", &mut just, &["Centered", "At ext line 1", "At ext line 2"]);
        e.dimjust = just as i32;
        // DIMTIH y DIMTOH: ambos horizontales, ambos alineados, o ISO (adentro alineado, afuera horizontal)
        let mut align = if e.dimtih != 0 && e.dimtoh != 0 {
            0
        } else if e.dimtih == 0 && e.dimtoh != 0 {
            2
        } else {
            1
        };
        let before = align;
        choice(ui, "Text alignment", "dimalign", &mut align, &["Horizontal", "Aligned with dimension line", "ISO standard"]);
        if align != before {
            (e.dimtih, e.dimtoh) = [(1, 1), (0, 0), (0, 1)][align];
        }
    }

    // Pestaña Ajuste: qué se mueve afuera cuando no hay lugar, y la escala global.
    fn fit(&mut self, ui: &mut Ui) {
        let e = &mut self.edit;
        num(ui, "Overall scale (multiplies all sizes)", &mut e.dimscale);
        if e.dimscale <= 0.0 {
            e.dimscale = 1.0;
        }
        let mut fit = e.dimatfit.clamp(0, 3) as usize;
        choice(ui, "If there is no room, move out", "dimatfit", &mut fit, &["Text and arrows", "Arrows", "Text", "Best fit"]);
        e.dimatfit = fit as i32;
        flag(ui, "Always keep text between extension lines", &mut e.dimtix);
        flag(ui, "Suppress arrows if they don't fit", &mut e.dimsoxd);
        flag(ui, "Dim line between ext lines when arrows go outside", &mut e.dimtofl);
    }

    // Pestaña Unidades: formato, precisión, prefijo y sufijo, y factor de escala de la medida.
    fn units(&mut self, ui: &mut Ui) {
        let e = &mut self.edit;
        ui.strong(tr("Linear dimensions"));
        ui.end_row();
        ui.label(tr("Decimals"));
        ui.add(egui::DragValue::new(&mut e.dimdec).range(0..=8));
        ui.end_row();
        let mut sep = if e.dimdsep == 44 { 1 } else { 0 };
        choice(ui, "Decimal separator", "dimdsep", &mut sep, &[".", ","]);
        e.dimdsep = if sep == 1 { 44 } else { 46 };
        num(ui, "Round off", &mut e.dimrnd);
        num(ui, "Scale factor", &mut e.dimlfac);
        if e.dimlfac == 0.0 {
            e.dimlfac = 1.0;
        }
        ui.label(tr("Prefix / suffix (<> is the value)"));
        ui.text_edit_singleline(&mut e.dimpost);
        ui.end_row();
        bit(ui, "No leading zeros", &mut e.dimzin, 4);
        bit(ui, "No trailing zeros", &mut e.dimzin, 8);
        ui.strong(tr("Angular dimensions"));
        ui.end_row();
        ui.label(tr("Decimals"));
        ui.add(egui::DragValue::new(&mut e.dimadec).range(0..=8));
        ui.end_row();
        bit(ui, "No trailing zeros", &mut e.dimazin, 2);
    }

    // ------------------------------------------------------------------------------------------------ vista previa

    /// Cotas de muestra con el estilo editado, en una pieza en L, un círculo y un ángulo (`RefreshPreview`).
    fn preview(&mut self, ui: &mut Ui, drw: &Drawing) {
        if self.preview.as_ref().is_none_or(|(st, _, _)| *st != self.edit) {
            let (shapes, context) = samples(drw, &self.edit);
            self.preview = Some((self.edit.clone(), shapes, context));
        }
        let (_, shapes, context) = self.preview.as_ref().expect("just made");
        let (rect, _) = ui.allocate_exact_size(egui::vec2(320.0, 320.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::BLACK);
        let mut lo = DVec2::splat(f64::MAX);
        let mut hi = DVec2::splat(f64::MIN);
        let all = shapes.iter().flat_map(|s| s.strokes.iter().flat_map(|t| t.points.iter())).chain(context.iter().flatten());
        for p in all {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        if hi.x <= lo.x || hi.y <= lo.y {
            return;
        }
        let margin = 16.0;
        let scale = ((rect.width() as f64 - 2.0 * margin) / (hi.x - lo.x)).min((rect.height() as f64 - 2.0 * margin) / (hi.y - lo.y));
        let mid = (lo + hi) / 2.0;
        let c = rect.center();
        let to = |p: DVec2| egui::pos2(c.x + ((p.x - mid.x) * scale) as f32, c.y - ((p.y - mid.y) * scale) as f32);
        for [a, b] in context {
            painter.line_segment([to(*a), to(*b)], egui::Stroke::new(1.0, Color32::from_gray(150)));
        }
        for s in shapes {
            for f in &s.fills {
                for t in &f.triangles {
                    let [r, g, b] = f.rgb;
                    painter.add(egui::Shape::convex_polygon(t.iter().map(|p| to(*p)).collect(), Color32::from_rgb(r, g, b), egui::Stroke::NONE));
                }
            }
            for t in &s.strokes {
                let [r, g, b] = t.rgb;
                painter.add(egui::Shape::line(t.points.iter().map(|p| to(*p)).collect(), egui::Stroke::new(1.0, Color32::from_rgb(r, g, b))));
            }
        }
    }
}

/// El estilo que toman las cotas nuevas: el actual, o el primero cuando el dibujo no nombra ninguno.
pub fn current_style(drw: &Drawing) -> String {
    let cur = &drw.settings.current_dim_style;
    if drw.dim_styles.contains_key(cur) { cur.clone() } else { drw.dim_styles.keys().next().cloned().unwrap_or_default() }
}

/// Las cotas seleccionadas (que se pueden construir) con `f` hecho a cada una, en el bloque de la hoja que se muestra.
fn selected_dimensions(doc: &Doc, f: impl Fn(&mut Dimension)) -> Vec<(String, Entity)> {
    let block = doc.sheet_block();
    doc.selected()
        .into_iter()
        .filter_map(|mut e| {
            let EntityKind::Dimension(d) = &mut e.kind else { return None };
            if !dimension::can_build(d) || d.keep_file_block {
                return None;
            }
            f(d);
            Some((block.clone(), e))
        })
        .collect()
}

/// Lo que muestra la vista previa: las formas de cada muestra y las líneas de lo que miden.
fn samples(drw: &Drawing, st: &DimStyle) -> (Vec<Shapes>, Vec<[DVec2; 2]>) {
    let mut scratch = Drawing::blank();
    scratch.text_styles = drw.text_styles.clone();
    scratch.blocks.extend(drw.blocks.iter().filter(|(n, _)| !n.starts_with('*')).map(|(n, b)| (n.clone(), b.clone())));
    scratch.dim_styles.insert(st.name.clone(), st.clone());
    let u = if st.dimtxt * st.dimscale > 0.0 { st.dimtxt * st.dimscale } else { 1.0 };
    let l = 16.0 * u;
    let v = |x: f64, y: f64| DVec2::new(x * l, y * l);
    let mut context = vec![
        [v(0.0, 0.0), v(1.0, 0.0)],
        [v(1.0, 0.0), v(1.0, 0.4)],
        [v(1.0, 0.4), v(1.5, 0.9)],
        [v(1.5, 0.9), v(1.5, 0.0)],
        [v(0.0, 0.0), v(0.0, -0.3)],
        [v(1.5, 0.0), v(1.5, -0.3)],
        [v(0.0, -0.3), v(1.5, -0.3)],
    ];
    let mut dims = Vec::new();
    let mut add = |kind: DimensionKind, pts: &[(usize, DVec2)], rotation: f64| {
        let mut d = dimension::new_dimension(kind, &st.name);
        for (k, p) in pts {
            d.points[*k] = p.extend(0.0);
        }
        d.rotation = rotation;
        dims.push(d);
    };
    add(DimensionKind::Linear, &[(3, v(0.0, 0.0)), (4, v(1.0, 0.4)), (0, v(0.5, 1.3))], 0.0);
    add(DimensionKind::Aligned, &[(3, v(1.0, 0.4)), (4, v(1.5, 0.9)), (0, v(1.0, 1.1))], 0.0);
    // una corta, para ver cómo se ajusta cuando no hay lugar
    add(DimensionKind::Linear, &[(3, v(1.5, -0.3)), (4, v(1.5, 0.0)), (0, v(1.8, 0.0))], std::f64::consts::FRAC_PI_2);
    // un círculo con su radio
    let (c, r) = (v(0.35, -1.0), 0.3 * l);
    for i in 0..36 {
        let a = |k: i32| c + r * DVec2::from_angle((k * 10) as f64 * std::f64::consts::PI / 180.0);
        context.push([a(i), a(i + 1)]);
    }
    add(DimensionKind::Radius, &[(0, c), (5, c + r * DVec2::from_angle(std::f64::consts::FRAC_PI_4))], 0.0);
    // un ángulo
    let (vx, side) = (v(0.9, -1.3), 0.9 * l);
    let a40 = 40f64.to_radians();
    context.push([vx, vx + DVec2::X * side]);
    context.push([vx, vx + side * DVec2::from_angle(a40)]);
    add(DimensionKind::Angular3Point, &[(5, vx), (3, vx + DVec2::X * side), (4, vx + side * DVec2::from_angle(a40)), (0, vx + 0.7 * side * DVec2::from_angle(a40 / 2.0))], 0.0);

    let shapes = dims
        .into_iter()
        .filter_map(|d| {
            let e = new_entity(Handle(1), "0", false, EntityKind::Dimension(d));
            let (_, parts) = dimension::build(&scratch, &e)?;
            let mut s = Shapes::default();
            for p in parts {
                let ps = geometry::entity_shapes(&scratch, &p);
                s.strokes.extend(ps.strokes);
                s.fills.extend(ps.fills);
            }
            Some(s)
        })
        .collect();
    (shapes, context)
}

// El índice de un marcador de punta de flecha por su nombre (0 si no se reconoce).
fn marker_index(name: &str) -> usize {
    let n = DimStyle::normalize_marker(name);
    DimStyle::MARKERS.iter().position(|(m, _)| *m == n).unwrap_or(0)
}

// Una lista de marcadores; verdadero si cambió.
fn marker_combo(ui: &mut Ui, label: &str, id: &str, index: &mut usize) -> bool {
    let before = *index;
    ui.label(tr(label));
    egui::ComboBox::from_id_salt(id).selected_text(tr(DimStyle::MARKERS[*index].1)).show_ui(ui, |ui| {
        for (i, (_, n)) in DimStyle::MARKERS.iter().enumerate() {
            ui.selectable_value(index, i, tr(n));
        }
    });
    ui.end_row();
    *index != before
}

/// Un tamaño del estilo (unidades del dibujo, antes de la escala general).
fn num(ui: &mut Ui, label: &str, v: &mut f64) {
    ui.label(tr(label));
    ui.add(egui::DragValue::new(v).speed(0.01).range(-1000.0..=1000.0).max_decimals(4));
    ui.end_row();
}

/// Una variable 0 / 1 como casilla.
fn flag(ui: &mut Ui, label: &str, v: &mut i32) {
    let mut on = *v != 0;
    ui.label("");
    if ui.checkbox(&mut on, label).changed() {
        *v = on as i32;
    }
    ui.end_row();
}

/// Un bit de una variable como casilla.
fn bit(ui: &mut Ui, label: &str, v: &mut i32, mask: i32) {
    let mut on = *v & mask != 0;
    ui.label("");
    if ui.checkbox(&mut on, label).changed() {
        *v = if on { *v | mask } else { *v & !mask };
    }
    ui.end_row();
}

// Una lista de opciones de una variable, por su índice.
fn choice(ui: &mut Ui, label: &str, id: &str, index: &mut usize, names: &[&str]) {
    ui.label(tr(label));
    egui::ComboBox::from_id_salt(id).selected_text(tr(names[(*index).min(names.len() - 1)])).show_ui(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            ui.selectable_value(index, i, tr(n));
        }
    });
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{Input, Job, Tool};

    fn dims(doc: &Doc) -> Vec<Dimension> {
        doc.drawing.blocks[&doc.sheet_block()].entities.values().filter_map(|e| if let EntityKind::Dimension(d) = &e.kind { Some(d.clone()) } else { None }).collect()
    }

    fn texts(doc: &Doc, block: &str) -> Vec<String> {
        doc.drawing.blocks[block].entities.values().filter_map(|e| if let EntityKind::MText(m) = &e.kind { Some(m.content.plain()) } else { None }).collect()
    }

    #[test]
    fn styles_edited_saved_and_applied() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let mut job = Job::start(Tool::DimLinear, Some(&doc));
        for (x, y) in [(0.0, 0.0), (20.5, 0.0), (10.0, 10.0)] {
            job.input(&mut doc, Input::Point(DVec2::new(x, y)), None, 1.0).unwrap();
        }
        let block = dims(&doc)[0].block.clone();
        assert_eq!(texts(&doc, &block), ["20.5"]);
        let mut dlg = DimStylesDialog::new(&doc.drawing);
        let style = dlg.edit.name.clone();
        assert!(dlg.delete(&mut doc).is_err(), "the only style");
        // guardar rehace las cotas que lo usan (y deshacer lo devuelve)
        dlg.edit.dimdec = 3;
        dlg.edit.dimzin = 0;
        assert!(dlg.dirty(&doc.drawing));
        dlg.save(&mut doc);
        assert!(!dlg.dirty(&doc.drawing));
        assert_eq!(texts(&doc, &block), ["20.500"]);
        doc.undo();
        assert_eq!(texts(&doc, &block), ["20.5"]);
        doc.redo();
        // un estilo nuevo; renombrado, las cotas lo siguen
        dlg.new_style(&mut doc, "Arch").unwrap();
        assert!(dlg.new_style(&mut doc, "Arch").is_err());
        dlg.load(&doc.drawing, &style);
        dlg.rename(&mut doc, "ISO").unwrap();
        assert_eq!(dims(&doc)[0].style, "ISO");
        // aplicado a la selección con un cambio sin guardar: una excepción
        dlg.load(&doc.drawing, "Arch");
        dlg.edit.dimpost = "<> mm".into();
        doc.select_all();
        dlg.apply_selected(&mut doc).unwrap();
        let d = &dims(&doc)[0];
        assert_eq!(d.style, "Arch");
        assert_eq!(d.overrides, [("dimpost".to_string(), "<> mm".to_string())]);
        assert_eq!(texts(&doc, &d.block), ["20.500 mm"]);
        // en uso: no se borra
        assert!(dlg.delete(&mut doc).is_err());
        assert!(!samples(&doc.drawing, &dlg.edit).0.is_empty());
    }
}
