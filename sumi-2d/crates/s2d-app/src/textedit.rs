//! Typing an MTEXT in the drawing (Gambas' `cadTextBuilder`).
//!
//! A new text follows the mouse until a click puts it there; dragging instead gives its point 1 and point 2 (a
//! box as wide as the drag, turned as it goes). A double click on an MTEXT edits it: the original is hidden until
//! the edit is accepted or cancelled. Keys: letters write at the caret, Enter ends, Ctrl+Enter starts a new line
//! (paragraph), Esc cancels; Left, Right, Home, End move the caret, Backspace and Delete erase one position.
//! The text bar sets the font, height, bold, italic, underline and strike of the whole text (Gambas' top bar),
//! and its colour (the toolbar's current colour, chosen while writing: `TopBarColor`).
//! A click in the drawing while editing ends the edit; while writing a new text it moves it there.

use glam::{DVec2, DVec3};
use s2d_core::entity::MText;
use s2d_core::text::{CharFormat, RichText, TextFrame};
use s2d_core::{Entity, EntityKind, Handle};

use crate::doc::Doc;

/// The text being written or edited.
#[derive(Debug, Clone)]
pub struct TextEdit {
    /// The MTEXT as it is now
    pub entity: Entity,
    /// When editing, the entity of the drawing it will replace
    pub original: Option<Handle>,
    /// The caret: before this position (`RichText::count`'s positions)
    pub caret: usize,
    /// The other end of the selection (the caret is one end); None: nothing selected
    pub anchor: Option<usize>,
    /// It has its insertion point (a new text follows the mouse until then)
    pub placed: bool,
    /// The format the bar shows, for new text and the whole text
    pub bar: TextBar,
}

/// What the text bar chooses.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBar {
    /// The font; "" the text style's (Gambas' "(style font)")
    pub font: String,
    /// The text's colour (256 ByLayer, 0 ByBlock)
    pub color: i32,
    pub height: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

impl Default for TextBar {
    /// The style's font, ByLayer, no height (the drawing's), plain
    fn default() -> Self {
        TextBar { font: String::new(), color: 256, height: 0.0, bold: false, italic: false, underline: false, strike: false }
    }
}

/// A key while writing.
pub enum TextKey {
    Type(String),
    NewLine,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    /// The same, extending the selection
    SelectLeft,
    SelectRight,
    SelectHome,
    SelectEnd,
    SelectAll,
}

impl TextEdit {
    /// A new empty text with the drawing's text height and style, on the current layer.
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

    /// Editing an MTEXT of the drawing: the caret at its end.
    pub fn edit(e: &Entity) -> Option<TextEdit> {
        let EntityKind::MText(m) = &e.kind else { return None };
        let g = m.content.general();
        let bar = TextBar { font: g.font, color: e.color, height: m.content.height, bold: g.bold, italic: g.italic, underline: g.underline, strike: g.strike };
        Some(TextEdit { entity: e.clone(), original: Some(e.handle), caret: m.content.count(), anchor: None, placed: true, bar })
    }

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

    /// A key; Enter and Esc are the app's (they end).
    pub fn key(&mut self, k: TextKey) {
        // what is selected goes when something is written or erased; moving leaves the selection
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
            // control characters aren't text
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

    /// The selected positions, first and last, if any.
    pub fn selection(&self) -> Option<(usize, usize)> {
        self.anchor.filter(|a| *a != self.caret).map(|a| (a.min(self.caret), a.max(self.caret)))
    }

    /// The format the text bar shows: that of the selection (what it has in common), else the whole text's.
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

    /// The bar changed from `before` to `bar`: the selection takes the difference, else the whole text takes the bar.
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

    /// A colour chosen: the selection takes it (256: the text's own), else the whole text.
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

    /// The selected "1/2" becomes a stacked fraction; false if it has no sign for it.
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

    /// The position nearest to `p` (a click in the text), if `p` is on the text: within a text height and a
    /// half of one of its caret positions.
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

    /// The text to `p`, as it is.
    pub fn move_to(&mut self, p: DVec2) {
        self.mtext_mut().at = p.extend(0.0);
    }

    /// Point 1 and point 2 of a drag: the text at `a`, in a box as wide as the drag, turned along it.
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

    /// The bar changed: the whole text takes it (Gambas' `ApplyFormat`).
    pub fn set_bar(&mut self, bar: TextBar) {
        let t = &mut self.mtext_mut().content;
        if bar.height > 0.0 {
            t.height = bar.height;
        }
        t.set_general(&bar.font, bar.bold, bar.italic, bar.strike, bar.underline);
        self.entity.color = bar.color;
        self.bar = bar;
    }

    /// The text where it would go with the mouse at `mouse` (a new text not yet placed follows it).
    pub fn shown(&self, mouse: Option<DVec2>) -> Entity {
        let mut e = self.entity.clone();
        e.visible = true;
        if let (false, Some(m), EntityKind::MText(t)) = (self.placed, mouse, &mut e.kind) {
            t.at = m.extend(0.0);
        }
        e
    }

    /// Puts the text in the drawing (one undo step): a new one at the end, an edited one in place of its
    /// original. An empty text isn't kept: false.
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

    /// Gives up: an edited original shows again.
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
        // editing: hidden while it lasts, then replaced (one undo step)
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
        // editing it again shows them
        let again = TextEdit::edit(&t.entity).unwrap();
        assert_eq!((again.bar.font.as_str(), again.bar.color), ("romans", 1));
    }

    #[test]
    fn a_part_of_the_text_takes_the_format() {
        let doc = Doc::new(Drawing::blank(), None);
        let mut t = TextEdit::new(&doc);
        t.key(TextKey::Type("one two 1/2".into()));
        // select "two" (positions 4 to 7): Home, 4 right, 3 selected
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
        // a selected fraction stacks
        t.key(TextKey::End);
        for _ in 0..3 {
            t.key(TextKey::SelectLeft);
        }
        assert!(t.stack_selection());
        assert_eq!(t.mtext().content.count(), 9);
        // writing over a selection replaces it
        t.key(TextKey::SelectAll);
        t.key(TextKey::Type("x".into()));
        assert_eq!(t.mtext().content.plain(), "x");
    }
}
