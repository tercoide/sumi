//! Drawings of the results, 1:1 in millimetres, one under another on a single sheet: each function draws at the
//! given origin (`x`, top `y`), going down, and returns the height it used.

use crate::code::CodeSet;
use crate::dxf::*;
use crate::joints::{BasePlate, EndPlate, ISection, Plate, ShearTab};
use crate::columns::ColumnDetail;
use crate::rebar::{BeamDetail, Bars, SlabDetail, SlabDirDetail};
use crate::steel::Joints;

const GAP: f64 = 500.0;

fn title(d: &mut Dxf, x: f64, y: f64, s: &str) {
    d.layer("TEXT", WHITE);
    d.text(x, y - 60.0, 50.0, s);
}

/// Positions of `n` bars across the inside width of a section, in one layer at height `y`.
fn bar_row(x0: f64, x1: f64, n: u32) -> Vec<f64> {
    match n {
        0 => vec![],
        1 => vec![(x0 + x1) / 2.0],
        _ => (0..n).map(|i| x0 + (x1 - x0) * i as f64 / (n - 1) as f64).collect(),
    }
}

/// Cross-section of a beam with stirrup and the given bars at the bottom or at the top.
fn section(d: &mut Dxf, x: f64, y: f64, c: &CodeSet, b: f64, h: f64, st_db: f64, bars: Option<&Bars>, top: bool, label: &str) {
    d.layer("CONCRETE", WHITE);
    d.rect(x, y - h, b, h);
    let cv = c.cover_beam;
    d.layer("STIRRUP", GREEN);
    d.rect(x + cv, y - h + cv, b - 2.0 * cv, h - 2.0 * cv);
    if let Some(bs) = bars.filter(|bs| bs.n > 0) {
        d.layer("REBAR", RED);
        let r = bs.db / 2.0;
        let (x0, x1) = (x + cv + st_db + r, x + b - cv - st_db - r);
        let per = bs.n.div_ceil(bs.layers.max(1));
        let mut left = bs.n;
        for layer in 0..bs.layers.max(1) {
            let k = left.min(per);
            left -= k;
            let off = cv + st_db + r + layer as f64 * (bs.db + c.min_clear.max(bs.db));
            let yy = if top { y - off } else { y - h + off };
            for px in bar_row(x0, x1, k) {
                d.circle(px, yy, r);
            }
        }
    }
    d.layer("TEXT", WHITE);
    d.text(x, y + 30.0, 40.0, label);
}

