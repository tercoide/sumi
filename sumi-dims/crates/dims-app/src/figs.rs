//! The figures of the window: a beam elevation, a slab plan and a column section, drawn at scale with the painter.

use dims_core::columns::ColumnDetail;
use dims_core::rebar::{stirrup_positions, BeamDetail, SlabDetail};
use dims_i18n::tr;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Stroke};

const CONCRETE: Color32 = Color32::from_gray(150);
const BAR: Color32 = Color32::from_rgb(230, 70, 60);
const TOP: Color32 = Color32::from_rgb(90, 140, 255);
const TIE: Color32 = Color32::from_rgb(80, 190, 90);
const MAG: Color32 = Color32::from_rgb(200, 90, 200);

/// Maps millimetres (y up) to the screen, fitted into a rectangle.
struct Cv<'a> {
    p: &'a Painter,
    o: Pos2,
    k: f32,
}

impl<'a> Cv<'a> {
    fn fit(p: &'a Painter, area: Rect, w: f64, h: f64) -> Cv<'a> {
        let area = area.shrink(28.0);
        let k = (area.width() / w.max(1.0) as f32).min(area.height() / h.max(1.0) as f32);
        let o = Pos2::new(area.center().x - w as f32 * k / 2.0, area.center().y + h as f32 * k / 2.0);
        Cv { p, o, k }
    }

    fn pt(&self, x: f64, y: f64) -> Pos2 {
        Pos2::new(self.o.x + x as f32 * self.k, self.o.y - y as f32 * self.k)
    }

    fn line(&self, a: (f64, f64), b: (f64, f64), s: Stroke) {
        self.p.line_segment([self.pt(a.0, a.1), self.pt(b.0, b.1)], s);
    }

    fn rect(&self, x: f64, y: f64, w: f64, h: f64, s: Stroke) {
        let (a, b, c, d) = ((x, y), (x + w, y), (x + w, y + h), (x, y + h));
        for (p, q) in [(a, b), (b, c), (c, d), (d, a)] {
            self.line(p, q, s);
        }
    }

    fn text(&self, x: f64, y: f64, align: Align2, s: &str, col: Color32) {
        self.p.text(self.pt(x, y), align, s, FontId::proportional(12.0), col);
    }
}

pub fn beam(ui: &mut egui::Ui, bd: &BeamDetail, cover: f64) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 260.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let cv = Cv::fit(&p, rect, bd.length, bd.h);
    let (l, h) = (bd.length, bd.h);
    cv.rect(0.0, 0.0, l, h, Stroke::new(1.5, CONCRETE));
    let dst = bd.stirrup_i.db.max(bd.stirrup_f.db).max(bd.stirrup_mid.db);
    for x in stirrup_positions(bd) {
        cv.line((x, cover), (x, h - cover), Stroke::new(1.0, TIE));
    }
    if let Some(b) = bd.bottom.as_ref().filter(|b| b.n > 0) {
        let y = cover + dst + b.db / 2.0;
        cv.line((cover, y), (l - cover, y), Stroke::new(2.5, BAR));
    }
    for (bars, from, len) in [(&bd.top_i, 0.0, bd.top_len_i), (&bd.top_f, l - bd.top_len_f, bd.top_len_f)] {
        if let Some(b) = bars.as_ref().filter(|b| b.n > 0) {
            let y = h - cover - dst - b.db / 2.0;
            cv.line((from.max(cover), y), ((from + len).min(l - cover), y), Stroke::new(2.5, TOP));
        }
    }
    let lab = |b: &Option<dims_core::rebar::Bars>| b.as_ref().map(|b| b.label()).filter(|s| !s.is_empty()).unwrap_or_else(|| "-".into());
    cv.text(l / 2.0, -20.0, Align2::CENTER_TOP, &tr!("bottom {}", lab(&bd.bottom)), BAR);
    cv.text(0.0, h + 20.0, Align2::LEFT_BOTTOM, &tr!("top {} for {:.0} mm", lab(&bd.top_i), bd.top_len_i), TOP);
    cv.text(l, h + 20.0, Align2::RIGHT_BOTTOM, &tr!("top {} for {:.0} mm", lab(&bd.top_f), bd.top_len_f), TOP);
}

pub fn slab(ui: &mut egui::Ui, s: &SlabDetail) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 360.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let (lx, lz) = (s.x.span, s.z.span);
    let cv = Cv::fit(&p, rect, lx, lz);
    cv.rect(0.0, 0.0, lx, lz, Stroke::new(1.5, CONCRETE));
    // bars of the x direction run along x, one per spacing across z
    let run = |bars: Option<dims_core::rebar::SlabBars>, from: f64, len: f64, along_x: bool, across: f64, col: Color32| {
        if let Some(b) = bars {
            let mut q = b.s / 2.0;
            while q < across {
                if along_x {
                    cv.line((from, q), (from + len, q), Stroke::new(1.0, col));
                } else {
                    cv.line((q, from), (q, from + len), Stroke::new(1.0, col));
                }
                q += b.s;
            }
        }
    };
    run(s.x.bottom, 20.0, lx - 40.0, true, lz, BAR);
    run(s.z.bottom, 20.0, lz - 40.0, false, lx, MAG);
    run(s.x.top_i, 0.0, s.x.ext_i, true, lz, TOP);
    run(s.x.top_f, lx - s.x.ext_f, s.x.ext_f, true, lz, TOP);
    run(s.z.top_i, 0.0, s.z.ext_i, false, lx, TOP);
    run(s.z.top_f, lz - s.z.ext_f, s.z.ext_f, false, lx, TOP);
}

pub fn column(ui: &mut egui::Ui, c: &ColumnDetail, cover: f64) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 300.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let cv = Cv::fit(&p, rect, c.dz, c.dy);
    let (hy, hz) = (c.dy / 2.0, c.dz / 2.0);
    cv.rect(0.0, 0.0, c.dz, c.dy, Stroke::new(1.5, CONCRETE));
    let t = c.ties.db;
    cv.rect(cover + t / 2.0, cover + t / 2.0, c.dz - 2.0 * cover - t, c.dy - 2.0 * cover - t, Stroke::new(1.5, TIE));
    let uniq = |v: Vec<f64>| {
        let mut u: Vec<f64> = vec![];
        for a in v {
            if !u.iter().any(|b| (a - b).abs() < 1e-6) {
                u.push(a);
            }
        }
        u.sort_by(|a, b| a.partial_cmp(b).unwrap());
        u
    };
    let zs = uniq(c.bars.iter().map(|b| b.1).collect());
    let ys = uniq(c.bars.iter().map(|b| b.0).collect());
    let (y0, y1, z0, z1) = (hy + ys[0], hy + ys[ys.len() - 1], hz + zs[0], hz + zs[zs.len() - 1]);
    for j in (2..zs.len().saturating_sub(1)).step_by(2) {
        cv.line((hz + zs[j], y0), (hz + zs[j], y1), Stroke::new(1.0, TIE));
    }
    for i in (2..ys.len().saturating_sub(1)).step_by(2) {
        cv.line((z0, hy + ys[i]), (z1, hy + ys[i]), Stroke::new(1.0, TIE));
    }
    for b in &c.bars {
        let centre = cv.pt(hz + b.1, hy + b.0);
        p.circle_filled(centre, (c.db / 2.0) as f32 * cv.k, BAR);
    }
}
