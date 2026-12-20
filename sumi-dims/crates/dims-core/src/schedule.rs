//! Bar schedule: every bar of the beams, slabs and columns as a mark with its shape, diameter, cut length, quantity and
//! weight, and the totals per diameter.
//!
//! Lengths are developed lengths of the bar's axis, in mm, rounded up to 10 mm:
//! * beam bottom bars: span + the anchorage into each support; top bars: the extension past the face + the 12 db tail of a
//!   standard 90° hook down into the support (L shape);
//! * stirrups and ties: the centreline perimeter + two hooks of max(6 db, 75 mm); cross-ties: the inner width + db + two hooks;
//! * slab bars: the span (positive) or the extension + the tail down the slab (negative, L shape), one bar per spacing;
//! * column bars: the unsupported length + one compression lap (bars lapped at every floor).
//!
//! Bends add no allowance (a hook's centreline is slightly longer than its straight tail): the weights are those of the
//! straight developed lengths, nominal 7850 kg/m³. A bar over an edge shared by two slabs is counted once per slab.

use dims_i18n::{t as tl, tr};
use crate::code::CodeSet;
use crate::columns::ColumnDetail;
use crate::rebar::{hook_main, stirrup_positions, BeamDetail, SlabDetail};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shape {
    Straight,
    /// One 90° hook.
    L,
    /// Closed stirrup or tie.
    Closed,
    /// Single leg with two 135° hooks.
    Cross,
}

impl Shape {
    pub fn name(&self) -> &'static str {
        match self {
            Shape::Straight => tl("straight"),
            Shape::L => tl("L"),
            Shape::Closed => tl("closed"),
            Shape::Cross => tl("cross-tie"),
        }
    }
}

/// One line of an element: `n` bars of a mark.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Index of the floor level (see [`crate::bridge::levels`]); `None` when the element could not be placed.
    pub storey: Option<usize>,
    pub element: String,
    pub what: String,
    pub mark: u32,
    pub n: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub mark: u32,
    pub shape: Shape,
    pub db: f64,
    /// Cut length (mm).
    pub length: f64,
    /// Quantity over the whole project.
    pub n: u32,
}

impl Mark {
    /// kg/m of a bar of this diameter.
    pub fn kg_per_m(db: f64) -> f64 {
        std::f64::consts::PI * db * db / 4.0 * 7850.0 * 1e-6
    }