/// Longitudinal elevation of a beam span, with its bars, stirrups by zones, and the two end sections.
pub fn beam(d: &mut Dxf, x: f64, y: f64, c: &CodeSet, bd: &BeamDetail) -> f64 {
    let (l, h, b) = (bd.length, bd.h, bd.b);
    title(d, x, y, &format!("{} span {}: {:.0} x {:.0}, L = {:.0} mm", bd.beam, bd.span, b, h, l));
    let y0 = y - 200.0; // top of the beam
    d.layer("CONCRETE", WHITE);
    d.rect(x, y0 - h, l, h);
    d.layer("SUPPORT", GREY);
    d.line(x, y0 + 60.0, x, y0 - h - 60.0);
    d.line(x + l, y0 + 60.0, x + l, y0 - h - 60.0);
    let cv = c.cover_beam;
    let dst = bd.stirrup_i.db.max(bd.stirrup_f.db).max(bd.stirrup_mid.db);
    // stirrups
    d.layer("STIRRUP", GREEN);
    // stirrups: the end zones' own spacing from 50 mm in, the middle's between them
    let ends = |from_right: bool, zone: f64, s: f64| -> Vec<f64> {
        let mut v = vec![];
        let mut p = 50.0;
        while p <= zone.max(50.0) + 1e-6 {
            v.push(if from_right { l - p } else { p });
            p += s;
        }
        v
    };
    let left = ends(false, bd.zone_i, bd.stirrup_i.s);
    let right = ends(true, bd.zone_f, bd.stirrup_f.s);
    let mut all = left.clone();
    let sm = bd.stirrup_mid.s;
    let first_right = right.last().copied().unwrap_or(l);
    let mut p = left.last().copied().unwrap_or(0.0) + sm;
    while p <= first_right - 0.5 * sm {
        all.push(p);
        p += sm;
    }
    all.extend(right);
    for px in all {
        d.line(x + px, y0 - h + cv, x + px, y0 - cv);
    }
    // bars
    d.layer("REBAR", RED);
    if let Some(bb) = bd.bottom.as_ref().filter(|bb| bb.n > 0) {
        let yy = y0 - h + cv + dst + bb.db / 2.0;
        d.line(x + cv, yy, x + l - cv, yy);
    }
    for (bars, from, len) in [(&bd.top_i, 0.0, bd.top_len_i), (&bd.top_f, l - bd.top_len_f, bd.top_len_f)] {
        if let Some(bs) = bars.as_ref().filter(|bs| bs.n > 0) {
            let yy = y0 - cv - dst - bs.db / 2.0;
            let (a, e) = (from.max(cv), (from + len).min(l - cv));
            d.line(x + a, yy, x + e, yy);
        }
    }
    // labels
    d.layer("TEXT", WHITE);
    let lab = |bs: &Option<Bars>| bs.as_ref().map(|b| b.label()).filter(|s| !s.is_empty()).unwrap_or_else(|| "-".into());
    d.text(x + l / 2.0 - 400.0, y0 - h - 90.0, 40.0, &format!("bottom {}  (anchor {:.0})", lab(&bd.bottom), bd.bottom_anchor));
    d.text(x + 20.0, y0 + 90.0, 40.0, &format!("top {} for {:.0} mm", lab(&bd.top_i), bd.top_len_i));
    d.text(x + l - 700.0, y0 + 90.0, 40.0, &format!("top {} for {:.0} mm", lab(&bd.top_f), bd.top_len_f));
    d.text(x + 20.0, y0 - h - 170.0, 40.0, &format!("{} for {:.0} mm", bd.stirrup_i.label(), bd.zone_i));
    d.text(x + l / 2.0 - 100.0, y0 - h - 170.0, 40.0, &format!("middle {}", bd.stirrup_mid.label()));
    d.text(x + l - 600.0, y0 - h - 170.0, 40.0, &format!("{} for {:.0} mm", bd.stirrup_f.label(), bd.zone_f));
    // sections: at the start support (top bars) and at midspan (bottom bars)
    let sy = y0 - h - 400.0;
    section(d, x, sy, c, b, h, dst, bd.top_i.as_ref(), true, "section at the start support");
    section(d, x + b + 300.0, sy, c, b, h, dst, bd.bottom.as_ref(), false, "section at midspan");
    section(d, x + 2.0 * (b + 300.0), sy, c, b, h, dst, bd.top_f.as_ref(), true, "section at the end support");
    for (i, note) in bd.notes.iter().enumerate() {
        d.text(x + 3.0 * (b + 300.0), sy - 40.0 - 60.0 * i as f64, 35.0, &format!("! {note}"));
    }
    200.0 + h + 400.0 + h + GAP + 60.0 * bd.notes.len() as f64
}

/// A beam end with its shear tab, seen from the side of the web: the support face at the left.
pub fn shear_tab(d: &mut Dxf, x: f64, y: f64, label: &str, beam: &ISection, t: &ShearTab) -> f64 {
    title(d, x, y, &format!("{label}: shear tab, {} x M{} {}", t.n, t.d, t.grade));
    let top = y - 150.0;
    let h = beam.h;
    d.layer("SUPPORT", GREY);
    d.line(x, top + 50.0, x, top - h - 50.0);
    d.layer("BEAM", WHITE);
    let bx = x + 10.0; // the beam ends 10 mm from the support
    d.line(bx, top, bx + 400.0, top);
    d.line(bx, top - h, bx + 400.0, top - h);
    d.line(bx, top - beam.tf, bx + 400.0, top - beam.tf);
    d.line(bx, top - h + beam.tf, bx + 400.0, top - h + beam.tf);
    d.line(bx, top, bx, top - h);
    d.layer("PLATE", CYAN);
    let py = top - (h - t.plate_h) / 2.0;
    d.rect(x, py - t.plate_h, t.plate_w, t.plate_h);
    d.layer("BOLTS", RED);
    let cy = py - t.plate_h / 2.0;
    let bx_c = x + t.e;
    for i in 0..t.n {
        let yy = cy + (i as f64 - (t.n as f64 - 1.0) / 2.0) * t.pitch;
        d.circle(bx_c, yy, (t.d + 2.0) / 2.0);
        d.circle(bx_c, yy, t.d / 2.0);
    }
    d.layer("WELD", GREEN);
    d.line(x - 8.0, py, x - 8.0, py - t.plate_h);
    d.layer("TEXT", WHITE);
    d.text(x + 430.0, cy + 40.0, 40.0, &format!("plate {:.0} x {:.0} x {:.0}", t.plate_t, t.plate_h, t.plate_w));
    d.text(x + 430.0, cy - 20.0, 40.0, &format!("pitch {:.0}, edge {:.0}, eccentricity {:.0}", t.pitch, t.edge, t.e));
    d.text(x + 430.0, cy - 80.0, 40.0, &format!("fillet {:.0} mm both sides", t.weld_leg));
    150.0 + h + GAP
}

