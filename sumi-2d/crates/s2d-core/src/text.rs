//! Contenido de un MTEXT: párrafos de tramos, cada tramo un trozo de texto (o una fracción apilada) con un formato.
//!
//! El `rtext` de Gambas guarda un registro por carácter, cada uno con todo el formato, un "carácter" de párrafo
//! entre párrafos, y calcula el formato común después (`FindGeneral`). Aquí los párrafos son explícitos, el texto
//! con el mismo formato es un tramo, y el formato común se calcula cuando se pide (`general`). El significado de
//! cada código es el de Gambas (`rtext.Load`).

use std::f64::consts::PI;

/// El texto del MTEXT y sus datos de acomodo (lo que la entidad tiene además de su punto de inserción).
#[derive(Debug, Clone, PartialEq)]
pub struct RichText {
    pub paragraphs: Vec<Paragraph>,
    /// Nombre del estilo de texto (minúsculas)
    pub style: String,
    /// Altura de las mayúsculas (DXF 40)
    pub height: f64,
    pub rotation: f64,
    /// Dónde está el punto de inserción: fila 0 arriba, 1 medio, 2 abajo (la línea base de la última línea);
    /// columna 0 izquierda, 1 centro, 2 derecha (DXF 71 = fila × 3 + columna + 1)
    pub attach_row: i32,
    pub attach_col: i32,
    pub frame: TextFrame,
    /// DXF 72: 1 de izquierda a derecha, 3 de arriba abajo, 5 según el estilo
    pub draw_direction: i32,
    /// DXF 44
    pub line_spacing: f64,
    /// DXF 90: 0 ninguno, 1 color, 2 color de la ventana
    pub background_fill: i32,
    pub background_color: i32,
}

/// Cómo se ajusta el texto.
#[derive(Debug, Clone, PartialEq)]
pub enum TextFrame {
    /// Sin caja: las líneas se cortan sólo en los párrafos
    Free,
    /// Una caja de este ancho (DXF 41): las líneas se parten dentro de ella
    Box { width: f64 },
    /// Un TEXT de DXF ajustado desde el punto de inserción hasta `end` estirando su ancho (justificación 5 del TEXT)
    Fit { end: glam::DVec3 },
    /// Lo mismo cambiando su altura (justificación 3 del TEXT)
    Aligned { end: glam::DVec3 },
}

// Un párrafo: su formato y sus tramos.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Paragraph {
    pub format: ParagraphFormat,
    pub runs: Vec<Run>,
}

/// `\p`: el formato que tiene un párrafo al final.
#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphFormat {
    /// -1 según el punto de inserción, 0 izquierda, 1 centro, 2 derecha, 3 justificado
    pub align: i32,
    /// Sangrías, en alturas de texto
    pub indent_first: f64,
    pub indent_left: f64,
    pub indent_right: f64,
}

impl Default for ParagraphFormat {
    fn default() -> Self {
        ParagraphFormat { align: -1, indent_first: 0.0, indent_left: 0.0, indent_right: 0.0 }
    }
}

// Un tramo: un trozo de contenido con un solo formato de carácter.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub format: CharFormat,
    pub content: RunContent,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunContent {
    /// `\~` (un espacio que no corta la línea) es U+00A0
    Text(String),
    /// `\S`: una fracción apilada; `kind` es '/', '#' o '^'
    Stack { top: String, bottom: String, kind: char },
}

// El formato de un carácter o tramo (cada código `\f`, `\H`, `\C`... cambia uno de estos campos).
#[derive(Debug, Clone, PartialEq)]
pub struct CharFormat {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub overline: bool,
    pub strike: bool,
    /// Índice de color; -1 = el de la entidad
    pub color: i32,
    /// Altura relativa a la del texto
    pub size: f64,
    /// Como viene en `\f`; "" = el del estilo
    pub font: String,
    pub width_factor: f64,
    /// Radianes
    pub oblique: f64,
    pub tracking: f64,
    /// `\A`: 0 abajo, 1 centro, 2 arriba
    pub valign: i32,
}

