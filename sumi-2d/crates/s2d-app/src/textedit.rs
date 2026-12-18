//! Escribir un MTEXT en el dibujo (el `cadTextBuilder` de Gambas).
//!
//! Un texto nuevo sigue al mouse hasta que un clic lo deja allí; arrastrando en cambio se dan su punto 1 y punto 2 (una
//! caja tan ancha como el arrastre, girada como va). Un doble clic en un MTEXT lo edita: el original queda oculto hasta
//! que la edición se acepta o se cancela. Teclas: las letras escriben en el cursor, Enter termina, Ctrl+Enter empieza
//! una línea nueva (párrafo), Esc cancela; Izquierda, Derecha, Inicio y Fin mueven el cursor, Retroceso y Suprimir
//! borran una posición. La barra de texto fija la fuente, altura, negrita, cursiva, subrayado y tachado de todo el
//! texto (la barra superior de Gambas), y su color (el color actual de la barra de herramientas, elegido mientras se
//! escribe: `TopBarColor`). Un clic en el dibujo mientras se edita termina la edición; al escribir un texto nuevo lo
//! mueve allí.

use glam::{DVec2, DVec3};
use s2d_core::entity::MText;
use s2d_core::text::{CharFormat, RichText, TextFrame};
use s2d_core::{Entity, EntityKind, Handle};

use crate::doc::Doc;

/// El texto que se escribe o se edita.
#[derive(Debug, Clone)]
pub struct TextEdit {
    /// El MTEXT como está ahora
    pub entity: Entity,
    /// Al editar, la entidad del dibujo a la que reemplazará
    pub original: Option<Handle>,
    /// El cursor: antes de esta posición (las posiciones de `RichText::count`)
    pub caret: usize,
    /// El otro extremo de la selección (el cursor es un extremo); None: nada seleccionado
    pub anchor: Option<usize>,
    /// Ya tiene su punto de inserción (un texto nuevo sigue al mouse hasta entonces)
    pub placed: bool,
    /// El formato que muestra la barra, para el texto nuevo y todo el texto
    pub bar: TextBar,
}

/// Lo que elige la barra de texto.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBar {
    /// La fuente; "" la del estilo de texto (el "(style font)" de Gambas)
    pub font: String,
    /// El color del texto (256 PorCapa, 0 PorBloque)
    pub color: i32,
    pub height: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

impl Default for TextBar {
    /// La fuente del estilo, PorCapa, sin altura (la del dibujo), simple
    fn default() -> Self {
        TextBar { font: String::new(), color: 256, height: 0.0, bold: false, italic: false, underline: false, strike: false }
    }
}

/// Una tecla mientras se escribe.
pub enum TextKey {
    Type(String),
    NewLine,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    /// Lo mismo, extendiendo la selección
    SelectLeft,
    SelectRight,
    SelectHome,
    SelectEnd,
    SelectAll,
}

impl TextEdit {
    /// Un texto nuevo vacío con la altura y el estilo de texto del dibujo, en la capa actual.
    pub fn new(doc: &Doc) -> TextEdit {
        let st = &doc.drawing.settings;
        let height = if st.text_height > 0.0 { st.text_height } else { 2.5 };
        let style = if st.current_text_style.is_empty() { "standard".to_string() } else { st.current_text_style.to_lowercase() };
        let content = RichText { height, style, ..RichText::new() };
        let kind = EntityKind::MText(MText { at: DVec3::ZERO, content });
        let entity = doc.new_entity(Handle(0), kind);
        let bar = TextBar { font: String::new(), color: entity.color, height, bold: false, italic: false, underline: false, strike: false };
        TextEdit { entity, original: None, caret: 0, anchor: None, placed: false, bar }
    }

    /// Editando un MTEXT del dibujo: el cursor al final.
    pub fn edit(e: &Entity) -> Option<TextEdit> {
        let EntityKind::MText(m) = &e.kind else { return None };
        let g = m.content.general();
        let bar = TextBar { font: g.font, color: e.color, height: m.content.height, bold: g.bold, italic: g.italic, underline: g.underline, strike: g.strike };
        Some(TextEdit { entity: e.clone(), original: Some(e.handle), caret: m.content.count(), anchor: None, placed: true, bar })
    }

    // El MTEXT que se escribe (siempre lo es la entidad de un TextEdit).
    pub fn mtext(&self) -> &MText {
        match &self.entity.kind {
            EntityKind::MText(m) => m,
            _ => unreachable!("a TextEdit holds an MTEXT"),
        }
    }

