//! La lista de comandos que empiezan con lo escrito (el `FCompletion` de GambasCAD y el `UpdateCompletion` de fMain):
//! mientras se selecciona, una palabra que se escribe muestra los comandos que empieza, sobre la línea de comandos.
//! Arriba y Abajo eligen (dando la vuelta), Esc la cierra, Enter toma el elegido salvo que lo escrito ya sea un
//! comando, un clic toma uno y lo ejecuta.
//!
//! Gambas lista los nombres de sus clases de entidad y unas pocas palabras; aquí los nombres que sumi-2d entiende, de
//! `Tool::from_command` y los comandos de los diálogos. Las formas cortas (L, CO...) también son comandos: Enter en
//! "L" dibuja una línea en vez de tomar LAYER de la lista (en Gambas se tomaría el primero de la lista).

use crate::tools::Tool;

/// Los comandos que abren un diálogo o hacen algo que no es una herramienta (`App::open_dialog_named`)
pub const DIALOG_COMMANDS: &[&str] = &[
    "SETTINGS", "OPTIONS", "OP", "COPYBASE", "CUTBASE", "DRAWINGSETTINGS", "UNITS", "UN", "LAYER", "LA", "DIMSTYLE", "D", "DDIM", "BLOCK",
    "B", "BMAKE", "PRINT", "PLOT", "SHEET", "SHEETS", "LAYOUT", "PLOTPENS", "PENS",
];

/// Lo que ofrece la lista: los nombres largos (`BuildCommandList`), ordenados.
const COMMANDS: &[&str] = &[
    "3DFACE", "ARC", "ARC3", "AREA", "ARRAY", "ATTDEF", "BHATCH", "BLOCK", "BMAKE", "BREAK", "CHAMFER", "CIRCLE", "COPY",
    "COPYBASE", "CUTBASE", "DDIM", "DIMALIGNED", "DIMANGULAR", "DIMARC", "DIMBASELINE", "DIMCONTINUE", "DIMDIAMETER",
    "DIMHORIZONTAL", "DIMLINEAR", "DIMORDINATE", "DIMRADIUS", "DIMSTYLE", "DIMVERTICAL", "DIST", "DIVIDE", "DRAWINGSETTINGS",
    "ELLIPSE", "ERASE", "EXPLODE", "FILLET", "HATCH", "INSERT", "LAYER", "LAYOUT", "LEADER", "LINE", "MEASUREANGLE", "MIRROR",
    "MLEADER", "MLINE", "MOVE", "MTEXT", "MVIEW", "OFFSET", "OPTIONS", "PLINE", "PLOT", "PLOTPENS", "POINT", "POLYGON",
    "POLYLINE", "PRINT", "PROTRACTOR", "RAY", "RECTANG", "RECTANGLE", "ROTATE", "RULER", "SCALE", "SELECT", "SELECTPOLY",
    "SETTINGS", "SHEET", "SOLID", "SPLINE", "STRETCH", "TEXT", "TEXT3D", "TRIM", "UNITS",
];

/// Si un texto escrito es un comando (el nombre o forma corta de una herramienta, o el de un diálogo)
pub fn is_command(s: &str) -> bool {
    let s = s.trim().to_uppercase();
    Tool::from_command(&s).is_some() || DIALOG_COMMANDS.contains(&s.as_str())
}

/// La lista, mientras se muestra
#[derive(Debug, Default)]
pub struct Completion {
    pub items: Vec<&'static str>,
    pub index: usize,
    /// Para qué se hizo la lista: se rehace cuando eso cambia
    typed: String,
    /// Esc la cerró: queda cerrada hasta que lo escrito cambie
    closed: bool,
}

impl Completion {
    /// Hace la lista para lo escrito (`UpdateCompletion`): sólo mientras se selecciona (con una herramienta en marcha,
    /// lo escrito son puntos o valores) y para una palabra (no coordenadas ni números); ninguna cuando nada coincide o
    /// la única coincidencia es lo escrito. Un comando escrito entero es el elegido, así Enter no lo cambia.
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

    // Si la lista se ve: no cerrada con Esc y con algo que ofrecer.
    pub fn visible(&self) -> bool {
        !self.closed && !self.items.is_empty()
    }

    /// Esc (`HideCompletion`)
    pub fn hide(&mut self) {
        self.closed = true;
    }

    /// Mueve la elección, dando la vuelta (`MoveSel`)
    pub fn move_sel(&mut self, delta: i32) {
        let n = self.items.len() as i32;
        if n > 0 {
            self.index = (self.index as i32 + delta).rem_euclid(n) as usize;
        }
    }

    /// El elegido (`Current`)
    pub fn current(&self) -> Option<&'static str> {
        self.items.get(self.index).copied()
    }

    /// Lo que envía Enter: el elegido, salvo que lo escrito ya sea un comando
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
        // toda herramienta que el usuario puede nombrar tiene su nombre largo en la lista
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
        // Enter toma el elegido
        assert_eq!(c.on_enter("dim"), "DIMALIGNED");
        assert!(!c.visible());

        // un comando escrito entero es el elegido; la única coincidencia igual a él: sin lista
        c.update("LINE", true);
        assert!(!c.visible());
        c.update("ARC", true);
        assert_eq!(c.items, ["ARC", "ARC3"]);
        assert_eq!(c.current(), Some("ARC"));
        // una forma corta es un comando: Enter la conserva
        c.update("l", true);
        assert_eq!(c.items, ["LAYER", "LAYOUT", "LEADER", "LINE"]);
        assert_eq!(c.on_enter("l"), "l");
        // números y puntos, nada que coincida, o una herramienta en marcha: ninguna
        for t in ["1,2", "@3<45", "", "QQ"] {
            c.update(t, true);
            assert!(!c.visible(), "{t}");
        }
        c.update("LA", false);
        assert!(!c.visible());

        // Esc la cierra hasta que lo escrito cambie
        c.update("LA", true);
        assert!(c.visible());
        c.hide();
        c.update("LA", true);
        assert!(!c.visible());
        c.update("LAY", true);
        assert!(c.visible());
    }
}
