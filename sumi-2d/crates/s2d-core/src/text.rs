//! MTEXT content: paragraphs of runs, each run a stretch of text (or a stacked fraction) with one format.
//!
//! Gambas' `rtext` keeps one record per character, each with the whole format, a paragraph "character" between
//! paragraphs, and works out the common format afterwards (`FindGeneral`). Here paragraphs are explicit, text
//! with the same format is one run, and the common format is computed when asked (`general`). The meaning of
//! every code is Gambas' (`rtext.Load`).

use std::f64::consts::PI;

/// The MTEXT's text and its layout data (what the entity has besides its insertion point).
#[derive(Debug, Clone, PartialEq)]
pub struct RichText {
    pub paragraphs: Vec<Paragraph>,
    /// Text style name (lower case)
    pub style: String,
    /// Height of the capitals (DXF 40)
    pub height: f64,
    pub rotation: f64,
    /// Where the insertion point is: row 0 top, 1 middle, 2 bottom (the last line's baseline); column 0 left,
    /// 1 center, 2 right (DXF 71 = row × 3 + column + 1)
    pub attach_row: i32,
    pub attach_col: i32,
    pub frame: TextFrame,
    /// DXF 72: 1 left to right, 3 top to bottom, 5 by style
    pub draw_direction: i32,
    /// DXF 44
    pub line_spacing: f64,
    /// DXF 90: 0 none, 1 colour, 2 window colour
    pub background_fill: i32,
    pub background_color: i32,
}

/// How the text is fitted.
#[derive(Debug, Clone, PartialEq)]
pub enum TextFrame {
    /// No box: lines break only at paragraphs
    Free,
    /// A box this wide (DXF 41): lines wrap inside it
    Box { width: f64 },
    /// A DXF TEXT fitted from the insertion point to `end` by stretching its width (TEXT justification 5)
    Fit { end: glam::DVec3 },
    /// The same by changing its height (TEXT justification 3)
    Aligned { end: glam::DVec3 },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Paragraph {
    pub format: ParagraphFormat,
    pub runs: Vec<Run>,
}

/// `\p`: the format a paragraph has at its end.
#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphFormat {
    /// -1 by the insertion point, 0 left, 1 center, 2 right, 3 justified
    pub align: i32,
    /// Indents, in text heights
    pub indent_first: f64,
    pub indent_left: f64,
    pub indent_right: f64,
}