impl Default for CharFormat {
    fn default() -> Self {
        CharFormat {
            bold: false,
            italic: false,
            underline: false,
            overline: false,
            strike: false,
            color: -1,
            size: 1.0,
            font: String::new(),
            width_factor: 1.0,
            oblique: 0.0,
            tracking: 1.0,
            valign: 0,
        }
    }
}

/// Lo que todo el texto tiene en común (el `FindGeneral` de Gambas): lo que muestra el diálogo de propiedades para
/// todo el texto.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct General {
    /// "" si los tramos difieren
    pub font: String,
    /// -1 si los tramos difieren
    pub color: i32,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
}

impl RichText {
    /// Un texto vacío con los valores por defecto de DXF.
    pub fn new() -> RichText {
        RichText {
            paragraphs: vec![Paragraph::default()],
            style: "standard".into(),
            height: 1.0,
            rotation: 0.0,
            attach_row: 0,
            attach_col: 0,
            frame: TextFrame::Free,
            draw_direction: 1,
            line_spacing: 1.0,
            background_fill: 0,
            background_color: 0,
        }
    }

    /// Fija el anclaje desde DXF 71 (1..9; cualquier otro es 1).
    pub fn set_attachment(&mut self, code: i32) {
        let code = if (1..=9).contains(&code) { code } else { 1 };
        self.attach_row = (code - 1) / 3;
        self.attach_col = (code - 1) % 3;
    }

    // El código DXF 71 del anclaje actual.
    pub fn attachment(&self) -> i32 {
        self.attach_row.min(2) * 3 + self.attach_col + 1
    }

    // El formato común de todos los tramos: lo que difiere queda en "" o -1, los estilos se combinan con Y.
    pub fn general(&self) -> General {
        let mut runs = self.paragraphs.iter().flat_map(|p| &p.runs).map(|r| &r.format);
        let Some(first) = runs.next() else { return General { color: -1, ..Default::default() } };
        let mut g = General {
            font: first.font.clone(),
            color: first.color,
            bold: first.bold,
            italic: first.italic,
            strike: first.strike,
            underline: first.underline,
        };
        for f in runs {
            if f.font != g.font {
                g.font.clear();
            }
            if f.color != g.color {
                g.color = -1;
            }
            g.bold &= f.bold;
            g.italic &= f.italic;
            g.strike &= f.strike;
            g.underline &= f.underline;
        }
        g
    }

    /// El texto sin códigos, con los párrafos unidos por '\n' (lo que lee una búsqueda o el asistente).
    pub fn plain(&self) -> String {
        let par = |p: &Paragraph| {
            p.runs
                .iter()
                .map(|r| match &r.content {
                    RunContent::Text(t) => t.clone(),
                    RunContent::Stack { top, bottom, kind } => format!("{top}{kind}{bottom}"),
                })
                .collect::<String>()
        };
        self.paragraphs.iter().map(par).collect::<Vec<_>>().join("\n")
    }

    /// Multiplica el factor de ancho de cada tramo y suma a su ángulo oblicuo (el 41 y 51 de un TEXT de DXF).
    pub fn scale_chars(&mut self, width_factor: f64, oblique: f64) {
        for r in self.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
            r.format.width_factor *= width_factor;
            r.format.oblique += oblique;
        }
    }

    /// Lee una cadena de MTEXT con sus códigos de formato. `plain`: un TEXT de DXF, que sólo tiene códigos `%%`. Las
    /// alturas absolutas `\H` se guardan relativas a `self.height`, así que se fija antes.
    pub fn load(&mut self, text: &str, plain: bool) {
        self.paragraphs = Parser::new(self.height, plain).parse(text);
    }
}

