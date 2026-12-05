//! An MTEXT's strokes (LFF fonts) and filled letters (system TTF / OTF fonts): lines broken at the box, aligned,
//! each run's letters with its format (Gambas' `rtext.Build`, `Measure`, `DrawRun` and `glx.DrawTextPoly`).
//! A font name that is one of the LFF fonts draws strokes; else a system font of that name draws filled letters
//! (Gambas draws those in LFF, except in its own 3D text); else the style's font, else romans.
//!
//! The text is cut into pieces (runs, or words and spaces when the box wraps), measured, broken into lines,
//! stacked from the top (1.6667 text heights between baselines), aligned by the attachment point and each
//! paragraph's alignment, then turned and moved to the insertion point.

use glam::DVec2;

use crate::entity::MText;
use crate::lff::{self, Font, LETTER_SPACING, SCALE, WORD_SPACING};
use crate::ttf::{self, TtfFont};
use crate::text::{CharFormat, ParagraphFormat, RichText, RunContent, TextFrame};

/// Between baselines, in line heights (as AutoCAD).
const LINE_SPACING: f64 = 1.6667;
/// Size of a fraction's numbers.
const STACK_SCALE: f64 = 0.7;
/// Bold is drawn again this much to the right, in text heights.
const BOLD_OFFSET: f64 = 0.04;
/// Italic adds this oblique, in degrees.
const ITALIC: f64 = 15.0;

/// A font of either kind.
#[derive(Clone, Copy)]
pub enum FontRef {
    Lff(&'static Font),
    Ttf(&'static TtfFont),
}

/// What a text draws: strokes, and letters to fill (each letter's contours, a hole inside its outline).
#[derive(Debug, Clone, Default)]
pub struct TextShapes {
    pub strokes: Vec<Vec<DVec2>>,
    pub letters: Vec<Vec<Vec<DVec2>>>,
}

impl TextShapes {
    fn points_mut(&mut self) -> impl Iterator<Item = &mut DVec2> {
        self.strokes.iter_mut().flatten().chain(self.letters.iter_mut().flatten().flatten())
    }
}

fn one_font(name: &str) -> Option<FontRef> {
    let stem = name.trim().rsplit(['/', '\\']).next().unwrap_or("");
    let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s).to_lowercase();
    if stem.is_empty() {
        return None;
    }
    lff::font(&stem).map(FontRef::Lff).or_else(|| ttf::font(name).map(FontRef::Ttf))
}

/// The font a name resolves to: an LFF font of that name (path and extension aside), else a system font of that
/// name, else `default`, else romans.
pub fn resolve_font(name: &str, default: &str) -> FontRef {
    one_font(name).or_else(|| one_font(default)).unwrap_or_else(|| FontRef::Lff(lff::font("romans").expect("romans is built in")))
}

enum PieceKind {
    Text(String),
    Stack { top: String, bottom: String, kind: char },
    /// The end of a paragraph, with its format
    End(ParagraphFormat),
}

struct Piece<'a> {
    format: &'a CharFormat,
    kind: PieceKind,
    width: f64,
    /// Its first position in the text (`RichText::count`'s positions)
    start: usize,
}

impl Piece<'_> {
    fn is_space(&self) -> bool {
        matches!(&self.kind, PieceKind::Text(t) if t.trim_matches(' ').is_empty())
    }
}

/// Text sizes and fonts while laying out.
struct Metrics<'a> {
    height: f64,
    width_scale: f64,
    style_font: &'a str,
}

