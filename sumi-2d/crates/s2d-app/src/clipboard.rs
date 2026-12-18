//! Cortar, copiar y pegar, también con otros programas (el `CadClipboard` de Gambas).
//!
//! Copiar pone la selección en el portapapeles como JSON, como tiene sus entidades el archivo de GambasCAD:
//! `{"format": "gambascad", "version": 1, "units": $INSUNITS, "unit_name": "mm", "entities": [...]}`, con los inserts
//! ya explotados en sus partes (quien pega puede no tener los bloques). Las entidades mismas (con sus inserts y
//! bloques) quedan aquí: cuando el portapapeles aún tiene lo copiado, se pegan esas.
//! Pegar el JSON de otro GambasCAD pega sus entidades; el de sumi-e es 3D: se pega su "planta" (líneas vistas desde
//! arriba, en metros, llevadas a las unidades de este dibujo). Un texto con tabulaciones o varias líneas (celdas de
//! una planilla) pasa a ser una tabla de líneas y textos, un bloque; una línea de texto, un MTEXT.
//! Lo que se pega queda seleccionado y sigue al mouse (la herramienta Mover) hasta que un clic lo deja.

use glam::{DVec2, DVec3};
use serde_json::{json, Value};

use s2d_core::drawing::Block;
use s2d_core::entity::{Insert, Line, MText};
use s2d_core::text::RichText;
use s2d_core::{dimension, explode, geometry, text_layout, Drawing, Entity, EntityKind, Handle};

use crate::doc::Doc;
use crate::tools::new_entity;
use crate::i18n::tr;

/// El "format" de lo que Copiar pone en el portapapeles.
pub const CLIP_FORMAT: &str = "gambascad";
/// Márgenes de celda y altura de fila de una tabla pegada, en alturas de texto.
const TABLE_MARGIN: f64 = 0.5;
const TABLE_ROW_HEIGHT: f64 = 2.0;

/// Lo que se copió aquí.
#[derive(Default)]
pub struct Clipboard {
    copied: Vec<Entity>,
    /// Los bloques de los inserts copiados, y los bloques de sus inserts
    blocks: Vec<Block>,
    /// La esquina inferior izquierda de lo copiado
    base: DVec2,
    /// El texto puesto en el portapapeles
    text: String,
}

/// Lo que agregó un pegado: sus entidades y el punto que sigue al mouse.
pub struct Pasted {
    pub handles: Vec<Handle>,
    pub base: DVec2,
}

impl Clipboard {
    /// Copia la selección (el texto para el portapapeles del sistema, None cuando no hay nada seleccionado), con el
    /// punto que seguirá al mouse al pegarla (`cadCopyBase`); None: su esquina inferior izquierda, como una copia común.
    pub fn copy_with_base(&mut self, doc: &mut Doc, base: Option<DVec2>) -> Option<String> {
        let sel = doc.selected();
        if sel.is_empty() {
            return None;
        }
        self.blocks.clear();
        for e in &sel {
            self.add_blocks(&doc.drawing, e);
        }
        self.base = base.or_else(|| lower_left(&doc.drawing, &sel)).unwrap_or_default();
        self.copied = sel;
        self.text = copy_json(doc, &self.copied, base);
        Some(self.text.clone())
    }

    /// El bloque de un insert, y los bloques de los inserts que tiene dentro.
    fn add_blocks(&mut self, drw: &Drawing, e: &Entity) {
        let (EntityKind::Insert(i) | EntityKind::Table(i)) = &e.kind else { return };
        if self.blocks.iter().any(|b| b.name == i.block) {
            return;
        }
        let Some(b) = drw.blocks.get(&i.block) else { return };
        self.blocks.push(b.clone());
        for x in b.entities.values() {
            self.add_blocks(drw, x);
        }
    }

    /// Pega el texto del portapapeles (`Paste`); `at` es donde está el mouse. Err dice por qué no se pegó nada.
    pub fn paste(&self, doc: &mut Doc, text: &str, at: DVec2) -> Result<Pasted, String> {
        if text.trim().is_empty() {
            return Err(tr("The clipboard is empty"));
        }
        if !self.copied.is_empty() && text == self.text {
            let handles = add_pasted(doc, self.copied.clone(), self.blocks.clone());
            return Ok(Pasted { handles, base: self.base });
        }
        if let Some(r) = paste_json(doc, text) {
            return r;
        }
        paste_text(doc, text, at)
    }
}