impl RichText {
    /// El texto con sus códigos de formato, para el 1 / 3 de un MTEXT (el `GetDxfMtextCodes` de Gambas). Cada tramo
    /// que no está en el formato por defecto va entre llaves con los códigos que difieren; `style_font` nombra la
    /// fuente cuando un tramo es negrita o cursiva sin una propia. Leer el resultado devuelve este mismo texto.
    pub fn to_codes(&self, style_font: &str) -> String {
        let mut out = String::new();
        let mut par = ParagraphFormat::default();
        for (n, p) in self.paragraphs.iter().enumerate() {
            if n > 0 {
                out.push_str("\\P");
            }
            // el formato de párrafo sólo se escribe cuando cambia
            if p.format != par {
                let f = &p.format;
                let align = match f.align {
                    0 => "l",
                    1 => "c",
                    2 => "r",
                    3 => "j",
                    _ => "",
                };
                out.push_str(&format!("\\pxi{},l{},r{}", num(f.indent_first), num(f.indent_left), num(f.indent_right)));
                if !align.is_empty() {
                    out.push_str(&format!(",q{align}"));
                }
                out.push(';');
                par = f.clone();
            }
            for r in &p.runs {
                let codes = format_codes(&r.format, style_font);
                let body = match &r.content {
                    RunContent::Text(t) => escape(t, false),
                    RunContent::Stack { top, bottom, kind } => {
                        format!("\\S{}{}{};", escape(top, true), kind, escape(bottom, true))
                    }
                };
                if codes.is_empty() {
                    out.push_str(&body);
                } else {
                    out.push('{');
                    out.push_str(&codes);
                    out.push_str(&body);
                    out.push('}');
                }
            }
        }
        out
    }
}

/// Una posición del texto como la ve el editor (los registros de `rtext` de Gambas): un carácter, una fracción, o el
/// fin de un párrafo (con el formato de ese párrafo).
#[derive(Debug, Clone, PartialEq)]
enum Item {
    Char(char, CharFormat),
    Stack(Run),
    Break(ParagraphFormat),
}

/// Edición en el dibujo (el `rtext.TypeText`, `TypeParagraph`, `Delete`, `SetGeneral` de Gambas): las posiciones
/// cuentan los caracteres, cada fracción como uno y el fin de cada párrafo como uno; el cursor en `i` está antes de
/// la posición `i`.
impl RichText {
    /// Cuántas posiciones: el cursor puede ir de 0 a esto.
    pub fn count(&self) -> usize {
        let chars: usize = self.paragraphs.iter().flat_map(|p| &p.runs).map(run_len).sum();
        chars + self.paragraphs.len().saturating_sub(1)
    }

    /// Nada que se vea: sólo espacios, o nada (un texto vacío no se guarda).
    pub fn blank(&self) -> bool {
        self.paragraphs.iter().flat_map(|p| &p.runs).all(|r| matches!(&r.content, RunContent::Text(t) if t.trim().is_empty()))
    }

    /// Escribe `s` en `i` con el formato de ahí (el del carácter anterior, si no el del siguiente, si no `typing`);
    /// devuelve la posición siguiente.
    pub fn type_text(&mut self, i: usize, s: &str, typing: &CharFormat) -> usize {
        let (mut items, last) = self.items();
        let i = i.min(items.len());
        let format = typing_format(&items, i, typing);
        for (k, c) in s.chars().enumerate() {
            items.insert(i + k, Item::Char(c, format.clone()));
        }
        self.set_items(items, last);
        i + s.chars().count()
    }

    /// Un párrafo nuevo en `i`, con el formato de aquel del que se corta; devuelve la posición siguiente.
    pub fn type_paragraph(&mut self, i: usize) -> usize {
        let (mut items, last) = self.items();
        let i = i.min(items.len());
        let format = items[i..].iter().find_map(|x| if let Item::Break(f) = x { Some(f.clone()) } else { None }).unwrap_or_else(|| last.clone());
        items.insert(i, Item::Break(format));
        self.set_items(items, last);
        i + 1
    }

    /// Borra la posición `i` (el fin de un párrafo lo une con el siguiente).
    pub fn delete(&mut self, i: usize) {
        let (mut items, last) = self.items();
        if i < items.len() {
            items.remove(i);
            self.set_items(items, last);
        }
    }

    /// Borra las posiciones `a` a `b` (sin incluir `b`).
    pub fn delete_range(&mut self, a: usize, b: usize) {
        let (mut items, last) = self.items();
        let b = b.min(items.len());
        if a < b {
            items.drain(a..b);
            self.set_items(items, last);
        }
    }

    /// Los formatos de los caracteres (y fracciones) de las posiciones `a` a `b`, sin los fines de párrafo.
    pub fn range_formats(&self, a: usize, b: usize) -> Vec<CharFormat> {
        let (items, _) = self.items();
        items
            .iter()
            .enumerate()
            .filter(|(i, _)| (a..b).contains(i))
            .filter_map(|(_, x)| match x {
                Item::Char(_, f) => Some(f.clone()),
                Item::Stack(r) => Some(r.format.clone()),
                Item::Break(_) => None,
            })
            .collect()
    }