impl Metrics<'_> {
    fn char_height(&self, f: &CharFormat) -> f64 {
        f.size * self.height
    }

    fn font(&self, f: &CharFormat) -> FontRef {
        if f.font.is_empty() {
            resolve_font(self.style_font, "romans")
        } else {
            resolve_font(&f.font, self.style_font)
        }
    }

    /// How far a string advances (`glx.TextAdvance`), with a space as the word spacing.
    fn advance(&self, text: &str, h: f64, f: &CharFormat) -> f64 {
        let font = match self.font(f) {
            FontRef::Lff(font) => font,
            FontRef::Ttf(font) => {
                let x: f64 = text.chars().map(|c| font.glyph(c).advance).sum();
                return x * h * f.tracking * f.width_factor * self.width_scale;
            }
        };
        let mut x = 0.0;
        for c in text.chars() {
            if c == ' ' || c == '\u{a0}' {
                x += WORD_SPACING;
                continue;
            }
            if let Some(g) = lff::glyph(font, c as u32) {
                x += g.x_max + LETTER_SPACING + (f.tracking - 1.0) * WORD_SPACING / 3.0;
            }
        }
        x * h * SCALE * f.width_factor * self.width_scale
    }

    fn measure(&self, p: &Piece) -> f64 {
        let h = self.char_height(p.format);
        match &p.kind {
            PieceKind::End(_) => 0.0,
            PieceKind::Text(t) => {
                let w = self.advance(t, h, p.format);
                if p.format.bold && !p.is_space() { w + h * BOLD_OFFSET } else { w }
            }
            PieceKind::Stack { top, bottom, kind } => {
                let hs = h * STACK_SCALE;
                let (wt, wb) = (self.advance(top, hs, p.format), self.advance(bottom, hs, p.format));
                if *kind == '#' { wt + wb + h * 0.5 } else { wt.max(wb) + h * 0.1 }
            }
        }
    }

    /// A string's strokes with its baseline start at `at` (`glx.DrawTextPoly`): scaled, sheared for the oblique.
    fn glyphs(&self, text: &str, h: f64, f: &CharFormat, at: DVec2, out: &mut TextShapes) {
        let oblique = f.oblique.to_degrees() + if f.italic { ITALIC } else { 0.0 };
        let shear = oblique.to_radians().sin();
        let bold = if f.bold { Some(h * BOLD_OFFSET) } else { None };
        let font = match self.font(f) {
            FontRef::Lff(font) => font,
            FontRef::Ttf(font) => {
                // filled letters: "H" heights scaled to the text height
                let sx = h * f.width_factor * self.width_scale;
                let mut x = 0.0;
                for c in text.chars() {
                    let g = font.glyph(c);
                    let letter: Vec<Vec<DVec2>> = g
                        .contours
                        .iter()
                        .map(|k| {
                            k.iter()
                                .map(|p| {
                                    let q = DVec2::new(p.x * sx + x, p.y * h);
                                    at + DVec2::new(q.x + q.y * shear, q.y)
                                })
                                .collect()
                        })
                        .collect();
                    if !letter.is_empty() {
                        if let Some(dx) = bold {
                            out.letters.push(letter.iter().map(|k| k.iter().map(|p| *p + DVec2::new(dx, 0.0)).collect()).collect());
                        }
                        out.letters.push(letter);
                    }
                    x += g.advance * sx * f.tracking;
                }
                return;
            }
        };
        let (sx, sy) = (h * SCALE * f.width_factor * self.width_scale, h * SCALE);
        let out = &mut out.strokes;
        let mut x = 0.0;
        for c in text.chars() {
            if c == ' ' || c == '\u{a0}' {
                x += WORD_SPACING;
                continue;
            }
            let Some(g) = lff::glyph(font, c as u32) else { continue };
            for s in &g.strokes {
                let pts: Vec<DVec2> = s
                    .iter()
                    .map(|p| {
                        let q = DVec2::new((p.x + x) * sx, p.y * sy);
                        at + DVec2::new(q.x + q.y * shear, q.y)
                    })
                    .collect();
                if let Some(dx) = bold {
                    out.push(pts.iter().map(|p| *p + DVec2::new(dx, 0.0)).collect());
                }
                out.push(pts);
            }
            x += g.x_max + LETTER_SPACING + (f.tracking - 1.0) * WORD_SPACING / 3.0;
        }
    }
}

/// The pieces of the text: each run, cut into words and spaces when lines may break, and each paragraph's end.
fn pieces(t: &RichText, words: bool) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut start = 0;
    for p in &t.paragraphs {
        for r in &p.runs {
            match &r.content {
                RunContent::Text(text) => {
                    if !words {
                        out.push(Piece { format: &r.format, kind: PieceKind::Text(text.clone()), width: 0.0, start });
                        start += text.chars().count();
                        continue;
                    }
                    let mut cur = String::new();
                    for c in text.chars() {
                        if !cur.is_empty() && (c == ' ') != cur.ends_with(' ') {
                            let n = cur.chars().count();
                            out.push(Piece { format: &r.format, kind: PieceKind::Text(std::mem::take(&mut cur)), width: 0.0, start });
                            start += n;
                        }
                        cur.push(c);
                    }
                    if !cur.is_empty() {
                        let n = cur.chars().count();
                        out.push(Piece { format: &r.format, kind: PieceKind::Text(cur), width: 0.0, start });
                        start += n;
                    }
                }
                RunContent::Stack { top, bottom, kind } => {
                    out.push(Piece { format: &r.format, kind: PieceKind::Stack { top: top.clone(), bottom: bottom.clone(), kind: *kind }, width: 0.0, start });
                    start += 1;
                }
            }
        }
        let format = p.runs.last().map(|r| &r.format);
        static DEFAULT: std::sync::OnceLock<CharFormat> = std::sync::OnceLock::new();
        out.push(Piece { format: format.unwrap_or_else(|| DEFAULT.get_or_init(CharFormat::default)), kind: PieceKind::End(p.format.clone()), width: 0.0, start });
        start += 1;
    }
    out
}

