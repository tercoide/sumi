//! The list of commands that start with what is typed (GambasCAD's `FCompletion` and fMain's `UpdateCompletion`):
//! while selecting, a word being typed shows the commands it begins, over the command line. Up and Down choose
//! (wrapping around), Esc closes it, Enter takes the one chosen unless what is typed is already a command, a
//! click takes one and runs it.
//!
//! Gambas lists the names of its entity classes and a few words; here the names sumi-2d understands, from
//! `Tool::from_command` and the dialogs' commands. Short forms (L, CO...) are commands too: Enter on "L" draws a
//! line instead of taking LAYER from the list (in Gambas the list's first would be taken).

use crate::tools::Tool;

/// The commands that open a dialog or do something other than a tool (`App::open_dialog_named`)
pub const DIALOG_COMMANDS: &[&str] = &[
    "SETTINGS", "OPTIONS", "OP", "COPYBASE", "CUTBASE", "DRAWINGSETTINGS", "UNITS", "UN", "LAYER", "LA", "DIMSTYLE", "D", "DDIM", "BLOCK",
    "B", "BMAKE", "PRINT", "PLOT", "SHEET", "SHEETS", "LAYOUT", "PLOTPENS", "PENS",
];

/// What the list offers: the long names (`BuildCommandList`), sorted.
const COMMANDS: &[&str] = &[
    "3DFACE", "ARC", "ARC3", "AREA", "ARRAY", "ATTDEF", "BHATCH", "BLOCK", "BMAKE", "BREAK", "CHAMFER", "CIRCLE", "COPY",
    "COPYBASE", "CUTBASE", "DDIM", "DIMALIGNED", "DIMANGULAR", "DIMARC", "DIMBASELINE", "DIMCONTINUE", "DIMDIAMETER",
    "DIMHORIZONTAL", "DIMLINEAR", "DIMORDINATE", "DIMRADIUS", "DIMSTYLE", "DIMVERTICAL", "DIST", "DIVIDE", "DRAWINGSETTINGS",
    "ELLIPSE", "ERASE", "EXPLODE", "FILLET", "HATCH", "INSERT", "LAYER", "LAYOUT", "LEADER", "LINE", "MEASUREANGLE", "MIRROR",
    "MLEADER", "MLINE", "MOVE", "MTEXT", "MVIEW", "OFFSET", "OPTIONS", "PLINE", "PLOT", "PLOTPENS", "POINT", "POLYGON",
    "POLYLINE", "PRINT", "PROTRACTOR", "RAY", "RECTANG", "RECTANGLE", "ROTATE", "RULER", "SCALE", "SELECT", "SELECTPOLY",
    "SETTINGS", "SHEET", "SOLID", "SPLINE", "STRETCH", "TEXT", "TEXT3D", "TRIM", "UNITS",
];

/// Whether a typed text is a command (a tool's name or short form, or a dialog's)
pub fn is_command(s: &str) -> bool {
    let s = s.trim().to_uppercase();
    Tool::from_command(&s).is_some() || DIALOG_COMMANDS.contains(&s.as_str())
}

/// The list, while shown
#[derive(Debug, Default)]
pub struct Completion {
    pub items: Vec<&'static str>,
    pub index: usize,
    /// What the list was made for: it is made again when that changes
    typed: String,
    /// Esc closed it: it stays closed until what is typed changes
    closed: bool,
}

impl Completion {
    /// Makes the list for what is typed (`UpdateCompletion`): only while selecting (with a tool at work, what is
    /// typed are points or values) and for a word (not coordinates or numbers); none when nothing matches or the
    /// only match is what is typed. A command typed whole is the one chosen, so Enter doesn't change it.
    pub fn update(&mut self, typed: &str, selecting: bool) {
        if !selecting {
            self.hide();
            self.typed.clear();
            return;
        }
        if typed == self.typed {
            return;
        }
        self.typed = typed.to_string();
        self.closed = false;
        let s = typed.trim().to_uppercase();
        self.items.clear();
        self.index = 0;
        if !s.starts_with(|c: char| c.is_ascii_uppercase()) {
            return;
        }
        self.items = COMMANDS.iter().copied().filter(|c| c.starts_with(&s)).collect();
        if self.items.len() == 1 && self.items[0] == s {
            self.items.clear();
        }
        self.index = self.items.iter().position(|c| *c == s).unwrap_or(0);
    }

    pub fn visible(&self) -> bool {
        !self.closed && !self.items.is_empty()
    }

    /// Esc (`HideCompletion`)
    pub fn hide(&mut self) {
        self.closed = true;
    }

    /// Moves the choice, wrapping around (`MoveSel`)
    pub fn move_sel(&mut self, delta: i32) {
        let n = self.items.len() as i32;
        if n > 0 {
            self.index = (self.index as i32 + delta).rem_euclid(n) as usize;
        }
    }

    /// The one chosen (`Current`)
    pub fn current(&self) -> Option<&'static str> {
        self.items.get(self.index).copied()
    }

    /// What Enter sends: the one chosen, unless what is typed is a command already
    pub fn on_enter(&mut self, typed: &str) -> String {
        let out = match self.current() {
            Some(c) if self.visible() && !is_command(typed) => c.to_string(),
            _ => typed.to_string(),
        };
        self.hide();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_understood_and_sorted() {
        for c in COMMANDS {
            assert!(is_command(c), "{c}");
        }
        let mut sorted = COMMANDS.to_vec();
        sorted.sort();
        assert_eq!(sorted, COMMANDS);
        // every tool the user can name has its long name listed
        for t in Tool::ALL {
            assert!(COMMANDS.iter().any(|c| Tool::from_command(c) == Some(t)), "{t:?}");
        }
    }

    #[test]
    fn list_for_what_is_typed() {
        let mut c = Completion::default();
        c.update("dim", true);
        assert!(c.visible());
        assert_eq!(c.items[..3], ["DIMALIGNED", "DIMANGULAR", "DIMARC"]);
        assert_eq!(c.current(), Some("DIMALIGNED"));
        c.move_sel(-1);
        assert_eq!(c.current(), Some("DIMVERTICAL"));
        c.move_sel(1);
        assert_eq!(c.current(), Some("DIMALIGNED"));
        // Enter takes the one chosen
        assert_eq!(c.on_enter("dim"), "DIMALIGNED");
        assert!(!c.visible());

        // a command typed whole is the one chosen; the only match equal to it: no list
        c.update("LINE", true);
        assert!(!c.visible());
        c.update("ARC", true);
        assert_eq!(c.items, ["ARC", "ARC3"]);
        assert_eq!(c.current(), Some("ARC"));
        // a short form is a command: Enter keeps it
        c.update("l", true);
        assert_eq!(c.items, ["LAYER", "LAYOUT", "LEADER", "LINE"]);
        assert_eq!(c.on_enter("l"), "l");
        // numbers and points, nothing that matches, or a tool at work: none
        for t in ["1,2", "@3<45", "", "QQ"] {
            c.update(t, true);
            assert!(!c.visible(), "{t}");
        }
        c.update("LA", false);
        assert!(!c.visible());

        // Esc closes it until what is typed changes
        c.update("LA", true);
        assert!(c.visible());
        c.hide();
        c.update("LA", true);
        assert!(!c.visible());
        c.update("LAY", true);
        assert!(c.visible());
    }
}