/// Las entidades seleccionadas como filas para una planilla, separadas por tabulaciones (el `EntitiesTable` de Gambas):
/// tipo, handle, capa, color, tipo de línea, el primer punto, el segundo punto de una línea, longitud, radio, área,
/// texto y bloque.
pub fn entities_table(drw: &Drawing, entities: &[Entity]) -> String {
    let num = |x: f64| {
        let s = format!("{x:.6}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0".to_string() } else { s.to_string() }
    };
    let xyz = |p: Option<DVec3>| p.map_or(vec![String::new(); 3], |p| vec![num(p.x), num(p.y), num(p.z)]);
    let clean = |t: &str| t.replace(['\t', '\r', '\n'], " ");
    let mut rows = vec!["Type\tId\tLayer\tColor\tLinetype\tX\tY\tZ\tX2\tY2\tZ2\tLength\tRadius\tArea\tText\tBlock".to_string()];
    for e in entities {
        let first = match &e.kind {
            EntityKind::Line(l) => Some(l.start),
            EntityKind::Ray(r) => Some(r.base),
            EntityKind::Point(p) => Some(p.at),
            EntityKind::Circle(c) => Some(c.center),
            EntityKind::Arc(a) => Some(a.center),
            EntityKind::Ellipse(el) => Some(el.center),
            EntityKind::LwPolyline(p) => p.vertices.first().map(|v| v.at.extend(p.elevation)),
            EntityKind::Polyline(p) => p.vertices.first().map(|v| v.at),
            EntityKind::Spline(sp) => sp.control_points.first().copied(),
            EntityKind::Solid(so) => Some(so.corners[0]),
            EntityKind::MText(m) => Some(m.at),
            EntityKind::Insert(i) | EntityKind::Table(i) => Some(i.at),
            EntityKind::Image(im) => Some(im.at),
            _ => None,
        };
        let second = if let EntityKind::Line(l) = &e.kind { Some(l.end) } else { None };
        let (mut length, mut radius, mut area) = (None, None, None);
        match &e.kind {
            EntityKind::Line(l) => length = Some(l.start.truncate().distance(l.end.truncate())),
            EntityKind::Circle(c) => {
                radius = Some(c.radius);
                length = Some(std::f64::consts::TAU * c.radius);
                area = Some(std::f64::consts::PI * c.radius * c.radius);
            }
            EntityKind::Arc(a) => {
                let mut sweep = a.end_angle - a.start_angle;
                while sweep <= 0.0 {
                    sweep += std::f64::consts::TAU;
                }
                radius = Some(a.radius);
                length = Some(a.radius * sweep);
            }
            EntityKind::LwPolyline(p) => {
                // a lo largo de lo dibujado (los arcos como sus tramos), el área de una cerrada
                let pts: Vec<DVec2> = s2d_core::geometry::entity_shapes(drw, e).strokes.into_iter().flat_map(|st| st.points).collect();
                length = Some(pts.windows(2).map(|w| w[0].distance(w[1])).sum());
                if p.closed {
                    let twice: f64 = pts.windows(2).map(|w| w[0].x * w[1].y - w[1].x * w[0].y).sum();
                    area = Some(twice.abs() / 2.0);
                }
            }
            _ => {}
        }
        let text = match &e.kind {
            EntityKind::MText(m) => m.content.plain(),
            EntityKind::Attdef(a) | EntityKind::Attrib(a) => a.text.clone(),
            _ => String::new(),
        };
        let block = match &e.kind {
            EntityKind::Insert(i) => i.block.clone(),
            _ => String::new(),
        };
        let color = match e.color {
            0 => "ByBlock".to_string(),
            256 => "ByLayer".to_string(),
            c => c.to_string(),
        };
        let mut cells = vec![e.kind.gender().to_string(), format!("{:X}", e.handle.0), e.layer.clone(), color, e.line_type.clone()];
        cells.extend(xyz(first));
        cells.extend(xyz(second));
        for v in [length, radius, area] {
            cells.push(v.map_or(String::new(), num));
        }
        cells.push(clean(&text));
        cells.push(block);
        rows.push(cells.join("\t"));
    }
    rows.join("\n") + "\n"
}