/// A beam end with its extended end plate: the plate seen from the beam, and the side elevation next to it.
pub fn end_plate(d: &mut Dxf, x: f64, y: f64, label: &str, beam: &ISection, col: Option<&ISection>, p: &EndPlate) -> f64 {
    title(d, x, y, &format!("{label}: end plate {}, {} x M{} {}, plate {:.0} x {:.0} x {:.0}", p.kind.label(), p.bolts(), p.d, p.grade, p.plate_t, p.plate_w, p.plate_h));
    let top = y - 150.0;
    // plate front view, centred on x + w/2; the beam's tension flange is at the top
    let (w, ph) = (p.plate_w, p.plate_h);
    let cx = x + w / 2.0;
    d.layer("PLATE", CYAN);
    d.rect(x, top - ph, w, ph);
    let m = (ph - beam.h) / 2.0; // plate above the beam's flange
    let y_flange_out = top - m;
    d.layer("BEAM", WHITE);
    d.rect(cx - beam.b / 2.0, y_flange_out - beam.tf, beam.b, beam.tf);
    d.rect(cx - beam.b / 2.0, y_flange_out - beam.h, beam.b, beam.tf);
    d.line(cx - beam.tw / 2.0, y_flange_out - beam.tf, cx - beam.tw / 2.0, y_flange_out - beam.h + beam.tf);
    d.line(cx + beam.tw / 2.0, y_flange_out - beam.tf, cx + beam.tw / 2.0, y_flange_out - beam.h + beam.tf);
    d.layer("BOLTS", RED);
    let g = p.gauge / 2.0;
    let mut rows: Vec<f64> = vec![y_flange_out + p.pf, y_flange_out - beam.tf - p.pf];
    if p.kind == Plate::Stiffened8 {
        rows.push(y_flange_out + p.pf + p.pitch);
        rows.push(y_flange_out - beam.tf - p.pf - p.pitch);
    }
    let y_low_out = y_flange_out - beam.h;
    // shear bolts at the compression flange: inner row, and the outer one if there are four
    rows.push(y_low_out + beam.tf + p.pf);
    if p.shear_bolts == 4 {
        rows.push(y_low_out - p.pf);
    }
    for yy in rows {
        for sx in [-g, g] {
            d.circle(cx + sx, yy, (p.d + 2.0) / 2.0);
            d.circle(cx + sx, yy, p.d / 2.0);
        }
    }
    if let Some(s) = &p.stiffener {
        d.layer("STIFFENER", YELLOW);
        d.line(cx, y_flange_out, cx, y_flange_out + s.h);
        d.text(cx + 10.0, y_flange_out + s.h / 2.0, 30.0, "stiffener");
    }
    // side view, to the right: column flange at the left, plate, beam flanges and web, stiffener
    let sx = x + w + 400.0;
    let tcf = col.map(|c| c.tf).unwrap_or(15.0);
    d.layer("COLUMN", MAGENTA);
    d.rect(sx, top - ph - 100.0, tcf, ph + 200.0);
    d.layer("PLATE", CYAN);
    let px = sx + tcf;
    d.rect(px, top - ph, p.plate_t, ph);
    d.layer("BEAM", WHITE);
    let bx = px + p.plate_t;
    let len = 350.0;
    for yy in [y_flange_out, y_flange_out - beam.tf, y_low_out + beam.tf, y_low_out] {
        d.line(bx, yy, bx + len, yy);
    }
    d.layer("WELD", GREEN);
    d.line(bx, y_flange_out + 6.0, bx + 6.0, y_flange_out);
    if let Some(s) = &p.stiffener {
        d.layer("STIFFENER", YELLOW);
        d.polygon(&[(bx, y_flange_out), (bx, y_flange_out + s.h), (bx + s.l, y_flange_out)]);
    }
    d.layer("BOLTS", RED);
    let mut ys: Vec<f64> = vec![y_flange_out + p.pf, y_flange_out - beam.tf - p.pf, y_low_out + beam.tf + p.pf];
    if p.kind == Plate::Stiffened8 {
        ys.push(y_flange_out + p.pf + p.pitch);
        ys.push(y_flange_out - beam.tf - p.pf - p.pitch);
    }
    if p.shear_bolts == 4 {
        ys.push(y_low_out - p.pf);
    }
    for yy in ys {
        d.line(sx - 20.0, yy, bx + 12.0, yy);
    }
    d.layer("TEXT", WHITE);
    let tx = sx + 560.0;
    let mut ty = top - 20.0;
    let mut say = |d: &mut Dxf, s: String| {
        d.text(tx, ty, 38.0, &s);
        ty -= 60.0;
    };
    say(d, format!("Ff = {:.0} kN, bolt lines {:.0} mm from the flange, gauge {:.0}", p.ff / 1e3, p.pf, p.gauge));
    say(d, match p.flange_weld {
        Some(l) => format!("flange weld: fillet {l:.0} mm both faces, web fillet {:.0} mm", p.web_weld),
        None => format!("flange weld: full penetration, web fillet {:.0} mm", p.web_weld),
    });
    if let Some(s) = &p.stiffener {
        say(d, format!("stiffener {:.0} mm thick, {:.0} high x {:.0} long", s.t, s.h, s.l));
    }
    if let Some(f) = &p.column_fix {
        if let Some((t, wd)) = f.continuity {
            say(d, format!("column: continuity plates {t:.0} x {wd:.0}, a pair at each beam flange"));
        }
        if let Some(t) = f.doubler {
            say(d, format!("column: web doubler {t:.0} mm"));
        }
    }
    let (g, r) = p.governing();
    say(d, format!("governs: {g} {r:.2}"));
    ph + 150.0 + GAP
}

