//! Force diagrams of an item (a beam span, a column): one plot per internal force, with every chosen load case overlapped and
//! the envelope behind them. Shared by sumi-dims and sumi-struct3d; it knows nothing of their models, only abscissae and values.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

/// One curve: the values of a load case at the abscissae of the plot.
pub struct Series<'a> {
    pub name: &'a str,
    pub color: Color32,
    pub y: &'a [f64],
    pub width: f32,
}

/// A reference curve with its own abscissae, drawn dashed over the cases (the resisting moment of the bars in place).
pub struct Line<'a> {
    pub name: &'a str,
    pub color: Color32,
    pub x: &'a [f64],
    pub y: &'a [f64],
}

/// A vertical mark at an abscissa with a short label (where a bar group stops).
pub struct Mark<'a> {
    pub x: f64,
    pub label: &'a str,
    pub color: Color32,
}

/// One plot.
pub struct Plot<'a> {
    pub title: &'a str,
    pub unit: &'a str,
    pub x: &'a [f64],
    pub series: Vec<Series<'a>>,
    /// Lowest and highest value at every abscissa, drawn as a band behind the curves.
    pub envelope: Option<(Vec<f64>, Vec<f64>)>,
    /// Positive values drawn downwards (the bending moment on the tension side).
    pub flip: bool,
    pub lines: Vec<Line<'a>>,
    pub marks: Vec<Mark<'a>>,
}

fn lerp(x: &[f64], y: &[f64], v: f64) -> f64 {
    for k in 1..x.len().min(y.len()) {
        if v <= x[k] {
            return y[k - 1] + (v - x[k - 1]) / (x[k] - x[k - 1]).max(1e-12) * (y[k] - y[k - 1]);
        }
    }
    y.last().copied().unwrap_or(0.0)
}

/// A colour for the i-th curve: distinct, readable on a dark and a light background.
pub fn palette(i: usize) -> Color32 {
    const P: [Color32; 10] = [
        Color32::from_rgb(230, 70, 60),
        Color32::from_rgb(70, 130, 230),
        Color32::from_rgb(60, 180, 90),
        Color32::from_rgb(230, 160, 40),
        Color32::from_rgb(170, 90, 200),
        Color32::from_rgb(40, 190, 200),
        Color32::from_rgb(210, 110, 150),
        Color32::from_rgb(140, 170, 50),
        Color32::from_rgb(120, 120, 230),
        Color32::from_rgb(200, 120, 70),
    ];
    P[i % P.len()]
}

/// Lowest and highest value of the curves at every abscissa.
pub fn envelope(curves: &[&[f64]]) -> Option<(Vec<f64>, Vec<f64>)> {
    let n = curves.first()?.len();
    let lo = (0..n).map(|k| curves.iter().map(|c| c[k]).fold(f64::INFINITY, f64::min)).collect();
    let hi = (0..n).map(|k| curves.iter().map(|c| c[k]).fold(f64::NEG_INFINITY, f64::max)).collect();
    Some((lo, hi))
}

fn fmt(v: f64) -> String {
    let a = v.abs();
    if a >= 1e9 {
        format!("{:.2}e9", v / 1e9)
    } else if a >= 1e6 {
        format!("{:.1}e6", v / 1e6)
    } else if a >= 1e3 {
        format!("{:.0}", v)
    } else {
        format!("{:.2}", v)
    }
}