/// El JSON de la copia, con su punto base cuando se dio uno.
fn copy_json(doc: &mut Doc, entities: &[Entity], base: Option<DVec2>) -> String {
    let mut list = Vec::new();
    for e in entities {
        add_exploded(doc, e, &mut list, 0);
    }
    let units = doc.drawing.settings.units;
    let mut v = json!({"format": CLIP_FORMAT, "version": 1, "units": units, "unit_name": unit_name(units), "entities": list});
    if let Some(b) = base {
        v["base"] = json!([b.x, b.y]);
    }
    v.to_string()
}

/// El JSON de una entidad; el de un insert, el de sus partes (movidas, giradas y escaladas, los inserts de adentro
/// también explotados), con la capa del insert y su color y ancho donde son PorBloque (`AddExploded`).
fn add_exploded(doc: &mut Doc, e: &Entity, list: &mut Vec<Value>, depth: usize) {
    let is_insert = matches!(e.kind, EntityKind::Insert(_) | EntityKind::Table(_));
    if !is_insert {
        list.extend(s2d_dxf::gcd_write::entity_json(&doc.drawing, e));
        return;
    }
    if depth > 16 {
        return;
    }
    let Ok(parts) = explode::explode(&mut doc.drawing, e) else { return };
    for mut p in parts.parts {
        p.layer = e.layer.clone();
        add_exploded(doc, &p, list, depth + 1);
    }
}

/// Cuántos metros es una unidad de $INSUNITS; 0 cuando no se conoce.
fn meters_per(units: i32) -> f64 {
    match units {
        1 => 0.0254,
        2 => 0.3048,
        4 => 0.001,
        5 => 0.01,
        6 => 1.0,
        7 => 1000.0,
        _ => 0.0,
    }
}

pub fn unit_name(units: i32) -> &'static str {
    match units {
        1 => "in",
        2 => "ft",
        4 => "mm",
        5 => "cm",
        6 => "m",
        7 => "km",
        _ => "",
    }
}

/// La esquina inferior izquierda de lo que dibujan las entidades.
fn lower_left(drw: &Drawing, entities: &[Entity]) -> Option<DVec2> {
    let strokes: Vec<_> = entities.iter().flat_map(|e| geometry::entity_shapes(drw, e).strokes).collect();
    geometry::bounds(&strokes).map(|(lo, _)| lo)
}

/// Pone las entidades en el dibujo en un paso de deshacer, con handles nuevos: vienen también los bloques que el
/// dibujo no tiene, una capa o tipo de línea que no tiene pasa a ser el actual, las cotas reciben su propio bloque.
fn add_pasted(doc: &mut Doc, entities: Vec<Entity>, blocks: Vec<Block>) -> Vec<Handle> {
    let current = doc.current_layer();
    let paper = doc.is_paper();
    let mut new_blocks: Vec<Block> = blocks.into_iter().filter(|b| !doc.drawing.blocks.contains_key(&b.name)).collect();
    let mut added = Vec::new();
    for e in entities {
        let (mut e, own) = doc.drawing.duplicate(&e);
        if e.layer.is_empty() || !doc.drawing.layers.contains_key(&e.layer) {
            e.layer = current.clone();
        }
        if !doc.drawing.line_types.contains_key(&e.line_type) && !matches!(e.line_type.to_uppercase().as_str(), "BYLAYER" | "BYBLOCK") {
            e.line_type = "BYLAYER".into();
        }
        e.paper_space = paper;
        if matches!(&e.kind, EntityKind::Dimension(d) if dimension::can_build(d)) {
            new_blocks.extend(dimension::new_block(&mut doc.drawing, &mut e));
        } else {
            new_blocks.extend(own);
        }
        added.push(e);
    }
    let handles = added.iter().map(|e| e.handle).collect();
    doc.edit_with_blocks("Paste", vec![], vec![], added, new_blocks);
    handles
}