    /// Cambia el formato de los caracteres de las posiciones `a` a `b` (una parte del texto, no todo).
    pub fn format_range(&mut self, a: usize, b: usize, change: impl Fn(&mut CharFormat)) {
        let (mut items, last) = self.items();
        for (i, x) in items.iter_mut().enumerate() {
            if !(a..b).contains(&i) {
                continue;
            }
            match x {
                Item::Char(_, f) => change(f),
                Item::Stack(r) => change(&mut r.format),
                Item::Break(_) => {}
            }
        }
        self.set_items(items, last);
    }

    /// El texto de las posiciones `a` a `b` pasa a ser una fracción apilada: "1/2" (o "1#2", "1^2") tiene 1 arriba y 2
    /// abajo. Devuelve la posición siguiente, o None si el texto de ahí no tiene tal signo (o tiene un párrafo).
    pub fn stack_range(&mut self, a: usize, b: usize) -> Option<usize> {
        let (mut items, last) = self.items();
        let b = b.min(items.len());
        if a >= b {
            return None;
        }
        let mut text = String::new();
        for x in &items[a..b] {
            match x {
                Item::Char(c, _) => text.push(*c),
                _ => return None,
            }
        }
        let at = text.find(['/', '#', '^'])?;
        let kind = text[at..].chars().next()?;
        let (top, bottom) = (text[..at].to_string(), text[at + 1..].to_string());
        let Item::Char(_, format) = items[a].clone() else { return None };
        items.splice(a..b, [Item::Stack(Run { format, content: RunContent::Stack { top, bottom, kind } })]);
        self.set_items(items, last);
        Some(a + 1)
    }

    /// Cambia el formato común, y con él el de cada tramo (lo que elige la barra de texto): un tramo con la fuente
    /// común anterior toma la nueva; la negrita, cursiva, tachado y subrayado que cambian, cambian en todo tramo.
    pub fn set_general(&mut self, font: &str, bold: bool, italic: bool, strike: bool, underline: bool) {
        let old = self.general();
        for r in self.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
            let f = &mut r.format;
            if f.font == old.font {
                f.font = font.to_string();
            }
            if old.bold != bold {
                f.bold = bold;
            }
            if old.italic != italic {
                f.italic = italic;
            }
            if old.strike != strike {
                f.strike = strike;
            }
            if old.underline != underline {
                f.underline = underline;
            }
        }
    }

    /// Las posiciones, y el formato del último párrafo (que no tiene un fin propio).
    fn items(&self) -> (Vec<Item>, ParagraphFormat) {
        let mut out = Vec::new();
        for (n, p) in self.paragraphs.iter().enumerate() {
            if n > 0 {
                out.push(Item::Break(self.paragraphs[n - 1].format.clone()));
            }
            for r in &p.runs {
                match &r.content {
                    RunContent::Text(t) => out.extend(t.chars().map(|c| Item::Char(c, r.format.clone()))),
                    RunContent::Stack { .. } => out.push(Item::Stack(r.clone())),
                }
            }
        }
        let last = self.paragraphs.last().map(|p| p.format.clone()).unwrap_or_default();
        (out, last)
    }

    /// Los párrafos de nuevo a partir de las posiciones: los caracteres seguidos con el mismo formato son un tramo.
    fn set_items(&mut self, items: Vec<Item>, last: ParagraphFormat) {
        let mut pars = Vec::new();
        let mut runs: Vec<Run> = Vec::new();
        for x in items {
            match x {
                Item::Char(c, f) => match runs.last_mut() {
                    Some(Run { format, content: RunContent::Text(t) }) if *format == f => t.push(c),
                    _ => runs.push(Run { format: f, content: RunContent::Text(c.to_string()) }),
                },
                Item::Stack(r) => runs.push(r),
                Item::Break(format) => pars.push(Paragraph { format, runs: std::mem::take(&mut runs) }),
            }
        }
        pars.push(Paragraph { format: last, runs });
        self.paragraphs = pars;
    }
}