/// Draws a plot; hovering shows the value of every curve at that abscissa. Returns the abscissa under the pointer.
pub fn plot(ui: &mut Ui, height: f32, p: &Plot) -> Option<f64> {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    let fg = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let area = Rect::from_min_max(Pos2::new(rect.left() + 54.0, rect.top() + 20.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0));
    painter.text(Pos2::new(rect.left() + 6.0, rect.top() + 3.0), Align2::LEFT_TOP, format!("{} [{}]", p.title, p.unit), FontId::proportional(12.0), fg);
    if p.x.len() < 2 {
        return None;
    }
    let (x0, x1) = (p.x[0], *p.x.last().unwrap());
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    let mut see = |v: f64| {
        lo = lo.min(v);
        hi = hi.max(v);
    };
    for s in &p.series {
        s.y.iter().for_each(|&v| see(v));
    }
    if let Some((l, h)) = &p.envelope {
        l.iter().chain(h).for_each(|&v| see(v));
    }
    for ln in &p.lines {
        ln.y.iter().for_each(|&v| see(v));
    }
    if hi - lo < 1e-9 {
        hi = lo + 1.0;
    }
    let pad = 0.08 * (hi - lo);
    let (lo, hi) = (if lo < 0.0 { lo - pad } else { lo }, if hi > 0.0 { hi + pad } else { hi });
    let sx = |x: f64| area.left() + ((x - x0) / (x1 - x0).max(1e-9)) as f32 * area.width();
    let sy = |v: f64| {
        let t = ((v - lo) / (hi - lo)) as f32;
        if p.flip {
            area.top() + t * area.height()
        } else {
            area.bottom() - t * area.height()
        }
    };
    // the zero line and the scale
    painter.line_segment([Pos2::new(area.left(), sy(0.0)), Pos2::new(area.right(), sy(0.0))], Stroke::new(1.0, weak));
    for (v, a) in [(hi, if p.flip { Align2::RIGHT_BOTTOM } else { Align2::RIGHT_TOP }), (lo, if p.flip { Align2::RIGHT_TOP } else { Align2::RIGHT_BOTTOM })] {
        if v != 0.0 {
            painter.text(Pos2::new(area.left() - 4.0, sy(v)), a, fmt(v), FontId::proportional(10.0), weak);
        }
    }
    painter.text(Pos2::new(area.left() - 4.0, sy(0.0)), Align2::RIGHT_CENTER, "0", FontId::proportional(10.0), weak);
    painter.text(Pos2::new(area.right(), area.bottom() + 2.0), Align2::RIGHT_BOTTOM, format!("{} .. {}", fmt(x0), fmt(x1)), FontId::proportional(10.0), weak);
    // the envelope as a band, one quad per interval
    if let Some((l, h)) = &p.envelope {
        let band = Color32::from_rgba_unmultiplied(150, 150, 150, 60);
        for k in 1..p.x.len().min(l.len()) {
            let q = vec![Pos2::new(sx(p.x[k - 1]), sy(h[k - 1])), Pos2::new(sx(p.x[k]), sy(h[k])), Pos2::new(sx(p.x[k]), sy(l[k])), Pos2::new(sx(p.x[k - 1]), sy(l[k - 1]))];
            painter.add(Shape::convex_polygon(q, band, Stroke::NONE));
        }
        for c in [l, h] {
            let pts: Vec<Pos2> = p.x.iter().zip(c).map(|(&x, &v)| Pos2::new(sx(x), sy(v))).collect();
            painter.add(Shape::line(pts, Stroke::new(1.5, fg)));
        }
    }
    for s in &p.series {
        let pts: Vec<Pos2> = p.x.iter().zip(s.y).map(|(&x, &v)| Pos2::new(sx(x), sy(v))).collect();
        painter.add(Shape::line(pts, Stroke::new(s.width, s.color)));
    }
    // reference curves, dashed
    for ln in &p.lines {
        let pts: Vec<Pos2> = ln.x.iter().zip(ln.y).map(|(&x, &v)| Pos2::new(sx(x), sy(v))).collect();
        painter.extend(Shape::dashed_line(&pts, Stroke::new(1.6, ln.color), 7.0, 4.0));
    }
    for m in &p.marks {
        if m.x < x0 || m.x > x1 {
            continue;
        }
        let px = sx(m.x);
        painter.extend(Shape::dashed_line(&[Pos2::new(px, area.top()), Pos2::new(px, area.bottom())], Stroke::new(1.0, m.color), 2.0, 3.0));
        painter.text(Pos2::new(px + 2.0, area.bottom() - 1.0), Align2::LEFT_BOTTOM, m.label, FontId::proportional(9.0), m.color);
    }
    // hover: the values of every curve at the abscissa
    let hover = resp.hover_pos().filter(|q| area.contains(*q));
    let at = hover.map(|q| x0 + ((q.x - area.left()) / area.width()) as f64 * (x1 - x0));
    if let (Some(q), Some(x)) = (hover, at) {
        painter.line_segment([Pos2::new(q.x, area.top()), Pos2::new(q.x, area.bottom())], Stroke::new(1.0, weak));
        let k = (1..p.x.len()).fold(0, |b, k| if (p.x[k] - x).abs() < (p.x[b] - x).abs() { k } else { b });
        let tip: Vec<String> = std::iter::once(format!("x = {}", fmt(p.x[k]))).chain(p.series.iter().map(|s| format!("{}: {}", s.name, fmt(s.y[k])))).chain(p.lines.iter().map(|l| format!("{}: {}", l.name, fmt(lerp(l.x, l.y, p.x[k]))))).collect();
        resp.on_hover_text(tip.join("\n"));
    }
    at
}