/// Las entidades del JSON de otro GambasCAD (`PasteJson`); None cuando el texto no es eso.
fn paste_json(doc: &mut Doc, text: &str) -> Option<Result<Pasted, String>> {
    let text = text.trim();
    if !text.starts_with('{') {
        return None;
    }
    let v: Value = serde_json::from_str(text).ok()?;
    let list = v.get("entities")?.as_array()?;
    let mut scale = 1.0;
    let list = if v.get("format").and_then(Value::as_str) == Some("sumi-e") {
        // 3D con Y arriba: lo que trae visto desde arriba ("plan": LINEs en XY, en metros)
        let plan = v.get("plan").and_then(Value::as_array).filter(|p| !p.is_empty());
        let Some(plan) = plan else { return Some(Err(tr("What was copied in sumi has nothing to show in plan"))) };
        let m = meters_per(doc.drawing.settings.units);
        if m > 0.0 {
            scale = 1.0 / m;
        }
        plan
    } else {
        list
    };
    let (mut entities, blocks) = s2d_dxf::gcd::read_entities(&doc.drawing, list);
    if entities.is_empty() {
        return Some(Err(tr("Nothing in the clipboard could be pasted")));
    }
    if scale != 1.0 {
        let t = s2d_core::transform::Similarity::scaling(DVec2::ZERO, scale);
        for e in &mut entities {
            s2d_core::transform::transform(e, &t);
        }
    }
    let mut base = lower_left(&doc.drawing, &entities).unwrap_or_default();
    // el punto base marcado al copiar
    if let Some(b) = v.get("base").and_then(Value::as_array) {
        if let (Some(x), Some(y)) = (b.first().and_then(Value::as_f64), b.get(1).and_then(Value::as_f64)) {
            base = DVec2::new(x, y) * scale;
        }
    }
    let handles = add_pasted(doc, entities, blocks);
    Some(Ok(Pasted { handles, base }))
}

/// Texto: una tabla cuando tiene tabulaciones o varias líneas, si no un MTEXT (`PasteText`).
fn paste_text(doc: &mut Doc, text: &str, at: DVec2) -> Result<Pasted, String> {
    let mut rows: Vec<&str> = text.split('\n').map(|r| r.trim_end_matches('\r')).collect();
    while rows.last().is_some_and(|r| r.trim().is_empty()) {
        rows.pop();
    }
    if rows.is_empty() {
        return Err(tr("The clipboard is empty"));
    }
    if rows.len() == 1 && !rows[0].contains('\t') {
        let mut content = RichText { height: text_height(doc), ..RichText::new() };
        content.style = style(doc);
        content.set_attachment(7);
        content.load(rows[0], true);
        let mut e = doc.new_entity(Handle(0), EntityKind::MText(MText { at: at.extend(0.0), content }));
        e.handle = doc.drawing.new_handle();
        let h = e.handle;
        doc.add_entity("Paste", e);
        return Ok(Pasted { handles: vec![h], base: at });
    }
    let cells: Vec<Vec<String>> = rows.iter().map(|r| r.split('\t').map(str::to_string).collect()).collect();
    let (insert, block) = make_table(doc, &cells, at).ok_or("Nothing to paste")?;
    let h = insert.handle;
    doc.edit_with_blocks("Paste", vec![], vec![], vec![insert], vec![block]);
    Ok(Pasted { handles: vec![h], base: at })
}

// La altura de texto del dibujo, o 2.5 si no tiene.
fn text_height(doc: &Doc) -> f64 {
    let h = doc.drawing.settings.text_height;
    if h > 0.0 { h } else { 2.5 }
}

// El estilo de texto actual en minúsculas, o "standard".
fn style(doc: &Doc) -> String {
    let s = &doc.drawing.settings.current_text_style;
    if s.is_empty() { "standard".into() } else { s.to_lowercase() }
}