    fn mtext_mut(&mut self) -> &mut MText {
        match &mut self.entity.kind {
            EntityKind::MText(m) => m,
            _ => unreachable!("a TextEdit holds an MTEXT"),
        }
    }

    /// Una tecla; Enter y Esc son de la aplicación (terminan).
    pub fn key(&mut self, k: TextKey) {
        // lo seleccionado se va cuando se escribe o se borra algo; moverse deja la selección
        let sel = self.selection();
        match (&k, sel) {
            (TextKey::Type(_) | TextKey::NewLine | TextKey::Backspace | TextKey::Delete, Some((a, b))) => {
                self.mtext_mut().content.delete_range(a, b);
                self.caret = a;
                self.anchor = None;
                if matches!(k, TextKey::Backspace | TextKey::Delete) {
                    return;
                }
            }
            (TextKey::Left, Some((a, _))) => {
                self.caret = a;
                self.anchor = None;
                return;
            }
            (TextKey::Right, Some((_, b))) => {
                self.caret = b;
                self.anchor = None;
                return;
            }
            (TextKey::SelectLeft | TextKey::SelectRight | TextKey::SelectHome | TextKey::SelectEnd | TextKey::SelectAll, _) => {
                let count = self.mtext().content.count();
                let anchor = self.anchor.unwrap_or(self.caret);
                match k {
                    TextKey::SelectLeft => self.caret = self.caret.saturating_sub(1),
                    TextKey::SelectRight => self.caret = (self.caret + 1).min(count),
                    TextKey::SelectHome => self.caret = 0,
                    TextKey::SelectEnd => self.caret = count,
                    _ => {
                        self.anchor = Some(0);
                        self.caret = count;
                        return;
                    }
                }
                self.anchor = Some(anchor).filter(|a| *a != self.caret);
                return;
            }
            _ => self.anchor = None,
        }
        let caret = self.caret;
        let typing = CharFormat { font: self.bar.font.clone(), bold: self.bar.bold, italic: self.bar.italic, underline: self.bar.underline, strike: self.bar.strike, ..Default::default() };
        let t = &mut self.mtext_mut().content;
        let count = t.count();
        self.caret = match k {
            // los caracteres de control no son texto
            TextKey::Type(s) => {
                let s: String = s.chars().filter(|c| !c.is_control()).collect();
                t.type_text(caret, &s, &typing)
            }
            TextKey::NewLine => t.type_paragraph(caret),
            TextKey::Backspace if caret > 0 => {
                t.delete(caret - 1);
                caret - 1
            }
            TextKey::Backspace => caret,
            TextKey::Delete => {
                t.delete(caret);
                caret
            }
            TextKey::Left => caret.saturating_sub(1),
            TextKey::Right => (caret + 1).min(count),
            TextKey::Home => 0,
            TextKey::End => count,
            _ => caret,
        };
    }

    /// Las posiciones seleccionadas, primera y última, si hay.
    pub fn selection(&self) -> Option<(usize, usize)> {
        self.anchor.filter(|a| *a != self.caret).map(|a| (a.min(self.caret), a.max(self.caret)))
    }

    /// El formato que muestra la barra de texto: el de la selección (lo que tiene en común), si no el de todo el texto.
    pub fn shown_bar(&self) -> TextBar {
        let Some((a, b)) = self.selection() else { return self.bar.clone() };
        let t = &self.mtext().content;
        let fs = t.range_formats(a, b);
        let Some(first) = fs.first() else { return self.bar.clone() };
        let all = |f: &dyn Fn(&CharFormat) -> bool| fs.iter().all(f);
        TextBar {
            font: if all(&|f| f.font == first.font) { first.font.clone() } else { String::new() },
            color: self.bar.color,
            height: if all(&|f| f.size == first.size) { t.height * first.size } else { self.bar.height },
            bold: all(&|f| f.bold),
            italic: all(&|f| f.italic),
            underline: all(&|f| f.underline),
            strike: all(&|f| f.strike),
        }
    }