/// One laid-out line: which pieces, its width and height, whether it starts or ends its paragraph.
struct Line {
    from: usize,
    to: usize,
    /// Where it ends with its trailing spaces (and its paragraph's end, on a paragraph's last line)
    end: usize,
    par: usize,
    first: bool,
    last: bool,
    width: f64,
    height: f64,
}

/// Where a caret is in the MTEXT's own frame: its foot (on the baseline) and the line's height.
type CaretAt = Option<(DVec2, f64)>;

/// The text's strokes in the MTEXT's own frame, before turning; the first line's width; where the caret at
/// position `caret` is.
fn build(t: &RichText, m: &Metrics, box_width: f64, attach_col: i32, caret: Option<usize>) -> (TextShapes, f64, CaretAt) {
    let wrap = box_width > 0.0;
    let mut ps = pieces(t, wrap);
    // the text of each piece as it was (a broken line's leading spaces are emptied), for the caret
    let texts: Vec<String> = ps.iter().map(|p| if let PieceKind::Text(s) = &p.kind { s.clone() } else { String::new() }).collect();
    for p in ps.iter_mut() {
        p.width = m.measure(p);
    }
    let par_of = |i: usize, ps: &[Piece]| (i..ps.len()).find(|&j| matches!(ps[j].kind, PieceKind::End(_))).unwrap_or(ps.len() - 1);
    let par_format = |i: usize, ps: &[Piece]| match &ps[par_of(i, ps)].kind {
        PieceKind::End(f) => f.clone(),
        _ => ParagraphFormat::default(),
    };

    // lines
    let mut lines: Vec<Line> = Vec::new();
    let (mut from, mut w, mut first) = (0, 0.0, true);
    for i in 0..ps.len() {
        if matches!(ps[i].kind, PieceKind::End(_)) {
            lines.push(Line { from, to: i, end: i + 1, par: i, first, last: true, width: 0.0, height: 0.0 });
            from = i + 1;
            w = 0.0;
            first = true;
            continue;
        }
        // a broken line doesn't start with spaces
        if w == 0.0 && !first && ps[i].is_space() {
            ps[i].kind = PieceKind::Text(String::new());
            ps[i].width = 0.0;
            continue;
        }
        if wrap && w > 0.0 && !ps[i].is_space() {
            let pf = par_format(i, &ps);
            let avail = box_width - (pf.indent_left + pf.indent_right + if first { pf.indent_first } else { 0.0 }) * t.height;
            if w + ps[i].width > avail {
                lines.push(Line { from, to: i, end: i, par: par_of(i, &ps), first, last: false, width: 0.0, height: 0.0 });
                from = i;
                w = 0.0;
                first = false;
            }
        }
        w += ps[i].width;
    }
    // widths and heights without trailing spaces
    let mut bases = Vec::new();
    for (n, l) in lines.iter_mut().enumerate() {
        while l.to > l.from && ps[l.to - 1].is_space() {
            l.to -= 1;
        }
        l.width = ps[l.from..l.to].iter().map(|p| p.width).sum();
        l.height = ps[l.from..l.to].iter().map(|p| m.char_height(p.format)).fold(0.0, f64::max);
        if l.height == 0.0 {
            l.height = m.char_height(ps[l.par].format);
        }
        let base = if n == 0 { -l.height } else { bases[n - 1] - l.height * LINE_SPACING };
        bases.push(base);
    }
    let total = -bases.last().copied().unwrap_or(0.0);
    let box_w = if wrap {
        box_width
    } else {
        lines
            .iter()
            .map(|l| {
                let pf = par_format(l.par, &ps);
                l.width + (pf.indent_left + pf.indent_right + if l.first { pf.indent_first } else { 0.0 }) * t.height
            })
            .fold(0.0, f64::max)
    };
    let left = -box_w * attach_col as f64 / 2.0;
    let dy = match t.attach_row {
        0 => 0.0,
        1 => total / 2.0,
        _ => total,
    };

    let mut out = TextShapes::default();
    let mut caret_at = None;
    for (n, l) in lines.iter().enumerate() {
        let pf = par_format(l.par, &ps);
        let align = if pf.align < 0 { attach_col } else { pf.align };
        let ind_l = (pf.indent_left + if l.first { pf.indent_first } else { 0.0 }) * t.height;
        let avail = box_w - ind_l - pf.indent_right * t.height;
        let mut x = left + ind_l;
        let mut extra = 0.0;
        match align {
            1 => x += (avail - l.width) / 2.0,
            2 => x += avail - l.width,
            3 if !l.last => {
                let spaces = ps[l.from..l.to].iter().filter(|p| p.is_space() && p.width > 0.0).count();
                if spaces > 0 {
                    extra = (avail - l.width) / spaces as f64;
                }
            }
            _ => {}
        }
        for (k, p) in ps.iter().enumerate().take(l.end).skip(l.from) {
            if let (Some(c), None) = (caret, caret_at) {
                let len = if let PieceKind::Text(_) = p.kind { texts[k].chars().count() } else { 1 };
                if c >= p.start && c < p.start + len {
                    let before: String = texts[k].chars().take(c - p.start).collect();
                    let dx = if p.width > 0.0 { m.advance(&before, m.char_height(p.format), p.format) } else { 0.0 };
                    caret_at = Some((DVec2::new(x + dx, bases[n] + dy), l.height));
                }
            }
            if k < l.to {
                draw_piece(p, m, x, bases[n] + dy, l.height, &mut out);
            }
            x += p.width;
            if extra > 0.0 && p.is_space() && p.width > 0.0 {
                x += extra;
            }
        }
    }
    (out, lines.first().map_or(0.0, |l| l.width), caret_at)
}