/// Una tabla de líneas y textos como un bloque (TABLE1, TABLE2...) y su insert en `p`, su esquina superior izquierda
/// (`MakeTable`). Cada columna tan ancha como su texto más largo; los números a la derecha, el resto a la izquierda. Las
/// partes toman el color y ancho del insert (PorBloque).
pub fn make_table(doc: &mut Doc, cells: &[Vec<String>], p: DVec2) -> Option<(Entity, Block)> {
    let h = text_height(doc);
    let (row_h, margin) = (h * TABLE_ROW_HEIGHT, h * TABLE_MARGIN);
    let cols = cells.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return None;
    }
    let style = style(doc);
    let font = geometry::style_font(&doc.drawing, &style).to_string();
    let mut widths = vec![0.0f64; cols];
    // los textos primero, para medirlos
    let mut texts: Vec<Vec<Option<MText>>> = Vec::new();
    for row in cells {
        let mut out = Vec::new();
        for j in 0..cols {
            let cell = row.get(j).map_or("", |s| s.trim());
            if cell.is_empty() {
                out.push(None);
                continue;
            }
            let mut content = RichText { height: h, style: style.clone(), ..RichText::new() };
            content.load(cell, true);
            let m = MText { at: DVec3::ZERO, content };
            let shapes = text_layout::mtext_shapes(&m, &font);
            let xs = shapes.strokes.iter().flatten().chain(shapes.letters.iter().flatten().flatten()).map(|q| q.x);
            let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
            // sin formas (una fuente sin esas letras): como lo estima Gambas
            let w = if hi > lo && hi - lo < 1e10 { hi - lo } else { h * cell.chars().count() as f64 * 0.7 };
            widths[j] = widths[j].max(w);
            out.push(Some(m));
        }
        texts.push(out);
    }
    for w in &mut widths {
        *w = (*w * 1.1).max(h) + 2.0 * margin;
    }
    let total_w: f64 = widths.iter().sum();
    let total_h = row_h * cells.len() as f64;

    let mut parts: Vec<EntityKind> = Vec::new();
    let mut y = -row_h / 2.0;
    for (i, row) in texts.into_iter().enumerate() {
        let mut x = 0.0;
        for (j, m) in row.into_iter().enumerate() {
            if let Some(mut m) = m {
                let number = is_number(cells[i][j].trim());
                // centro a la izquierda, o centro a la derecha para los números
                m.content.set_attachment(if number { 6 } else { 4 });
                m.at = DVec3::new(if number { x + widths[j] - margin } else { x + margin }, y, 0.0);
                parts.push(EntityKind::MText(m));
            }
            x += widths[j];
        }
        y -= row_h;
    }
    // la grilla
    let line = |a: DVec2, b: DVec2| EntityKind::Line(Line { start: a.extend(0.0), end: b.extend(0.0) });
    for i in 0..=cells.len() {
        let y = -(i as f64) * row_h;
        parts.push(line(DVec2::new(0.0, y), DVec2::new(total_w, y)));
    }
    let mut x = 0.0;
    for j in 0..=cols {
        parts.push(line(DVec2::new(x, 0.0), DVec2::new(x, -total_h)));
        if j < cols {
            x += widths[j];
        }
    }

    let drw = &mut doc.drawing;
    let name = (1..).map(|n| format!("TABLE{n}")).find(|n| !drw.blocks.contains_key(n))?;
    let mut block = Block { name: name.clone(), layer: "0".into(), explodable: true, ..Default::default() };
    block.handle = drw.new_handle();
    block.record = drw.new_handle();
    let layer0 = if drw.layers.contains_key("0") { "0".to_string() } else { doc_layer(drw) };
    for kind in parts {
        let mut e = new_entity(drw.new_handle(), &layer0, false, kind);
        e.color = 0;
        e.line_width = s2d_core::lineweights::BY_BLOCK;
        e.line_type = "BYLAYER".into();
        block.entities.insert(e.handle, e);
    }
    let insert = Insert { block: name, at: p.extend(0.0), scale: DVec3::ONE, rotation: 0.0, attribs: vec![], columns: 1, rows: 1, column_spacing: 0.0, row_spacing: 0.0 };
    let mut e = doc.new_entity(Handle(0), EntityKind::Insert(insert));
    e.handle = doc.drawing.new_handle();
    Some((e, block))
}

// La capa donde van las partes de lo pegado: la actual, o la primera si no existe.
fn doc_layer(drw: &Drawing) -> String {
    drw.layers.keys().next().cloned().unwrap_or_default()
}