/// Las posiciones de un tramo: sus caracteres, o 1 para una fracción.
fn run_len(r: &Run) -> usize {
    match &r.content {
        RunContent::Text(t) => t.chars().count(),
        RunContent::Stack { .. } => 1,
    }
}

/// El formato con que escribir en `i` (el `TypingFormat` de Gambas): el del carácter anterior, si no el del primero,
/// si no `typing`.
fn typing_format(items: &[Item], i: usize, typing: &CharFormat) -> CharFormat {
    let fmt = |x: &Item| match x {
        Item::Char(_, f) => Some(f.clone()),
        Item::Stack(r) => Some(r.format.clone()),
        Item::Break(_) => None,
    };
    items[..i].iter().rev().find_map(fmt).or_else(|| items.iter().find_map(fmt)).unwrap_or_else(|| typing.clone())
}

// Los códigos `\f`, `\C`, `\H`... de lo que un formato cambia respecto del formato por defecto.
fn format_codes(f: &CharFormat, style_font: &str) -> String {
    let d = CharFormat::default();
    let mut s = String::new();
    if f.font != d.font || f.bold || f.italic {
        let font = if f.font.is_empty() { style_font } else { f.font.as_str() };
        s.push_str(&format!("\\f{}|b{}|i{};", font, f.bold as i32, f.italic as i32));
    }
    if f.color != d.color {
        s.push_str(&format!("\\C{};", f.color));
    }
    if f.size != d.size {
        s.push_str(&format!("\\H{}x;", num(f.size)));
    }
    if f.width_factor != d.width_factor {
        s.push_str(&format!("\\W{};", num(f.width_factor)));
    }
    if f.oblique != d.oblique {
        s.push_str(&format!("\\Q{};", num(f.oblique * 180.0 / PI)));
    }
    if f.tracking != d.tracking {
        s.push_str(&format!("\\T{};", num(f.tracking)));
    }
    if f.valign != d.valign {
        s.push_str(&format!("\\A{};", f.valign));
    }
    if f.underline {
        s.push_str("\\L");
    }
    if f.overline {
        s.push_str("\\O");
    }
    if f.strike {
        s.push_str("\\K");
    }
    s
}

// Escapa los caracteres que en un MTEXT tienen un significado propio (`\`, `{`, `}`, el espacio fijo, y en una
// fracción también `/`, `#` y `^`).
fn escape(t: &str, in_stack: bool) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\u{a0}' => out.push_str("\\~"),
            '/' | '#' | '^' if in_stack => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Un número escrito lo más corto posible sin perder exactitud.
fn num(x: f64) -> String {
    format!("{x}")
}

impl Default for RichText {
    fn default() -> Self {
        RichText::new()
    }
}

/// El estado mientras se leen los códigos: los formatos actuales, el texto que aún no está en un tramo, y los
/// niveles de `{ }`.
struct Parser {
    height: f64,
    plain: bool,
    format: CharFormat,
    paragraph: ParagraphFormat,
    saved: Vec<(CharFormat, ParagraphFormat)>,
    buf: String,
    runs: Vec<Run>,
    done: Vec<Paragraph>,
}

impl Parser {
    fn new(height: f64, plain: bool) -> Parser {
        Parser {
            height,
            plain,
            format: CharFormat::default(),
            paragraph: ParagraphFormat::default(),
            saved: Vec::new(),
            buf: String::new(),
            runs: Vec::new(),
            done: Vec::new(),
        }
    }