    /// La barra cambió de `before` a `bar`: la selección toma la diferencia, si no todo el texto toma la barra.
    pub fn change_bar(&mut self, before: &TextBar, bar: TextBar) {
        let Some((a, b)) = self.selection() else { return self.set_bar(bar) };
        let height = self.mtext().content.height;
        let (bar2, before2) = (bar.clone(), before.clone());
        self.mtext_mut().content.format_range(a, b, move |f| {
            if bar2.font != before2.font {
                f.font = bar2.font.clone();
            }
            if bar2.bold != before2.bold {
                f.bold = bar2.bold;
            }
            if bar2.italic != before2.italic {
                f.italic = bar2.italic;
            }
            if bar2.underline != before2.underline {
                f.underline = bar2.underline;
            }
            if bar2.strike != before2.strike {
                f.strike = bar2.strike;
            }
            if bar2.height != before2.height && height > 0.0 {
                f.size = bar2.height / height;
            }
        });
    }

    /// Se eligió un color: la selección lo toma (256: el propio del texto), si no todo el texto.
    pub fn change_color(&mut self, color: i32) {
        match self.selection() {
            Some((a, b)) => self.mtext_mut().content.format_range(a, b, move |f| f.color = if color == 256 { -1 } else { color }),
            None => {
                let mut bar = self.bar.clone();
                bar.color = color;
                self.set_bar(bar);
            }
        }
    }