/// Plan of a column on its base plate.
pub fn base_plate(d: &mut Dxf, x: f64, y: f64, label: &str, col: &ISection, p: &BasePlate) -> f64 {
    title(d, x, y, &format!("{label}: base plate {:.0} x {:.0} x {:.0}", p.n, p.b, p.t));
    let top = y - 150.0;
    d.layer("PLATE", CYAN);
    d.rect(x, top - p.n, p.b, p.n);
    let cx = x + p.b / 2.0;
    let cy = top - p.n / 2.0;
    d.layer("COLUMN", MAGENTA);
    // the column's flanges run across the plate's width b, its depth along n
    d.rect(cx - col.b / 2.0, cy + col.h / 2.0 - col.tf, col.b, col.tf);
    d.rect(cx - col.b / 2.0, cy - col.h / 2.0, col.b, col.tf);
    d.line(cx - col.tw / 2.0, cy - col.h / 2.0 + col.tf, cx - col.tw / 2.0, cy + col.h / 2.0 - col.tf);
    d.line(cx + col.tw / 2.0, cy - col.h / 2.0 + col.tf, cx + col.tw / 2.0, cy + col.h / 2.0 - col.tf);
    d.layer("TEXT", WHITE);
    d.text(x + p.b + 60.0, cy + 40.0, 40.0, &format!("φPp = {:.0} kN for Pu = {:.0} kN", p.phi_pp / 1e3, p.pu / 1e3));
    d.text(x + p.b + 60.0, cy - 20.0, 40.0, "anchor bolts: not designed");
    p.n + 150.0 + GAP
}