/// One piece with its baseline at `base` (`DrawRun`).
fn draw_piece(p: &Piece, m: &Metrics, x: f64, base: f64, line_h: f64, out: &mut TextShapes) {
    let f = p.format;
    let h = m.char_height(f);
    let mut y = base;
    if h < line_h {
        match f.valign {
            1 => y += (line_h - h) / 2.0,
            2 => y += line_h - h,
            _ => {}
        }
    }
    match &p.kind {
        PieceKind::End(_) => return,
        PieceKind::Text(t) => {
            if !t.trim().is_empty() {
                m.glyphs(t, h, f, DVec2::new(x, y), out);
            }
        }
        PieceKind::Stack { top, bottom, kind } => {
            let hs = h * STACK_SCALE;
            let (wt, wb) = (m.advance(top, hs, f), m.advance(bottom, hs, f));
            match kind {
                '#' => {
                    m.glyphs(top, hs, f, DVec2::new(x, y + h * 0.45), out);
                    out.strokes.push(vec![DVec2::new(x + wt + h * 0.05, y - h * 0.15), DVec2::new(x + wt + h * 0.45, y + h * 1.15)]);
                    m.glyphs(bottom, hs, f, DVec2::new(x + wt + h * 0.5, y - h * 0.15), out);
                }
                '/' => {
                    let w = wt.max(wb);
                    m.glyphs(top, hs, f, DVec2::new(x + h * 0.05 + (w - wt) / 2.0, y + h * 0.65), out);
                    m.glyphs(bottom, hs, f, DVec2::new(x + h * 0.05 + (w - wb) / 2.0, y - h * 0.35), out);
                    out.strokes.push(vec![DVec2::new(x, y + h * 0.5), DVec2::new(x + w + h * 0.1, y + h * 0.5)]);
                }
                _ => {
                    m.glyphs(top, hs, f, DVec2::new(x + h * 0.05, y + h * 0.6), out);
                    m.glyphs(bottom, hs, f, DVec2::new(x + h * 0.05, y - h * 0.3), out);
                }
            }
        }
    }
    let line = |yy: f64| vec![DVec2::new(x, yy), DVec2::new(x + p.width, yy)];
    if f.underline {
        out.strokes.push(line(y - h * 0.2));
    }
    if f.overline {
        out.strokes.push(line(y + h * 1.2));
    }
    if f.strike {
        out.strokes.push(line(y + h * 0.45));
    }
}

/// What the MTEXT draws, in world coordinates. `style_font` is its text style's font (file name or font name).
pub fn mtext_shapes(mt: &MText, style_font: &str) -> TextShapes {
    layout(mt, style_font, None).0
}

/// Where the caret before position `caret` is drawn: a segment from below the baseline to the line's top, in
/// world coordinates (Gambas' `rtext.Caret`).
pub fn mtext_caret(mt: &MText, style_font: &str, caret: usize) -> Option<[DVec2; 2]> {
    let (_, at) = layout(mt, style_font, Some(caret));
    at
}