/// Un número como lo escribe una planilla: dígitos con punto o coma, un signo, un exponente, un porcentaje.
fn is_number(s: &str) -> bool {
    let t = s.trim_end_matches('%').replace(',', ".").replace(' ', "");
    !t.is_empty() && t.parse::<f64>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clipboard_is_recognized() {
        assert_eq!(classify("  \n"), Content::Empty);
        assert_eq!(classify("hello"), Content::Text);
        assert_eq!(classify("a\tb\n1\t2\n"), Content::Table { rows: 2, cols: 2 });
        assert_eq!(classify("one\ntwo\nthree"), Content::Table { rows: 3, cols: 1 });
        assert_eq!(classify("{\"entities\": []}"), Content::Entities);
        assert!(matches!(classify("/no/such/file.png"), Content::Text));
        let h = "<table><tr><td>A</td><td><b>1</b>&nbsp;x</td></tr><tr><td>B</td><td>2</td></tr></table>";
        assert_eq!(html_table(h).unwrap(), "A\t1 x\nB\t2");
    }

    #[test]
    fn pictures_become_images_side_by_side() {
        let dir = std::env::temp_dir().join(format!("s2d-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("p.png");
        image::RgbaImage::new(40, 20).save(&f).unwrap();
        let mut doc = Doc::new(Drawing::blank(), None);
        let p = paste_pictures(&mut doc, &[f.clone(), f.clone(), dir.join("missing.png")], DVec2::new(5.0, 5.0), 10.0).unwrap();
        assert_eq!(p.handles.len(), 2);
        let b = &doc.drawing.blocks[&doc.sheet_block()];
        let EntityKind::Image(i) = &b.entities[&p.handles[1]].kind else { panic!() };
        assert!((i.at.x - 15.5).abs() < 1e-9 && (i.u.x - 0.25).abs() < 1e-9 && i.height_px == 20);
        assert!(paste_pictures(&mut doc, &[dir.join("missing.png")], DVec2::ZERO, 10.0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sheet(doc: &Doc) -> Vec<Entity> {
        doc.drawing.blocks[&doc.sheet_block()].entities.values().cloned().collect()
    }

    fn line(doc: &mut Doc, a: (f64, f64), b: (f64, f64)) -> Handle {
        let h = doc.drawing.new_handle();
        let kind = EntityKind::Line(Line { start: DVec3::new(a.0, a.1, 0.0), end: DVec3::new(b.0, b.1, 0.0) });
        doc.add_entity("LINE", new_entity(h, "0", false, kind));
        h
    }

    #[test]
    fn copy_and_paste_here_and_in_another_drawing() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let mut clip = Clipboard::default();
        assert!(clip.copy_with_base(&mut doc, None).is_none(), "nothing selected");
        let h = line(&mut doc, (2.0, 3.0), (10.0, 5.0));
        doc.selection.insert(h);
        let text = clip.copy_with_base(&mut doc, None).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["format"], "gambascad");
        assert_eq!(v["entities"][0]["entity"], "LINE");
        // aquí: lo copiado, su esquina la base
        let p = clip.paste(&mut doc, &text, DVec2::ZERO).unwrap();
        assert_eq!(p.base, DVec2::new(2.0, 3.0));
        assert_eq!(sheet(&doc).len(), 2);
        assert_ne!(p.handles[0], h);
        // otro dibujo: desde el JSON
        let mut other = Doc::new(Drawing::blank(), None);
        let p = Clipboard::default().paste(&mut other, &text, DVec2::ZERO).unwrap();
        assert_eq!(p.base, DVec2::new(2.0, 3.0));
        assert!(matches!(sheet(&other)[0].kind, EntityKind::Line(_)));
        other.undo();
        assert!(sheet(&other).is_empty());
    }

    #[test]
    fn the_selection_as_a_table() {
        let mut doc = Doc::new(Drawing::blank(), None);
        line(&mut doc, (0.0, 0.0), (3.0, 4.0));
        let rows = entities_table(&doc.drawing, &sheet(&doc));
        let lines: Vec<&str> = rows.lines().collect();
        assert_eq!(lines.len(), 2);
        let cells: Vec<&str> = lines[1].split('\t').collect();
        assert_eq!(cells.len(), 16);
        assert_eq!((cells[0], cells[5], cells[8], cells[11]), ("LINE", "0", "3", "5"));
    }

    #[test]
    fn a_base_point_goes_with_the_copy() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let mut clip = Clipboard::default();
        let h = line(&mut doc, (2.0, 3.0), (10.0, 5.0));
        doc.selection.insert(h);
        let text = clip.copy_with_base(&mut doc, Some(DVec2::new(10.0, 5.0))).unwrap();
        assert_eq!(clip.paste(&mut doc, &text, DVec2::ZERO).unwrap().base, DVec2::new(10.0, 5.0));
        // en otro dibujo, desde el JSON
        let mut other = Doc::new(Drawing::blank(), None);
        assert_eq!(Clipboard::default().paste(&mut other, &text, DVec2::ZERO).unwrap().base, DVec2::new(10.0, 5.0));
    }

    #[test]
    fn text_and_a_table() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let clip = Clipboard::default();
        clip.paste(&mut doc, "Hello\n", DVec2::new(1.0, 1.0)).unwrap();
        let EntityKind::MText(m) = &sheet(&doc)[0].kind else { panic!() };
        assert_eq!(m.content.plain(), "Hello");
        let p = clip.paste(&mut doc, "Item\tQty\nBolts\t12\nNuts\t3,5\n", DVec2::new(0.0, 50.0)).unwrap();
        let e = &doc.drawing.blocks[&doc.sheet_block()].entities[&p.handles[0]];
        let EntityKind::Insert(i) = &e.kind else { panic!() };
        assert_eq!(i.block, "TABLE1");
        let b = &doc.drawing.blocks["TABLE1"];
        let lines = b.entities.values().filter(|e| matches!(e.kind, EntityKind::Line(_))).count();
        let texts = b.entities.values().filter(|e| matches!(e.kind, EntityKind::MText(_))).count();
        // las líneas de 4 filas y de 3 columnas, 6 textos
        assert_eq!((lines, texts), (7, 6));
        assert!(is_number("3,5") && is_number("-1e3") && !is_number("Qty"));
    }
}

/// Qué es el texto del portapapeles.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Empty,
    /// Entidades copiadas de sumi-2d o sumi-e (JSON)
    Entities,
    /// Archivos de imagen nombrados uno por línea
    Files(Vec<std::path::PathBuf>),
    /// Celdas: filas y columnas
    Table { rows: usize, cols: usize },
    /// Una línea de texto
    Text,
}