    pub fn weight(&self) -> f64 {
        self.n as f64 * self.length / 1000.0 * Self::kg_per_m(self.db)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Schedule {
    pub lines: Vec<Line>,
    pub marks: Vec<Mark>,
    /// Elevations of the floor levels (mm), lowest first: the names of the storeys.
    pub levels: Vec<f64>,
    /// Rule set and standards of the results (first lines of the CSV).
    pub header: Vec<String>,
}

impl Schedule {
    /// Total weight (kg) per diameter.
    pub fn by_diameter(&self) -> Vec<(f64, f64, f64)> {
        let mut m: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
        for k in &self.marks {
            let e = m.entry((k.db * 10.0) as u32).or_default();
            e.0 += k.n as f64 * k.length / 1000.0;
            e.1 += k.weight();
        }
        m.into_iter().map(|(d, (l, w))| (d as f64 / 10.0, l, w)).collect()
    }

    /// The storeys present, lowest first; the elements that could not be placed last.
    pub fn storeys(&self) -> Vec<Option<usize>> {
        let mut v: Vec<Option<usize>> = self.lines.iter().map(|l| l.storey).collect();
        v.sort_by_key(|s| s.unwrap_or(usize::MAX));
        v.dedup();
        v
    }

    /// "Level 2 (y = 6.20 m)": the name of a storey.
    pub fn storey_name(&self, storey: Option<usize>) -> String {
        match storey {
            Some(k) => match self.levels.get(k) {
                Some(y) => tr!("Level {} (y = {:.2} m)", k, y / 1000.0),
                None => tr!("Level {}", k),
            },
            None => tl("Unassigned").to_string(),
        }
    }

    /// The marks used in a storey with their quantity there: (mark, quantity).
    pub fn storey_rows(&self, storey: Option<usize>) -> Vec<(&Mark, u32)> {
        let mut q: BTreeMap<u32, u32> = BTreeMap::new();
        for l in self.lines.iter().filter(|l| l.storey == storey) {
            *q.entry(l.mark).or_default() += l.n;
        }
        q.into_iter().filter_map(|(m, n)| self.marks.iter().find(|k| k.mark == m).map(|k| (k, n))).collect()
    }

    /// Length (m) and weight (kg) per diameter in a storey: (diameter, length, weight).
    pub fn storey_by_diameter(&self, storey: Option<usize>) -> Vec<(f64, f64, f64)> {
        let mut m: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
        for (k, n) in self.storey_rows(storey) {
            let e = m.entry((k.db * 10.0) as u32).or_default();
            let len = n as f64 * k.length / 1000.0;
            e.0 += len;
            e.1 += len * Mark::kg_per_m(k.db);
        }
        m.into_iter().map(|(d, (l, w))| (d as f64 / 10.0, l, w)).collect()
    }

    pub fn storey_weight(&self, storey: Option<usize>) -> f64 {
        self.storey_by_diameter(storey).iter().map(|d| d.2).sum::<f64>() + 0.0
    }

    pub fn total_weight(&self) -> f64 {
        self.marks.iter().map(Mark::weight).sum::<f64>() + 0.0
    }

    /// CSV of the marks: mark, shape, diameter, length, quantity, total length (m), weight (kg).
    pub fn csv(&self) -> String {
        let mut s: String = self.header.iter().map(|l| format!("\"{}\"\n", l.replace('"', "'"))).collect();
        s += &format!("\n{}\n", tl("mark,shape,diameter_mm,length_mm,quantity,total_length_m,weight_kg"));
        for k in &self.marks {
            s += &format!("{},{},{},{:.0},{},{:.2},{:.2}\n", k.mark, k.shape.name(), k.db, k.length, k.n, k.n as f64 * k.length / 1000.0, k.weight());
        }
        s += &format!("\n{}\n", tl("storey,element,what,mark,quantity"));
        for l in &self.lines {
            s += &format!("\"{}\",{},{},{},{}\n", self.storey_name(l.storey), l.element, l.what, l.mark, l.n);
        }
        s += &format!("\n{}\n", tl("storey,mark,quantity,total_length_m,weight_kg"));
        for st in self.storeys() {
            for (k, n) in self.storey_rows(st) {
                let len = n as f64 * k.length / 1000.0;
                s += &format!("\"{}\",{},{},{:.2},{:.2}\n", self.storey_name(st), k.mark, n, len, len * Mark::kg_per_m(k.db));
            }
        }
        s
    }
}

struct Builder {
    lines: Vec<Line>,
    marks: Vec<Mark>,
    storey: Option<usize>,
}

impl Builder {
    fn add(&mut self, element: &str, what: &str, shape: Shape, db: f64, length: f64, n: u32) {
        if n == 0 || db <= 0.0 || length <= 0.0 {
            return;
        }
        let length = (length / 10.0).ceil() * 10.0;
        let mark = match self.marks.iter_mut().find(|m| m.shape == shape && m.db == db && m.length == length) {
            Some(m) => {
                m.n += n;
                m.mark
            }
            None => {
                let mark = self.marks.len() as u32 + 1;
                self.marks.push(Mark { mark, shape, db, length, n });
                mark
            }
        };
        self.lines.push(Line { storey: self.storey, element: element.into(), what: what.into(), mark, n });
    }
}

fn hook_ext(db: f64) -> f64 {
    (6.0 * db).max(75.0)
}

/// Closed stirrup of a `w` x `h` section: centreline perimeter and two hooks.
fn closed_len(w: f64, h: f64, cover: f64, db: f64) -> f64 {
    2.0 * ((w - 2.0 * cover - db) + (h - 2.0 * cover - db)) + 2.0 * hook_ext(db)
}

pub fn build(c: &CodeSet, beams: &[BeamDetail], slabs: &[SlabDetail], columns: &[ColumnDetail]) -> Schedule {
    build_with(c, beams, slabs, columns, None)
}

/// Like [`build`], with the storeys of the details (levels) mapped to the chosen storeys: `map[level] = storey`.
pub fn build_with(c: &CodeSet, beams: &[BeamDetail], slabs: &[SlabDetail], columns: &[ColumnDetail], map: Option<&[usize]>) -> Schedule {
    let st = |k: Option<usize>| k.and_then(|k| map.map_or(Some(k), |m| m.get(k).copied()));
    let mut b = Builder { lines: vec![], marks: vec![], storey: None };
    let cv = c.cover_beam;
    for bd in beams {
        b.storey = st(bd.storey);
        let el = format!("{} span {}", bd.beam, bd.span);
        if let Some(x) = bd.bottom.as_ref().filter(|x| x.n > 0) {
            b.add(&el, tl("bottom bars"), Shape::Straight, x.db, bd.length + 2.0 * bd.bottom_anchor, x.n);
        }
        for (x, len, side) in [(&bd.top_i, bd.top_len_i, tl("top bars, start")), (&bd.top_f, bd.top_len_f, tl("top bars, end"))] {
            if let Some(x) = x.as_ref().filter(|x| x.n > 0) {
                b.add(&el, side, Shape::L, x.db, len + hook_main(x.db).1, x.n);
            }
        }
        let pos = stirrup_positions(bd);
        let (l, zi, zf) = (bd.length, bd.zone_i.max(50.0), bd.zone_f.max(50.0));
        for (name, st, count) in [
            (tl("stirrups, start zone"), bd.stirrup_i, pos.iter().filter(|&&p| p <= zi + 1e-6).count()),
            (tl("stirrups, end zone"), bd.stirrup_f, pos.iter().filter(|&&p| p >= l - zf - 1e-6 && p > zi + 1e-6).count()),
            (tl("stirrups, middle"), bd.stirrup_mid, pos.iter().filter(|&&p| p > zi + 1e-6 && p < l - zf - 1e-6).count()),
        ] {
            b.add(&el, name, Shape::Closed, st.db, closed_len(bd.b, bd.h, cv, st.db), count as u32);
        }
    }
    for s in slabs {
        b.storey = st(s.storey);
        let tail = (s.h - 2.0 * cv).max(50.0);
        for (dir, name, along, across) in [(&s.x, "x", s.x.span, s.z.span), (&s.z, "z", s.z.span, s.x.span)] {
            let count = |sp: f64| (across / sp).ceil() as u32;
            if let Some(x) = dir.bottom {
                b.add(&s.name, &tr!("bottom bars along {}", name), Shape::Straight, x.db, along, count(x.s));
            }
            for (x, ext, side) in [(dir.top_i, dir.ext_i, "start"), (dir.top_f, dir.ext_f, "end")] {
                if let Some(x) = x {
                    b.add(&s.name, &tr!("top bars along {}, {}", name, tl(side)), Shape::L, x.db, ext + tail, count(x.s));
                }
            }
        }
    }
    for col in columns {
        b.storey = st(col.storey);
        let names = col.bar.as_str();
        let t = col.ties.db;
        b.add(names, tl("longitudinal bars"), Shape::Straight, col.db, col.lu + col.lap_compression, col.bars.len() as u32);
        let n_ties = (col.lu / col.ties.s).ceil() as u32 + 1;
        b.add(names, tl("ties"), Shape::Closed, t, closed_len(col.dz, col.dy, cv, t), n_ties);
        // cross-ties: parallel to y span the depth, parallel to z the width
        b.add(names, tl("cross-ties (parallel to y)"), Shape::Cross, t, col.dy - 2.0 * cv + 2.0 * hook_ext(t), col.ties.cross_y as u32 * n_ties);
        b.add(names, tl("cross-ties (parallel to z)"), Shape::Cross, t, col.dz - 2.0 * cv + 2.0 * hook_ext(t), col.ties.cross_z as u32 * n_ties);
    }
    Schedule { lines: b.lines, marks: b.marks, levels: vec![], header: crate::report::header(c) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rebar::*;

    fn beam() -> BeamDetail {
        BeamDetail { fc: 25.0, d: 0.0, diagram: Default::default(),
            storey: None,
            beam: "V1".into(),
            span: 1,
            length: 4000.0,
            b: 200.0,
            h: 400.0,
            bottom: Some(Bars { n: 3, db: 16.0, layers: 1, area: 603.0 }),
            top_i: Some(Bars { n: 2, db: 12.0, layers: 1, area: 226.0 }),
            top_f: None,
            top_len_i: 1350.0,
            top_len_f: 0.0,
            bottom_anchor: 650.0,
            stirrup_i: Stirrup { db: 8.0, s: 100.0 },
            stirrup_mid: Stirrup { db: 6.0, s: 200.0 },
            stirrup_f: Stirrup { db: 8.0, s: 100.0 },
            zone_i: 600.0,
            zone_f: 600.0,
            notes: vec![],
        }
    }

    #[test]
    fn weights_are_the_commercial_ones() {
        // Ø6 0,222, Ø8 0,395, Ø10 0,617, Ø12 0,888, Ø16 1,578, Ø20 2,466, Ø25 3,853, Ø32 6,313 kg/m
        for (d, w) in [(6.0, 0.222), (8.0, 0.395), (10.0, 0.617), (12.0, 0.888), (16.0, 1.578), (20.0, 2.466), (25.0, 3.853), (32.0, 6.313)] {
            assert!((Mark::kg_per_m(d) - w).abs() < 0.002, "{d}");
        }
    }

    #[test]
    fn beam_schedule_by_hand() {
        let c = CodeSet::argentina();
        let s = build(&c, &[beam()], &[], &[]);
        // bottom: 3 bars of 4000 + 1300 = 5300 mm
        let bot = s.marks.iter().find(|m| m.db == 16.0).unwrap();
        assert_eq!((bot.n, bot.length, bot.shape), (3, 5300.0, Shape::Straight));
        // top: 2 L bars of 1350 + 12 * 12 = 1494 -> 1500 (up to 10 mm)
        let top = s.marks.iter().find(|m| m.db == 12.0).unwrap();
        assert_eq!((top.n, top.length, top.shape), (2, 1500.0, Shape::L));
        // stirrup Ø8: 2((200-40-8)+(400-40-8)) + 2*75 -> hook = max(48, 75) = 75: 2*504 + 150 = 1158 -> 1160
        let st = s.marks.iter().find(|m| m.db == 8.0).unwrap();
        assert_eq!((st.length, st.shape), (1160.0, Shape::Closed));
        // stirrups: zones 50, 150, ..., 550 (6) at each end; the middle is chained: all positions counted once
        let total = s.lines.iter().filter(|l| l.what.starts_with("stirrups")).map(|l| l.n).sum::<u32>() as usize;
        assert_eq!(total, stirrup_positions(&beam()).len());
        // the weight of the bottom bars: 3 * 5,3 m * 1,578
        assert!((bot.weight() - 3.0 * 5.3 * 1.578).abs() < 0.05);
        assert!((s.total_weight() - s.by_diameter().iter().map(|d| d.2).sum::<f64>()).abs() < 1e-9);
    }

    #[test]
    fn equal_bars_share_a_mark() {
        let c = CodeSet::argentina();
        let s = build(&c, &[beam(), beam()], &[], &[]);
        let bot: Vec<_> = s.marks.iter().filter(|m| m.db == 16.0).collect();
        assert_eq!(bot.len(), 1);
        assert_eq!(bot[0].n, 6);
        assert!(s.csv().lines().count() > 5);
    }

    #[test]
    fn slab_and_column() {
        let c = CodeSet::argentina();
        let dd = |bottom: Option<SlabBars>| SlabDirDetail { span: 4000.0, bottom, top_i: Some(SlabBars { db: 8.0, s: 150.0, area: 335.0 }), top_f: None, ext_i: 1250.0, ext_f: 0.0, shear_ratio: 0.4 };
        let sl = SlabDetail { plates: Default::default(), storey: None, name: "L1".into(), h: 120.0, fc: 21.0, x: dd(Some(SlabBars { db: 8.0, s: 200.0, area: 251.0 })), z: dd(Some(SlabBars { db: 10.0, s: 250.0, area: 314.0 })), ld_top: 600.0, ldh: 250.0, notes: vec![] };
        let cd = crate::columns::choose(&c, 300.0, 300.0, 25.0, 2800.0, &[("a".into(), 800e3, (10e6, 20e6), (0.0, 0.0), 0.0, 0.0)], &Default::default()).unwrap();
        let n = cd.bars.len() as u32;
        let s = build(&c, &[], &[sl], &[cd.clone(), cd.clone()]);
        // slab: bottom x Ø8: 4000 / 200 = 20 bars of 4000; bottom z Ø10: 16 bars; tops Ø8: 27 + 27 bars of 1250 + 80 = 1330
        assert!(s.marks.iter().any(|m| m.db == 10.0 && m.n == 16 && m.length == 4000.0));
        assert!(s.marks.iter().any(|m| m.db == 8.0 && m.shape == Shape::L && m.length == 1330.0 && m.n == 54));
        // two equal columns: one group, 2 * n bars of lu + lap
        let lb = s.marks.iter().find(|m| m.db == cd.db && m.shape == Shape::Straight && m.length >= 2800.0).unwrap();
        assert_eq!(lb.n, 2 * n);
        assert_eq!(lb.length, ((2800.0 + cd.lap_compression) / 10.0f64).ceil() * 10.0);
    }

    #[test]
    fn storeys_split_the_schedule_and_add_up() {
        let c = CodeSet::argentina();
        let (mut a, mut b, mut z) = (beam(), beam(), beam());
        a.storey = Some(1);
        b.storey = Some(2);
        z.storey = None;
        let mut s = build(&c, &[a, b.clone(), b, z], &[], &[]);
        s.levels = vec![0.0, 3050.0, 6100.0];
        assert_eq!(s.storeys(), vec![Some(1), Some(2), None]);
        assert!(s.storey_name(Some(2)).contains("6.10"));
        assert_eq!(s.storey_name(None), "Unassigned");
        // equal beams share marks; the second storey has two of them, the first one
        let m16 = s.marks.iter().find(|m| m.db == 16.0).unwrap().mark;
        let q = |st: Option<usize>| s.storey_rows(st).iter().find(|(k, _)| k.mark == m16).map(|x| x.1).unwrap();
        assert_eq!((q(Some(1)), q(Some(2)), q(None)), (3, 6, 3));
        // the storeys add up to the project
        let sum: f64 = s.storeys().into_iter().map(|st| s.storey_weight(st)).sum();
        assert!((sum - s.total_weight()).abs() < 1e-6, "{sum} {}", s.total_weight());
        let csv = s.csv();
        assert!(csv.contains("\"Level 2 (y = 6.10 m)\""));
    }

    #[test]
    fn floors_merge_the_levels_that_are_not_storeys() {
        use crate::analysis::{Analysis, Floors, LevelInfo};
        let c = CodeSet::argentina();
        let (mut b1, mut b3) = (beam(), beam());
        b1.storey = Some(1);
        b3.storey = Some(3);
        let mut col = crate::columns::choose(&c, 300.0, 300.0, 25.0, 1500.0, &[("a".into(), 800e3, (10e6, 20e6), (0.0, 0.0), 0.0, 0.0)], &Default::default()).unwrap();
        col.storey = Some(2); // reaches a stair landing, between the floors at 3000 and 6000
        let lv = |y: f64, beams, columns| LevelInfo { y, beams, slabs: 0, columns, floor: true };
        let mut a = Analysis { beams: vec![b1, b3], columns: vec![col], levels: vec![lv(0.0, 0, 0), lv(3000.0, 1, 0), lv(4500.0, 0, 1), lv(6000.0, 1, 0)], ..Default::default() };
        // automatic: the levels with a beam or a slab; the landing's column goes to the floor above it
        a.set_floors(&Floors::Auto, &c);
        assert_eq!(a.levels.iter().map(|l| l.floor).collect::<Vec<_>>(), vec![false, true, false, true]);
        assert_eq!(a.schedule.levels, vec![3000.0, 6000.0]);
        assert_eq!(a.schedule.storeys(), vec![Some(0), Some(1)]);
        let col_line = a.schedule.lines.iter().find(|l| l.what.contains("longitudinal")).unwrap();
        assert_eq!(col_line.storey, Some(1));
        // every level: as the levels are
        a.set_floors(&Floors::All, &c);
        assert_eq!(a.schedule.storeys().len(), 3);
        // a list: only the roof; everything below it belongs to it
        a.set_floors(&Floors::List(vec![6000.0]), &c);
        assert_eq!(a.schedule.storeys(), vec![Some(0)]);
        assert!((a.schedule.storey_weight(Some(0)) - a.schedule.total_weight()).abs() < 1e-9);
        // a list that matches nothing falls back to every level
        a.set_floors(&Floors::List(vec![123.0]), &c);
        assert_eq!(a.levels.iter().filter(|l| l.floor).count(), 4);
        // and the setting survives a round trip in the project file
        let mut st = crate::analysis::Settings::default();
        st.floors = Floors::List(vec![3000.0, 6000.0]);
        let back: crate::analysis::Settings = serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(back.floors, st.floors);
        assert_eq!(serde_json::to_string(&Floors::Auto).unwrap(), "\"auto\"");
    }
}