/// Plan of a slab: the bottom bars of both directions and the top bars at the supports, with their callouts.
pub fn slab(d: &mut Dxf, x: f64, y: f64, sl: &SlabDetail) -> f64 {
    let (lx, lz) = (sl.x.span, sl.z.span);
    title(d, x, y, &format!("{}: slab {:.0} x {:.0} mm, h = {:.0} mm, f'c {:.0} MPa", sl.name, lx, lz, sl.h, sl.fc));
    let top = y - 200.0;
    let y0 = top - lz; // bottom edge of the plan
    d.layer("SLAB", WHITE);
    d.rect(x, y0, lx, lz);
    // bars of the x direction run along x and repeat along z: one per spacing
    let run = |d: &mut Dxf, bars: &Option<crate::rebar::SlabBars>, from_x: f64, len: f64, along_x: bool, across: f64| {
        if let Some(b) = bars {
            let mut p = b.s / 2.0;
            while p < across {
                if along_x {
                    d.line(x + from_x, y0 + p, x + from_x + len, y0 + p);
                } else {
                    d.line(x + p, y0 + from_x, x + p, y0 + from_x + len);
                }
                p += b.s;
            }
        }
    };
    d.layer("SLAB_BOTTOM_X", RED);
    run(d, &sl.x.bottom, 20.0, lx - 40.0, true, lz);
    d.layer("SLAB_BOTTOM_Z", MAGENTA);
    run(d, &sl.z.bottom, 20.0, lz - 40.0, false, lx);
    d.layer("SLAB_TOP", BLUE);
    run(d, &sl.x.top_i, 0.0, sl.x.ext_i, true, lz);
    run(d, &sl.x.top_f, lx - sl.x.ext_f, sl.x.ext_f, true, lz);
    run(d, &sl.z.top_i, 0.0, sl.z.ext_i, false, lx);
    run(d, &sl.z.top_f, lz - sl.z.ext_f, sl.z.ext_f, false, lx);
    d.layer("TEXT", WHITE);
    let lab = |b: &Option<crate::rebar::SlabBars>| b.map(|b| b.label()).unwrap_or_else(|| "-".into());
    let mut ty = top;
    let mut say = |d: &mut Dxf, s: String| {
        d.text(x + lx + 100.0, ty - 40.0, 40.0, &s);
        ty -= 70.0;
    };
    let line = |name: &str, dd: &SlabDirDetail| {
        format!("{name}: bottom {}; top {} ({:.0} mm) / {} ({:.0} mm); Vu/phiVc {:.2}", lab(&dd.bottom), lab(&dd.top_i), dd.ext_i, lab(&dd.top_f), dd.ext_f, dd.shear_ratio)
    };
    say(d, line("x", &sl.x));
    say(d, line("z", &sl.z));
    say(d, format!("top bars: ld = {:.0} mm, ldh = {:.0} mm", sl.ld_top, sl.ldh));
    for n in &sl.notes {
        say(d, format!("! {n}"));
    }
    200.0 + lz + GAP
}

/// Cross-section of a column at 1:1: outline, ties (closed, with cross-ties) and bars, with the callout.
pub fn column(d: &mut Dxf, x: f64, y: f64, col: &ColumnDetail, names: &str, cover: f64) -> f64 {
    title(d, x, y, &format!("{names}: {:.0} x {:.0} mm, f'c {:.0} MPa", col.dy, col.dz, col.fc));
    let top = y - 200.0;
    // z across (width), y up (depth); origin at the lower-left corner of the outline
    let (ox, oy) = (x, top - col.dy);
    d.layer("COLUMN", WHITE);
    d.rect(ox, oy, col.dz, col.dy);
    d.layer("COLUMN_TIES", GREEN);
    let t = col.ties.db;
    d.rect(ox + cover + t / 2.0, oy + cover + t / 2.0, col.dz - 2.0 * cover - t, col.dy - 2.0 * cover - t);
    let (cx, cy) = (ox + col.dz / 2.0, oy + col.dy / 2.0);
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
    let zs = uniq(col.bars.iter().map(|b| b.1).collect());
    let ys = uniq(col.bars.iter().map(|b| b.0).collect());
    let (y0, y1) = (cy + ys[0], cy + ys[ys.len() - 1]);
    let (z0, z1) = (cx + zs[0], cx + zs[zs.len() - 1]);
    // cross-ties on the alternate interior bars, 2, 4, ...
    for j in (2..zs.len().saturating_sub(1)).step_by(2) {
        d.line(cx + zs[j], y0, cx + zs[j], y1);
    }
    for i in (2..ys.len().saturating_sub(1)).step_by(2) {
        d.line(z0, cy + ys[i], z1, cy + ys[i]);
    }
    d.layer("COLUMN_BARS", RED);
    for b in &col.bars {
        d.circle(cx + b.1, cy + b.0, col.db / 2.0);
    }
    d.layer("TEXT", WHITE);
    let mut ty = top;
    let mut say = |d: &mut Dxf, s: String| {
        d.text(ox + col.dz + 100.0, ty - 40.0, 40.0, &s);
        ty -= 70.0;
    };
    say(d, format!("{} %%c{:.0}  ({:.0} mm2, {:.2} %)", col.bars.len(), col.db, col.ast, 100.0 * col.rho));
    say(d, format!("ties %%c{:.0} c/{:.0}, {} + {} cross-tie(s)", col.ties.db, col.ties.s, col.ties.cross_y, col.ties.cross_z));
    say(d, format!("Pu {:.0} kN, Mz {:.1} My {:.1} kN.m, ratio {:.2}", col.pu / 1e3, col.mz / 1e6, col.my / 1e6, col.ratio));
    say(d, format!("lap: compression {:.0} mm, tension {:.0} mm", col.lap_compression, col.lap_tension));
    200.0 + col.dy.max(300.0) + GAP
}