/// Reconoce el texto: entidades, archivos de imagen, celdas (tabulaciones, o varias líneas) o texto simple.
pub fn classify(text: &str) -> Content {
    let t = text.trim();
    if t.is_empty() {
        return Content::Empty;
    }
    if t.starts_with('{') && serde_json::from_str::<Value>(t).ok().is_some_and(|v| v.get("entities").is_some()) {
        return Content::Entities;
    }
    let files = image_files_in(text);
    if !files.is_empty() {
        return Content::Files(files);
    }
    let rows: Vec<&str> = text.lines().filter(|r| !r.trim().is_empty()).collect();
    if rows.len() > 1 || t.contains('\t') {
        let cols = rows.iter().map(|r| r.split('\t').count()).max().unwrap_or(1);
        return Content::Table { rows: rows.len(), cols };
    }
    Content::Text
}

/// Las celdas de una tabla HTML (lo que ofrece una planilla además de su texto) como filas separadas por tabulaciones, si tiene.
pub fn html_table(html: &str) -> Option<String> {
    let lower = html.to_lowercase();
    let mut rows = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find("<tr") {
        let start = at + i;
        let end = lower[start..].find("</tr").map_or(lower.len(), |e| start + e);
        let mut cells = Vec::new();
        let mut c = start;
        while let Some(i) = lower[c..end].find("<td").or_else(|| lower[c..end].find("<th")) {
            let open = c + i;
            let Some(gt) = lower[open..end].find('>') else { break };
            let body_start = open + gt + 1;
            let body_end = lower[body_start..end].find("</t").map_or(end, |e| body_start + e);
            let mut text = String::new();
            let mut in_tag = false;
            for ch in html[body_start..body_end].chars() {
                match ch {
                    '<' => in_tag = true,
                    '>' => in_tag = false,
                    _ if !in_tag => text.push(ch),
                    _ => {}
                }
            }
            let text = text.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace('\n', " ");
            cells.push(text.trim().to_string());
            c = body_end;
        }
        if !cells.is_empty() {
            rows.push(cells.join("\t"));
        }
        at = end;
    }
    (!rows.is_empty()).then(|| rows.join("\n"))
}