fn layout(mt: &MText, style_font: &str, caret: Option<usize>) -> (TextShapes, Option<[DVec2; 2]>) {
    let t = &mt.content;
    let at = mt.at.truncate();
    let mut m = Metrics { height: t.height, width_scale: 1.0, style_font };
    let (box_width, col, mut angle) = match t.frame {
        TextFrame::Box { width } => (width, t.attach_col, t.rotation),
        TextFrame::Free => (0.0, t.attach_col, t.rotation),
        // Fit and Aligned go from the insertion point to `end`, from the left
        TextFrame::Fit { end } | TextFrame::Aligned { end } => {
            let d = end.truncate() - at;
            (0.0, 0, if d.length() > 0.0 { d.y.atan2(d.x) } else { t.rotation })
        }
    };
    let (mut shapes, first_width, mut caret_at) = build(t, &m, box_width, col, caret);
    if let TextFrame::Fit { end } | TextFrame::Aligned { end } = t.frame {
        let dist = (end.truncate() - at).length();
        if dist > 0.0 && first_width > 0.0 {
            match t.frame {
                TextFrame::Fit { .. } => m.width_scale = dist / first_width,
                _ => m.height *= dist / first_width,
            }
            (shapes, _, caret_at) = build(t, &m, 0.0, 0, caret);
        }
    } else if angle.is_nan() {
        angle = 0.0;
    }
    let (s, c) = angle.sin_cos();
    let world = |p: DVec2| at + DVec2::new(p.x * c - p.y * s, p.x * s + p.y * c);
    for p in shapes.points_mut() {
        *p = world(*p);
    }
    let caret = caret_at.map(|(foot, h)| [world(foot - DVec2::new(0.0, h * 0.25)), world(foot + DVec2::new(0.0, h * 1.1))]);
    (shapes, caret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::RichText;

    fn mtext(text: &str, attach: i32) -> MText {
        let mut t = RichText { height: 2.0, ..RichText::new() };
        t.set_attachment(attach);
        t.load(text, false);
        MText { at: glam::DVec3::ZERO, content: t }
    }

    fn strokes_of(m: &MText, font: &str) -> Vec<Vec<DVec2>> {
        mtext_shapes(m, font).strokes
    }

    fn bounds(s: &[Vec<DVec2>]) -> (DVec2, DVec2) {
        let pts = s.iter().flatten();
        pts.fold((DVec2::MAX, DVec2::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
    }

    #[test]
    fn letters_sit_on_the_baseline_of_the_attachment() {
        // bottom left: the last baseline at the insertion point, capitals 2 high
        let (lo, hi) = bounds(&strokes_of(&mtext("HI", 7), "romans"));
        assert!(lo.y.abs() < 1e-9 && (hi.y - 2.0).abs() < 0.05, "{lo} {hi}");
        assert!(lo.x >= 0.0);
        // top right: everything below and to the left of it (romans' capitals are 9 units, 1.0125 heights)
        let (_, hi) = bounds(&strokes_of(&mtext("HI", 3), "romans"));
        assert!(hi.x <= 1e-9 && hi.y <= 0.03, "{hi}");
    }

    #[test]
    fn paragraphs_stack_downwards() {
        let one = bounds(&strokes_of(&mtext("H", 1), "romans"));
        let two = bounds(&strokes_of(&mtext("H\\PH", 1), "romans"));
        // the second line's baseline 1.6667 heights below the first
        assert!((one.0.y - two.0.y - 2.0 * LINE_SPACING).abs() < 1e-6, "{one:?} {two:?}");
    }

    #[test]
    fn a_box_breaks_lines() {
        let mut m = mtext("aaa bbb ccc ddd", 1);
        let free = bounds(&strokes_of(&m, "romans"));
        m.content.frame = TextFrame::Box { width: 6.0 };
        let boxed = bounds(&strokes_of(&m, "romans"));
        assert!(boxed.1.x - boxed.0.x <= 6.0 + 1e-9 && boxed.0.y < free.0.y);
    }

    #[test]
    fn the_caret_follows_the_text() {
        let m = mtext("ab\\Pcd", 1);
        let c = |i| mtext_caret(&m, "romans", i).unwrap();
        // before "a": at the insertion point's left, on the first line
        let [foot, _] = c(0);
        assert!(foot.x.abs() < 1e-9);
        // after "b" (the paragraph's end) further right, on the same line
        let [end, _] = c(2);
        assert!(end.x > 0.5 && (end.y - foot.y).abs() < 1e-9);
        // "c" starts the next line, lower
        let [next, _] = c(3);
        assert!(next.x.abs() < 1e-9 && next.y < foot.y - 2.0);
        // the end of the text
        assert!(c(5)[0].x > 0.5);
        assert!(mtext_caret(&m, "romans", 6).is_none());
    }
}