/// Columns with the same section, bars and ties, grouped: (names, detail).
pub fn group_columns(cols: &[ColumnDetail]) -> Vec<(String, &ColumnDetail)> {
    let mut g: Vec<(String, &ColumnDetail)> = Vec::new();
    for c in cols {
        let same = |o: &ColumnDetail| o.dy == c.dy && o.dz == c.dz && o.fc == c.fc && o.db == c.db && o.ny == c.ny && o.nz == c.nz && o.ties == c.ties;
        match g.iter_mut().find(|(_, o)| same(o)) {
            Some((n, _)) => {
                n.push_str(", ");
                n.push_str(&c.bar);
            }
            None => g.push((c.bar.clone(), c)),
        }
    }
    g
}

/// Every drawing of a project on one sheet, one under another: the columns, the slabs, the beams' reinforcement, then the joints.
pub fn sheet(c: &CodeSet, beams: &[BeamDetail], slabs: &[SlabDetail], columns: &[ColumnDetail], joints: Option<&Joints>) -> Dxf {
    let mut d = Dxf::new();
    let mut y = 0.0;
    for (names, col) in group_columns(columns) {
        y -= column(&mut d, 0.0, y, col, &names, c.cover_beam);
    }
    for s in slabs {
        y -= slab(&mut d, 0.0, y, s);
    }
    for b in beams {
        y -= beam(&mut d, 0.0, y, c, b);
    }
    if let Some(j) = joints {
        for t in &j.tabs {
            let label = format!("{} {} (node {}, {})", t.beam, t.end, t.node, t.profile);
            match (&t.result, &t.moment) {
                (Some(Ok(s)), _) => y -= shear_tab(&mut d, 0.0, y, &label, &t.section, s),
                (_, Some(Ok(p))) => y -= end_plate(&mut d, 0.0, y, &label, &t.section, t.column_section.as_ref(), p),
                _ => {
                    title(&mut d, 0.0, y, &format!("{label}: no connection found"));
                    y -= 300.0;
                }
            }
        }
        for b in &j.bases {
            let label = format!("{} base at node {} ({})", b.column, b.node, b.profile);
            match &b.result {
                Ok(p) => y -= base_plate(&mut d, 0.0, y, &label, &b.section, p),
                Err(e) => {
                    title(&mut d, 0.0, y, &format!("{label}: {e}"));
                    y -= 300.0;
                }
            }
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    fn model_count(d: &s2d_core::Drawing) -> usize {
        d.blocks[&d.sheets[0].block].entities.len()
    }
    use crate::steel::{self, Options2};
    use e3d_core::MaterialLibrary;

    #[test]
    fn steel_sheet_reads_back_in_sumi_2d() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Examples/portico-acero.std");
        let mut lib = MaterialLibrary::builtin();
        let m = e3d_core::staad::read_file(&path, &mut lib).unwrap().model;
        let c = CodeSet::argentina();
        let j = steel::design(&m, &lib, &c, &Options2::default()).unwrap();
        let d = sheet(&c, &[], &[], &[], Some(&j));
        let n = d.entity_count();
        assert!(n > 100, "{n}");
        let text = d.finish();
        let loaded = s2d_dxf::read_dxf_bytes(text.as_bytes()).unwrap();
        assert_eq!(model_count(&loaded.drawing), n, "{:?}", loaded.warnings);
        for layer in ["PLATE", "BOLTS", "BEAM", "TEXT"] {
            assert!(loaded.drawing.layers.contains_key(layer), "{layer}");
        }
    }

    #[test]
    fn beam_sheet_has_bars_and_stirrups() {
        use crate::rebar::*;
        let c = CodeSet::argentina();
        let bd = BeamDetail {
            beam: "V1".into(),
            span: 1,
            length: 4000.0,
            b: 200.0,
            h: 400.0,
            bottom: Some(Bars { n: 3, db: 16.0, layers: 1, area: 603.0 }),
            top_i: Some(Bars { n: 2, db: 12.0, layers: 1, area: 226.0 }),
            top_f: Some(Bars { n: 5, db: 16.0, layers: 2, area: 1005.0 }),
            top_len_i: 1350.0,
            top_len_f: 1350.0,
            bottom_anchor: 650.0,
            stirrup_i: Stirrup { db: 8.0, s: 100.0 },
            stirrup_mid: Stirrup { db: 6.0, s: 200.0 },
            stirrup_f: Stirrup { db: 8.0, s: 100.0 },
            zone_i: 600.0,
            zone_f: 600.0,
            notes: vec![],
        };
        let d = sheet(&c, &[bd], &[], &[], None);
        let loaded = s2d_dxf::read_dxf_bytes(d.finish().as_bytes()).unwrap();
        assert_eq!(model_count(&loaded.drawing), d.entity_count());
        // 3 sections' bars: 2 + 3 + 5 circles at least
        let circles = d.finish().matches("\nCIRCLE\n").count();
        assert_eq!(circles, 2 + 3 + 5);
        assert!(loaded.drawing.layers.contains_key("STIRRUP") && loaded.drawing.layers.contains_key("REBAR"));
    }

    #[test]
    fn slab_plan() {
        use crate::rebar::*;
        let c = CodeSet::argentina();
        let dd = |bottom: Option<SlabBars>| SlabDirDetail { span: 4000.0, bottom, top_i: Some(SlabBars { db: 8.0, s: 150.0, area: 335.0 }), top_f: None, ext_i: 1250.0, ext_f: 0.0, shear_ratio: 0.4 };
        let sl = SlabDetail { name: "L1".into(), h: 120.0, fc: 21.0, x: dd(Some(SlabBars { db: 8.0, s: 200.0, area: 251.0 })), z: dd(Some(SlabBars { db: 10.0, s: 250.0, area: 314.0 })), ld_top: 600.0, ldh: 250.0, notes: vec![] };
        let d = sheet(&c, &[], &[sl], &[], None);
        let text = d.finish();
        assert!(s2d_dxf::read_dxf_bytes(text.as_bytes()).is_ok());
        // bottom x: 4000/200 = 20 lines, bottom z: 16; top x at the start: 4000/150 = 27, top z: 27; plus the 4 edges and texts
        assert_eq!(text.matches("SLAB_BOTTOM_X").count(), 20 + 1); // + its layer table entry
        assert_eq!(text.matches("SLAB_BOTTOM_Z").count(), 16 + 1);
    }

    #[test]
    fn column_section() {
        let c = CodeSet::argentina();
        let cd = crate::columns::choose(&c, 300.0, 300.0, 25.0, 2800.0, &[("a".into(), 800e3, (10e6, 20e6), (0.0, 0.0), 0.0, 0.0)], &Default::default()).unwrap();
        let n = cd.bars.len();
        let d = sheet(&c, &[], &[], &[cd.clone(), cd], None);
        let text = d.finish();
        assert!(s2d_dxf::read_dxf_bytes(text.as_bytes()).is_ok());
        // two identical columns are drawn once: n circles
        assert_eq!(text.matches("\nCIRCLE\n").count(), n);
    }
}