/// El texto del portapapeles del sistema, leído por arboard (la lectura de egui-winit puede fallar donde esta funciona).
pub fn clipboard_text() -> Option<String> {
    let mut cb = arboard::Clipboard::new().ok()?;
    if let Some(t) = cb.get_text().ok().filter(|t| !t.trim().is_empty()) {
        return Some(t.replace("\r\n", "\n"));
    }
    // las celdas de una planilla pueden venir sólo como HTML
    cb.get().html().ok().and_then(|h| html_table(&h))
}

/// Archivos de imagen nombrados por el texto (una ruta o dirección file:// por línea, todos imágenes existentes): lo
/// que copia un administrador de archivos (`ImageFilesIn`).
pub fn image_files_in(text: &str) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let path = line.strip_prefix("file://").unwrap_or(line).replace("%20", " ");
        let p = std::path::PathBuf::from(path);
        let image = p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff"].contains(&e.to_lowercase().as_str()));
        if !image || !p.is_file() {
            return vec![];
        }
        out.push(p);
    }
    out
}

/// Imágenes del portapapeles como archivos: archivos de imagen copiados en un administrador de archivos, o una imagen guardada en `dir`.
pub fn clipboard_pictures(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(mut cb) = arboard::Clipboard::new() else { return vec![] };
    if let Ok(files) = cb.get().file_list() {
        let files = image_files_in(&files.iter().map(|f| f.to_string_lossy().to_string()).collect::<Vec<_>>().join("\n"));
        if !files.is_empty() {
            return files;
        }
    }
    let Ok(img) = cb.get_image() else { return vec![] };
    save_picture(dir, img.width, img.height, img.bytes.into_owned().into_iter()).into_iter().collect()
}

/// Guarda píxeles RGBA como un PNG nuevo en `dir`.
pub fn save_picture(dir: &std::path::Path, w: usize, h: usize, rgba: impl Iterator<Item = u8>) -> Option<std::path::PathBuf> {
    let buf = image::RgbaImage::from_raw(w as u32, h as u32, rgba.collect())?;
    std::fs::create_dir_all(dir).ok()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let path = dir.join(format!("pasted-{stamp}.png"));
    buf.save(&path).ok()?;
    Some(path)
}

/// IMAGEs para archivos de imagen, lado a lado desde `at`, cada una de ancho `width` (unidades del dibujo): las pegadas, que
/// luego siguen al mouse como cualquier pegado.
pub fn paste_pictures(doc: &mut Doc, files: &[std::path::PathBuf], at: DVec2, width: f64) -> Result<Pasted, String> {
    let mut entities = Vec::new();
    let mut x = at.x;
    for f in files {
        let Ok((w, h)) = image::image_dimensions(f) else { continue };
        let step = width / w as f64;
        let kind = EntityKind::Image(s2d_core::entity::Image {
            at: DVec3::new(x, at.y, 0.0),
            u: DVec3::new(step, 0.0, 0.0),
            v: DVec3::new(0.0, step, 0.0),
            width_px: w as i32,
            height_px: h as i32,
            path: f.to_string_lossy().to_string(),
            flags: 1,
        });
        let mut e = doc.new_entity(Handle(0), kind);
        e.handle = doc.drawing.new_handle();
        x += width * 1.05;
        entities.push(e);
    }
    if entities.is_empty() {
        return Err(tr("The clipboard has no picture that could be read"));
    }
    let handles: Vec<Handle> = entities.iter().map(|e| e.handle).collect();
    doc.edit("Paste picture", vec![], vec![], entities);
    Ok(Pasted { handles, base: at })
}