impl Default for ParagraphFormat {
    fn default() -> Self {
        ParagraphFormat { align: -1, indent_first: 0.0, indent_left: 0.0, indent_right: 0.0 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub format: CharFormat,
    pub content: RunContent,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunContent {
    /// `\~` (a space that doesn't break the line) is U+00A0
    Text(String),
    /// `\S`: a stacked fraction; `kind` is '/', '#' or '^'
    Stack { top: String, bottom: String, kind: char },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CharFormat {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub overline: bool,
    pub strike: bool,
    /// Colour index; -1 = the entity's
    pub color: i32,
    /// Height relative to the text's
    pub size: f64,
    /// As it comes in `\f`; "" = the style's
    pub font: String,
    pub width_factor: f64,
    /// Radians
    pub oblique: f64,
    pub tracking: f64,
    /// `\A`: 0 bottom, 1 center, 2 top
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

/// What all the text has in common (Gambas' `FindGeneral`): what the properties dialog shows for the whole text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct General {
    /// "" if the runs differ
    pub font: String,
    /// -1 if the runs differ
    pub color: i32,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
}

impl RichText {
    /// An empty text with the DXF defaults.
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

    /// Sets the attachment from DXF 71 (1..9; anything else is 1).
    pub fn set_attachment(&mut self, code: i32) {
        let code = if (1..=9).contains(&code) { code } else { 1 };
        self.attach_row = (code - 1) / 3;
        self.attach_col = (code - 1) % 3;
    }

    pub fn attachment(&self) -> i32 {
        self.attach_row.min(2) * 3 + self.attach_col + 1
    }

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

    /// The text without codes, paragraphs joined by '\n' (what a search or the assistant reads).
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

    /// Multiplies every run's width factor and adds to its oblique angle (a DXF TEXT's 41 and 51).
    pub fn scale_chars(&mut self, width_factor: f64, oblique: f64) {
        for r in self.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
            r.format.width_factor *= width_factor;
            r.format.oblique += oblique;
        }
    }

    /// Reads an MTEXT string with its format codes. `plain`: a DXF TEXT, which only has `%%` codes. Absolute
    /// `\H` heights are kept relative to `self.height`, so set it first.
    pub fn load(&mut self, text: &str, plain: bool) {
        self.paragraphs = Parser::new(self.height, plain).parse(text);
    }
}

impl RichText {
    /// The text with its format codes, for an MTEXT's 1 / 3 (Gambas' `GetDxfMtextCodes`). Each run that isn't
    /// in the default format goes in braces with the codes that differ; `style_font` names the font when a run
    /// is bold or italic without one of its own. Reading the result gives this text again.
    pub fn to_codes(&self, style_font: &str) -> String {
        let mut out = String::new();
        let mut par = ParagraphFormat::default();
        for (n, p) in self.paragraphs.iter().enumerate() {
            if n > 0 {
                out.push_str("\\P");
            }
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

/// The codes of what a run's format changes from the default.
/// One position of the text as the editor sees it (Gambas' `rtext` records): a character, a fraction, or the end
/// of a paragraph (with that paragraph's format).
#[derive(Debug, Clone, PartialEq)]
enum Item {
    Char(char, CharFormat),
    Stack(Run),
    Break(ParagraphFormat),
}

/// Editing in the drawing (Gambas' `rtext.TypeText`, `TypeParagraph`, `Delete`, `SetGeneral`): positions count the
/// characters, each fraction as one and each paragraph's end as one; the caret at `i` is before position `i`.
impl RichText {
    /// How many positions: where the caret can go is 0 to this.
    pub fn count(&self) -> usize {
        let chars: usize = self.paragraphs.iter().flat_map(|p| &p.runs).map(run_len).sum();
        chars + self.paragraphs.len().saturating_sub(1)
    }

    /// Nothing that shows: only spaces, or nothing (an empty text isn't kept).
    pub fn blank(&self) -> bool {
        self.paragraphs.iter().flat_map(|p| &p.runs).all(|r| matches!(&r.content, RunContent::Text(t) if t.trim().is_empty()))
    }

    /// Writes `s` at `i` with the format there (the character before, else the one after, else `typing`);
    /// returns the position after it.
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

    /// A new paragraph at `i`, with the format of the one it is cut from; returns the position after it.
    pub fn type_paragraph(&mut self, i: usize) -> usize {
        let (mut items, last) = self.items();
        let i = i.min(items.len());
        let format = items[i..].iter().find_map(|x| if let Item::Break(f) = x { Some(f.clone()) } else { None }).unwrap_or_else(|| last.clone());
        items.insert(i, Item::Break(format));
        self.set_items(items, last);
        i + 1
    }

    /// Deletes position `i` (a paragraph's end joins it to the next).
    pub fn delete(&mut self, i: usize) {
        let (mut items, last) = self.items();
        if i < items.len() {
            items.remove(i);
            self.set_items(items, last);
        }
    }

    /// Deletes positions `a` to `b` (not including `b`).
    pub fn delete_range(&mut self, a: usize, b: usize) {
        let (mut items, last) = self.items();
        let b = b.min(items.len());
        if a < b {
            items.drain(a..b);
            self.set_items(items, last);
        }
    }

    /// The formats of the characters (and fractions) in positions `a` to `b`, paragraph ends left out.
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

    /// Changes the format of the characters in positions `a` to `b` (a part of the text, not all of it).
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

    /// The text in positions `a` to `b` becomes a stacked fraction: "1/2" (or "1#2", "1^2") has 1 above and 2
    /// below. Returns the position after it, or None if the text there has no such sign (or has a paragraph).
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

    /// Changes the common format, and with it each run's (what the text bar chooses): a run with the old common
    /// font takes the new one; bold, italic, strike and underline that change change in every run.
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

    /// The positions, and the last paragraph's format (it has no end of its own).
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

    /// The paragraphs again from positions: characters of the same format in a row are one run.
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

/// A run's positions: its characters, or 1 for a fraction.
fn run_len(r: &Run) -> usize {
    match &r.content {
        RunContent::Text(t) => t.chars().count(),
        RunContent::Stack { .. } => 1,
    }
}

/// The format to write with at `i` (Gambas' `TypingFormat`): the character before, else the first one, else
/// `typing`.
fn typing_format(items: &[Item], i: usize, typing: &CharFormat) -> CharFormat {
    let fmt = |x: &Item| match x {
        Item::Char(_, f) => Some(f.clone()),
        Item::Stack(r) => Some(r.format.clone()),
        Item::Break(_) => None,
    };
    items[..i].iter().rev().find_map(fmt).or_else(|| items.iter().find_map(fmt)).unwrap_or_else(|| typing.clone())
}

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

/// A number as short as it can be written exactly.
fn num(x: f64) -> String {
    format!("{x}")
}

impl Default for RichText {
    fn default() -> Self {
        RichText::new()
    }
}

/// The state while reading the codes: the current formats, the text not yet put in a run, and `{ }` levels.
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

    /// The text read so far becomes a run with the current format (joined to the last one if it is the same).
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

    fn end_paragraph(&mut self) {
        self.flush();
        let runs = std::mem::take(&mut self.runs);
        self.done.push(Paragraph { format: self.paragraph.clone(), runs });
    }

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
                // a tab in caret notation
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

    /// `%%d`, `%%p`, `%%c`, `%%%`, `%%u` / `%%o` / `%%k` (toggles), `%%nnn` (a character by its decimal code).
    /// `i` is just after the `%%`; returns where reading goes on.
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
                // up to three digits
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

    /// A code after `\`; `i` is just after the backslash. Returns where reading goes on.
    fn backslash_code(&mut self, chars: &[char], i: usize) -> usize {
        let Some(&code) = chars.get(i) else { return i };
        match code {
            // new paragraph (X: in dimensions, N: a new column)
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
            // \M+nXXXX, multibyte: not supported, skipped
            'M' => return i + 7,
            _ => {
                // codes with a value end at the next ';' (without one the code is ignored)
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

    fn value_code(&mut self, code: char, arg: &str) {
        let f = &mut self.format;
        match code {
            // absolute or relative; kept relative to the text's height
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
                // \fArial|b1|i0|c0|p34;  or  \Fromans;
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
            // \c (true colour) and unknown codes: their value is skipped
            _ => {}
        }
    }

    /// `\pxqc;`  `\pi-3,l3,t3;`  `\pxql,i1,l2;` (indents in text heights)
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

/// `\S1/2;`  `\S1#4;`  `\S+0.1^ -0.2;` (a `\` escapes the next character)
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

fn unescape(s: &str) -> String {
    s.replace("\\/", "/").replace("\\#", "#").replace("\\^", "^")
}

/// "2" absolute, "0.5x" relative to the current value; zero or negative keeps the current value.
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
        // typed after "c" takes its colour
        let i = t.type_text(3, "X", &CharFormat::default());
        assert_eq!(i, 4);
        assert_eq!(t.to_codes(""), "ab{\\C1;cXd}");
        // a new paragraph, then joined again
        let i = t.type_paragraph(2);
        assert_eq!((i, t.paragraphs.len(), t.count()), (3, 2, 6));
        assert_eq!(t.plain(), "ab\ncXd");
        t.delete(2);
        assert_eq!(t.plain(), "abcXd");
        assert_eq!(t.paragraphs.len(), 1);
        // from nothing: the typing format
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