    /// El texto leído hasta ahora pasa a ser un tramo con el formato actual (unido al último si es igual).
    fn flush(&mut self) {
        if self.buf.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.buf);
        if let Some(Run { format, content: RunContent::Text(t) }) = self.runs.last_mut() {
            if *format == self.format {
                t.push_str(&text);
                return;
            }
        }
        self.runs.push(Run { format: self.format.clone(), content: RunContent::Text(text) });
    }

    // Cierra el párrafo actual con su formato.
    fn end_paragraph(&mut self) {
        self.flush();
        let runs = std::mem::take(&mut self.runs);
        self.done.push(Paragraph { format: self.paragraph.clone(), runs });
    }

    // Recorre el texto carácter por carácter: `%%` y `\` abren un código, `{` y `}` guardan y restauran el formato.
    fn parse(mut self, text: &str) -> Vec<Paragraph> {
        let chars: Vec<char> = text.chars().collect();
        let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '%' && at(i + 1) == '%' {
                i = self.percent_code(&chars, i + 2);
            } else if c == '\\' && !self.plain {
                i = self.backslash_code(&chars, i + 1);
            } else if c == '{' && !self.plain {
                self.flush();
                self.saved.push((self.format.clone(), self.paragraph.clone()));
                i += 1;
            } else if c == '}' && !self.plain {
                self.flush();
                if let Some((f, p)) = self.saved.pop() {
                    self.format = f;
                    self.paragraph = p;
                }
                i += 1;
            } else if c == '\t' {
                self.buf.push_str("    ");
                i += 1;
            } else if c == '^' && at(i + 1) == 'I' {
                // un tabulador en notación de acento circunflejo
                self.buf.push_str("    ");
                i += 2;
            } else if c == '\n' {
                self.end_paragraph();
                i += 1;
            } else if c == '\r' {
                i += 1;
            } else {
                self.buf.push(c);
                i += 1;
            }
        }
        self.end_paragraph();
        self.done
    }

    /// `%%d`, `%%p`, `%%c`, `%%%`, `%%u` / `%%o` / `%%k` (interruptores), `%%nnn` (un carácter por su código decimal).
    /// `i` queda justo después del `%%`; devuelve dónde sigue la lectura.
    fn percent_code(&mut self, chars: &[char], i: usize) -> usize {
        let Some(&code) = chars.get(i) else {
            self.buf.push_str("%%");
            return i;
        };
        match code.to_ascii_lowercase() {
            'd' => self.buf.push('°'),
            'p' => self.buf.push('±'),
            'c' => self.buf.push('\u{2205}'),
            '%' => self.buf.push('%'),
            t @ ('u' | 'o' | 'k') => {
                self.flush();
                match t {
                    'u' => self.format.underline = !self.format.underline,
                    'o' => self.format.overline = !self.format.overline,
                    _ => self.format.strike = !self.format.strike,
                }
            }
            d if d.is_ascii_digit() => {
                // hasta tres dígitos
                let mut end = i + 1;
                while end < i + 3 && chars.get(end).is_some_and(|c| c.is_ascii_digit()) {
                    end += 1;
                }
                let number: String = chars[i..end].iter().collect();
                if let Some(ch) = number.parse::<u32>().ok().and_then(char::from_u32) {
                    self.buf.push(ch);
                }
                return end;
            }
            other => {
                self.buf.push_str("%%");
                self.buf.push(other);
            }
        }
        i + 1
    }

    /// Un código después de `\`; `i` queda justo después de la barra invertida. Devuelve dónde sigue la lectura.
    fn backslash_code(&mut self, chars: &[char], i: usize) -> usize {
        let Some(&code) = chars.get(i) else { return i };
        match code {
            // párrafo nuevo (X: en cotas, N: una columna nueva)
            'P' | 'X' | 'N' => self.end_paragraph(),
            '~' => self.buf.push('\u{a0}'),
            '\\' | '{' | '}' => self.buf.push(code),
            'L' | 'l' | 'O' | 'o' | 'K' | 'k' => {
                self.flush();
                let on = code.is_ascii_uppercase();
                match code.to_ascii_uppercase() {
                    'L' => self.format.underline = on,
                    'O' => self.format.overline = on,
                    _ => self.format.strike = on,
                }
            }
            'U' => {
                // \U+00B0
                if chars.get(i + 1) == Some(&'+') {
                    let hex: String = chars.iter().skip(i + 2).take(4).collect();
                    if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        self.buf.push(ch);
                    }
                    return i + 6;
                }
            }
            // \M+nXXXX, multibyte: no se admite, se salta
            'M' => return i + 7,
            _ => {
                // los códigos con valor terminan en el siguiente ';' (sin uno el código se ignora)
                let Some(semi) = chars[i + 1..].iter().position(|&c| c == ';').map(|p| p + i + 1) else {
                    return i + 1;
                };
                let arg: String = chars[i + 1..semi].iter().collect();
                self.flush();
                self.value_code(code, &arg);
                return semi + 1;
            }
        }
        i + 1
    }

    // Un código con valor (`\H`, `\W`, `\C`...): cambia el formato actual.
    fn value_code(&mut self, code: char, arg: &str) {
        let f = &mut self.format;
        match code {
            // absoluta o relativa; se guarda relativa a la altura del texto
            'H' => {
                f.size = if arg.to_ascii_lowercase().ends_with('x') {
                    relative(arg, f.size)
                } else {
                    relative(arg, f.size * self.height) / self.height
                }
            }
            'W' => f.width_factor = relative(arg, f.width_factor),
            'T' => f.tracking = relative(arg, f.tracking),
            'Q' => f.oblique = number(arg, 0.0) * PI / 180.0,
            'A' => f.valign = number(arg, 0.0) as i32,
            'C' => f.color = number(arg, -1.0) as i32,
            'f' | 'F' => {
                // \fArial|b1|i0|c0|p34;  o  \Fromans;
                let mut parts = arg.split('|');
                f.font = parts.next().unwrap_or("").trim().to_string();
                for p in parts {
                    match p.chars().next() {
                        Some('b') => f.bold = &p[1..] == "1",
                        Some('i') => f.italic = &p[1..] == "1",
                        _ => {}
                    }
                }
            }
            'p' => self.paragraph_code(arg),
            'S' => {
                self.runs.push(Run { format: self.format.clone(), content: stack(arg) });
            }
            // \c (color verdadero) y los códigos desconocidos: se salta su valor
            _ => {}
        }
    }

    /// `\pxqc;`  `\pi-3,l3,t3;`  `\pxql,i1,l2;` (sangrías en alturas de texto)
    fn paragraph_code(&mut self, arg: &str) {
        for item in arg.split(',') {
            let item = item.strip_prefix('x').unwrap_or(item);
            let mut chars = item.chars();
            let value = || number(&item[1..], 0.0);
            match chars.next() {
                Some('q') => {
                    self.paragraph.align = match chars.next() {
                        Some('l') => 0,
                        Some('c') => 1,
                        Some('r') => 2,
                        Some('j') | Some('d') => 3,
                        _ => -1,
                    }
                }
                Some('i') => self.paragraph.indent_first = value(),
                Some('l') => self.paragraph.indent_left = value(),
                Some('r') => self.paragraph.indent_right = value(),
                _ => {}
            }
        }
    }
}

