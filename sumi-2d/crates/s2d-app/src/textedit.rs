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
        TextEdit { entity, original: None, caret: 0, placed: false, bar }
    }

    /// Editing an MTEXT of the drawing: the caret at its end.
    pub fn edit(e: &Entity) -> Option<TextEdit> {
        let EntityKind::MText(m) = &e.kind else { return None };
        let g = m.content.general();
        let bar = TextBar { font: g.font, color: e.color, height: m.content.height, bold: g.bold, italic: g.italic, underline: g.underline, strike: g.strike };
        Some(TextEdit { entity: e.clone(), original: Some(e.handle), caret: m.content.count(), placed: true, bar })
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
        };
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
}