    /// El "1/2" seleccionado pasa a ser una fracción apilada; falso si no tiene signo para eso.
    pub fn stack_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else { return false };
        match self.mtext_mut().content.stack_range(a, b) {
            Some(at) => {
                self.caret = at;
                self.anchor = None;
                true
            }
            None => false,
        }
    }

    /// La posición más cercana a `p` (un clic en el texto), si `p` está sobre el texto: a menos de una altura de texto y
    /// media de una de sus posiciones de cursor.
    pub fn index_at(&self, drawing: &s2d_core::Drawing, p: DVec2) -> Option<usize> {
        let m = self.mtext();
        let font = s2d_core::geometry::style_font(drawing, &m.content.style);
        let mut best: Option<(f64, usize)> = None;
        for i in 0..=m.content.count() {
            let Some([a, b]) = s2d_core::text_layout::mtext_caret(m, font, i) else { continue };
            let ab = b - a;
            let t = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            let d = p.distance(a + ab * t);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, i));
            }
        }
        best.filter(|(d, _)| *d <= m.content.height * 1.5).map(|(_, i)| i)
    }

    /// El texto a `p`, como está.
    pub fn move_to(&mut self, p: DVec2) {
        self.mtext_mut().at = p.extend(0.0);
    }

    /// Punto 1 y punto 2 de un arrastre: el texto en `a`, en una caja tan ancha como el arrastre, girada a lo largo de él.
    pub fn drag(&mut self, a: DVec2, b: DVec2) {
        let m = self.mtext_mut();
        m.at = a.extend(0.0);
        let d = b - a;
        if d.length() > 0.0 {
            m.content.frame = TextFrame::Box { width: d.length() };
            m.content.rotation = d.y.atan2(d.x);
        }
        self.placed = true;
    }

    /// La barra cambió: todo el texto la toma (el `ApplyFormat` de Gambas).
    pub fn set_bar(&mut self, bar: TextBar) {
        let t = &mut self.mtext_mut().content;
        if bar.height > 0.0 {
            t.height = bar.height;
        }
        t.set_general(&bar.font, bar.bold, bar.italic, bar.strike, bar.underline);
        self.entity.color = bar.color;
        self.bar = bar;
    }

    /// El texto donde iría con el mouse en `mouse` (un texto nuevo aún no puesto lo sigue).
    pub fn shown(&self, mouse: Option<DVec2>) -> Entity {
        let mut e = self.entity.clone();
        e.visible = true;
        if let (false, Some(m), EntityKind::MText(t)) = (self.placed, mouse, &mut e.kind) {
            t.at = m.extend(0.0);
        }
        e
    }

    /// Pone el texto en el dibujo (un paso de deshacer): uno nuevo al final, uno editado en lugar de su original. Un
    /// texto vacío no se conserva: falso.
    pub fn finish(&self, doc: &mut Doc) -> bool {
        if let Some(h) = self.original {
            doc.set_hidden(h, false);
        }
        if self.mtext().content.blank() {
            return false;
        }
        let mut e = self.entity.clone();
        e.visible = true;
        match self.original {
            Some(h) => {
                e.handle = h;
                doc.replace_entity("Edit MTEXT", e);
            }
            None => {
                e.handle = doc.drawing.new_handle();
                doc.add_entity("MTEXT", e);
            }
        }
        true
    }

    /// Se rinde: un original editado se muestra otra vez.
    pub fn cancel(&self, doc: &mut Doc) {
        if let Some(h) = self.original {
            doc.set_hidden(h, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2d_core::Drawing;

    fn texts(doc: &Doc) -> Vec<String> {
        let b = &doc.drawing.blocks[&doc.sheet_block()];
        b.entities.values().filter_map(|e| if let EntityKind::MText(m) = &e.kind { Some(m.content.plain()) } else { None }).collect()
    }

    #[test]
    fn write_a_text_and_edit_it() {
        let mut doc = Doc::new(Drawing::blank(), None);
        let mut t = TextEdit::new(&doc);
        assert!(!t.finish(&mut doc), "nothing written: nothing kept");
        t.key(TextKey::Type("Helo".into()));
        t.key(TextKey::Left);
        t.key(TextKey::Type("l".into()));
        t.key(TextKey::End);
        t.key(TextKey::NewLine);
        t.key(TextKey::Type("world!".into()));
        t.key(TextKey::Backspace);
        t.drag(DVec2::new(1.0, 1.0), DVec2::new(1.0, 21.0));
        assert!(t.finish(&mut doc));
        assert_eq!(texts(&doc), ["Hello\nworld"]);
        let e = doc.drawing.blocks[&doc.sheet_block()].entities.values().next().unwrap().clone();
        let EntityKind::MText(m) = &e.kind else { panic!() };
        assert_eq!(m.content.frame, TextFrame::Box { width: 20.0 });
        assert!((m.content.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        // editando: oculto mientras dura, luego reemplazado (un paso de deshacer)
        let mut t = TextEdit::edit(&e).unwrap();
        doc.set_hidden(e.handle, true);
        t.key(TextKey::Home);
        t.key(TextKey::Delete);
        t.set_bar(TextBar { bold: true, ..t.bar.clone() });
        assert!(t.finish(&mut doc));
        assert_eq!(texts(&doc), ["ello\nworld"]);
        let b = &doc.drawing.blocks[&doc.sheet_block()];
        let e2 = &b.entities[&e.handle];
        assert!(e2.visible);
        let EntityKind::MText(m) = &e2.kind else { panic!() };
        assert!(m.content.general().bold);
        doc.undo();
        assert_eq!(texts(&doc), ["Hello\nworld"]);
    }

    #[test]
    fn the_bar_sets_font_and_colour() {
        let doc = Doc::new(Drawing::blank(), None);
        let mut t = TextEdit::new(&doc);
        t.key(TextKey::Type("ab".into()));
        let mut bar = t.bar.clone();
        bar.font = "romans".into();
        bar.color = 1;
        t.set_bar(bar);
        assert_eq!((t.mtext().content.general().font.as_str(), t.entity.color), ("romans", 1));
        // editarlo otra vez los muestra
        let again = TextEdit::edit(&t.entity).unwrap();
        assert_eq!((again.bar.font.as_str(), again.bar.color), ("romans", 1));
    }

    #[test]
    fn a_part_of_the_text_takes_the_format() {
        let doc = Doc::new(Drawing::blank(), None);
        let mut t = TextEdit::new(&doc);
        t.key(TextKey::Type("one two 1/2".into()));
        // seleccionar "two" (posiciones 4 a 7): Inicio, 4 a la derecha, 3 seleccionados
        t.key(TextKey::Home);
        for _ in 0..4 {
            t.key(TextKey::Right);
        }
        for _ in 0..3 {
            t.key(TextKey::SelectRight);
        }
        assert_eq!(t.selection(), Some((4, 7)));
        let before = t.shown_bar();
        assert!(!before.bold);
        t.change_bar(&before, TextBar { bold: true, ..before.clone() });
        t.change_color(1);
        let c = &t.mtext().content;
        let bold: Vec<(String, bool, i32)> = c.paragraphs[0].runs.iter().map(|r| (match &r.content { s2d_core::text::RunContent::Text(x) => x.clone(), _ => String::new() }, r.format.bold, r.format.color)).collect();
        assert_eq!(bold, [("one ".into(), false, -1), ("two".into(), true, 1), (" 1/2".into(), false, -1)]);
        assert!(t.shown_bar().bold, "the bar shows the selection's format");
        // una fracción seleccionada se apila
        t.key(TextKey::End);
        for _ in 0..3 {
            t.key(TextKey::SelectLeft);
        }
        assert!(t.stack_selection());
        assert_eq!(t.mtext().content.count(), 9);
        // escribir sobre una selección la reemplaza
        t.key(TextKey::SelectAll);
        t.key(TextKey::Type("x".into()));
        assert_eq!(t.mtext().content.plain(), "x");
    }
}