/// `\S1/2;`  `\S1#4;`  `\S+0.1^ -0.2;` (una `\` escapa el carácter siguiente)
fn stack(arg: &str) -> RunContent {
    let chars: Vec<char> = arg.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 2,
            k @ ('^' | '/' | '#') => {
                let top = unescape(&chars[..i].iter().collect::<String>());
                let mut bottom = unescape(&chars[i + 1..].iter().collect::<String>());
                if k == '^' && bottom.starts_with(' ') {
                    bottom.remove(0);
                }
                return RunContent::Stack { top, bottom, kind: k };
            }
            _ => i += 1,
        }
    }
    RunContent::Stack { top: arg.to_string(), bottom: String::new(), kind: '^' }
}

// Quita el escape de los signos de fracción.
fn unescape(s: &str) -> String {
    s.replace("\\/", "/").replace("\\#", "#").replace("\\^", "^")
}

/// "2" absoluto, "0.5x" relativo al valor actual; cero o negativo conserva el valor actual.
fn relative(arg: &str, current: f64) -> f64 {
    let f = match arg.strip_suffix(['x', 'X']) {
        Some(factor) => number(factor, 1.0) * current,
        None => number(arg, current),
    };
    if f <= 0.0 {
        current
    } else {
        f
    }
}

// Un número, o el valor por defecto si no se puede leer.
fn number(s: &str, default: f64) -> f64 {
    s.trim().parse().unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(s: &str) -> RichText {
        let mut t = RichText { height: 2.0, ..RichText::new() };
        t.load(s, false);
        t
    }

    #[test]
    fn paragraphs_and_runs() {
        let t = load("ab{\\Lcd}e\\Pf");
        assert_eq!(t.paragraphs.len(), 2);
        let runs = &t.paragraphs[0].runs;
        assert_eq!(runs.len(), 3, "same-format text is one run");
        assert_eq!(runs[1].content, RunContent::Text("cd".into()));
        assert!(runs[1].format.underline);
        assert!(!runs[2].format.underline, "the brace level ended");
        assert_eq!(t.plain(), "abcde\nf");
    }

    #[test]
    fn heights_widths_and_fonts() {
        let t = load("\\H4;A\\H0.5x;B\\W0.8;\\fArial|b1|i0;C");
        let r = &t.paragraphs[0].runs;
        assert_eq!(r[0].format.size, 2.0, "absolute 4 over a height of 2");
        assert_eq!(r[1].format.size, 1.0);
        assert_eq!((r[2].format.font.as_str(), r[2].format.bold, r[2].format.width_factor), ("Arial", true, 0.8));
    }

    #[test]
    fn percent_codes_and_escapes() {
        let t = load("%%c50 %%d %%p1 %%% %%uu%%u %%065 \\U+00B0 a\\~b \\\\");
        assert_eq!(t.plain(), "\u{2205}50 ° ±1 % u A ° a\u{a0}b \\");
        assert!(t.paragraphs[0].runs.iter().any(|r| r.format.underline));
    }

    #[test]
    fn plain_text_keeps_backslashes_and_braces() {
        let mut t = RichText::new();
        t.load("C:\\dir {x}", true);
        assert_eq!(t.plain(), "C:\\dir {x}");
    }

    #[test]
    fn stacks_and_paragraph_format() {
        let t = load("\\pxqc,i1;1\\S1/2;\\S+0.1^ -0.2;");
        let p = &t.paragraphs[0];
        assert_eq!((p.format.align, p.format.indent_first), (1, 1.0));
        assert_eq!(p.runs[1].content, RunContent::Stack { top: "1".into(), bottom: "2".into(), kind: '/' });
        assert_eq!(p.runs[2].content, RunContent::Stack { top: "+0.1".into(), bottom: "-0.2".into(), kind: '^' });
    }

    #[test]
    fn codes_read_back_the_same() {
        for src in [
            "plain",
            "ab{\\Lcd}e\\Pf",
            "\\H4;A\\H0.5x;B\\W0.8;\\fArial|b1|i0;C",
            "\\pxqc,i1;1\\S1/2;\\S+0.1^ -0.2;",
            "a\\~b \\\\ \\{x\\} {\\C3;\\Q15;\\T1.2;\\A1;\\O\\Kz}",
        ] {
            let t = load(src);
            let mut back = RichText { height: 2.0, ..RichText::new() };
            back.load(&t.to_codes("romans"), false);
            assert_eq!(back.paragraphs, t.paragraphs, "{src} -> {}", t.to_codes("romans"));
        }
    }

    #[test]
    fn general_is_what_all_runs_share() {
        let t = load("{\\fArial;\\C1;a}{\\fArial;\\C2;b}");
        let g = t.general();
        assert_eq!((g.font.as_str(), g.color), ("Arial", -1));
    }

    #[test]
    fn typing_and_deleting() {
        let mut t = load("ab{\\C1;cd}");
        assert_eq!(t.count(), 4);
        // lo escrito tras "c" toma su color
        let i = t.type_text(3, "X", &CharFormat::default());
        assert_eq!(i, 4);
        assert_eq!(t.to_codes(""), "ab{\\C1;cXd}");
        // un párrafo nuevo, y luego unidos otra vez
        let i = t.type_paragraph(2);
        assert_eq!((i, t.paragraphs.len(), t.count()), (3, 2, 6));
        assert_eq!(t.plain(), "ab\ncXd");
        t.delete(2);
        assert_eq!(t.plain(), "abcXd");
        assert_eq!(t.paragraphs.len(), 1);
        // desde la nada: el formato de escritura
        let mut e = RichText::new();
        assert!(e.blank());
        let bold = CharFormat { bold: true, ..Default::default() };
        e.type_text(0, "hi", &bold);
        assert!(!e.blank() && e.general().bold);
        e.set_general("", false, true, false, false);
        let g = e.general();
        assert!(!g.bold && g.italic);
    }
}
